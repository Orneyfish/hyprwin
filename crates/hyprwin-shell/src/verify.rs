//! Exhaustive per-component hitbox, state-transition, and pixel-diff verification
//! for the Caelestia left bar/taskbar, topbar dashboard, right quick-access sidebar/OSD,
//! and bottom fuzzy launcher.

#![allow(clippy::missing_errors_doc)]

use hyprwin_core::{DrawerTarget, QuickToggleId, ShellConfig, StatusIconId};
use tiny_skia::Pixmap;

use crate::layout::{SceneMode, build_scene, build_scene_with_model, validate_layout_bounds};
use crate::paint::{IconKind, PaintCommand, PaintList, UiRect};
use crate::raster::{FontSet, rasterize_paint_list};
use crate::state::{ComponentAction, ComponentId, DashboardTab, ShellModel};
use crate::theme::CaelestiaScheme;

/// Structured outcome reported by each per-component verification check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentCheckReport {
    pub name: &'static str,
    pub detail: String,
}

type CheckFn = fn() -> Result<String, String>;

/// Runs all 17 per-component tests covering bar, topbar, sidebar/OSD, launcher, and layouts.
///
/// # Errors
/// Returns an error string naming the failing component assertion.
pub fn run_component_test_suite() -> Result<Vec<ComponentCheckReport>, String> {
    let checks: [(&'static str, CheckFn); 17] = [
        ("left_bar.visibility_hover_and_toggle", check_bar_visibility),
        ("left_bar.os_logo", check_bar_os_logo),
        ("left_bar.workspaces", check_bar_workspaces),
        ("left_bar.active_window", check_bar_active_window),
        ("left_bar.system_tray", check_bar_system_tray),
        ("left_bar.clock", check_bar_clock),
        ("left_bar.status_icons", check_bar_status_icons),
        ("left_bar.power_button", check_bar_power_button),
        ("topbar.dashboard_tabs", check_topbar_dashboard_tabs),
        ("topbar.clock_telemetry_card", check_topbar_clock_card),
        ("topbar.media_controls", check_topbar_media_controls),
        ("topbar.resource_gauges", check_topbar_resource_gauges),
        ("sidebar.volume_osd", check_sidebar_volume_osd),
        (
            "sidebar.audio_and_mic_controls",
            check_sidebar_audio_and_mic,
        ),
        ("sidebar.quick_toggles", check_sidebar_quick_toggles),
        ("launcher.search_and_rows", check_launcher_search_and_rows),
        (
            "layout.multi_resolution_and_themes",
            check_multi_resolution_and_themes,
        ),
    ];

    let mut reports = Vec::with_capacity(checks.len());
    for (name, check_fn) in checks {
        let detail = check_fn().map_err(|e| format!("{name}: {e}"))?;
        reports.push(ComponentCheckReport { name, detail });
    }
    Ok(reports)
}

fn render_checked(
    width: u32,
    height: u32,
    scheme: &CaelestiaScheme,
    cfg: &ShellConfig,
    model: &ShellModel,
) -> Result<(PaintList, Pixmap), String> {
    let list = build_scene_with_model(width, height, scheme, cfg, model);
    validate_layout_bounds(&list)?;
    let pix = rasterize_paint_list(&list, FontSet::default()).map_err(|e| e.to_string())?;
    Ok((list, pix))
}

fn require_component_rect(list: &PaintList, id: ComponentId) -> Result<UiRect, String> {
    list.find_component(id)
        .map(|c| c.rect)
        .ok_or_else(|| format!("missing registered component `{id:?}`"))
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn region_pixel_diff(before: &Pixmap, after: &Pixmap, rect: UiRect) -> usize {
    if before.width() != after.width() || before.height() != after.height() {
        return usize::MAX;
    }
    let w = before.width();
    let h = before.height();
    let x0 = (rect.x.floor().max(0.0) as u32).min(w);
    let y0 = (rect.y.floor().max(0.0) as u32).min(h);
    let x1 = ((rect.x + rect.w).ceil().max(0.0) as u32).min(w);
    let y1 = ((rect.y + rect.h).ceil().max(0.0) as u32).min(h);

    let a = before.data();
    let b = after.data();
    let mut diff = 0_usize;

    for y in y0..y1 {
        let row_start = (y * w) as usize;
        for x in x0..x1 {
            let idx = (row_start + x as usize) * 4;
            if a[idx..idx + 4] != b[idx..idx + 4] {
                diff += 1;
            }
        }
    }
    diff
}

/// Verifies `left_bar` visibility under `persistent`, `show_on_hover`, and `DrawerTarget::Bar`.
pub fn check_bar_visibility() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let mut cfg = ShellConfig::caelestia_defaults();
    let mut model = ShellModel::clean_default(&cfg);
    model.shell_state = hyprwin_core::ShellState::new();

    let (hidden_list, _) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    if hidden_list.panels.iter().any(|p| p.name == "left_bar") {
        return Err("expected `left_bar` hidden when not persistent/hovered/toggled".to_string());
    }
    if hidden_list.find_component(ComponentId::BarOsLogo).is_some() {
        return Err("hidden bar still registered `BarOsLogo`".to_string());
    }

    model.shell_state.set_bar_hovered(true);
    let (hovered_list, _) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    if !hovered_list.panels.iter().any(|p| p.name == "left_bar") {
        return Err("expected `left_bar` visible on hover".to_string());
    }

    model.shell_state.set_bar_hovered(false);
    model.apply_action(ComponentAction::ToggleDrawer(DrawerTarget::Bar));
    let (toggled_list, _) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    if !toggled_list.panels.iter().any(|p| p.name == "left_bar") {
        return Err("expected `left_bar` visible when DrawerTarget::Bar toggled open".to_string());
    }

    model.apply_action(ComponentAction::ToggleDrawer(DrawerTarget::Bar));
    cfg.bar.persistent = true;
    let (persistent_list, _) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    if !persistent_list.panels.iter().any(|p| p.name == "left_bar") {
        return Err("expected `left_bar` visible when `bar.persistent = true`".to_string());
    }

    Ok("hidden/hover/drawer-toggle/persistent states verified".to_string())
}

/// Verifies clicking `BarOsLogo` toggles the bottom Fuzzy Launcher drawer.
pub fn check_bar_os_logo() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let cfg = ShellConfig::caelestia_defaults();
    let mut model = ShellModel::demo_default(&cfg);

    let (list1, _) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    if list1.panels.len() != 5 {
        return Err(format!(
            "expected 5 panels initially, got {}",
            list1.panels.len()
        ));
    }

    let (cx, cy) = require_component_rect(&list1, ComponentId::BarOsLogo)?.center();
    let act1 = model.click_at(&list1, cx, cy);
    if act1 != Some(ComponentAction::ToggleDrawer(DrawerTarget::Launcher)) {
        return Err(format!("unexpected OsLogo click action: {act1:?}"));
    }

    let (list2, _) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    if list2.panels.len() != 4 || list2.panels.iter().any(|p| p.name == "launcher") {
        return Err("clicking `BarOsLogo` did not close launcher drawer".to_string());
    }

    let act2 = model.click_at(&list2, cx, cy);
    if act2 != Some(ComponentAction::ToggleDrawer(DrawerTarget::Launcher)) {
        return Err(format!("unexpected second OsLogo click action: {act2:?}"));
    }

    let (list3, _) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    if list3.panels.len() != 5 {
        return Err("clicking `BarOsLogo` again did not reopen launcher drawer".to_string());
    }

    Ok("click hit-test toggled Launcher drawer (5 -> 4 -> 5 panels)".to_string())
}

/// Verifies clicking each workspace indicator `1..=5` switches active workspace and repaints pixels.
pub fn check_bar_workspaces() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let cfg = ShellConfig::caelestia_defaults();
    let mut model = ShellModel::demo_default(&cfg);

    let (mut cur_list, mut cur_pix) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let ws_region = UiRect::new(11.0, 68.0, 36.0, 152.0);
    let mut min_diff = usize::MAX;

    for target_ws in [1_u8, 3, 4, 5, 2] {
        let rect = require_component_rect(&cur_list, ComponentId::BarWorkspace(target_ws))?;
        let (cx, cy) = rect.center();
        let act = model.click_at(&cur_list, cx, cy);
        if act != Some(ComponentAction::SwitchWorkspace(target_ws)) {
            return Err(format!(
                "workspace {target_ws} click produced wrong action: {act:?}"
            ));
        }
        if model.active_workspace != target_ws {
            return Err(format!(
                "active_workspace did not update to {target_ws} (got {})",
                model.active_workspace
            ));
        }
        let (next_list, next_pix) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
        let diff = region_pixel_diff(&cur_pix, &next_pix, ws_region);
        if diff == 0 {
            return Err(format!(
                "switching to workspace {target_ws} produced 0 pixel diff"
            ));
        }
        min_diff = min_diff.min(diff);
        cur_list = next_list;
        cur_pix = next_pix;
    }

    Ok(format!(
        "workspaces 1..=5 hit-tested and repainted (min diff {min_diff} px)"
    ))
}

/// Verifies clicking `BarActiveWindow` and changing active app icons updates bar pixels.
pub fn check_bar_active_window() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let cfg = ShellConfig::caelestia_defaults();
    let mut model = ShellModel::demo_default(&cfg);

    let (list1, pix1) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let rect = require_component_rect(&list1, ComponentId::BarActiveWindow)?;
    let (cx, cy) = rect.center();
    if model.click_at(&list1, cx, cy) != Some(ComponentAction::FocusActiveWindow) {
        return Err("clicking active window pill did not dispatch FocusActiveWindow".to_string());
    }

    model.active_window_icon = IconKind::Code;
    let (_, pix2) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let diff1 = region_pixel_diff(&pix1, &pix2, rect);

    model.active_window_icon = IconKind::Browser;
    let (_, pix3) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let diff2 = region_pixel_diff(&pix2, &pix3, rect);

    if diff1 == 0 || diff2 == 0 {
        return Err(format!(
            "active window icon transitions produced 0 diff ({diff1}, {diff2})"
        ));
    }

    Ok(format!(
        "Terminal/Code/Browser icon transitions verified ({diff1}/{diff2} px)"
    ))
}

/// Verifies all 4 tray icons hit-test cleanly and `bar.tray.background`/`recolour` flags take effect.
pub fn check_bar_system_tray() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let default_cfg = ShellConfig::caelestia_defaults();
    let mut model = ShellModel::demo_default(&default_cfg);

    let (list_default, pix_default) = render_checked(1920, 1080, &scheme, &default_cfg, &model)?;
    for idx in 0..4_u8 {
        let rect = require_component_rect(&list_default, ComponentId::BarTrayItem(idx))?;
        let (cx, cy) = rect.center();
        let act = model.click_at(&list_default, cx, cy);
        if act != Some(ComponentAction::ActivateTrayItem(idx)) {
            return Err(format!("tray item {idx} click produced {act:?}"));
        }
    }

    let tray_region = UiRect::new(11.0, 1080.0 - 472.0, 36.0, 128.0);

    let mut no_bg_cfg = default_cfg.clone();
    no_bg_cfg.bar.tray.background = false;
    let (_, pix_no_bg) = render_checked(1920, 1080, &scheme, &no_bg_cfg, &model)?;
    let bg_diff = region_pixel_diff(&pix_default, &pix_no_bg, tray_region);
    if bg_diff == 0 {
        return Err("disabling `bar.tray.background` had no visual effect".to_string());
    }

    let mut mono_cfg = default_cfg;
    mono_cfg.bar.tray.recolour = false;
    let (_, pix_mono) = render_checked(1920, 1080, &scheme, &mono_cfg, &model)?;
    let recolour_diff = region_pixel_diff(&pix_default, &pix_mono, tray_region);
    if recolour_diff == 0 {
        return Err("disabling `bar.tray.recolour` had no visual effect".to_string());
    }

    Ok(format!(
        "4 tray items hit-tested; background diff {bg_diff} px, recolour diff {recolour_diff} px"
    ))
}

/// Verifies `BarClock` hit-test toggles Dashboard and time updates change rendered pixels.
pub fn check_bar_clock() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let cfg = ShellConfig::caelestia_defaults();
    let mut model = ShellModel::demo_default(&cfg);

    let (list1, pix1) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let rect = require_component_rect(&list1, ComponentId::BarClock)?;
    let (cx, cy) = rect.center();
    let act = model.click_at(&list1, cx, cy);
    if act != Some(ComponentAction::ToggleClockCalendar) {
        return Err(format!("clock click produced {act:?}"));
    }
    if model.shell_state.is_drawer_open(DrawerTarget::Dashboard) {
        return Err("clock click did not toggle Dashboard closed".to_string());
    }

    model.shell_state.toggle_drawer(DrawerTarget::Dashboard);
    model.clock_hour = "23".to_string();
    model.clock_minute = "59".to_string();
    let (_, pix2) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let diff = region_pixel_diff(&pix1, &pix2, rect);
    if diff == 0 {
        return Err("changing stacked bar clock 16:08 -> 23:59 produced 0 pixel diff".to_string());
    }

    Ok(format!(
        "clock toggle + 16:08->23:59 repaint verified ({diff} px)"
    ))
}

/// Verifies status icons across default (5), all-enabled (7), and empty (0) configurations.
pub fn check_bar_status_icons() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let cfg = ShellConfig::caelestia_defaults();
    let mut model = ShellModel::demo_default(&cfg);

    let (list_default, _) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let enabled_default: Vec<StatusIconId> = cfg
        .bar
        .status_icons
        .iter()
        .filter(|e| e.enabled)
        .map(|e| e.id)
        .collect();
    for id in &enabled_default {
        let rect = require_component_rect(&list_default, ComponentId::BarStatusIcon(*id))?;
        let (cx, cy) = rect.center();
        if model.click_at(&list_default, cx, cy) != Some(ComponentAction::InspectStatusIcon(*id)) {
            return Err(format!("status icon {id:?} click mismatch"));
        }
    }

    let mut all_cfg = cfg.clone();
    for entry in &mut all_cfg.bar.status_icons {
        entry.enabled = true;
    }
    let (list_all_768, _) = render_checked(1366, 768, &scheme, &all_cfg, &model)?;
    for entry in &all_cfg.bar.status_icons {
        require_component_rect(&list_all_768, ComponentId::BarStatusIcon(entry.id))?;
    }

    let mut none_cfg = cfg;
    for entry in &mut none_cfg.bar.status_icons {
        entry.enabled = false;
    }
    let (list_none, _) = render_checked(1920, 1080, &scheme, &none_cfg, &model)?;
    let status_count = list_none
        .components
        .iter()
        .filter(|c| matches!(c.id, ComponentId::BarStatusIcon(_)))
        .count();
    if status_count != 0 {
        return Err(format!(
            "expected 0 status icons when all disabled, found {status_count}"
        ));
    }

    Ok("default (5), all-enabled @1366x768 (7), and none (0) validated".to_string())
}

/// Verifies clicking `BarPowerButton` toggles the Session drawer and highlights the button.
pub fn check_bar_power_button() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let cfg = ShellConfig::caelestia_defaults();
    let mut model = ShellModel::demo_default(&cfg);

    let (list1, pix1) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let rect = require_component_rect(&list1, ComponentId::BarPowerButton)?;
    let (cx, cy) = rect.center();
    let act = model.click_at(&list1, cx, cy);
    if act != Some(ComponentAction::ToggleDrawer(DrawerTarget::Session)) {
        return Err(format!("power button click produced {act:?}"));
    }
    if !model.shell_state.is_drawer_open(DrawerTarget::Session) {
        return Err("Session drawer did not open on power click".to_string());
    }

    let (_, pix2) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let diff = region_pixel_diff(&pix1, &pix2, rect);
    if diff == 0 {
        return Err("active Session state produced 0 pixel diff on Power button".to_string());
    }

    Ok(format!(
        "power button toggled Session drawer ({diff} px highlight)"
    ))
}

/// Verifies clicking all 4 Topbar Dashboard tabs (`Dash`, `Media`, `Performance`, `Weather`).
pub fn check_topbar_dashboard_tabs() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let cfg = ShellConfig::caelestia_defaults();
    let mut model = ShellModel::demo_default(&cfg);

    let (mut cur_list, mut cur_pix) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let panel_rect = cur_list
        .panels
        .iter()
        .find(|p| p.name == "top_dashboard")
        .map(|p| p.rect)
        .ok_or_else(|| "missing `top_dashboard` panel".to_string())?;

    let mut min_diff = usize::MAX;
    for tab in [
        DashboardTab::Media,
        DashboardTab::Performance,
        DashboardTab::Weather,
        DashboardTab::Dash,
    ] {
        let tab_rect = require_component_rect(&cur_list, ComponentId::DashboardTab(tab))?;
        let (cx, cy) = tab_rect.center();
        let act = model.click_at(&cur_list, cx, cy);
        if act != Some(ComponentAction::SelectDashboardTab(tab)) || model.dashboard_tab != tab {
            return Err(format!("tab click failed for {tab:?}: {act:?}"));
        }
        let (next_list, next_pix) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
        let diff = region_pixel_diff(&cur_pix, &next_pix, panel_rect);
        if diff == 0 {
            return Err(format!("tab switch to {tab:?} produced 0 pixel diff"));
        }
        min_diff = min_diff.min(diff);
        cur_list = next_list;
        cur_pix = next_pix;
    }

    Ok(format!(
        "Dash/Media/Performance/Weather tabs switched & repainted (min {min_diff} px)"
    ))
}

/// Verifies `DashboardClockCard` reflects updated date, time, shell status, and RSS metrics.
pub fn check_topbar_clock_card() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let cfg = ShellConfig::caelestia_defaults();
    let mut model = ShellModel::demo_default(&cfg);

    let (list1, pix1) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let card_rect = require_component_rect(&list1, ComponentId::DashboardClockCard)?;

    model.date_label = "Saturday, Dec 5".to_string();
    model.clock_hour = "09".to_string();
    model.clock_minute = "42".to_string();
    model.shell_status = "Shell: Safe Fallback".to_string();
    model.rss_status = "29.4 MB RSS | 0.02% CPU".to_string();

    let (_, pix2) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let diff = region_pixel_diff(&pix1, &pix2, card_rect);
    if diff == 0 {
        return Err("DashboardClockCard update produced 0 pixel diff".to_string());
    }

    Ok(format!(
        "date/clock/status/RSS update repainted ({diff} px)"
    ))
}

/// Verifies Topbar Media `Play/Pause`, `Next`, `Prev`, and `Scrub` bar hit-tests & repaints.
pub fn check_topbar_media_controls() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let cfg = ShellConfig::caelestia_defaults();
    let mut model = ShellModel::demo_default(&cfg);

    let (list1, pix1) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    if !list1.commands.iter().any(|c| {
        matches!(
            c,
            PaintCommand::VectorIcon {
                kind: IconKind::Pause,
                ..
            }
        )
    }) {
        return Err("expected `IconKind::Pause` while playing=true".to_string());
    }

    // Play/Pause toggle
    let play_rect = require_component_rect(&list1, ComponentId::DashboardMediaPlayPause)?;
    let (px, py) = play_rect.center();
    if model.click_at(&list1, px, py) != Some(ComponentAction::MediaTogglePlayPause)
        || model.media.playing
    {
        return Err("MediaPlayPause click failed to pause".to_string());
    }
    let (list2, pix2) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let play_diff = region_pixel_diff(&pix1, &pix2, play_rect);
    if play_diff == 0 {
        return Err("Play/Pause transition produced 0 pixel diff".to_string());
    }

    // Next track
    let next_rect = require_component_rect(&list2, ComponentId::DashboardMediaNext)?;
    let (nx, ny) = next_rect.center();
    if model.click_at(&list2, nx, ny) != Some(ComponentAction::MediaNext)
        || model.media.track_index != 1
    {
        return Err("MediaNext click did not advance track_index".to_string());
    }

    // Prev track back to 0
    let (list3, _) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let prev_rect = require_component_rect(&list3, ComponentId::DashboardMediaPrev)?;
    let (prx, pry) = prev_rect.center();
    if model.click_at(&list3, prx, pry) != Some(ComponentAction::MediaPrev)
        || model.media.track_index != 0
    {
        return Err("MediaPrev click did not rewind track_index".to_string());
    }

    // Scrub bar at 25%
    let (list4, pix4) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let scrub_rect = require_component_rect(&list4, ComponentId::DashboardMediaScrub)?;
    let scrub_x = scrub_rect.x + scrub_rect.w * 0.25;
    let scrub_y = scrub_rect.y + scrub_rect.h * 0.5;
    let scrub_act = model.click_at(&list4, scrub_x, scrub_y);
    if !matches!(scrub_act, Some(ComponentAction::MediaSeek(f)) if (f - 0.25).abs() < 0.02) {
        return Err(format!("MediaScrub click mismatch: {scrub_act:?}"));
    }
    let (_, pix5) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let scrub_diff = region_pixel_diff(&pix4, &pix5, scrub_rect);
    if scrub_diff == 0 {
        return Err("MediaScrub update produced 0 pixel diff".to_string());
    }

    Ok(format!(
        "Pause<->Play ({play_diff} px), Next/Prev cycle, Scrub 25% ({scrub_diff} px)"
    ))
}

/// Verifies Dashboard telemetry gauges at 0%, 50%, and 100%.
pub fn check_topbar_resource_gauges() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let cfg = ShellConfig::caelestia_defaults();
    let mut model = ShellModel::demo_default(&cfg);

    let (list0, _) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let card_rect = require_component_rect(&list0, ComponentId::DashboardTelemetryCard)?;

    model.telemetry.cpu_pct = 0;
    model.telemetry.gpu_pct = 0;
    model.telemetry.ram_mb = 12;
    model.telemetry.ram_frac = 0.0;
    let (_, pix_low) = render_checked(1920, 1080, &scheme, &cfg, &model)?;

    model.telemetry.cpu_pct = 50;
    model.telemetry.gpu_pct = 50;
    model.telemetry.ram_mb = 100;
    model.telemetry.ram_frac = 0.50;
    let (_, pix_mid) = render_checked(1920, 1080, &scheme, &cfg, &model)?;

    model.telemetry.cpu_pct = 100;
    model.telemetry.gpu_pct = 100;
    model.telemetry.ram_mb = 256;
    model.telemetry.ram_frac = 1.0;
    let (_, pix_hi) = render_checked(1920, 1080, &scheme, &cfg, &model)?;

    let d1 = region_pixel_diff(&pix_low, &pix_mid, card_rect);
    let d2 = region_pixel_diff(&pix_mid, &pix_hi, card_rect);
    if d1 == 0 || d2 == 0 {
        return Err(format!(
            "telemetry meter transitions had 0 diff ({d1}, {d2})"
        ));
    }

    Ok(format!(
        "CPU/GPU/RAM 0%/50%/100% bounds & repaints verified ({d1}/{d2} px)"
    ))
}

/// Verifies `osd` pill visibility, 0%/68%/100% levels, and muted visual state.
pub fn check_sidebar_volume_osd() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let cfg = ShellConfig::caelestia_defaults();
    let mut model = ShellModel::demo_default(&cfg);

    let (list68, pix68) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let osd_rect = require_component_rect(&list68, ComponentId::OsdVolumePill)?;

    model.apply_action(ComponentAction::SetVolumePercent(100));
    let (_, pix100) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let fill_diff = region_pixel_diff(&pix68, &pix100, osd_rect);

    model.apply_action(ComponentAction::SetVolumePercent(0));
    let (_, pix0) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let zero_diff = region_pixel_diff(&pix100, &pix0, osd_rect);

    model.apply_action(ComponentAction::ToggleAudioMute);
    let (_, pix_muted) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let mute_diff = region_pixel_diff(&pix0, &pix_muted, osd_rect);

    if fill_diff == 0 || zero_diff == 0 || mute_diff == 0 {
        return Err(format!(
            "OSD state diffs expected > 0 ({fill_diff}, {zero_diff}, {mute_diff})"
        ));
    }

    model.osd_visible = false;
    let (list_hidden, _) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    if list_hidden.panels.iter().any(|p| p.name == "osd") {
        return Err("OSD panel remained present when `osd_visible = false`".to_string());
    }

    Ok(format!(
        "0%/68%/100%/muted/hidden verified ({fill_diff}/{mute_diff} px)"
    ))
}

/// Verifies WASAPI Volume Slider, Audio Mute Toggle (syncing OSD + bar), and Mic Mute Row.
pub fn check_sidebar_audio_and_mic() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let cfg = ShellConfig::caelestia_defaults();
    let mut model = ShellModel::demo_default(&cfg);

    let (list1, pix1) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let slider_rect = require_component_rect(&list1, ComponentId::AudioVolumeSlider)?;
    let osd_rect = require_component_rect(&list1, ComponentId::OsdVolumePill)?;

    let act25 = model.click_at(
        &list1,
        slider_rect.x + slider_rect.w * 0.25,
        slider_rect.y + slider_rect.h * 0.5,
    );
    if !matches!(act25, Some(ComponentAction::SetVolumePercent(v)) if (24..=26).contains(&v)) {
        return Err(format!("slider 25% click produced {act25:?}"));
    }

    let (list2, pix2) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let slider_diff = region_pixel_diff(&pix1, &pix2, slider_rect);
    let osd_sync_diff = region_pixel_diff(&pix1, &pix2, osd_rect);
    if slider_diff == 0 || osd_sync_diff == 0 {
        return Err(format!(
            "slider->OSD sync diff failed ({slider_diff}, {osd_sync_diff})"
        ));
    }

    // Mute toggle syncs AudioMuteToggle + BarStatusIcon(Audio)
    let mute_rect = require_component_rect(&list2, ComponentId::AudioMuteToggle)?;
    let bar_audio_rect =
        require_component_rect(&list2, ComponentId::BarStatusIcon(StatusIconId::Audio))?;
    let (mx, my) = mute_rect.center();
    if model.click_at(&list2, mx, my) != Some(ComponentAction::ToggleAudioMute)
        || !model.audio_muted
    {
        return Err("AudioMuteToggle click did not mute audio".to_string());
    }
    let (list3, pix3) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let bar_mute_diff = region_pixel_diff(&pix2, &pix3, bar_audio_rect);
    if bar_mute_diff == 0 {
        return Err("muting audio did not repaint left-bar Audio status icon".to_string());
    }

    // Mic status row syncs QuickToggle(Mic)
    let mic_row = require_component_rect(&list3, ComponentId::MicStatusRow)?;
    let mic_tile = require_component_rect(&list3, ComponentId::QuickToggle(QuickToggleId::Mic))?;
    let (mic_x, mic_y) = mic_row.center();
    if model.click_at(&list3, mic_x, mic_y) != Some(ComponentAction::ToggleMicMute)
        || !model.mic_muted
    {
        return Err("MicStatusRow click did not mute mic".to_string());
    }
    if !model.active_toggles.contains(&QuickToggleId::Mic) {
        return Err("muting mic did not sync QuickToggleId::Mic".to_string());
    }
    let (list4, pix4) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let mic_tile_diff = region_pixel_diff(&pix3, &pix4, mic_tile);
    if mic_tile_diff == 0 {
        return Err("MicStatusRow toggle did not repaint Mic quick toggle".to_string());
    }

    // KeepAwake switch flips and repaints
    let awake_sw = require_component_rect(&list4, ComponentId::KeepAwakeSwitch)?;
    let (ax, ay) = awake_sw.center();
    if model.click_at(&list4, ax, ay) != Some(ComponentAction::ToggleKeepAwake) || !model.keep_awake
    {
        return Err("KeepAwakeSwitch click did not enable keep_awake".to_string());
    }
    let (_, pix5) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let awake_diff = region_pixel_diff(&pix4, &pix5, awake_sw);
    if awake_diff == 0 {
        return Err("KeepAwakeSwitch toggle produced 0 pixel diff".to_string());
    }

    Ok(format!(
        "slider->OSD ({osd_sync_diff} px), mute->bar ({bar_mute_diff} px), mic->toggle ({mic_tile_diff} px), awake ({awake_diff} px)"
    ))
}

/// Verifies every Quick Toggle button (`Wifi`..`Dnd` + `Vpn`) flips state and repaints its rect.
pub fn check_sidebar_quick_toggles() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let cfg = ShellConfig::caelestia_defaults();
    let mut model = ShellModel::demo_default(&cfg);

    let (mut cur_list, mut cur_pix) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let default_ids = [
        QuickToggleId::Wifi,
        QuickToggleId::Bluetooth,
        QuickToggleId::Display,
        QuickToggleId::Rog,
        QuickToggleId::Mic,
        QuickToggleId::Settings,
        QuickToggleId::GameMode,
        QuickToggleId::Dnd,
    ];
    let mut tested = 0_usize;

    for id in default_ids {
        let rect = require_component_rect(&cur_list, ComponentId::QuickToggle(id))?;
        let was_active = model.active_toggles.contains(&id);
        let (cx, cy) = rect.center();
        let act = model.click_at(&cur_list, cx, cy);
        if act != Some(ComponentAction::ToggleQuickSetting(id)) {
            return Err(format!("quick toggle {id:?} click returned {act:?}"));
        }
        if model.active_toggles.contains(&id) == was_active {
            return Err(format!("quick toggle {id:?} state failed to flip"));
        }
        let (next_list, next_pix) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
        let diff = region_pixel_diff(&cur_pix, &next_pix, rect);
        if diff == 0 {
            return Err(format!("quick toggle {id:?} flip produced 0 pixel diff"));
        }
        tested += 1;
        cur_list = next_list;
        cur_pix = next_pix;
    }

    // Also verify 9th enum variant `Vpn` when enabled in place of `Dnd` in the 8-slot grid
    let mut vpn_cfg = cfg;
    for entry in &mut vpn_cfg.quick_toggles {
        if entry.id == QuickToggleId::Dnd {
            entry.enabled = false;
        }
        if entry.id == QuickToggleId::Vpn {
            entry.enabled = true;
        }
    }
    let (vpn_list1, vpn_pix1) = render_checked(1920, 1080, &scheme, &vpn_cfg, &model)?;
    let vpn_rect =
        require_component_rect(&vpn_list1, ComponentId::QuickToggle(QuickToggleId::Vpn))?;
    let (vx, vy) = vpn_rect.center();
    if model.click_at(&vpn_list1, vx, vy)
        != Some(ComponentAction::ToggleQuickSetting(QuickToggleId::Vpn))
    {
        return Err("VPN quick toggle click mismatch".to_string());
    }
    let (_, vpn_pix2) = render_checked(1920, 1080, &scheme, &vpn_cfg, &model)?;
    if region_pixel_diff(&vpn_pix1, &vpn_pix2, vpn_rect) == 0 {
        return Err("VPN quick toggle flip produced 0 pixel diff".to_string());
    }
    tested += 1;

    Ok(format!(
        "all {tested} quick toggle types hit-tested, flipped, and repainted"
    ))
}

/// Verifies fuzzy search filtering (`""`, `"kit"`, `"rog"`, `"zzzz"`) and launching a row.
pub fn check_launcher_search_and_rows() -> Result<String, String> {
    let scheme = CaelestiaScheme::caelestia_twilight();
    let cfg = ShellConfig::caelestia_defaults();
    let mut model = ShellModel::demo_default(&cfg);

    let (list_default, _) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let search_rect = require_component_rect(&list_default, ComponentId::LauncherSearchInput)?;
    let (sx, sy) = search_rect.center();
    if model.click_at(&list_default, sx, sy) != Some(ComponentAction::FocusLauncherSearch) {
        return Err("LauncherSearchInput click mismatch".to_string());
    }

    model.launcher_query = "kit".to_string();
    let (list_kit, _) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let kit_rows: Vec<_> = list_kit
        .components
        .iter()
        .filter(|c| matches!(c.id, ComponentId::LauncherResultRow(_)))
        .collect();
    if kit_rows.len() != 1 {
        return Err(format!(
            "query `kit` expected 1 row, got {}",
            kit_rows.len()
        ));
    }

    model.launcher_query = "rog".to_string();
    let rog_matches = model.filtered_launcher_apps(true);
    if rog_matches.len() != 1 || rog_matches[0].title != "ROG Control" {
        return Err(format!(
            "query `rog` expected [ROG Control], got {:?}",
            rog_matches.iter().map(|a| &a.title).collect::<Vec<_>>()
        ));
    }

    model.launcher_query = "zzzz".to_string();
    let (list_none, _) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    if list_none
        .find_component(ComponentId::LauncherResultRow(0))
        .is_some()
    {
        return Err("query `zzzz` should yield 0 result rows".to_string());
    }

    model.launcher_query.clear();
    let (list_all, _) = render_checked(1920, 1080, &scheme, &cfg, &model)?;
    let row0 = require_component_rect(&list_all, ComponentId::LauncherResultRow(0))?;
    let (rx, ry) = row0.center();
    let launched = model.click_at(&list_all, rx, ry);
    if launched != Some(ComponentAction::LaunchApp("Kitty".to_string())) {
        return Err(format!("LauncherResultRow(0) click produced {launched:?}"));
    }
    if model.shell_state.is_drawer_open(DrawerTarget::Launcher) {
        return Err("launching an app did not close Launcher drawer".to_string());
    }

    Ok("search focus, empty/kit/rog/zzzz filtering, and LaunchApp verified".to_string())
}

/// Verifies bounds and zero panel/component overlaps across 1920x1080, 2560x1440, 1366x768,
/// and both `caelestia-twilight` + `espresso-tonalspot` schemes.
pub fn check_multi_resolution_and_themes() -> Result<String, String> {
    let cfg = ShellConfig::caelestia_defaults();
    let schemes = [
        CaelestiaScheme::caelestia_twilight(),
        CaelestiaScheme::espresso_tonalspot(),
    ];
    let sizes = [(1920_u32, 1080_u32), (2560, 1440), (1366, 768)];
    let mut validated = 0_usize;

    for scheme in &schemes {
        for &(w, h) in &sizes {
            for mode in [SceneMode::FullOverview, SceneMode::CleanDesktop] {
                let list = build_scene(w, h, mode, scheme, &cfg);
                validate_layout_bounds(&list)
                    .map_err(|e| format!("{} {}x{} {:?}: {e}", scheme.name, w, h, mode))?;
                validated += 1;
            }
            for tab in [
                DashboardTab::Dash,
                DashboardTab::Media,
                DashboardTab::Performance,
                DashboardTab::Weather,
            ] {
                let mut model = ShellModel::demo_default(&cfg);
                model.apply_action(ComponentAction::SelectDashboardTab(tab));
                let list = build_scene_with_model(w, h, scheme, &cfg, &model);
                validate_layout_bounds(&list)
                    .map_err(|e| format!("{} {}x{} {:?}: {e}", scheme.name, w, h, tab))?;
                validated += 1;
            }
        }
    }

    Ok(format!(
        "{validated} resolution/theme/scene configurations passed zero-overlap bounds"
    ))
}
