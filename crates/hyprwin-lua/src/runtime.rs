//! Isolated Lua 5.4 (`mlua`) evaluation runtime for `HyprWin` (`hl.*`) configurations.

use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hyprwin_core::{CubicBezier, MonitorModeRule, MonitorPositionRule, MonitorRule, Rgba};
use mlua::{HookTriggers, Lua, Table, Value, VmState};

use crate::config::{
    AnimationSpec, CompiledAction, ConfigValidationError, EnvVarSpec, ExecSpec, GestureSpec,
    HyprConfig, KeybindSpec, LayerRuleSpec, NamedCurve, WindowRuleSpec, WorkspaceRuleSpec,
    compile_bind_action,
};

/// Default wall-clock evaluation timeout for Lua configuration scripts (`500ms`).
pub const DEFAULT_EVAL_TIMEOUT: Duration = Duration::from_millis(500);

/// Hard Lua VM heap allocation limit (`16 MiB`).
pub const LUA_MEMORY_LIMIT_BYTES: usize = 16 * 1024 * 1024;

/// Number of VM instructions between wall-clock timeout hook checks.
const HOOK_INSTRUCTION_INTERVAL: u32 = 10_000;

/// Errors returned while loading or evaluating a Lua configuration script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigLoadError {
    /// Reading the Lua entry file failed.
    Io(String),
    /// Parsing or executing the Lua chunk failed.
    Lua(String),
    /// Script execution exceeded the configured wall-clock timeout.
    Timeout,
    /// Resulting [`HyprConfig`] failed invariant validation.
    Validation(ConfigValidationError),
}

impl fmt::Display for ConfigLoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(msg) => write!(f, "config I/O error: {msg}"),
            Self::Lua(msg) => write!(f, "Lua config error: {msg}"),
            Self::Timeout => f.write_str("Lua config evaluation timed out"),
            Self::Validation(err) => write!(f, "config validation error: {err}"),
        }
    }
}

impl std::error::Error for ConfigLoadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Validation(err) => Some(err),
            Self::Io(_) | Self::Lua(_) | Self::Timeout => None,
        }
    }
}

impl From<ConfigValidationError> for ConfigLoadError {
    fn from(err: ConfigValidationError) -> Self {
        Self::Validation(err)
    }
}

impl From<std::io::Error> for ConfigLoadError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

impl From<mlua::Error> for ConfigLoadError {
    fn from(err: mlua::Error) -> Self {
        Self::Lua(err.to_string())
    }
}

struct EvalState {
    config: HyprConfig,
    next_callback_id: u32,
}

impl EvalState {
    fn new() -> Self {
        let mut config = HyprConfig::base_setup_defaults();
        config.monitors.clear();
        config.gestures.clear();
        config.curves.clear();
        config.animations.clear();
        config.workspace_rules.clear();
        config.layer_rules.clear();
        config.window_rules.clear();
        config.keybinds.clear();
        config.env.clear();
        config.execs.clear();
        Self {
            config,
            next_callback_id: 1,
        }
    }

    fn alloc_callback_id(&mut self) -> u32 {
        let id = self.next_callback_id;
        self.next_callback_id = self.next_callback_id.saturating_add(1);
        id
    }
}

/// Evaluates `source` in a fresh isolated staging `mlua::Lua` VM and validates the
/// resulting [`HyprConfig`].
///
/// # Errors
/// Returns [`ConfigLoadError::Timeout`] if evaluation exceeds `timeout`,
/// [`ConfigLoadError::Lua`] on Lua syntax/runtime/memory errors, or
/// [`ConfigLoadError::Validation`] if the resulting config fails invariants.
pub(crate) fn evaluate_lua_str(
    source: &str,
    chunk_name: Option<&str>,
    base_dir: Option<&Path>,
    timeout: Duration,
) -> Result<HyprConfig, ConfigLoadError> {
    let lua = Lua::new();
    lua.set_memory_limit(LUA_MEMORY_LIMIT_BYTES)?;

    if let Some(dir) = base_dir {
        prepend_package_path(&lua, dir)?;
    }

    let state = Arc::new(Mutex::new(EvalState::new()));
    register_hl_globals(&lua, &state)?;

    let timed_out = Arc::new(AtomicBool::new(false));
    let hook_flag = Arc::clone(&timed_out);
    let deadline = Instant::now().checked_add(timeout);

    lua.set_hook(
        HookTriggers::new().every_nth_instruction(HOOK_INSTRUCTION_INTERVAL),
        move |_lua, _debug| {
            let expired = deadline.is_some_and(|limit| Instant::now() >= limit);
            if expired || hook_flag.load(Ordering::Relaxed) {
                hook_flag.store(true, Ordering::Relaxed);
                return Err(mlua::Error::RuntimeError(
                    "config evaluation timed out".to_string(),
                ));
            }
            Ok(VmState::Continue)
        },
    );

    let mut chunk = lua.load(source);
    if let Some(name) = chunk_name {
        chunk = chunk.set_name(name);
    }
    let exec_result = chunk.exec();
    lua.remove_hook();

    if timed_out.load(Ordering::Relaxed) {
        return Err(ConfigLoadError::Timeout);
    }
    exec_result?;

    let cfg = state
        .lock()
        .map_err(|_| ConfigLoadError::Lua("internal evaluation state poisoned".to_string()))?
        .config
        .clone();
    cfg.validate()?;
    Ok(cfg)
}

fn prepend_package_path(lua: &Lua, dir: &Path) -> mlua::Result<()> {
    let Ok(package) = lua.globals().get::<Table>("package") else {
        return Ok(());
    };
    let existing: String = package.get("path").unwrap_or_default();
    let dir_str = dir.to_string_lossy();
    let updated = if existing.is_empty() {
        format!("{dir_str}/?.lua;{dir_str}/?/init.lua")
    } else {
        format!("{dir_str}/?.lua;{dir_str}/?/init.lua;{existing}")
    };
    package.set("path", updated)
}

fn with_state<R>(
    state: &Arc<Mutex<EvalState>>,
    f: impl FnOnce(&mut EvalState) -> mlua::Result<R>,
) -> mlua::Result<R> {
    let mut guard = state
        .lock()
        .map_err(|_| mlua::Error::RuntimeError("evaluation state lock poisoned".to_string()))?;
    f(&mut guard)
}

fn register_hl_globals(lua: &Lua, state: &Arc<Mutex<EvalState>>) -> mlua::Result<()> {
    let hl = lua.create_table()?;
    register_config_fns(lua, &hl, state)?;
    register_rule_fns(lua, &hl, state)?;
    register_exec_and_bind_fns(lua, &hl, state)?;
    hl.set("dsp", build_dsp_table(lua)?)?;
    lua.globals().set("hl", hl)
}

fn register_config_fns(lua: &Lua, hl: &Table, state: &Arc<Mutex<EvalState>>) -> mlua::Result<()> {
    let st = Arc::clone(state);
    hl.set(
        "config",
        lua.create_function(move |_, tbl: Table| {
            with_state(&st, |s| merge_config_table(&mut s.config, &tbl))
        })?,
    )?;

    let st = Arc::clone(state);
    hl.set(
        "monitor",
        lua.create_function(move |_, tbl: Table| {
            let rule = parse_monitor_rule(&tbl)?;
            with_state(&st, |s| {
                s.config.monitors.push(rule);
                Ok(())
            })
        })?,
    )?;

    let st = Arc::clone(state);
    hl.set(
        "gesture",
        lua.create_function(move |_, tbl: Table| {
            with_state(&st, |s| {
                let spec = parse_gesture_spec(&tbl, s)?;
                s.config.gestures.push(spec);
                Ok(())
            })
        })?,
    )?;

    let st = Arc::clone(state);
    hl.set(
        "curve",
        lua.create_function(move |_, (name, tbl): (String, Table)| {
            let curve = parse_named_curve(name, &tbl)?;
            with_state(&st, |s| {
                upsert_curve(&mut s.config.curves, curve);
                Ok(())
            })
        })?,
    )?;

    let st = Arc::clone(state);
    hl.set(
        "animation",
        lua.create_function(move |_, tbl: Table| {
            let anim = parse_animation_spec(&tbl)?;
            with_state(&st, |s| {
                upsert_animation(&mut s.config.animations, anim);
                Ok(())
            })
        })?,
    )
}

fn register_rule_fns(lua: &Lua, hl: &Table, state: &Arc<Mutex<EvalState>>) -> mlua::Result<()> {
    let st = Arc::clone(state);
    hl.set(
        "window_rule",
        lua.create_function(move |_, tbl: Table| {
            let rule = parse_window_rule(&tbl)?;
            with_state(&st, |s| {
                s.config.window_rules.push(rule);
                Ok(())
            })
        })?,
    )?;

    let st = Arc::clone(state);
    hl.set(
        "layer_rule",
        lua.create_function(move |_, tbl: Table| {
            let rule = parse_layer_rule(&tbl)?;
            with_state(&st, |s| {
                s.config.layer_rules.push(rule);
                Ok(())
            })
        })?,
    )?;

    let st = Arc::clone(state);
    hl.set(
        "workspace_rule",
        lua.create_function(move |_, tbl: Table| {
            let rule = parse_workspace_rule(&tbl)?;
            with_state(&st, |s| {
                s.config.workspace_rules.push(rule);
                Ok(())
            })
        })?,
    )
}

fn register_exec_and_bind_fns(
    lua: &Lua,
    hl: &Table,
    state: &Arc<Mutex<EvalState>>,
) -> mlua::Result<()> {
    let st = Arc::clone(state);
    hl.set(
        "env",
        lua.create_function(move |_, (key, value): (String, Value)| {
            let val_str = value_to_string(&value, "env value")?;
            with_state(&st, |s| {
                upsert_env(
                    &mut s.config.env,
                    EnvVarSpec {
                        key,
                        value: val_str,
                    },
                );
                Ok(())
            })
        })?,
    )?;

    let st = Arc::clone(state);
    hl.set(
        "exec_once",
        lua.create_function(move |_, command: String| {
            with_state(&st, |s| {
                s.config.execs.push(ExecSpec {
                    command,
                    once: true,
                });
                Ok(())
            })
        })?,
    )?;

    let st = Arc::clone(state);
    hl.set(
        "exec",
        lua.create_function(move |_, command: String| {
            with_state(&st, |s| {
                s.config.execs.push(ExecSpec {
                    command,
                    once: false,
                });
                Ok(())
            })
        })?,
    )?;

    let st = Arc::clone(state);
    hl.set(
        "bind",
        lua.create_function(
            move |_, (combo, action, opts): (String, Value, Option<Table>)| {
                with_state(&st, |s| {
                    let spec = parse_bind_spec(combo, action, opts.as_ref(), s)?;
                    s.config.keybinds.push(spec);
                    Ok(())
                })
            },
        )?,
    )
}

fn build_dsp_table(lua: &Lua) -> mlua::Result<Table> {
    let dsp = lua.create_table()?;
    dsp.set(
        "ipc",
        lua.create_function(|lua, cmd: String| make_descriptor(lua, "ipc", &cmd))?,
    )?;
    dsp.set(
        "exec_cmd",
        lua.create_function(|lua, cmd: String| make_descriptor(lua, "exec", &cmd))?,
    )?;
    dsp.set(
        "global",
        lua.create_function(|lua, name: String| make_descriptor(lua, "global", &name))?,
    )?;
    dsp.set(
        "workspace",
        lua.create_function(|lua, target: Value| {
            let cmd = parse_workspace_dispatch_target(&target)?;
            make_descriptor(lua, "dispatch", &cmd)
        })?,
    )?;

    let window = lua.create_table()?;
    window.set(
        "cycle_next",
        lua.create_function(|lua, ()| make_descriptor(lua, "dispatch", "dispatch cyclenext"))?,
    )?;
    window.set(
        "toggle_floating",
        lua.create_function(|lua, ()| make_descriptor(lua, "dispatch", "dispatch togglefloating"))?,
    )?;
    window.set(
        "fullscreen",
        lua.create_function(|lua, ()| make_descriptor(lua, "dispatch", "dispatch fullscreen"))?,
    )?;
    window.set(
        "toggle_split",
        lua.create_function(|lua, ()| make_descriptor(lua, "dispatch", "dispatch togglesplit"))?,
    )?;
    dsp.set("window", window)?;
    Ok(dsp)
}

fn make_descriptor(lua: &Lua, kind: &str, arg: &str) -> mlua::Result<Table> {
    let tbl = lua.create_table()?;
    tbl.set("kind", kind)?;
    tbl.set("arg", arg)?;
    Ok(tbl)
}

fn parse_workspace_dispatch_target(target: &Value) -> mlua::Result<String> {
    match target {
        Value::Integer(n) => {
            let ws = u8::try_from(*n).map_err(|_| {
                mlua::Error::RuntimeError(format!("workspace index `{n}` out of range"))
            })?;
            Ok(format!("dispatch workspace {ws}"))
        }
        Value::Number(n) if n.is_finite() && n.fract() == 0.0 && *n >= 0.0 => {
            let ws = format!("{n:.0}").parse::<u8>().map_err(|_| {
                mlua::Error::RuntimeError(format!("workspace index `{n}` out of range"))
            })?;
            Ok(format!("dispatch workspace {ws}"))
        }
        Value::String(s) => {
            let text = s.to_str()?;
            let trimmed = text.trim();
            if let Some(special) = trimmed.strip_prefix("special:") {
                Ok(format!("dispatch togglespecialworkspace {special}"))
            } else {
                Ok(format!("dispatch workspace {trimmed}"))
            }
        }
        _ => Err(mlua::Error::RuntimeError(
            "expected workspace number or string".to_string(),
        )),
    }
}

fn merge_config_table(cfg: &mut HyprConfig, tbl: &Table) -> mlua::Result<()> {
    if let Some(general) = tbl.get::<Option<Table>>("general")? {
        merge_general(&mut cfg.general, &general)?;
    }
    if let Some(decoration) = tbl.get::<Option<Table>>("decoration")? {
        merge_decoration(&mut cfg.decoration, &decoration)?;
    }
    if let Some(dwindle) = tbl.get::<Option<Table>>("dwindle")? {
        merge_dwindle(&mut cfg.dwindle, &dwindle)?;
    }
    if let Some(input) = tbl.get::<Option<Table>>("input")? {
        merge_input(&mut cfg.input, &input)?;
    }
    if let Some(misc) = tbl.get::<Option<Table>>("misc")? {
        merge_misc(&mut cfg.misc, &misc)?;
    }
    if let Some(binds) = tbl.get::<Option<Table>>("binds")?
        && let Some(hide) = get_opt_bool(&binds, "hide_special_on_workspace_change")?
    {
        cfg.misc.hide_special_on_workspace_change = hide;
    }
    if let Some(game) = tbl.get::<Option<Table>>("game_detection")? {
        merge_game_detection(&mut cfg.game_detection, &game)?;
    }
    Ok(())
}

fn merge_general(general: &mut crate::config::GeneralConfig, tbl: &Table) -> mlua::Result<()> {
    if let Some(v) = tbl.get::<Option<u32>>("gaps_in")? {
        general.gaps_in = v;
    }
    if let Some(v) = tbl.get::<Option<u32>>("gaps_out")? {
        general.gaps_out = v;
    }
    if let Some(v) = tbl.get::<Option<u32>>("gaps_workspaces")? {
        general.gaps_workspaces = v;
    }
    if let Some(v) = tbl.get::<Option<u32>>("border_size")? {
        general.border_size = v;
    }
    if let Some(col) = tbl.get::<Option<Table>>("col")? {
        if let Some(s) = col.get::<Option<String>>("active_border")? {
            general.active_border = parse_color(&s)?;
        }
        if let Some(s) = col.get::<Option<String>>("inactive_border")? {
            general.inactive_border = parse_color(&s)?;
        }
        if let Some(s) = col.get::<Option<String>>("pinned_border_start")? {
            general.pinned_border_start = parse_color(&s)?;
        }
        if let Some(s) = col.get::<Option<String>>("pinned_border_end")? {
            general.pinned_border_end = parse_color(&s)?;
        }
    }
    if let Some(v) = get_opt_bool(tbl, "resize_on_border")? {
        general.resize_on_border = v;
    }
    if let Some(v) = get_opt_bool(tbl, "no_focus_fallback")? {
        general.no_focus_fallback = v;
    }
    if let Some(v) = get_opt_bool(tbl, "allow_tearing")? {
        general.allow_tearing = v;
    }
    if let Some(snap) = tbl.get::<Option<Table>>("snap")? {
        if let Some(v) = get_opt_bool(&snap, "enabled")? {
            general.snap.enabled = v;
        }
        if let Some(v) = snap.get::<Option<u32>>("window_gap")? {
            general.snap.window_gap = v;
        }
        if let Some(v) = snap.get::<Option<u32>>("monitor_gap")? {
            general.snap.monitor_gap = v;
        }
        if let Some(v) = get_opt_bool(&snap, "respect_gaps")? {
            general.snap.respect_gaps = v;
        }
    }
    Ok(())
}

fn merge_decoration(dec: &mut crate::config::DecorationConfig, tbl: &Table) -> mlua::Result<()> {
    if let Some(v) = tbl.get::<Option<u32>>("rounding")? {
        dec.rounding = v;
    }
    if let Some(v) = tbl.get::<Option<f32>>("rounding_power")? {
        dec.rounding_power = v;
    }
    if let Some(blur) = tbl.get::<Option<Table>>("blur")? {
        merge_blur(&mut dec.blur, &blur)?;
    }
    if let Some(shadow) = tbl.get::<Option<Table>>("shadow")? {
        merge_shadow(&mut dec.shadow, &shadow)?;
    }
    if let Some(v) = get_opt_bool(tbl, "dim_inactive")? {
        dec.dim_inactive = v;
    }
    if let Some(v) = tbl.get::<Option<f32>>("dim_strength")? {
        dec.dim_strength = v;
    }
    if let Some(v) = tbl.get::<Option<f32>>("dim_special")? {
        dec.dim_special = v;
    }
    Ok(())
}

fn merge_blur(blur: &mut crate::config::BlurConfig, tbl: &Table) -> mlua::Result<()> {
    if let Some(v) = get_opt_bool(tbl, "enabled")? {
        blur.enabled = v;
    }
    if let Some(v) = get_opt_bool(tbl, "xray")? {
        blur.xray = v;
    }
    if let Some(v) = get_opt_bool(tbl, "special")? {
        blur.special = v;
    }
    if let Some(v) = get_opt_bool(tbl, "new_optimizations")? {
        blur.new_optimizations = v;
    }
    if let Some(v) = tbl.get::<Option<u32>>("size")? {
        blur.size = v;
    }
    if let Some(v) = tbl.get::<Option<u32>>("passes")? {
        blur.passes = v;
    }
    if let Some(v) = tbl.get::<Option<f32>>("brightness")? {
        blur.brightness = v;
    }
    if let Some(v) = tbl.get::<Option<f32>>("noise")? {
        blur.noise = v;
    }
    if let Some(v) = tbl.get::<Option<f32>>("contrast")? {
        blur.contrast = v;
    }
    if let Some(v) = tbl.get::<Option<f32>>("vibrancy")? {
        blur.vibrancy = v;
    }
    if let Some(v) = tbl.get::<Option<f32>>("vibrancy_darkness")? {
        blur.vibrancy_darkness = v;
    }
    Ok(())
}

fn merge_shadow(shadow: &mut crate::config::ShadowConfig, tbl: &Table) -> mlua::Result<()> {
    if let Some(v) = get_opt_bool(tbl, "enabled")? {
        shadow.enabled = v;
    }
    if let Some(v) = tbl.get::<Option<u32>>("range")? {
        shadow.range = v;
    }
    if let Some(offset) = tbl.get::<Option<Table>>("offset")? {
        let x: i32 = offset.get(1)?;
        let y: i32 = offset.get(2)?;
        shadow.offset = (x, y);
    }
    if let Some(v) = tbl.get::<Option<u32>>("render_power")? {
        shadow.render_power = v;
    }
    if let Some(s) = tbl.get::<Option<String>>("color")? {
        shadow.color = parse_color(&s)?;
    }
    Ok(())
}

fn merge_dwindle(dwindle: &mut crate::config::DwindleConfig, tbl: &Table) -> mlua::Result<()> {
    if let Some(v) = get_opt_bool(tbl, "preserve_split")? {
        dwindle.preserve_split = v;
    }
    if let Some(v) = get_opt_bool(tbl, "smart_split")? {
        dwindle.smart_split = v;
    }
    if let Some(v) = get_opt_bool(tbl, "smart_resizing")? {
        dwindle.smart_resizing = v;
    }
    Ok(())
}

fn merge_input(input: &mut crate::config::InputConfig, tbl: &Table) -> mlua::Result<()> {
    if let Some(v) = tbl.get::<Option<String>>("kb_layout")? {
        input.kb_layout = v;
    }
    if let Some(v) = get_opt_bool(tbl, "numlock_by_default")? {
        input.numlock_by_default = v;
    }
    if let Some(v) = tbl.get::<Option<u32>>("repeat_delay")? {
        input.repeat_delay_ms = v;
    }
    if let Some(v) = tbl.get::<Option<u32>>("repeat_delay_ms")? {
        input.repeat_delay_ms = v;
    }
    if let Some(v) = tbl.get::<Option<u32>>("repeat_rate")? {
        input.repeat_rate_hz = v;
    }
    if let Some(v) = tbl.get::<Option<u32>>("repeat_rate_hz")? {
        input.repeat_rate_hz = v;
    }
    if let Some(v) = tbl.get::<Option<u8>>("follow_mouse")? {
        input.follow_mouse = v;
    }
    if let Some(tp) = tbl.get::<Option<Table>>("touchpad")? {
        if let Some(v) = get_opt_bool(&tp, "natural_scroll")? {
            input.touchpad.natural_scroll = v;
        }
        if let Some(v) = get_opt_bool(&tp, "disable_while_typing")? {
            input.touchpad.disable_while_typing = v;
        }
        if let Some(v) = get_opt_bool(&tp, "clickfinger_behavior")? {
            input.touchpad.clickfinger_behavior = v;
        }
        if let Some(v) = tp.get::<Option<f32>>("scroll_factor")? {
            input.touchpad.scroll_factor = v;
        }
    }
    Ok(())
}

fn merge_misc(misc: &mut crate::config::MiscConfig, tbl: &Table) -> mlua::Result<()> {
    if let Some(s) = tbl.get::<Option<String>>("background_color")? {
        misc.background_color = parse_color(&s)?;
    }
    if let Some(v) = tbl.get::<Option<u8>>("vrr")? {
        misc.vrr = v;
    }
    if let Some(v) = get_opt_bool(tbl, "hide_special_on_workspace_change")? {
        misc.hide_special_on_workspace_change = v;
    }
    if let Some(v) = tbl.get::<Option<f32>>("zoom_factor")? {
        misc.zoom_factor = v;
    }
    if let Some(v) = get_opt_bool(tbl, "focus_on_activate")? {
        misc.focus_on_activate = v;
    }
    Ok(())
}

fn merge_game_detection(
    game: &mut crate::config::GameDetectionConfig,
    tbl: &Table,
) -> mlua::Result<()> {
    if let Some(v) = get_opt_bool(tbl, "use_quns_fullscreen")? {
        game.use_quns_fullscreen = v;
    }
    if let Some(list) = tbl.get::<Option<Table>>("process_allowlist")? {
        let mut items = Vec::new();
        for pair in list.sequence_values::<String>() {
            items.push(pair?);
        }
        game.process_allowlist = items;
    }
    Ok(())
}

fn parse_monitor_rule(tbl: &Table) -> mlua::Result<MonitorRule> {
    let output = tbl.get::<Option<String>>("output")?.unwrap_or_default();
    let mode_raw = tbl
        .get::<Option<String>>("mode")?
        .unwrap_or_else(|| "preferred".to_string());
    let mode = match mode_raw.trim().to_ascii_lowercase().as_str() {
        "" | "preferred" => MonitorModeRule::Preferred,
        "highres" | "highrr" => MonitorModeRule::HighRes,
        other => {
            return Err(mlua::Error::RuntimeError(format!(
                "unsupported monitor mode `{other}`"
            )));
        }
    };
    let pos_raw = tbl
        .get::<Option<String>>("position")?
        .unwrap_or_else(|| "auto-right".to_string());
    let position = parse_monitor_position(&pos_raw)?;
    let scale = tbl.get::<Option<f32>>("scale")?.unwrap_or(1.0);
    if !scale.is_finite() || scale <= 0.0 {
        return Err(mlua::Error::RuntimeError(format!(
            "invalid monitor scale `{scale}`"
        )));
    }
    Ok(MonitorRule {
        output,
        mode,
        position,
        scale,
    })
}

fn parse_monitor_position(raw: &str) -> mlua::Result<MonitorPositionRule> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("auto") || trimmed.eq_ignore_ascii_case("auto-right") {
        return Ok(MonitorPositionRule::AutoRight);
    }
    if let Some((xs, ys)) = trimmed.split_once(['x', 'X']) {
        let x = xs
            .trim()
            .parse::<i32>()
            .map_err(|_| mlua::Error::RuntimeError(format!("invalid monitor position `{raw}`")))?;
        let y = ys
            .trim()
            .parse::<i32>()
            .map_err(|_| mlua::Error::RuntimeError(format!("invalid monitor position `{raw}`")))?;
        return Ok(MonitorPositionRule::Fixed { x, y });
    }
    Err(mlua::Error::RuntimeError(format!(
        "unsupported monitor position `{raw}`"
    )))
}

fn parse_gesture_spec(tbl: &Table, state: &mut EvalState) -> mlua::Result<GestureSpec> {
    let fingers: u8 = tbl.get("fingers")?;
    let direction: String = tbl.get("direction")?;
    let action_val: Value = tbl.get("action")?;
    let action = match action_val {
        Value::String(s) => s.to_str()?.to_string(),
        Value::Function(_) => {
            let id = state.alloc_callback_id();
            format!("lua:callback:{id}")
        }
        Value::Table(desc) => {
            let kind: String = desc.get("kind")?;
            let arg: String = desc.get("arg")?;
            match kind.as_str() {
                "ipc" | "dispatch" => format!("ipc:{arg}"),
                "global" => format!("global:{arg}"),
                _ => arg,
            }
        }
        _ => {
            return Err(mlua::Error::RuntimeError(
                "gesture action must be a string, descriptor, or function".to_string(),
            ));
        }
    };
    Ok(GestureSpec {
        fingers,
        direction,
        action,
    })
}

fn parse_named_curve(name: String, tbl: &Table) -> mlua::Result<NamedCurve> {
    let curve_type = tbl
        .get::<Option<String>>("type")?
        .unwrap_or_else(|| "bezier".to_string());
    if curve_type != "bezier" {
        return Err(mlua::Error::RuntimeError(format!(
            "unsupported curve type `{curve_type}`"
        )));
    }
    let points: Table = tbl.get("points")?;
    let p1: Table = points.get(1)?;
    let p2: Table = points.get(2)?;
    let x1: f32 = p1.get(1)?;
    let y1: f32 = p1.get(2)?;
    let x2: f32 = p2.get(1)?;
    let y2: f32 = p2.get(2)?;
    if !(x1.is_finite() && y1.is_finite() && x2.is_finite() && y2.is_finite()) {
        return Err(mlua::Error::RuntimeError(format!(
            "curve `{name}` contains non-finite control points"
        )));
    }
    Ok(NamedCurve {
        name,
        bezier: CubicBezier::new(x1, y1, x2, y2),
    })
}

fn parse_animation_spec(tbl: &Table) -> mlua::Result<AnimationSpec> {
    let leaf: String = tbl.get("leaf")?;
    let enabled = get_opt_bool(tbl, "enabled")?.unwrap_or(true);
    let speed = tbl.get::<Option<f32>>("speed")?.unwrap_or(1.0);
    if !speed.is_finite() || speed < 0.0 {
        return Err(mlua::Error::RuntimeError(format!(
            "animation `{leaf}` has invalid speed `{speed}`"
        )));
    }
    let bezier = tbl
        .get::<Option<String>>("bezier")?
        .unwrap_or_else(|| "default".to_string());
    let style = tbl.get::<Option<String>>("style")?;
    Ok(AnimationSpec {
        leaf,
        enabled,
        speed,
        bezier,
        style,
    })
}

fn parse_window_rule(tbl: &Table) -> mlua::Result<WindowRuleSpec> {
    let match_tbl = tbl.get::<Option<Table>>("match")?;
    let (match_class, match_title, match_process, match_pin, match_float) =
        if let Some(m) = match_tbl {
            (
                m.get::<Option<String>>("class")?,
                m.get::<Option<String>>("title")?,
                m.get::<Option<String>>("process")?,
                get_opt_bool(&m, "pin")?,
                get_opt_bool(&m, "float")?,
            )
        } else {
            (None, None, None, None, None)
        };

    let size = parse_opt_pair(tbl, "size")?;
    let move_pos = match parse_opt_pair(tbl, "move")? {
        Some(pair) => Some(pair),
        None => parse_opt_pair(tbl, "move_pos")?,
    };

    Ok(WindowRuleSpec {
        match_class,
        match_title,
        match_process,
        match_pin,
        match_float,
        float: get_opt_bool(tbl, "float")?,
        center: get_opt_bool(tbl, "center")?,
        pin: get_opt_bool(tbl, "pin")?,
        keep_aspect_ratio: get_opt_bool(tbl, "keep_aspect_ratio")?,
        immediate: get_opt_bool(tbl, "immediate")?,
        no_shadow: get_opt_bool(tbl, "no_shadow")?,
        no_blur: get_opt_bool(tbl, "no_blur")?,
        size,
        move_pos,
        border_color: tbl.get::<Option<String>>("border_color")?,
    })
}

fn parse_layer_rule(tbl: &Table) -> mlua::Result<LayerRuleSpec> {
    let namespace = if let Some(m) = tbl.get::<Option<Table>>("match")? {
        m.get::<String>("namespace")?
    } else {
        tbl.get::<String>("namespace")?
    };
    Ok(LayerRuleSpec {
        namespace,
        blur: get_opt_bool(tbl, "blur")?,
        xray: get_opt_bool(tbl, "xray")?,
        no_anim: get_opt_bool(tbl, "no_anim")?,
        ignore_alpha: tbl.get::<Option<f32>>("ignore_alpha")?,
    })
}

fn parse_workspace_rule(tbl: &Table) -> mlua::Result<WorkspaceRuleSpec> {
    let ws_val: Value = tbl.get("workspace")?;
    let workspace = value_to_string(&ws_val, "workspace")?;
    let gaps_out = tbl.get::<Option<u32>>("gaps_out")?;
    Ok(WorkspaceRuleSpec {
        workspace,
        gaps_out,
    })
}

fn parse_bind_spec(
    combo: String,
    action: Value,
    opts: Option<&Table>,
    state: &mut EvalState,
) -> mlua::Result<KeybindSpec> {
    let (raw_action, compiled) = match action {
        Value::String(s) => {
            let raw = s.to_str()?.to_string();
            let compiled = compile_bind_action(&raw);
            (raw, compiled)
        }
        Value::Function(_) => {
            let id = state.alloc_callback_id();
            (
                format!("lua:callback:{id}"),
                CompiledAction::LuaCallback(id),
            )
        }
        Value::Table(desc) => compile_descriptor_table(&desc)?,
        _ => {
            return Err(mlua::Error::RuntimeError(
                "bind action must be a string, `hl.dsp.*` descriptor, or function".to_string(),
            ));
        }
    };

    let (description, locked, repeating, release) = if let Some(o) = opts {
        (
            o.get::<Option<String>>("description")?,
            get_opt_bool(o, "locked")?.unwrap_or(false),
            get_opt_bool(o, "repeating")?.unwrap_or(false),
            get_opt_bool(o, "release")?.unwrap_or(false),
        )
    } else {
        (None, false, false, false)
    };

    Ok(KeybindSpec {
        combo,
        raw_action,
        compiled,
        description,
        locked,
        repeating,
        release,
    })
}

fn compile_descriptor_table(desc: &Table) -> mlua::Result<(String, CompiledAction)> {
    let kind: String = desc.get("kind")?;
    let arg: String = desc.get("arg")?;
    match kind.as_str() {
        "ipc" | "dispatch" => {
            let raw = format!("ipc:{arg}");
            let compiled = compile_bind_action(&raw);
            Ok((raw, compiled))
        }
        "exec" => Ok((arg.clone(), CompiledAction::Exec(arg))),
        "global" => {
            let raw = format!("global:{arg}");
            Ok((raw.clone(), CompiledAction::Exec(raw)))
        }
        other => Err(mlua::Error::RuntimeError(format!(
            "unknown `hl.dsp` descriptor kind `{other}`"
        ))),
    }
}

fn parse_color(raw: &str) -> mlua::Result<Rgba> {
    Rgba::parse_hypr_rgba(raw)
        .map_err(|err| mlua::Error::RuntimeError(format!("invalid color `{raw}`: {err}")))
}

fn get_opt_bool(tbl: &Table, key: &str) -> mlua::Result<Option<bool>> {
    let val: Value = tbl.get(key)?;
    match val {
        Value::Nil => Ok(None),
        other => parse_lua_bool_or_int(&other, key).map(Some),
    }
}

#[allow(clippy::float_cmp)]
fn parse_lua_bool_or_int(val: &Value, key: &str) -> mlua::Result<bool> {
    match val {
        Value::Boolean(b) => Ok(*b),
        Value::Integer(0) => Ok(false),
        Value::Integer(1) => Ok(true),
        Value::Number(n) if *n == 0.0 => Ok(false),
        Value::Number(n) if *n == 1.0 => Ok(true),
        _ => Err(mlua::Error::RuntimeError(format!(
            "expected boolean or 0/1 integer for `{key}`"
        ))),
    }
}

fn parse_opt_pair(tbl: &Table, key: &str) -> mlua::Result<Option<(String, String)>> {
    let val: Value = tbl.get(key)?;
    match val {
        Value::Nil => Ok(None),
        Value::Table(pair) => {
            let a_val: Value = pair.get(1)?;
            let b_val: Value = pair.get(2)?;
            let a = value_to_string(&a_val, key)?;
            let b = value_to_string(&b_val, key)?;
            Ok(Some((a, b)))
        }
        Value::String(s) => {
            let text = s.to_str()?;
            let mut parts = text.split_whitespace();
            let (Some(a), Some(b), None) = (parts.next(), parts.next(), parts.next()) else {
                return Err(mlua::Error::RuntimeError(format!(
                    "expected two values for `{key}`"
                )));
            };
            Ok(Some((a.to_string(), b.to_string())))
        }
        _ => Err(mlua::Error::RuntimeError(format!(
            "expected pair table or two-token string for `{key}`"
        ))),
    }
}

fn value_to_string(val: &Value, field: &str) -> mlua::Result<String> {
    match val {
        Value::String(s) => Ok(s.to_str()?.to_string()),
        Value::Integer(i) => Ok(i.to_string()),
        Value::Number(n) if n.is_finite() => Ok(n.to_string()),
        Value::Boolean(b) => Ok(b.to_string()),
        _ => Err(mlua::Error::RuntimeError(format!(
            "expected string/number/boolean for `{field}`"
        ))),
    }
}

fn upsert_curve(curves: &mut Vec<NamedCurve>, curve: NamedCurve) {
    if let Some(existing) = curves.iter_mut().find(|c| c.name == curve.name) {
        *existing = curve;
    } else {
        curves.push(curve);
    }
}

fn upsert_animation(anims: &mut Vec<AnimationSpec>, anim: AnimationSpec) {
    if let Some(existing) = anims.iter_mut().find(|a| a.leaf == anim.leaf) {
        *existing = anim;
    } else {
        anims.push(anim);
    }
}

fn upsert_env(envs: &mut Vec<EnvVarSpec>, env: EnvVarSpec) {
    if let Some(existing) = envs.iter_mut().find(|e| e.key == env.key) {
        *existing = env;
    } else {
        envs.push(env);
    }
}
