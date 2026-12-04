//! `hyprwin-shell` binary entrypoint (Caelestia UI preview rasterizer & Windows D2D/DComp host).

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use hyprwin_core::{DrawerTarget, QuickToggleId, ShellConfig};
use hyprwin_shell::{
    CaelestiaScheme, ComponentAction, DashboardTab, FontSet, IconKind, SceneMode, ShellModel,
    build_scene, build_scene_with_model, render_to_png_file, run_component_test_suite,
    validate_layout_bounds,
};

#[cfg(target_os = "windows")]
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--version" | "-V") => {
            println!("hyprwin-shell {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("--check-ui") => match run_check_ui() {
            Ok(msg) => {
                println!("{msg}");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("UI check failed: {err}");
                ExitCode::FAILURE
            }
        },
        Some("--test-components") => match run_test_components() {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("component verification failed: {err}");
                ExitCode::FAILURE
            }
        },
        Some("--render-preview") => match run_render_preview(&args[1..]) {
            Ok(msg) => {
                println!("{msg}");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("preview render failed: {err}");
                ExitCode::FAILURE
            }
        },
        Some("--render-component-gallery") => match run_render_component_gallery(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("component gallery render failed: {err}");
                ExitCode::FAILURE
            }
        },
        Some("--desktop" | "--interactive") => match run_desktop_mode(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("desktop session failed: {err}");
                ExitCode::FAILURE
            }
        },
        None | Some("--help" | "-h") => {
            print_usage();
            ExitCode::SUCCESS
        }
        Some(flag) => {
            eprintln!("unknown option `{flag}`");
            print_usage();
            ExitCode::FAILURE
        }
    }
}

fn print_usage() {
    println!(
        "hyprwin-shell {} — Caelestia native shell\n\
         Usage:\n  \
           hyprwin-shell --check-ui\n  \
           hyprwin-shell --test-components\n  \
           hyprwin-shell --desktop [--width 1600] [--height 900] [--tab dash|media|performance|weather] [--theme twilight|espresso] [--scheme <path>] [--font <ui.ttf>] [--font-bold <ui-bold.ttf>] [--font-mono <mono.ttf>] [--auto-close-ms <ms>]\n  \
           hyprwin-shell --render-preview <out.png> [--scene full|clean] [--theme twilight|espresso] [--width 1920] [--height 1080] [--scheme <path>] [--font <ui.ttf>] [--font-bold <ui-bold.ttf>] [--font-mono <mono.ttf>]\n  \
           hyprwin-shell --render-component-gallery <out_dir> [--theme twilight|espresso] [--scheme <path>] [--font <ui.ttf>] [--font-bold <ui-bold.ttf>] [--font-mono <mono.ttf>]",
        env!("CARGO_PKG_VERSION")
    );
}

fn run_check_ui() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let cfg = ShellConfig::caelestia_defaults();
    let full = build_scene(1920, 1080, SceneMode::FullOverview, &scheme, &cfg);
    validate_layout_bounds(&full)?;
    let clean = build_scene(1920, 1080, SceneMode::CleanDesktop, &scheme, &cfg);
    validate_layout_bounds(&clean)?;
    Ok(format!(
        "ok: Caelestia UI validated ({} full commands, {} clean commands, 0 panel overlaps)",
        full.commands.len(),
        clean.commands.len()
    ))
}

fn run_test_components() -> Result<(), String> {
    let reports = run_component_test_suite()?;
    for rep in &reports {
        println!("[PASS] {}: {}", rep.name, rep.detail);
    }
    println!(
        "ok: all {} component test groups passed (0 overlaps)",
        reports.len()
    );
    Ok(())
}

struct PreviewOpts {
    out_path: PathBuf,
    scene: SceneMode,
    theme: String,
    width: u32,
    height: u32,
    scheme_path: Option<PathBuf>,
    font_ui: Option<PathBuf>,
    font_bold: Option<PathBuf>,
    font_mono: Option<PathBuf>,
}

fn parse_preview_opts(args: &[String]) -> Result<PreviewOpts, String> {
    let out_path = PathBuf::from(
        args.first()
            .ok_or_else(|| "missing output PNG path after `--render-preview`".to_string())?,
    );
    let mut opts = PreviewOpts {
        out_path,
        scene: SceneMode::FullOverview,
        theme: "twilight".to_string(),
        width: 1920,
        height: 1080,
        scheme_path: None,
        font_ui: None,
        font_bold: None,
        font_mono: None,
    };

    let mut i = 1_usize;
    while i < args.len() {
        let next = |flag: &str| -> Result<String, String> {
            args.get(i + 1)
                .cloned()
                .ok_or_else(|| format!("missing value after `{flag}`"))
        };
        match args[i].as_str() {
            "--scene" => {
                opts.scene = match next("--scene")?.as_str() {
                    "full" => SceneMode::FullOverview,
                    "clean" => SceneMode::CleanDesktop,
                    other => {
                        return Err(format!("unknown scene `{other}` (use `full` or `clean`)"));
                    }
                };
            }
            "--theme" => {
                opts.theme = next("--theme")?;
            }
            "--width" => {
                let val = next("--width")?;
                opts.width = val
                    .parse::<u32>()
                    .map_err(|e| format!("invalid width `{val}`: {e}"))?;
            }
            "--height" => {
                let val = next("--height")?;
                opts.height = val
                    .parse::<u32>()
                    .map_err(|e| format!("invalid height `{val}`: {e}"))?;
            }
            "--scheme" => opts.scheme_path = Some(PathBuf::from(next("--scheme")?)),
            "--font" => opts.font_ui = Some(PathBuf::from(next("--font")?)),
            "--font-bold" => opts.font_bold = Some(PathBuf::from(next("--font-bold")?)),
            "--font-mono" => opts.font_mono = Some(PathBuf::from(next("--font-mono")?)),
            other => return Err(format!("unknown flag `{other}`")),
        }
        i += 2;
    }

    Ok(opts)
}

fn read_opt_font(path: Option<&PathBuf>) -> Result<Option<Vec<u8>>, String> {
    match path {
        Some(p) => std::fs::read(p)
            .map(Some)
            .map_err(|e| format!("failed to read font `{}`: {e}", p.display())),
        None => Ok(None),
    }
}

fn resolve_scheme(scheme_path: Option<&PathBuf>, theme: &str) -> Result<CaelestiaScheme, String> {
    if let Some(path) = scheme_path {
        let json = std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read `{}`: {e}", path.display()))?;
        CaelestiaScheme::from_scheme_json(&json).map_err(|e| e.to_string())
    } else {
        match theme {
            "twilight" => Ok(CaelestiaScheme::caelestia_twilight()),
            "espresso" => Ok(CaelestiaScheme::espresso_tonalspot()),
            other => Err(format!(
                "unknown theme `{other}` (use `twilight` or `espresso`)"
            )),
        }
    }
}

struct DesktopOpts {
    width: u32,
    height: u32,
    tab: DashboardTab,
    theme: String,
    scheme_path: Option<PathBuf>,
    font_ui: Option<PathBuf>,
    font_bold: Option<PathBuf>,
    font_mono: Option<PathBuf>,
    auto_close_ms: Option<u32>,
}

fn parse_desktop_opts(args: &[String]) -> Result<DesktopOpts, String> {
    let mut opts = DesktopOpts {
        width: 1600,
        height: 900,
        tab: DashboardTab::Performance,
        theme: "twilight".to_string(),
        scheme_path: None,
        font_ui: None,
        font_bold: None,
        font_mono: None,
        auto_close_ms: None,
    };

    let mut i = 0_usize;
    while i < args.len() {
        let next = |flag: &str| -> Result<String, String> {
            args.get(i + 1)
                .cloned()
                .ok_or_else(|| format!("missing value after `{flag}`"))
        };
        match args[i].as_str() {
            "--width" => {
                let val = next("--width")?;
                opts.width = val
                    .parse::<u32>()
                    .map_err(|e| format!("invalid width `{val}`: {e}"))?;
            }
            "--height" => {
                let val = next("--height")?;
                opts.height = val
                    .parse::<u32>()
                    .map_err(|e| format!("invalid height `{val}`: {e}"))?;
            }
            "--tab" => {
                opts.tab = match next("--tab")?.as_str() {
                    "dash" => DashboardTab::Dash,
                    "media" => DashboardTab::Media,
                    "performance" => DashboardTab::Performance,
                    "weather" => DashboardTab::Weather,
                    other => {
                        return Err(format!(
                            "unknown tab `{other}` (use `dash`, `media`, `performance`, or `weather`)"
                        ));
                    }
                };
            }
            "--theme" => opts.theme = next("--theme")?,
            "--scheme" => opts.scheme_path = Some(PathBuf::from(next("--scheme")?)),
            "--font" => opts.font_ui = Some(PathBuf::from(next("--font")?)),
            "--font-bold" => opts.font_bold = Some(PathBuf::from(next("--font-bold")?)),
            "--font-mono" => opts.font_mono = Some(PathBuf::from(next("--font-mono")?)),
            "--auto-close-ms" => {
                let val = next("--auto-close-ms")?;
                opts.auto_close_ms = Some(
                    val.parse::<u32>()
                        .map_err(|e| format!("invalid `--auto-close-ms` `{val}`: {e}"))?,
                );
            }
            other => return Err(format!("unknown flag `{other}`")),
        }
        i += 2;
    }
    Ok(opts)
}

#[allow(unused_variables)]
fn run_desktop_mode(args: &[String]) -> Result<(), String> {
    let opts = parse_desktop_opts(args)?;
    let scheme = resolve_scheme(opts.scheme_path.as_ref(), &opts.theme)?;
    let font_ui = read_opt_font(opts.font_ui.as_ref())?;
    let font_bold = read_opt_font(opts.font_bold.as_ref())?;
    let font_mono = read_opt_font(opts.font_mono.as_ref())?;

    let cfg = ShellConfig::caelestia_defaults();
    let mut model = ShellModel::demo_default(&cfg);
    model.apply_action(ComponentAction::SelectDashboardTab(opts.tab));

    #[cfg(target_os = "windows")]
    {
        hyprwin_shell::win32_window::run_interactive_window(
            hyprwin_shell::win32_window::WindowOpts {
                width: opts.width,
                height: opts.height,
                scheme,
                shell_cfg: cfg,
                model,
                font_ui,
                font_bold,
                font_mono,
                auto_close_ms: opts.auto_close_ms,
            },
        )
    }

    #[cfg(not(target_os = "windows"))]
    {
        let _ = (&scheme, &model, font_ui, font_bold, font_mono);
        Err(
            "`--desktop` interactive window mode requires the Windows PE binary (`hyprwin-shell.exe` under Windows or Wine)"
                .to_string(),
        )
    }
}

fn run_render_preview(args: &[String]) -> Result<String, String> {
    let opts = parse_preview_opts(args)?;
    let scheme = resolve_scheme(opts.scheme_path.as_ref(), &opts.theme)?;

    let ui_bytes = read_opt_font(opts.font_ui.as_ref())?;
    let bold_bytes = read_opt_font(opts.font_bold.as_ref())?;
    let mono_bytes = read_opt_font(opts.font_mono.as_ref())?;
    let fonts = FontSet {
        ui_regular: ui_bytes.as_deref(),
        ui_bold: bold_bytes.as_deref(),
        mono: mono_bytes.as_deref(),
    };

    let cfg = ShellConfig::caelestia_defaults();
    let list = build_scene(opts.width, opts.height, opts.scene, &scheme, &cfg);
    validate_layout_bounds(&list)?;
    render_to_png_file(&list, fonts, &opts.out_path).map_err(|e| e.to_string())?;

    Ok(format!(
        "rendered {}x{} {:?} (`{}`) preview to {} ({} commands)",
        opts.width,
        opts.height,
        opts.scene,
        scheme.name,
        opts.out_path.display(),
        list.commands.len()
    ))
}

fn build_gallery_shots() -> Vec<(&'static str, u32, u32, ShellConfig, ShellModel)> {
    // Shot 1: Default 1920x1080 state (Dash tab, Workspace 2, Pause button, Audio speaker mute toggle)
    let cfg1 = ShellConfig::caelestia_defaults();
    let model1 = ShellModel::demo_default(&cfg1);

    // Shot 2: Media tab + Workspace 4 + Browser globe icon + Nordic Drift + 92% volume + "kit" search
    let cfg2 = ShellConfig::caelestia_defaults();
    let mut model2 = ShellModel::demo_default(&cfg2);
    model2.apply_action(ComponentAction::SwitchWorkspace(4));
    model2.active_window_icon = IconKind::Browser;
    model2.apply_action(ComponentAction::SelectDashboardTab(DashboardTab::Media));
    model2.apply_action(ComponentAction::MediaNext);
    model2.apply_action(ComponentAction::SetVolumePercent(92));
    model2.launcher_query = "kit".to_string();

    // Shot 3: Partial 76% BatteryTank + KeepAwake ON + Audio/Mic muted + toggles + all 7 bar icons + Session
    let mut cfg3 = ShellConfig::caelestia_defaults();
    for entry in &mut cfg3.bar.status_icons {
        entry.enabled = true;
    }
    for entry in &mut cfg3.quick_toggles {
        if entry.id == QuickToggleId::Settings {
            entry.enabled = false;
        }
        if entry.id == QuickToggleId::Vpn {
            entry.enabled = true;
        }
    }
    let mut model3 = ShellModel::demo_default(&cfg3);
    model3.apply_action(ComponentAction::SelectDashboardTab(
        DashboardTab::Performance,
    ));
    model3.telemetry.cpu_pct = 44;
    model3.telemetry.gpu_pct = 31;
    model3.telemetry.battery_pct = 76;
    model3.telemetry.battery_charging = false;
    model3.telemetry.battery_status = "4h 18m".to_string();
    model3.apply_action(ComponentAction::ToggleKeepAwake);
    model3.apply_action(ComponentAction::ToggleAudioMute);
    model3.apply_action(ComponentAction::ToggleMicMute);
    model3.apply_action(ComponentAction::ToggleQuickSetting(QuickToggleId::Display));
    model3.apply_action(ComponentAction::ToggleQuickSetting(QuickToggleId::Dnd));
    model3.apply_action(ComponentAction::ToggleQuickSetting(QuickToggleId::Vpn));
    model3.apply_action(ComponentAction::ToggleQuickSetting(QuickToggleId::GameMode));
    model3.apply_action(ComponentAction::ToggleDrawer(DrawerTarget::Session));

    // Shot 4: Compact 1366x768 layout + Weather tab + Workspace 1 + 23:59 clock + tray bg OFF + "rog" search + 34% volume
    let mut cfg4 = ShellConfig::caelestia_defaults();
    cfg4.bar.tray.background = false;
    let mut model4 = ShellModel::demo_default(&cfg4);
    model4.apply_action(ComponentAction::SwitchWorkspace(1));
    model4.apply_action(ComponentAction::SelectDashboardTab(DashboardTab::Weather));
    model4.clock_hour = "23".to_string();
    model4.clock_minute = "59".to_string();
    model4.apply_action(ComponentAction::SetVolumePercent(34));
    model4.launcher_query = "rog".to_string();

    // Shot 5: Full 1920x1080 WeatherTab view
    let cfg5 = ShellConfig::caelestia_defaults();
    let mut model5 = ShellModel::demo_default(&cfg5);
    model5.apply_action(ComponentAction::SelectDashboardTab(DashboardTab::Weather));

    // Shot 6: Clean 1920x1080 Performance tab showcase in default unmuted laptop state
    let cfg6 = ShellConfig::caelestia_defaults();
    let mut model6 = ShellModel::demo_default(&cfg6);
    model6.apply_action(ComponentAction::SelectDashboardTab(
        DashboardTab::Performance,
    ));

    vec![
        ("component-01-default.png", 1920, 1080, cfg1, model1),
        ("component-02-media-ws4.png", 1920, 1080, cfg2, model2),
        (
            "component-03-perf-muted-toggles.png",
            1920,
            1080,
            cfg3,
            model3,
        ),
        ("component-04-weather-1366.png", 1366, 768, cfg4, model4),
        ("component-05-weather-1080.png", 1920, 1080, cfg5, model5),
        (
            "component-06-performance-1080.png",
            1920,
            1080,
            cfg6,
            model6,
        ),
    ]
}

fn run_render_component_gallery(args: &[String]) -> Result<(), String> {
    let opts = parse_preview_opts(args)?;
    let out_dir = &opts.out_path;
    std::fs::create_dir_all(out_dir)
        .map_err(|e| format!("failed to create `{}`: {e}", out_dir.display()))?;

    let scheme = resolve_scheme(opts.scheme_path.as_ref(), &opts.theme)?;
    let ui_bytes = read_opt_font(opts.font_ui.as_ref())?;
    let bold_bytes = read_opt_font(opts.font_bold.as_ref())?;
    let mono_bytes = read_opt_font(opts.font_mono.as_ref())?;
    let fonts = FontSet {
        ui_regular: ui_bytes.as_deref(),
        ui_bold: bold_bytes.as_deref(),
        mono: mono_bytes.as_deref(),
    };

    for (filename, w, h, cfg, model) in build_gallery_shots() {
        let out_file = out_dir.join(filename);
        let list = build_scene_with_model(w, h, &scheme, &cfg, &model);
        validate_layout_bounds(&list)?;
        render_to_png_file(&list, fonts, &out_file).map_err(|e| e.to_string())?;
        println!(
            "rendered {w}x{h} gallery shot `{}` ({} commands, {} panels, {} components)",
            out_file.display(),
            list.commands.len(),
            list.panels.len(),
            list.components.len()
        );
    }

    Ok(())
}
