//! Caelestia UI layout builder applying multi-hue material hierarchy,
//! restrained quick-toggle focal cues, and UI-sans vs monospace pairing.

#![allow(clippy::cast_precision_loss, clippy::too_many_lines)]

use hyprwin_core::{
    DrawerTarget, DwindleTree, PhysicalRect, QuickToggleId, Rgba, ShellConfig, StatusIconId,
    WindowId,
};

use crate::paint::{FontRole, IconKind, PaintCommand, PaintList, TextAlign, UiRect};
use crate::state::{AppBadgeRole, ComponentId, DashboardTab, ShellModel};
use crate::theme::{CaelestiaScheme, with_alpha};

/// Preview scene mode rendered by `hyprwin-shell`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneMode {
    /// Full showcase with Left Bar, Top Dashboard, Bottom-Right Quick Access, Launcher, OSD, and tiled windows.
    FullOverview,
    /// Clean desktop with Left Bar, Dwindle tiled windows, and floating `PiP` window.
    CleanDesktop,
}

/// Builds the complete retained [`PaintList`] for a static [`SceneMode`].
pub fn build_scene(
    width: u32,
    height: u32,
    scene: SceneMode,
    scheme: &CaelestiaScheme,
    shell_cfg: &ShellConfig,
) -> PaintList {
    let model = match scene {
        SceneMode::FullOverview => ShellModel::demo_default(shell_cfg),
        SceneMode::CleanDesktop => ShellModel::clean_default(shell_cfg),
    };
    build_scene_with_model(width, height, scheme, shell_cfg, &model)
}

/// Builds the complete retained [`PaintList`] from a live mutable [`ShellModel`].
pub fn build_scene_with_model(
    width: u32,
    height: u32,
    scheme: &CaelestiaScheme,
    shell_cfg: &ShellConfig,
    model: &ShellModel,
) -> PaintList {
    let mut list = PaintList::new(width, height);
    list.backdrop_top = scheme.wallpaper_top;
    list.backdrop_mid = scheme.wallpaper_mid;
    list.backdrop_bottom = scheme.wallpaper_bottom;
    list.glow_cool = scheme.wallpaper_glow_cool;
    list.glow_warm = scheme.wallpaper_glow_warm;

    let wf = width as f32;
    let hf = height as f32;

    list.push(PaintCommand::WallpaperBackdrop { width, height });

    let bar_visible = model.shell_state.is_bar_visible(&shell_cfg.bar);
    let dashboard_open = model.shell_state.is_drawer_open(DrawerTarget::Dashboard);
    let sidebar_open = model.shell_state.is_drawer_open(DrawerTarget::Sidebar);
    let launcher_open = model.shell_state.is_drawer_open(DrawerTarget::Launcher);
    let clean_pip_pos = !dashboard_open && !sidebar_open && !launcher_open;

    let frame_pad = 10.0_f32;
    let bar_w = if bar_visible { 58.0_f32 } else { frame_pad };
    let work_x = bar_w;
    let work_y = frame_pad;
    let work_w = (wf - bar_w - frame_pad).max(320.0);
    let work_h = (hf - frame_pad * 2.0).max(240.0);

    draw_desktop_windows(
        &mut list,
        scheme,
        clean_pip_pos,
        work_x,
        work_y,
        work_w,
        work_h,
    );
    draw_outer_frame_and_bar(
        &mut list,
        scheme,
        shell_cfg,
        model,
        bar_visible,
        bar_w,
        frame_pad,
        wf,
        hf,
    );

    if dashboard_open {
        draw_top_dashboard(&mut list, scheme, model, work_x, work_w, hf, frame_pad);
    }

    let utilities_rect = if sidebar_open {
        Some(draw_bottom_right_utilities(
            &mut list, scheme, shell_cfg, model, wf, hf, frame_pad,
        ))
    } else {
        None
    };

    if model.osd_visible {
        draw_right_osd(
            &mut list,
            scheme,
            model,
            wf,
            hf,
            frame_pad,
            utilities_rect.map(|r| r.y),
        );
    }

    if launcher_open {
        draw_bottom_launcher(
            &mut list,
            scheme,
            shell_cfg,
            model,
            work_x,
            work_w,
            hf,
            frame_pad,
            utilities_rect.map(|r| r.x),
        );
    }

    list
}

/// Validates that all registered shell panels and components stay strictly inside viewport bounds
/// and never overlap each other.
///
/// # Errors
/// Returns a descriptive collision/bounds error string if any panel or component violates invariants.
pub fn validate_layout_bounds(list: &PaintList) -> Result<(), String> {
    let vw = list.width as f32;
    let vh = list.height as f32;

    for p in &list.panels {
        if p.rect.x < 0.0
            || p.rect.y < 0.0
            || p.rect.x + p.rect.w > vw + 0.5
            || p.rect.y + p.rect.h > vh + 0.5
        {
            return Err(format!(
                "panel `{}` ({:?}) exceeds viewport {}x{}",
                p.name, p.rect, list.width, list.height
            ));
        }
    }

    for (i, a) in list.panels.iter().enumerate() {
        for b in list.panels.iter().skip(i + 1) {
            if a.rect.overlaps(b.rect) {
                return Err(format!(
                    "panel `{}` ({:?}) overlaps `{}` ({:?})",
                    a.name, a.rect, b.name, b.rect
                ));
            }
        }
    }

    validate_components(list)
}

/// Validates component hitboxes: positive dimensions, containment inside parent panel,
/// and zero overlaps among interactive components.
///
/// # Errors
/// Returns a descriptive error string if any component invariant fails.
pub fn validate_components(list: &PaintList) -> Result<(), String> {
    for c in &list.components {
        if c.rect.w <= 0.0 || c.rect.h <= 0.0 {
            return Err(format!(
                "component `{:?}` has non-positive size {:?}",
                c.id, c.rect
            ));
        }
        let Some(parent) = list.panels.iter().find(|p| p.name == c.panel) else {
            return Err(format!(
                "component `{:?}` references missing panel `{}`",
                c.id, c.panel
            ));
        };
        if c.rect.x < parent.rect.x - 1.0
            || c.rect.y < parent.rect.y - 1.0
            || c.rect.x + c.rect.w > parent.rect.x + parent.rect.w + 1.0
            || c.rect.y + c.rect.h > parent.rect.y + parent.rect.h + 1.0
        {
            return Err(format!(
                "component `{:?}` ({:?}) escapes parent panel `{}` ({:?})",
                c.id, c.rect, c.panel, parent.rect
            ));
        }
    }

    for (i, a) in list.components.iter().enumerate() {
        if !a.interactive {
            continue;
        }
        for b in list.components.iter().skip(i + 1) {
            if !b.interactive {
                continue;
            }
            if a.rect.overlaps(b.rect) {
                return Err(format!(
                    "interactive component `{:?}` ({:?}) overlaps `{:?}` ({:?})",
                    a.id, a.rect, b.id, b.rect
                ));
            }
        }
    }

    Ok(())
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn draw_desktop_windows(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    clean_pip_pos: bool,
    work_x: f32,
    work_y: f32,
    work_w: f32,
    work_h: f32,
) {
    let area = PhysicalRect::new(
        work_x.round() as i32,
        work_y.round() as i32,
        work_w.round() as u32,
        work_h.round() as u32,
    );
    let mut tree = DwindleTree::new(true);
    tree.insert(WindowId(1), None, area);
    tree.insert(WindowId(2), Some(WindowId(1)), area);
    tree.insert(WindowId(3), Some(WindowId(2)), area);

    let placements = tree.compute_layout(area, 8, 8);
    let active_border = with_alpha(scheme.primary, 0x99);
    let inactive_border = with_alpha(scheme.outline_variant, 0x88);

    for (idx, (_, rect)) in placements.iter().enumerate() {
        let ui = UiRect::new(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
        );
        let is_active = idx == 0;
        list.push(PaintCommand::RoundedRect {
            rect: ui,
            radius: 18.0,
            squircle: true,
            fill: Some(with_alpha(scheme.app_surface, 0xEB)),
            stroke: Some((
                if is_active {
                    active_border
                } else {
                    inactive_border
                },
                if is_active { 1.6 } else { 1.0 },
            )),
        });

        match idx {
            0 => draw_terminal_mock(list, scheme, ui),
            1 => draw_editor_mock(list, scheme, clean_pip_pos, ui),
            _ => draw_telemetry_mock(list, scheme, ui),
        }
    }

    // Floating Picture-in-Picture window (pinned gold/amber border matching rules.lua)
    let pip = if clean_pip_pos {
        UiRect::new(work_x + work_w * 0.72, work_y + work_h * 0.72, 360.0, 204.0)
    } else {
        UiRect::new(work_x + work_w - 442.0, work_y + 276.0, 340.0, 192.0)
    };
    list.push(PaintCommand::DropShadow {
        rect: pip,
        radius: 16.0,
        spread: 14.0,
        alpha: 0x85,
    });
    list.push(PaintCommand::RoundedRect {
        rect: pip,
        radius: 16.0,
        squircle: true,
        fill: Some(with_alpha(scheme.surface_container, 0xF0)),
        stroke: Some((with_alpha(scheme.pinned_amber, 0xDD), 2.0)),
    });
    list.push(PaintCommand::GradientRect {
        rect: UiRect::new(pip.x + 12.0, pip.y + 12.0, pip.w - 24.0, pip.h - 54.0),
        radius: 10.0,
        squircle: false,
        start: with_alpha(scheme.secondary_container, 0xD0),
        end: with_alpha(scheme.primary_container, 0xE0),
        horizontal: true,
    });
    list.push(PaintCommand::Circle {
        cx: pip.x + pip.w * 0.5,
        cy: pip.y + 74.0,
        r: 20.0,
        fill: Some(with_alpha(scheme.surface, 0xAA)),
        stroke: Some((with_alpha(scheme.on_surface, 0x44), 1.0)),
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Play,
        rect: UiRect::new(pip.x + pip.w * 0.5 - 11.0, pip.y + 63.0, 22.0, 22.0),
        color: scheme.pinned_amber,
    });
    list.push(PaintCommand::Text {
        x: pip.x + 14.0,
        y: pip.y + pip.h - 29.0,
        max_width: pip.w - 28.0,
        size: 12.5,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.pinned_amber,
        text: "Picture-in-Picture  ·  Pinned".to_string(),
    });
}

fn draw_terminal_mock(list: &mut PaintList, scheme: &CaelestiaScheme, ui: UiRect) {
    // Subtle window badge
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(ui.x + 20.0, ui.y + 16.0, 118.0, 24.0),
        radius: 12.0,
        squircle: false,
        fill: Some(scheme.surface_container),
        stroke: Some((with_alpha(scheme.outline_variant, 0x80), 1.0)),
    });
    list.push(PaintCommand::Text {
        x: ui.x + 20.0,
        y: ui.y + 21.0,
        max_width: 118.0,
        size: 11.5,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: scheme.primary,
        text: "WezTerm".to_string(),
    });

    let lines = [
        (scheme.success, "orneyfish@hyprwin  ~/Hyperland-for-Windows"),
        (scheme.on_surface, "$ hyprwin --check-config"),
        (
            scheme.success,
            "ok: 2 monitors (BOE 0x0A69 @ 0x0), 9 curves",
        ),
        (
            scheme.on_surface_variant,
            "watchdog: CloakLedger armed  |  mimalloc",
        ),
        (
            scheme.secondary,
            "daemon: 11.4 MB  shell: 38.2 MB  CPU: 0.04%",
        ),
        (
            scheme.primary,
            "$ cargo xwin build --target x86_64-pc-windows-msvc",
        ),
        (
            scheme.syntax_fn,
            "   Compiling hyprwin-shell (D2D1 + DComp)",
        ),
        (scheme.success, "    Finished `dev` target in 1.82s"),
    ];
    let start_y = ui.y + 56.0;
    for (i, (color, text)) in lines.iter().enumerate() {
        list.push(PaintCommand::Text {
            x: ui.x + 24.0,
            y: start_y + (i as f32) * 26.0,
            max_width: 550.0,
            size: 13.0,
            font: FontRole::Mono,
            align: TextAlign::Left,
            color: *color,
            text: (*text).to_string(),
        });
    }
}

fn draw_editor_mock(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    clean_pip_pos: bool,
    ui: UiRect,
) {
    let start_y = if clean_pip_pos {
        ui.y + 20.0
    } else {
        ui.y + 266.0
    };
    list.push(PaintCommand::Text {
        x: ui.x + 24.0,
        y: start_y,
        max_width: 455.0,
        size: 12.5,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.secondary,
        text: "crates/hyprwin/src/compositor.rs".to_string(),
    });

    let lines = [
        (
            scheme.syntax_keyword,
            "pub fn apply_layout(&mut self) -> Result<()> {",
        ),
        (
            scheme.syntax_fn,
            "    self.workspaces.layout_workspace_into(",
        ),
        (
            scheme.on_surface,
            "        ws, area, 4, 5, &mut self.scratch);",
        ),
        (
            scheme.syntax_comment,
            "    // Compensate DWMWA_EXTENDED_FRAME_BOUNDS",
        ),
        (
            scheme.syntax_type,
            "    for (_, r) in &mut self.scratch { *r = r.expand(insets); }",
        ),
        (scheme.on_surface_variant, "}"),
    ];
    for (i, (color, text)) in lines.iter().enumerate() {
        list.push(PaintCommand::Text {
            x: ui.x + 24.0,
            y: start_y + 28.0 + (i as f32) * 24.0,
            max_width: 455.0,
            size: 12.5,
            font: FontRole::Mono,
            align: TextAlign::Left,
            color: *color,
            text: (*text).to_string(),
        });
    }
}

fn draw_telemetry_mock(list: &mut PaintList, scheme: &CaelestiaScheme, ui: UiRect) {
    list.push(PaintCommand::Text {
        x: ui.x + 24.0,
        y: ui.y + 26.0,
        max_width: ui.w - 48.0,
        size: 13.5,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.info,
        text: "NVIDIA RTX  ·  Direct3D 11 + DirectComposition".to_string(),
    });
    list.push(PaintCommand::Text {
        x: ui.x + 24.0,
        y: ui.y + 54.0,
        max_width: ui.w - 48.0,
        size: 12.5,
        font: FontRole::Mono,
        align: TextAlign::Left,
        color: scheme.on_surface_variant,
        text: "Shell Mode: Winlogon\\Shell  |  G-Helper: Balanced  |  165 Hz".to_string(),
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_outer_frame_and_bar(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    shell_cfg: &ShellConfig,
    model: &ShellModel,
    bar_visible: bool,
    bar_w: f32,
    frame_pad: f32,
    wf: f32,
    hf: f32,
) {
    let bar_bg = with_alpha(scheme.surface, 0xF4);
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(0.0, 0.0, bar_w, hf),
        radius: 0.0,
        squircle: false,
        fill: Some(bar_bg),
        stroke: None,
    });
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(bar_w, 0.0, wf - bar_w, frame_pad),
        radius: 0.0,
        squircle: false,
        fill: Some(bar_bg),
        stroke: None,
    });
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(bar_w, hf - frame_pad, wf - bar_w, frame_pad),
        radius: 0.0,
        squircle: false,
        fill: Some(bar_bg),
        stroke: None,
    });
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(wf - frame_pad, 0.0, frame_pad, hf),
        radius: 0.0,
        squircle: false,
        fill: Some(bar_bg),
        stroke: None,
    });
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(
            bar_w,
            frame_pad,
            wf - bar_w - frame_pad,
            hf - frame_pad * 2.0,
        ),
        radius: 18.0,
        squircle: true,
        fill: None,
        stroke: Some((with_alpha(scheme.outline_variant, 0x80), 1.0)),
    });

    if !bar_visible {
        return;
    }

    list.register_panel("left_bar", UiRect::new(0.0, 0.0, bar_w, hf));

    let cx = bar_w * 0.5;

    // 1. OS Logo badge
    let logo_rect = UiRect::new(cx - 17.0, 17.0, 34.0, 34.0);
    list.push(PaintCommand::Circle {
        cx,
        cy: 34.0,
        r: 17.0,
        fill: Some(scheme.surface_container),
        stroke: Some((with_alpha(scheme.primary, 0x66), 1.0)),
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::OsLogo,
        rect: UiRect::new(cx - 10.0, 24.0, 20.0, 20.0),
        color: scheme.primary,
    });
    list.register_component(ComponentId::BarOsLogo, "left_bar", logo_rect, true);

    // 2. Workspaces pill (luminous periwinkle active capsule + sky/emerald occupied dots)
    let ws_pill = UiRect::new(11.0, 68.0, bar_w - 22.0, 152.0);
    list.push(PaintCommand::RoundedRect {
        rect: ws_pill,
        radius: 18.0,
        squircle: false,
        fill: Some(scheme.surface_container_low),
        stroke: Some((with_alpha(scheme.outline_variant, 0x55), 1.0)),
    });
    let ws_ys = [84.0, 114.0, 144.0, 174.0, 204.0];
    for (idx, &wy) in ws_ys.iter().enumerate() {
        #[allow(clippy::cast_possible_truncation)]
        let ws_num = (idx + 1) as u8;
        let is_active = model.active_workspace == ws_num;
        let is_occupied = model.occupied_workspaces.get(idx).copied().unwrap_or(false);
        if is_active {
            list.push(PaintCommand::RoundedRect {
                rect: UiRect::new(cx - 5.5, wy - 11.0, 11.0, 22.0),
                radius: 5.5,
                squircle: false,
                fill: Some(scheme.primary),
                stroke: None,
            });
        } else {
            let color = if !is_occupied {
                with_alpha(scheme.outline, 0x77)
            } else if idx == 0 {
                scheme.success
            } else {
                scheme.secondary
            };
            list.push(PaintCommand::Circle {
                cx,
                cy: wy,
                r: if is_occupied { 4.2 } else { 3.2 },
                fill: Some(color),
                stroke: None,
            });
        }
        list.register_component(
            ComponentId::BarWorkspace(ws_num),
            "left_bar",
            UiRect::new(11.0, wy - 12.0, bar_w - 22.0, 24.0),
            true,
        );
    }

    // 3. Active window indicator pill
    let active_win_rect = UiRect::new(11.0, 230.0, bar_w - 22.0, 40.0);
    list.push(PaintCommand::RoundedRect {
        rect: active_win_rect,
        radius: 16.0,
        squircle: false,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    list.push(PaintCommand::VectorIcon {
        kind: model.active_window_icon,
        rect: UiRect::new(cx - 9.0, 241.0, 18.0, 18.0),
        color: scheme.success,
    });
    list.register_component(
        ComponentId::BarActiveWindow,
        "left_bar",
        active_win_rect,
        true,
    );

    // 4. Recoloured System Tray pill (respecting bar.tray.background & bar.tray.recolour)
    let tray_pill = UiRect::new(11.0, hf - 472.0, bar_w - 22.0, 128.0);
    if shell_cfg.bar.tray.background {
        list.push(PaintCommand::RoundedRect {
            rect: tray_pill,
            radius: 18.0,
            squircle: false,
            fill: Some(scheme.surface_container_low),
            stroke: Some((with_alpha(scheme.outline_variant, 0x55), 1.0)),
        });
    }
    let tray_items = [
        (IconKind::TraySync, scheme.secondary),
        (IconKind::Music, scheme.success),
        (IconKind::Rog, scheme.warning),
        (IconKind::TrayShield, scheme.primary),
    ];
    for (i, (icon, col)) in tray_items.iter().enumerate() {
        let icon_color = if shell_cfg.bar.tray.recolour {
            *col
        } else {
            scheme.on_surface_variant
        };
        let iy = tray_pill.y + 12.0 + (i as f32) * 27.0;
        list.push(PaintCommand::VectorIcon {
            kind: *icon,
            rect: UiRect::new(cx - 8.5, iy, 17.0, 17.0),
            color: icon_color,
        });
        #[allow(clippy::cast_possible_truncation)]
        list.register_component(
            ComponentId::BarTrayItem(i as u8),
            "left_bar",
            UiRect::new(cx - 12.0, iy - 3.0, 24.0, 24.0),
            true,
        );
    }

    // 5. Stacked Clock
    let clock_y = hf - 328.0;
    list.push(PaintCommand::Text {
        x: 0.0,
        y: clock_y,
        max_width: bar_w,
        size: 16.0,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: scheme.primary,
        text: model.clock_hour.clone(),
    });
    list.push(PaintCommand::Text {
        x: 0.0,
        y: clock_y + 20.0,
        max_width: bar_w,
        size: 16.0,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: scheme.on_surface,
        text: model.clock_minute.clone(),
    });
    list.register_component(
        ComponentId::BarClock,
        "left_bar",
        UiRect::new(6.0, clock_y - 2.0, bar_w - 12.0, 38.0),
        true,
    );

    // 6. Status Icons pill (semantic multi-hue indicators)
    let enabled_status: Vec<(StatusIconId, IconKind, Rgba)> = shell_cfg
        .bar
        .status_icons
        .iter()
        .filter(|e| e.enabled)
        .map(|e| match e.id {
            StatusIconId::LockStatus => (e.id, IconKind::Lock, scheme.on_surface_variant),
            StatusIconId::Audio => {
                if model.audio_muted {
                    (e.id, IconKind::VolumeMuted, scheme.error)
                } else {
                    (e.id, IconKind::Volume, scheme.on_surface)
                }
            }
            StatusIconId::Microphone => {
                let col = if model.mic_muted {
                    scheme.error
                } else {
                    scheme.warning
                };
                (e.id, IconKind::Mic, col)
            }
            StatusIconId::KbLayout => (e.id, IconKind::Display, scheme.secondary),
            StatusIconId::Network => (e.id, IconKind::Wifi, scheme.success),
            StatusIconId::Bluetooth => (e.id, IconKind::Bluetooth, scheme.info),
            StatusIconId::Battery => (e.id, IconKind::Battery, scheme.success),
        })
        .collect();
    if !enabled_status.is_empty() {
        let status_h = (enabled_status.len() as f32) * 28.0 + 20.0;
        let status_y = hf - 64.0 - status_h;
        list.push(PaintCommand::RoundedRect {
            rect: UiRect::new(11.0, status_y, bar_w - 22.0, status_h),
            radius: 18.0,
            squircle: false,
            fill: Some(scheme.surface_container_low),
            stroke: Some((with_alpha(scheme.outline_variant, 0x55), 1.0)),
        });
        for (i, (id, icon, col)) in enabled_status.iter().enumerate() {
            let iy = status_y + 12.0 + (i as f32) * 28.0;
            list.push(PaintCommand::VectorIcon {
                kind: *icon,
                rect: UiRect::new(cx - 8.5, iy, 17.0, 17.0),
                color: *col,
            });
            list.register_component(
                ComponentId::BarStatusIcon(*id),
                "left_bar",
                UiRect::new(cx - 12.0, iy - 3.5, 24.0, 24.0),
                true,
            );
        }
    }

    // 7. Power Button
    let pwr_y = hf - 36.0;
    let session_open = model.shell_state.is_drawer_open(DrawerTarget::Session);
    list.push(PaintCommand::Circle {
        cx,
        cy: pwr_y,
        r: 16.0,
        fill: Some(with_alpha(
            scheme.error,
            if session_open { 0x52 } else { 0x24 },
        )),
        stroke: Some((
            with_alpha(scheme.error, if session_open { 0xE6 } else { 0x66 }),
            if session_open { 1.5 } else { 1.0 },
        )),
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Power,
        rect: UiRect::new(cx - 8.5, pwr_y - 8.5, 17.0, 17.0),
        color: scheme.error,
    });
    list.register_component(
        ComponentId::BarPowerButton,
        "left_bar",
        UiRect::new(cx - 16.0, pwr_y - 16.0, 32.0, 32.0),
        true,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_top_dashboard(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    model: &ShellModel,
    work_x: f32,
    work_w: f32,
    hf: f32,
    frame_pad: f32,
) {
    let (w, h) = match model.dashboard_tab {
        DashboardTab::Dash | DashboardTab::Media => (684.0_f32, 236.0_f32),
        DashboardTab::Performance | DashboardTab::Weather => (
            (work_w - 140.0).clamp(684.0, 860.0),
            if hf < 860.0 { 392.0 } else { 432.0 },
        ),
    };
    let x = work_x + (work_w - w) * 0.5;
    let y = frame_pad;
    let rect = UiRect::new(x, y, w, h);
    list.register_panel("top_dashboard", rect);

    list.push(PaintCommand::DropShadow {
        rect,
        radius: 24.0,
        spread: 20.0,
        alpha: 0x90,
    });
    list.push(PaintCommand::RoundedRect {
        rect,
        radius: 24.0,
        squircle: true,
        fill: Some(with_alpha(scheme.surface_container_low, 0xED)),
        stroke: Some((with_alpha(scheme.outline_variant, 0x99), 1.0)),
    });
    list.push(PaintCommand::SpecularRim {
        rect,
        radius: 24.0,
        color: Rgba::new(0xFF, 0xFF, 0xFF, 0x22),
    });

    // Tab bar
    for (i, tab) in DashboardTab::ALL.iter().enumerate() {
        let tx = x + 18.0 + (i as f32) * 124.0;
        let tab_rect = UiRect::new(tx, y + 14.0, 114.0, 32.0);
        let active = *tab == model.dashboard_tab;
        list.push(PaintCommand::RoundedRect {
            rect: tab_rect,
            radius: 16.0,
            squircle: false,
            fill: Some(if active {
                scheme.primary_container
            } else {
                scheme.surface_container
            }),
            stroke: if active {
                Some((with_alpha(scheme.primary, 0x77), 1.0))
            } else {
                None
            },
        });
        list.push(PaintCommand::Text {
            x: tab_rect.x,
            y: tab_rect.y + 8.0,
            max_width: tab_rect.w,
            size: 13.0,
            font: if active {
                FontRole::UiBold
            } else {
                FontRole::UiRegular
            },
            align: TextAlign::Center,
            color: if active {
                scheme.on_primary_container
            } else {
                scheme.on_surface_variant
            },
            text: tab.label().to_string(),
        });
        list.register_component(
            ComponentId::DashboardTab(*tab),
            "top_dashboard",
            tab_rect,
            true,
        );
    }

    match model.dashboard_tab {
        DashboardTab::Dash => draw_dashboard_home_cards(list, scheme, model, x, y),
        DashboardTab::Media => draw_dashboard_media_tab(list, scheme, model, x, y, w),
        DashboardTab::Performance => draw_dashboard_perf_tab(list, scheme, model, x, y, w, h),
        DashboardTab::Weather => draw_dashboard_weather_tab(list, scheme, model, x, y, w, h),
    }
}

fn draw_dashboard_home_cards(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    model: &ShellModel,
    x: f32,
    y: f32,
) {
    // Left Card: Date & Shell Telemetry
    let c1 = UiRect::new(x + 18.0, y + 60.0, 200.0, 158.0);
    list.register_component(ComponentId::DashboardClockCard, "top_dashboard", c1, false);
    list.push(PaintCommand::RoundedRect {
        rect: c1,
        radius: 18.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    list.push(PaintCommand::Text {
        x: c1.x + 16.0,
        y: c1.y + 18.0,
        max_width: c1.w - 32.0,
        size: 13.0,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.secondary,
        text: model.date_label.clone(),
    });
    list.push(PaintCommand::Text {
        x: c1.x + 16.0,
        y: c1.y + 42.0,
        max_width: c1.w - 32.0,
        size: 32.0,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: format!("{}:{}", model.clock_hour, model.clock_minute),
    });
    list.push(PaintCommand::Text {
        x: c1.x + 16.0,
        y: c1.y + 94.0,
        max_width: c1.w - 32.0,
        size: 12.0,
        font: FontRole::UiRegular,
        align: TextAlign::Left,
        color: scheme.on_surface_variant,
        text: model.shell_status.clone(),
    });
    list.push(PaintCommand::Text {
        x: c1.x + 16.0,
        y: c1.y + 120.0,
        max_width: c1.w - 28.0,
        size: 11.0,
        font: FontRole::Mono,
        align: TextAlign::Left,
        color: scheme.success,
        text: model.rss_status.clone(),
    });

    // Middle Card: Media Player with vibrant gradient album art & scrub bar
    let c2 = UiRect::new(c1.x + c1.w + 14.0, y + 60.0, 214.0, 158.0);
    list.push(PaintCommand::RoundedRect {
        rect: c2,
        radius: 18.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    list.push(PaintCommand::GradientRect {
        rect: UiRect::new(c2.x + 14.0, c2.y + 16.0, 44.0, 44.0),
        radius: 12.0,
        squircle: true,
        start: scheme.info,
        end: scheme.tertiary,
        horizontal: false,
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Music,
        rect: UiRect::new(c2.x + 25.0, c2.y + 27.0, 22.0, 22.0),
        color: scheme.on_primary,
    });
    let (track_title, track_source) = model
        .media
        .current_track()
        .map_or(("No Media", "-"), |t| (t.title.as_str(), t.source.as_str()));
    list.push(PaintCommand::Text {
        x: c2.x + 68.0,
        y: c2.y + 19.0,
        max_width: c2.w - 82.0,
        size: 14.0,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: track_title.to_string(),
    });
    list.push(PaintCommand::Text {
        x: c2.x + 68.0,
        y: c2.y + 40.0,
        max_width: c2.w - 82.0,
        size: 12.0,
        font: FontRole::UiRegular,
        align: TextAlign::Left,
        color: scheme.success,
        text: track_source.to_string(),
    });
    let track_w = c2.w - 28.0;
    let progress = model.media.progress.clamp(0.0, 1.0);
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(c2.x + 14.0, c2.y + 82.0, track_w, 6.0),
        radius: 3.0,
        squircle: false,
        fill: Some(scheme.surface_container_highest),
        stroke: None,
    });
    if progress > 0.01 {
        list.push(PaintCommand::GradientRect {
            rect: UiRect::new(c2.x + 14.0, c2.y + 82.0, track_w * progress, 6.0),
            radius: 3.0,
            squircle: false,
            start: scheme.primary,
            end: scheme.secondary,
            horizontal: true,
        });
    }
    list.register_component(
        ComponentId::DashboardMediaScrub,
        "top_dashboard",
        UiRect::new(c2.x + 14.0, c2.y + 74.0, track_w, 22.0),
        true,
    );

    let btn_cx = c2.x + c2.w * 0.5;
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Prev,
        rect: UiRect::new(btn_cx - 48.0, c2.y + 108.0, 20.0, 20.0),
        color: scheme.on_surface_variant,
    });
    list.register_component(
        ComponentId::DashboardMediaPrev,
        "top_dashboard",
        UiRect::new(btn_cx - 58.0, c2.y + 100.0, 34.0, 36.0),
        true,
    );
    list.push(PaintCommand::Circle {
        cx: btn_cx,
        cy: c2.y + 118.0,
        r: 18.0,
        fill: Some(scheme.primary),
        stroke: None,
    });
    list.push(PaintCommand::VectorIcon {
        kind: if model.media.playing {
            IconKind::Pause
        } else {
            IconKind::Play
        },
        rect: UiRect::new(btn_cx - 9.0, c2.y + 109.0, 18.0, 18.0),
        color: scheme.on_primary,
    });
    list.register_component(
        ComponentId::DashboardMediaPlayPause,
        "top_dashboard",
        UiRect::new(btn_cx - 18.0, c2.y + 100.0, 36.0, 36.0),
        true,
    );
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Next,
        rect: UiRect::new(btn_cx + 28.0, c2.y + 108.0, 20.0, 20.0),
        color: scheme.on_surface_variant,
    });
    list.register_component(
        ComponentId::DashboardMediaNext,
        "top_dashboard",
        UiRect::new(btn_cx + 24.0, c2.y + 100.0, 34.0, 36.0),
        true,
    );

    // Right Card: Distinct Color-Coded Resource Gauges
    let c3 = UiRect::new(c2.x + c2.w + 14.0, y + 60.0, 206.0, 158.0);
    list.register_component(
        ComponentId::DashboardTelemetryCard,
        "top_dashboard",
        c3,
        false,
    );
    list.push(PaintCommand::RoundedRect {
        rect: c3,
        radius: 18.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    let cpu_frac = (f32::from(model.telemetry.cpu_pct) / 100.0).clamp(0.0, 1.0);
    let gpu_frac = (f32::from(model.telemetry.gpu_pct) / 100.0).clamp(0.0, 1.0);
    let ram_frac = model.telemetry.ram_frac.clamp(0.0, 1.0);
    let cpu_label = format!("{}%", model.telemetry.cpu_pct);
    let gpu_label = format!("{}%", model.telemetry.gpu_pct);
    let ram_label = format!("{} MB", model.telemetry.ram_mb);
    let meters = [
        ("CPU", cpu_frac, cpu_label.as_str(), scheme.primary),
        ("RTX GPU", gpu_frac, gpu_label.as_str(), scheme.secondary),
        ("RAM", ram_frac, ram_label.as_str(), scheme.success),
    ];
    for (i, (name, frac, val, col)) in meters.iter().enumerate() {
        let my = c3.y + 18.0 + (i as f32) * 44.0;
        list.push(PaintCommand::Text {
            x: c3.x + 14.0,
            y: my,
            max_width: 100.0,
            size: 12.5,
            font: FontRole::UiBold,
            align: TextAlign::Left,
            color: scheme.on_surface,
            text: (*name).to_string(),
        });
        list.push(PaintCommand::Text {
            x: c3.x + 90.0,
            y: my,
            max_width: c3.w - 104.0,
            size: 12.0,
            font: FontRole::Mono,
            align: TextAlign::Right,
            color: *col,
            text: (*val).to_string(),
        });
        list.push(PaintCommand::RoundedRect {
            rect: UiRect::new(c3.x + 14.0, my + 21.0, c3.w - 28.0, 7.0),
            radius: 3.5,
            squircle: false,
            fill: Some(scheme.surface_container_highest),
            stroke: None,
        });
        if *frac > 0.01 {
            list.push(PaintCommand::RoundedRect {
                rect: UiRect::new(c3.x + 14.0, my + 21.0, (c3.w - 28.0) * (*frac), 7.0),
                radius: 3.5,
                squircle: false,
                fill: Some(*col),
                stroke: None,
            });
        }
    }
}

fn draw_dashboard_media_tab(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    model: &ShellModel,
    x: f32,
    y: f32,
    w: f32,
) {
    let body = UiRect::new(x + 18.0, y + 60.0, w - 36.0, 158.0);
    list.register_component(ComponentId::DashboardTabBody, "top_dashboard", body, false);
    list.push(PaintCommand::RoundedRect {
        rect: body,
        radius: 18.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    let (title, source) = model
        .media
        .current_track()
        .map_or(("No Active Track", "Idle"), |t| {
            (t.title.as_str(), t.source.as_str())
        });
    list.push(PaintCommand::GradientRect {
        rect: UiRect::new(body.x + 18.0, body.y + 22.0, 114.0, 114.0),
        radius: 16.0,
        squircle: true,
        start: scheme.info,
        end: scheme.tertiary,
        horizontal: false,
    });
    list.push(PaintCommand::Text {
        x: body.x + 150.0,
        y: body.y + 26.0,
        max_width: body.w - 170.0,
        size: 18.0,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: format!("Now Playing · {title}"),
    });
    list.push(PaintCommand::Text {
        x: body.x + 150.0,
        y: body.y + 56.0,
        max_width: body.w - 170.0,
        size: 13.0,
        font: FontRole::UiRegular,
        align: TextAlign::Left,
        color: scheme.success,
        text: format!(
            "{source} · {}",
            if model.media.playing {
                "Playing"
            } else {
                "Paused"
            }
        ),
    });
    list.push(PaintCommand::Text {
        x: body.x + 150.0,
        y: body.y + 90.0,
        max_width: body.w - 170.0,
        size: 12.0,
        font: FontRole::Mono,
        align: TextAlign::Left,
        color: scheme.on_surface_variant,
        text: format!(
            "Queue: {} tracks · Position {:.0}%",
            model.media.tracks.len(),
            model.media.progress * 100.0
        ),
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_dashboard_perf_tab(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    model: &ShellModel,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) {
    let body = UiRect::new(x + 18.0, y + 58.0, w - 36.0, h - 74.0);
    list.register_component(ComponentId::DashboardTabBody, "top_dashboard", body, false);

    let gap = 12.0_f32;
    let batt_w = 112.0_f32;
    let main_w = body.w - batt_w - gap;
    let top_h = ((body.h - gap) * 0.43).round();
    let bot_y = body.y + top_h + gap;
    let bot_h = body.h - top_h - gap;

    // 1. Top Row: HeroCard (CPU) + HeroCard (GPU) matching Caelestia `HeroCard.qml`
    let hero_w = (main_w - gap) * 0.5;
    let cpu_rect = UiRect::new(body.x, body.y, hero_w, top_h);
    let gpu_rect = UiRect::new(body.x + hero_w + gap, body.y, hero_w, top_h);

    draw_perf_hero_card(
        list,
        scheme,
        cpu_rect,
        IconKind::CpuChip,
        "CPU",
        &model.telemetry.cpu_name,
        model.telemetry.cpu_pct,
        model.telemetry.cpu_temp_c,
        scheme.primary,
        scheme.primary_container,
    );
    draw_perf_hero_card(
        list,
        scheme,
        gpu_rect,
        IconKind::Display,
        "GPU",
        &model.telemetry.gpu_name,
        model.telemetry.gpu_pct,
        model.telemetry.gpu_temp_c,
        scheme.secondary,
        scheme.secondary_container,
    );

    // 2. Bottom Row: StorageCard + NetworkCard + MemoryCard matching `Performance.qml`
    let card_w = (main_w - gap * 2.0) / 3.0;
    let storage_rect = UiRect::new(body.x, bot_y, card_w, bot_h);
    let network_rect = UiRect::new(body.x + card_w + gap, bot_y, card_w, bot_h);
    let memory_rect = UiRect::new(body.x + (card_w + gap) * 2.0, bot_y, card_w, bot_h);

    draw_perf_storage_card(list, scheme, model, storage_rect);
    draw_perf_network_card(list, scheme, model, network_rect);
    draw_perf_memory_card(list, scheme, model, memory_rect);

    // 3. Right Vertical Liquid BatteryTank matching `BatteryTank.qml`
    let batt_rect = UiRect::new(body.x + main_w + gap, body.y, batt_w, body.h);
    draw_perf_battery_tank(list, scheme, model, batt_rect);
}

#[allow(clippy::too_many_arguments)]
fn draw_perf_hero_card(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    card: UiRect,
    icon: IconKind,
    label: &str,
    sub_label: &str,
    usage_pct: u8,
    temp_c: u8,
    accent: Rgba,
    badge_fill: Rgba,
) {
    list.push(PaintCommand::RoundedRect {
        rect: card,
        radius: 20.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: Some((with_alpha(scheme.outline_variant, 0x55), 1.0)),
    });

    // Circular progress ring + inner icon
    let dial_x = card.x + 36.0;
    let dial_y = card.y + 34.0;
    let ring_r = 18.0_f32;
    list.push(PaintCommand::Arc {
        cx: dial_x,
        cy: dial_y,
        r: ring_r,
        start_deg: 0.0,
        sweep_deg: 360.0,
        stroke_width: 3.5,
        color: scheme.surface_container_highest,
    });
    let usage_frac = (f32::from(usage_pct) / 100.0).clamp(0.0, 1.0);
    if usage_frac > 0.01 {
        list.push(PaintCommand::Arc {
            cx: dial_x,
            cy: dial_y,
            r: ring_r,
            start_deg: -90.0,
            sweep_deg: 360.0 * usage_frac,
            stroke_width: 3.8,
            color: accent,
        });
    }
    list.push(PaintCommand::VectorIcon {
        kind: icon,
        rect: UiRect::new(dial_x - 8.5, dial_y - 8.5, 17.0, 17.0),
        color: accent,
    });

    // Title & chip sub-label
    list.push(PaintCommand::Text {
        x: card.x + 64.0,
        y: card.y + 15.0,
        max_width: card.w - 160.0,
        size: 14.5,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: accent,
        text: label.to_string(),
    });
    list.push(PaintCommand::Text {
        x: card.x + 64.0,
        y: card.y + 36.0,
        max_width: card.w - 160.0,
        size: 11.5,
        font: FontRole::UiRegular,
        align: TextAlign::Left,
        color: scheme.on_surface_variant,
        text: sub_label.to_string(),
    });

    // Bottom-right MaterialShape scalloped usage badge (Cookie4Sided / Sunny / SoftBurst)
    let bcx = card.x + card.w - 48.0;
    let bcy = card.y + card.h - 42.0;
    let lobes = if usage_pct >= 80 {
        12_u8
    } else if usage_pct >= 40 {
        8_u8
    } else {
        4_u8
    };
    list.push(PaintCommand::Text {
        x: bcx - 36.0,
        y: bcy - 44.0,
        max_width: 72.0,
        size: 11.0,
        font: FontRole::UiRegular,
        align: TextAlign::Center,
        color: scheme.on_surface_variant,
        text: "Usage".to_string(),
    });
    list.push(PaintCommand::ScallopedBadge {
        cx: bcx,
        cy: bcy,
        r: 29.0,
        lobes,
        depth: if lobes == 4 { 0.08 } else { 0.10 },
        fill: badge_fill,
        stroke: Some((with_alpha(accent, 0x66), 1.0)),
    });
    list.push(PaintCommand::Text {
        x: bcx - 28.0,
        y: bcy - 9.0,
        max_width: 56.0,
        size: 15.5,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: accent,
        text: format!("{usage_pct}%"),
    });

    // Bottom-left sensor temperature + progress bar
    let temp_color = if temp_c > 90 { scheme.error } else { accent };
    let temp_y = card.y + card.h - 44.0;
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Thermometer,
        rect: UiRect::new(card.x + 15.0, temp_y, 15.0, 15.0),
        color: temp_color,
    });
    list.push(PaintCommand::Text {
        x: card.x + 34.0,
        y: temp_y + 1.0,
        max_width: 90.0,
        size: 12.5,
        font: FontRole::Mono,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: format!("{temp_c}°C"),
    });
    let bar_w = (card.w - 116.0).max(80.0);
    let bar_y = card.y + card.h - 21.0;
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(card.x + 16.0, bar_y, bar_w, 6.0),
        radius: 3.0,
        squircle: false,
        fill: Some(scheme.surface_container_highest),
        stroke: None,
    });
    let temp_frac = (f32::from(temp_c) / 100.0).clamp(0.05, 1.0);
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(card.x + 16.0, bar_y, bar_w * temp_frac, 6.0),
        radius: 3.0,
        squircle: false,
        fill: Some(temp_color),
        stroke: None,
    });
}

fn draw_perf_storage_card(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    model: &ShellModel,
    card: UiRect,
) {
    list.push(PaintCommand::RoundedRect {
        rect: card,
        radius: 20.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: Some((with_alpha(scheme.outline_variant, 0x55), 1.0)),
    });

    let gcx = card.x + 52.0;
    let gcy = card.y + 62.0;
    let gr = 34.0_f32;
    list.push(PaintCommand::Arc {
        cx: gcx,
        cy: gcy,
        r: gr,
        start_deg: 135.0,
        sweep_deg: 270.0,
        stroke_width: 5.5,
        color: scheme.surface_container_highest,
    });
    let frac = (f32::from(model.telemetry.storage_pct) / 100.0).clamp(0.0, 1.0);
    if frac > 0.01 {
        list.push(PaintCommand::Arc {
            cx: gcx,
            cy: gcy,
            r: gr,
            start_deg: 135.0,
            sweep_deg: 270.0 * frac,
            stroke_width: 5.5,
            color: scheme.secondary,
        });
    }
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::HardDrive,
        rect: UiRect::new(gcx - 7.0, gcy - 22.0, 14.0, 14.0),
        color: scheme.secondary,
    });
    list.push(PaintCommand::Text {
        x: gcx - 28.0,
        y: gcy - 5.0,
        max_width: 56.0,
        size: 13.5,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: scheme.secondary,
        text: format!("{}%", model.telemetry.storage_pct),
    });
    list.push(PaintCommand::Text {
        x: gcx - 28.0,
        y: gcy + 13.0,
        max_width: 56.0,
        size: 10.5,
        font: FontRole::UiRegular,
        align: TextAlign::Center,
        color: scheme.on_surface_variant,
        text: "Used".to_string(),
    });

    list.push(PaintCommand::Text {
        x: card.x + 98.0,
        y: card.y + 38.0,
        max_width: card.w - 110.0,
        size: 13.5,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: "Storage".to_string(),
    });
    list.push(PaintCommand::Text {
        x: card.x + 98.0,
        y: card.y + 60.0,
        max_width: card.w - 110.0,
        size: 11.5,
        font: FontRole::Mono,
        align: TextAlign::Left,
        color: scheme.secondary,
        text: format!(
            "{}/{} GiB",
            model.telemetry.storage_used_gib, model.telemetry.storage_total_gib
        ),
    });

    let pill = UiRect::new(card.x + 14.0, card.y + card.h - 42.0, card.w - 28.0, 28.0);
    list.push(PaintCommand::RoundedRect {
        rect: pill,
        radius: 14.0,
        squircle: false,
        fill: Some(scheme.secondary_container),
        stroke: Some((with_alpha(scheme.secondary, 0x44), 1.0)),
    });
    list.push(PaintCommand::Text {
        x: pill.x + 10.0,
        y: pill.y + 6.5,
        max_width: pill.w - 34.0,
        size: 11.5,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: scheme.on_secondary_container,
        text: model.telemetry.storage_mount.clone(),
    });
    let chev_x = pill.x + pill.w - 22.0;
    let chev_y = pill.y + 12.0;
    list.push(PaintCommand::Line {
        x1: chev_x,
        y1: chev_y,
        x2: chev_x + 4.0,
        y2: chev_y + 4.5,
        color: scheme.on_secondary_container,
        width: 1.6,
    });
    list.push(PaintCommand::Line {
        x1: chev_x + 4.0,
        y1: chev_y + 4.5,
        x2: chev_x + 8.0,
        y2: chev_y,
        color: scheme.on_secondary_container,
        width: 1.6,
    });
}

fn draw_perf_network_card(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    model: &ShellModel,
    card: UiRect,
) {
    list.push(PaintCommand::RoundedRect {
        rect: card,
        radius: 20.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: Some((with_alpha(scheme.outline_variant, 0x55), 1.0)),
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::SwapVert,
        rect: UiRect::new(card.x + 14.0, card.y + 14.0, 16.0, 16.0),
        color: scheme.primary,
    });
    list.push(PaintCommand::Text {
        x: card.x + 36.0,
        y: card.y + 13.5,
        max_width: card.w - 50.0,
        size: 13.5,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: "Network".to_string(),
    });

    let plot = UiRect::new(
        card.x + 14.0,
        card.y + 38.0,
        card.w - 28.0,
        (card.h - 108.0).max(36.0),
    );
    list.push(PaintCommand::RoundedRect {
        rect: plot,
        radius: 10.0,
        squircle: false,
        fill: Some(scheme.surface_container_low),
        stroke: Some((with_alpha(scheme.outline_variant, 0x44), 1.0)),
    });
    list.push(PaintCommand::Sparkline {
        rect: UiRect::new(plot.x + 4.0, plot.y + 4.0, plot.w - 8.0, plot.h - 8.0),
        values: model.telemetry.net_down_history.clone(),
        stroke_color: scheme.tertiary,
        fill_color: with_alpha(scheme.tertiary, 0x3A),
        stroke_width: 2.0,
    });
    list.push(PaintCommand::Sparkline {
        rect: UiRect::new(plot.x + 4.0, plot.y + 4.0, plot.w - 8.0, plot.h - 8.0),
        values: model.telemetry.net_up_history.clone(),
        stroke_color: scheme.secondary,
        fill_color: with_alpha(scheme.secondary, 0x26),
        stroke_width: 1.8,
    });

    let stats = [
        (
            "Down",
            model.telemetry.net_down_label.as_str(),
            scheme.tertiary,
        ),
        (
            "Up",
            model.telemetry.net_up_label.as_str(),
            scheme.secondary,
        ),
        (
            "Total",
            model.telemetry.net_total_label.as_str(),
            scheme.on_surface_variant,
        ),
    ];
    let base_y = card.y + card.h - 60.0;
    for (i, (label, val, col)) in stats.iter().enumerate() {
        let ry = base_y + (i as f32) * 18.0;
        list.push(PaintCommand::Text {
            x: card.x + 14.0,
            y: ry,
            max_width: 72.0,
            size: 11.0,
            font: FontRole::UiRegular,
            align: TextAlign::Left,
            color: scheme.on_surface_variant,
            text: (*label).to_string(),
        });
        list.push(PaintCommand::Text {
            x: card.x + 70.0,
            y: ry,
            max_width: card.w - 84.0,
            size: 11.0,
            font: FontRole::Mono,
            align: TextAlign::Right,
            color: *col,
            text: (*val).to_string(),
        });
    }
}

fn draw_perf_memory_card(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    model: &ShellModel,
    card: UiRect,
) {
    list.push(PaintCommand::RoundedRect {
        rect: card,
        radius: 20.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: Some((with_alpha(scheme.outline_variant, 0x55), 1.0)),
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::MemoryRam,
        rect: UiRect::new(card.x + 14.0, card.y + 14.0, 16.0, 16.0),
        color: scheme.tertiary,
    });
    list.push(PaintCommand::Text {
        x: card.x + 36.0,
        y: card.y + 13.5,
        max_width: card.w - 50.0,
        size: 13.5,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: "Memory".to_string(),
    });

    let gcx = card.x + card.w * 0.5;
    let gcy = card.y + card.h * 0.54;
    let gr = (card.h * 0.22).clamp(28.0, 38.0);
    list.push(PaintCommand::Arc {
        cx: gcx,
        cy: gcy,
        r: gr,
        start_deg: 135.0,
        sweep_deg: 270.0,
        stroke_width: 6.0,
        color: scheme.surface_container_highest,
    });
    let frac = model.telemetry.ram_frac.clamp(0.0, 1.0);
    if frac > 0.01 {
        list.push(PaintCommand::Arc {
            cx: gcx,
            cy: gcy,
            r: gr,
            start_deg: 135.0,
            sweep_deg: 270.0 * frac,
            stroke_width: 6.0,
            color: scheme.tertiary,
        });
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mem_pct = (frac * 100.0).round() as u8;
    list.push(PaintCommand::Text {
        x: gcx - 32.0,
        y: gcy - 10.0,
        max_width: 64.0,
        size: 14.5,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: scheme.tertiary,
        text: format!("{mem_pct}%"),
    });
    list.push(PaintCommand::Text {
        x: gcx - 32.0,
        y: gcy + 10.0,
        max_width: 64.0,
        size: 10.5,
        font: FontRole::UiRegular,
        align: TextAlign::Center,
        color: scheme.on_surface_variant,
        text: "Used".to_string(),
    });
    list.push(PaintCommand::Text {
        x: card.x + 12.0,
        y: card.y + card.h - 26.0,
        max_width: card.w - 24.0,
        size: 11.5,
        font: FontRole::Mono,
        align: TextAlign::Center,
        color: scheme.on_surface,
        text: format!(
            "{:.1} / {:.0} GiB",
            model.telemetry.ram_used_gib, model.telemetry.ram_total_gib
        ),
    });
}

fn draw_perf_battery_tank(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    model: &ShellModel,
    tank: UiRect,
) {
    list.push(PaintCommand::RoundedRect {
        rect: tank,
        radius: 20.0,
        squircle: true,
        fill: Some(scheme.surface_container_high),
        stroke: Some((with_alpha(scheme.outline_variant, 0x66), 1.0)),
    });

    let frac = (f32::from(model.telemetry.battery_pct) / 100.0).clamp(0.0, 1.0);
    let fill_h = (tank.h * frac).clamp(0.0, tank.h);
    let liquid_top = tank.y + tank.h - fill_h;
    if fill_h > 4.0 {
        list.push(PaintCommand::GradientRect {
            rect: UiRect::new(tank.x, liquid_top, tank.w, fill_h),
            radius: 18.0,
            squircle: true,
            start: scheme.secondary,
            end: scheme.primary,
            horizontal: false,
        });
    }

    let header_on_fill = liquid_top < tank.y + 52.0;
    let hdr_icon_col = if header_on_fill {
        scheme.on_primary
    } else {
        scheme.primary
    };
    let hdr_text_col = if header_on_fill {
        scheme.on_primary
    } else {
        scheme.on_surface
    };

    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Battery,
        rect: UiRect::new(tank.x + 14.0, tank.y + 14.0, 20.0, 20.0),
        color: hdr_icon_col,
    });
    list.push(PaintCommand::Text {
        x: tank.x + 14.0,
        y: tank.y + 38.0,
        max_width: tank.w - 28.0,
        size: 13.0,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: hdr_text_col,
        text: "Battery".to_string(),
    });

    let footer_on_fill = fill_h >= 54.0;
    let sub_col = if footer_on_fill {
        scheme.on_primary
    } else {
        scheme.on_surface_variant
    };
    let pct_col = if footer_on_fill {
        scheme.on_primary
    } else {
        scheme.primary
    };

    list.push(PaintCommand::Text {
        x: tank.x + 10.0,
        y: tank.y + tank.h - 54.0,
        max_width: tank.w - 22.0,
        size: 11.5,
        font: FontRole::UiBold,
        align: TextAlign::Right,
        color: sub_col,
        text: model.telemetry.battery_status.clone(),
    });
    if model.telemetry.battery_charging {
        list.push(PaintCommand::VectorIcon {
            kind: IconKind::Bolt,
            rect: UiRect::new(tank.x + 14.0, tank.y + tank.h - 32.0, 18.0, 18.0),
            color: pct_col,
        });
    }
    list.push(PaintCommand::Text {
        x: tank.x + 32.0,
        y: tank.y + tank.h - 35.0,
        max_width: tank.w - 44.0,
        size: 21.0,
        font: FontRole::UiBold,
        align: TextAlign::Right,
        color: pct_col,
        text: format!("{}%", model.telemetry.battery_pct),
    });
}

#[allow(clippy::too_many_arguments)]
fn draw_dashboard_weather_tab(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    model: &ShellModel,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) {
    let body = UiRect::new(x + 18.0, y + 58.0, w - 36.0, h - 74.0);
    list.register_component(ComponentId::DashboardTabBody, "top_dashboard", body, false);

    let weather = &model.weather;
    let compact = body.h < 336.0;
    let hero_h = if compact { 82.0_f32 } else { 96.0_f32 };
    let det_h = 54.0_f32;

    // 1. Header row: City & Date (left) + Sunrise & Sunset (right)
    list.push(PaintCommand::Text {
        x: body.x + 6.0,
        y: body.y,
        max_width: body.w * 0.52,
        size: 20.0,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: weather.city.clone(),
    });
    list.push(PaintCommand::Text {
        x: body.x + 6.0,
        y: body.y + 25.0,
        max_width: body.w * 0.52,
        size: 11.5,
        font: FontRole::UiRegular,
        align: TextAlign::Left,
        color: scheme.on_surface_variant,
        text: weather.date_full.clone(),
    });

    let stats_right = [
        (
            body.x + body.w - 208.0,
            IconKind::Sunrise,
            "Sunrise",
            weather.sunrise.as_str(),
            scheme.warning,
        ),
        (
            body.x + body.w - 102.0,
            IconKind::MoonStars,
            "Sunset",
            weather.sunset.as_str(),
            scheme.tertiary,
        ),
    ];
    for (sx, icon, lbl, val, col) in stats_right {
        list.push(PaintCommand::VectorIcon {
            kind: icon,
            rect: UiRect::new(sx, body.y + 6.0, 22.0, 22.0),
            color: col,
        });
        list.push(PaintCommand::Text {
            x: sx + 28.0,
            y: body.y + 3.0,
            max_width: 70.0,
            size: 10.5,
            font: FontRole::UiRegular,
            align: TextAlign::Left,
            color: scheme.on_surface_variant,
            text: lbl.to_string(),
        });
        list.push(PaintCommand::Text {
            x: sx + 28.0,
            y: body.y + 18.0,
            max_width: 70.0,
            size: 12.5,
            font: FontRole::Mono,
            align: TextAlign::Left,
            color: scheme.on_surface,
            text: val.to_string(),
        });
    }

    // 2. Hero current temperature pill
    let hero = UiRect::new(body.x, body.y + 46.0, body.w, hero_h);
    list.push(PaintCommand::GradientRect {
        rect: hero,
        radius: 28.0,
        squircle: true,
        start: scheme.surface_container,
        end: scheme.surface_container_high,
        horizontal: true,
    });
    list.push(PaintCommand::RoundedRect {
        rect: hero,
        radius: 28.0,
        squircle: true,
        fill: None,
        stroke: Some((with_alpha(scheme.outline_variant, 0x55), 1.0)),
    });
    let center_x = hero.x + hero.w * 0.5;
    list.push(PaintCommand::VectorIcon {
        kind: weather.icon,
        rect: UiRect::new(center_x - 104.0, hero.y + (hero.h - 46.0) * 0.5, 46.0, 46.0),
        color: scheme.secondary,
    });
    list.push(PaintCommand::Text {
        x: center_x - 42.0,
        y: hero.y + (hero.h - 58.0) * 0.5,
        max_width: 150.0,
        size: 36.0,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.primary,
        text: format!("{}°C", weather.temp_c),
    });
    list.push(PaintCommand::Text {
        x: center_x - 40.0,
        y: hero.y + (hero.h - 58.0) * 0.5 + 42.0,
        max_width: 190.0,
        size: 12.5,
        font: FontRole::UiRegular,
        align: TextAlign::Left,
        color: scheme.on_surface_variant,
        text: weather.description.clone(),
    });

    // 3. Three Detail Cards (Humidity, Feels like, Wind)
    let det_y = hero.y + hero.h + 10.0;
    let det_gap = 12.0_f32;
    let det_w = (body.w - det_gap * 2.0) / 3.0;
    let humidity_str = format!("{}%", weather.humidity_pct);
    let feels_str = format!("{}°C", weather.feels_like_c);
    let wind_str = format!("{} km/h", weather.wind_kmh);
    let details = [
        (
            IconKind::WaterDrop,
            "Humidity",
            humidity_str.as_str(),
            scheme.secondary,
        ),
        (
            IconKind::Thermometer,
            "Feels like",
            feels_str.as_str(),
            scheme.primary,
        ),
        (IconKind::Wind, "Wind", wind_str.as_str(), scheme.tertiary),
    ];
    for (i, (icon, label, val, col)) in details.iter().enumerate() {
        let dx = body.x + (i as f32) * (det_w + det_gap);
        let dcard = UiRect::new(dx, det_y, det_w, det_h);
        list.push(PaintCommand::RoundedRect {
            rect: dcard,
            radius: 16.0,
            squircle: true,
            fill: Some(scheme.surface_container),
            stroke: Some((with_alpha(scheme.outline_variant, 0x44), 1.0)),
        });
        let group_x = dcard.x + (dcard.w - 102.0) * 0.5;
        list.push(PaintCommand::VectorIcon {
            kind: *icon,
            rect: UiRect::new(group_x, dcard.y + 15.0, 22.0, 22.0),
            color: *col,
        });
        list.push(PaintCommand::Text {
            x: group_x + 32.0,
            y: dcard.y + 10.0,
            max_width: 78.0,
            size: 11.0,
            font: FontRole::UiRegular,
            align: TextAlign::Left,
            color: scheme.on_surface_variant,
            text: (*label).to_string(),
        });
        list.push(PaintCommand::Text {
            x: group_x + 32.0,
            y: dcard.y + 27.0,
            max_width: 78.0,
            size: 13.5,
            font: FontRole::UiBold,
            align: TextAlign::Left,
            color: scheme.on_surface,
            text: (*val).to_string(),
        });
    }

    // 4. 7-day forecast strip
    let fc_title_y = det_y + det_h + 10.0;
    list.push(PaintCommand::Text {
        x: body.x + 6.0,
        y: fc_title_y,
        max_width: 220.0,
        size: 12.5,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: "7-day forecast".to_string(),
    });

    let fc_y = fc_title_y + 22.0;
    let fc_h = (body.y + body.h - fc_y).max(74.0);
    let fc_gap = 10.0_f32;
    let fc_count = weather.forecast.len().max(1);
    let fc_w = (body.w - fc_gap * ((fc_count - 1) as f32)) / (fc_count as f32);

    for (i, day) in weather.forecast.iter().enumerate() {
        let fx = body.x + (i as f32) * (fc_w + fc_gap);
        let fcard = UiRect::new(fx, fc_y, fc_w, fc_h);
        list.push(PaintCommand::RoundedRect {
            rect: fcard,
            radius: 16.0,
            squircle: true,
            fill: Some(scheme.surface_container),
            stroke: Some((
                if i == 0 {
                    with_alpha(scheme.primary, 0x88)
                } else {
                    with_alpha(scheme.outline_variant, 0x44)
                },
                1.0,
            )),
        });
        list.push(PaintCommand::Text {
            x: fcard.x + 4.0,
            y: fcard.y + 8.0,
            max_width: fcard.w - 8.0,
            size: 12.5,
            font: FontRole::UiBold,
            align: TextAlign::Center,
            color: scheme.primary,
            text: day.day.clone(),
        });
        list.push(PaintCommand::Text {
            x: fcard.x + 4.0,
            y: fcard.y + 25.0,
            max_width: fcard.w - 8.0,
            size: 10.5,
            font: FontRole::UiRegular,
            align: TextAlign::Center,
            color: scheme.on_surface_variant,
            text: day.date.clone(),
        });
        let icon_col = match day.icon {
            IconKind::Sun | IconKind::PartlyCloudy => scheme.warning,
            IconKind::Rain => scheme.info,
            IconKind::Cloud => scheme.secondary,
            _ => scheme.primary,
        };
        let icon_y = fcard.y + (fcard.h * 0.5) - 9.0;
        list.push(PaintCommand::VectorIcon {
            kind: day.icon,
            rect: UiRect::new(fcard.x + fcard.w * 0.5 - 12.0, icon_y, 24.0, 24.0),
            color: icon_col,
        });
        list.push(PaintCommand::Text {
            x: fcard.x + 4.0,
            y: fcard.y + fcard.h - 22.0,
            max_width: fcard.w - 8.0,
            size: 11.5,
            font: FontRole::UiBold,
            align: TextAlign::Center,
            color: scheme.tertiary,
            text: format!("{}° / {}°", day.min_c, day.max_c),
        });
    }
}

fn draw_right_osd(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    model: &ShellModel,
    wf: f32,
    hf: f32,
    frame_pad: f32,
    utilities_top_y: Option<f32>,
) {
    let w = 54.0_f32;
    let h = 210.0_f32;
    let x = wf - frame_pad - w - 12.0;
    let preferred_y = (hf - h) * 0.44;
    let y = match utilities_top_y {
        Some(uy) => preferred_y.min((uy - 12.0 - h).max(frame_pad)),
        None => preferred_y.max(frame_pad),
    };
    let rect = UiRect::new(x, y, w, h);
    list.register_panel("osd", rect);
    list.register_component(ComponentId::OsdVolumePill, "osd", rect, true);

    list.push(PaintCommand::DropShadow {
        rect,
        radius: 26.0,
        spread: 14.0,
        alpha: 0x85,
    });
    list.push(PaintCommand::RoundedRect {
        rect,
        radius: 26.0,
        squircle: false,
        fill: Some(with_alpha(scheme.surface_container_low, 0xEE)),
        stroke: Some((with_alpha(scheme.outline_variant, 0x99), 1.0)),
    });
    list.push(PaintCommand::VectorIcon {
        kind: if model.audio_muted {
            IconKind::VolumeMuted
        } else {
            IconKind::Volume
        },
        rect: UiRect::new(x + 17.0, y + 16.0, 20.0, 20.0),
        color: if model.audio_muted {
            scheme.error
        } else {
            scheme.secondary
        },
    });
    let track = UiRect::new(x + 21.0, y + 48.0, 12.0, 118.0);
    list.push(PaintCommand::RoundedRect {
        rect: track,
        radius: 6.0,
        squircle: false,
        fill: Some(scheme.surface_container_highest),
        stroke: None,
    });
    let frac = if model.audio_muted {
        0.0
    } else {
        (f32::from(model.volume_percent) / 100.0).clamp(0.0, 1.0)
    };
    let fill_h = track.h * frac;
    if fill_h > 1.0 {
        list.push(PaintCommand::GradientRect {
            rect: UiRect::new(track.x, track.y + track.h - fill_h, track.w, fill_h),
            radius: 6.0,
            squircle: false,
            start: scheme.secondary,
            end: scheme.primary,
            horizontal: false,
        });
    }
    list.push(PaintCommand::Text {
        x,
        y: y + h - 30.0,
        max_width: w,
        size: 12.5,
        font: FontRole::Mono,
        align: TextAlign::Center,
        color: if model.audio_muted {
            scheme.error
        } else {
            scheme.on_surface
        },
        text: if model.audio_muted {
            "0".to_string()
        } else {
            model.volume_percent.to_string()
        },
    });
}

fn draw_bottom_right_utilities(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    shell_cfg: &ShellConfig,
    model: &ShellModel,
    wf: f32,
    hf: f32,
    frame_pad: f32,
) -> UiRect {
    let w = 392.0_f32;
    let h = 340.0_f32;
    let x = wf - frame_pad - w - 12.0;
    let y = hf - frame_pad - h;
    let rect = UiRect::new(x, y, w, h);
    list.register_panel("quick_access_utilities", rect);

    list.push(PaintCommand::DropShadow {
        rect,
        radius: 24.0,
        spread: 20.0,
        alpha: 0x95,
    });
    list.push(PaintCommand::RoundedRect {
        rect,
        radius: 24.0,
        squircle: true,
        fill: Some(with_alpha(scheme.surface_container_low, 0xEE)),
        stroke: Some((with_alpha(scheme.outline_variant, 0x99), 1.0)),
    });
    list.push(PaintCommand::SpecularRim {
        rect,
        radius: 24.0,
        color: Rgba::new(0xFF, 0xFF, 0xFF, 0x22),
    });

    // Audio Card
    let audio_card = UiRect::new(x + 14.0, y + 14.0, w - 28.0, 98.0);
    list.push(PaintCommand::RoundedRect {
        rect: audio_card,
        radius: 18.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    let mute_btn = UiRect::new(audio_card.x + 12.0, audio_card.y + 10.0, 24.0, 24.0);
    list.push(PaintCommand::VectorIcon {
        kind: if model.audio_muted {
            IconKind::VolumeMuted
        } else {
            IconKind::Volume
        },
        rect: UiRect::new(mute_btn.x + 3.0, mute_btn.y + 3.0, 18.0, 18.0),
        color: if model.audio_muted {
            scheme.error
        } else {
            scheme.secondary
        },
    });
    list.register_component(
        ComponentId::AudioMuteToggle,
        "quick_access_utilities",
        mute_btn,
        true,
    );

    list.push(PaintCommand::Text {
        x: audio_card.x + 42.0,
        y: audio_card.y + 13.0,
        max_width: audio_card.w - 114.0,
        size: 13.5,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: "Audio  ·  Speakers (WASAPI)".to_string(),
    });
    list.push(PaintCommand::Text {
        x: audio_card.x + 14.0,
        y: audio_card.y + 13.0,
        max_width: audio_card.w - 28.0,
        size: 13.0,
        font: FontRole::Mono,
        align: TextAlign::Right,
        color: if model.audio_muted {
            scheme.error
        } else {
            scheme.secondary
        },
        text: if model.audio_muted {
            "Muted".to_string()
        } else {
            format!("{}%", model.volume_percent)
        },
    });
    let slider_w = audio_card.w - 28.0;
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(audio_card.x + 14.0, audio_card.y + 43.0, slider_w, 10.0),
        radius: 5.0,
        squircle: false,
        fill: Some(scheme.surface_container_highest),
        stroke: None,
    });
    let vol_frac = if model.audio_muted {
        0.0
    } else {
        (f32::from(model.volume_percent) / 100.0).clamp(0.0, 1.0)
    };
    if vol_frac > 0.01 {
        list.push(PaintCommand::GradientRect {
            rect: UiRect::new(
                audio_card.x + 14.0,
                audio_card.y + 43.0,
                slider_w * vol_frac,
                10.0,
            ),
            radius: 5.0,
            squircle: false,
            start: scheme.primary,
            end: scheme.secondary,
            horizontal: true,
        });
    }
    list.register_component(
        ComponentId::AudioVolumeSlider,
        "quick_access_utilities",
        UiRect::new(audio_card.x + 14.0, audio_card.y + 37.0, slider_w, 22.0),
        true,
    );

    let mic_row = UiRect::new(
        audio_card.x + 12.0,
        audio_card.y + 61.0,
        audio_card.w - 24.0,
        28.0,
    );
    list.push(PaintCommand::Text {
        x: audio_card.x + 14.0,
        y: audio_card.y + 66.0,
        max_width: audio_card.w - 28.0,
        size: 12.0,
        font: FontRole::UiRegular,
        align: TextAlign::Left,
        color: if model.mic_muted {
            scheme.error
        } else {
            scheme.on_surface_variant
        },
        text: if model.mic_muted {
            "Mic: Array Microphone  (Muted)".to_string()
        } else {
            "Mic: Array Microphone  (Active)".to_string()
        },
    });
    list.register_component(
        ComponentId::MicStatusRow,
        "quick_access_utilities",
        mic_row,
        true,
    );

    // Quick Toggles Card — restrained visual hierarchy (no 6-tile solid flood)
    let toggles_card = UiRect::new(x + 14.0, y + 124.0, w - 28.0, 202.0);
    list.push(PaintCommand::RoundedRect {
        rect: toggles_card,
        radius: 18.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    list.push(PaintCommand::Text {
        x: toggles_card.x + 14.0,
        y: toggles_card.y + 14.0,
        max_width: toggles_card.w - 28.0,
        size: 13.5,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: "Quick toggles".to_string(),
    });

    let toggles = build_toggle_visuals(shell_cfg, scheme, model);
    let cols = 4_usize;
    let gap = 10.0_f32;
    let cell_w = (toggles_card.w - 28.0 - gap * 3.0) / (cols as f32);
    let cell_h = 64.0_f32;

    for (idx, item) in toggles.iter().take(8).enumerate() {
        let row = idx / cols;
        let col = idx % cols;
        let bx = toggles_card.x + 14.0 + (col as f32) * (cell_w + gap);
        let by = toggles_card.y + 44.0 + (row as f32) * (cell_h + gap);
        let btn = UiRect::new(bx, by, cell_w, cell_h);

        list.push(PaintCommand::RoundedRect {
            rect: btn,
            radius: 16.0,
            squircle: true,
            fill: Some(item.bg),
            stroke: item.border.map(|c| (c, 1.0)),
        });
        list.push(PaintCommand::VectorIcon {
            kind: item.icon,
            rect: UiRect::new(bx + cell_w * 0.5 - 10.0, by + 11.0, 20.0, 20.0),
            color: item.fg,
        });
        list.push(PaintCommand::Text {
            x: bx + 2.0,
            y: by + 39.0,
            max_width: cell_w - 4.0,
            size: 11.5,
            font: if item.bold {
                FontRole::UiBold
            } else {
                FontRole::UiRegular
            },
            align: TextAlign::Center,
            color: item.fg,
            text: item.label.to_string(),
        });
        list.register_component(
            ComponentId::QuickToggle(item.id),
            "quick_access_utilities",
            btn,
            true,
        );
    }

    rect
}

struct ToggleVisual {
    id: QuickToggleId,
    icon: IconKind,
    label: &'static str,
    bg: Rgba,
    fg: Rgba,
    border: Option<Rgba>,
    bold: bool,
}

fn build_toggle_visuals(
    shell_cfg: &ShellConfig,
    scheme: &CaelestiaScheme,
    model: &ShellModel,
) -> Vec<ToggleVisual> {
    shell_cfg
        .quick_toggles
        .iter()
        .filter(|t| t.enabled)
        .map(|t| {
            let active = model.active_toggles.contains(&t.id);
            match t.id {
                QuickToggleId::Wifi => ToggleVisual {
                    id: t.id,
                    icon: IconKind::Wifi,
                    label: "Wi-Fi",
                    bg: if active {
                        with_alpha(scheme.success, 0x26)
                    } else {
                        scheme.surface_container_high
                    },
                    fg: if active {
                        scheme.success
                    } else {
                        scheme.on_surface_variant
                    },
                    border: active.then(|| with_alpha(scheme.success, 0x66)),
                    bold: active,
                },
                QuickToggleId::Bluetooth => ToggleVisual {
                    id: t.id,
                    icon: IconKind::Bluetooth,
                    label: "BT",
                    bg: if active {
                        with_alpha(scheme.info, 0x26)
                    } else {
                        scheme.surface_container_high
                    },
                    fg: if active {
                        scheme.info
                    } else {
                        scheme.on_surface_variant
                    },
                    border: active.then(|| with_alpha(scheme.info, 0x66)),
                    bold: active,
                },
                QuickToggleId::Display => ToggleVisual {
                    id: t.id,
                    icon: IconKind::Display,
                    label: "Display",
                    bg: if active {
                        with_alpha(scheme.secondary, 0x26)
                    } else {
                        scheme.surface_container_high
                    },
                    fg: if active {
                        scheme.secondary
                    } else {
                        scheme.on_surface
                    },
                    border: active.then(|| with_alpha(scheme.secondary, 0x66)),
                    bold: active,
                },
                QuickToggleId::Rog => ToggleVisual {
                    id: t.id,
                    icon: IconKind::Rog,
                    label: "ROG",
                    bg: if active {
                        with_alpha(scheme.warning, 0x24)
                    } else {
                        scheme.surface_container_high
                    },
                    fg: if active {
                        scheme.warning
                    } else {
                        scheme.on_surface_variant
                    },
                    border: active.then(|| with_alpha(scheme.warning, 0x66)),
                    bold: active,
                },
                QuickToggleId::Mic => ToggleVisual {
                    id: t.id,
                    icon: IconKind::Mic,
                    label: "Mic",
                    bg: if active {
                        with_alpha(scheme.error, 0x26)
                    } else {
                        scheme.surface_container_high
                    },
                    fg: if active {
                        scheme.error
                    } else {
                        scheme.on_surface
                    },
                    border: active.then(|| with_alpha(scheme.error, 0x66)),
                    bold: active,
                },
                QuickToggleId::Settings => ToggleVisual {
                    id: t.id,
                    icon: IconKind::Settings,
                    label: "Nexus",
                    bg: if active {
                        scheme.primary_container
                    } else {
                        scheme.surface_container_high
                    },
                    fg: if active {
                        scheme.on_primary_container
                    } else {
                        scheme.on_surface_variant
                    },
                    border: active.then(|| with_alpha(scheme.primary, 0x66)),
                    bold: active,
                },
                // One focal primary mode tile stands out cleanly when active
                QuickToggleId::GameMode => ToggleVisual {
                    id: t.id,
                    icon: IconKind::GameMode,
                    label: "Game",
                    bg: if active {
                        scheme.primary
                    } else {
                        scheme.surface_container_high
                    },
                    fg: if active {
                        scheme.on_primary
                    } else {
                        scheme.on_surface_variant
                    },
                    border: None,
                    bold: active,
                },
                QuickToggleId::Dnd => ToggleVisual {
                    id: t.id,
                    icon: IconKind::Dnd,
                    label: "DND",
                    bg: if active {
                        with_alpha(scheme.tertiary, 0x26)
                    } else {
                        scheme.surface_container_high
                    },
                    fg: if active {
                        scheme.tertiary
                    } else {
                        scheme.on_surface_variant
                    },
                    border: active.then(|| with_alpha(scheme.tertiary, 0x66)),
                    bold: active,
                },
                QuickToggleId::Vpn => ToggleVisual {
                    id: t.id,
                    icon: IconKind::TrayShield,
                    label: "VPN",
                    bg: if active {
                        with_alpha(scheme.secondary, 0x26)
                    } else {
                        scheme.surface_container_high
                    },
                    fg: if active {
                        scheme.secondary
                    } else {
                        scheme.on_surface_variant
                    },
                    border: active.then(|| with_alpha(scheme.secondary, 0x66)),
                    bold: active,
                },
            }
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn draw_bottom_launcher(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    shell_cfg: &ShellConfig,
    model: &ShellModel,
    work_x: f32,
    work_w: f32,
    hf: f32,
    frame_pad: f32,
    utilities_left_x: Option<f32>,
) {
    let w = 540.0_f32;
    let h = 326.0_f32;
    let centered_x = work_x + (work_w - w) * 0.5;
    let x = match utilities_left_x {
        Some(ux) if centered_x + w > ux - 12.0 => (ux - 12.0 - w).max(work_x + 12.0),
        _ => centered_x,
    };
    let y = hf - frame_pad - h;
    let rect = UiRect::new(x, y, w, h);
    list.register_panel("launcher", rect);

    list.push(PaintCommand::DropShadow {
        rect,
        radius: 24.0,
        spread: 20.0,
        alpha: 0x95,
    });
    list.push(PaintCommand::RoundedRect {
        rect,
        radius: 24.0,
        squircle: true,
        fill: Some(with_alpha(scheme.surface_container_low, 0xEE)),
        stroke: Some((with_alpha(scheme.outline_variant, 0x99), 1.0)),
    });
    list.push(PaintCommand::SpecularRim {
        rect,
        radius: 24.0,
        color: Rgba::new(0xFF, 0xFF, 0xFF, 0x22),
    });

    // Search Input Pill
    let search = UiRect::new(x + 16.0, y + 16.0, w - 32.0, 44.0);
    list.push(PaintCommand::RoundedRect {
        rect: search,
        radius: 22.0,
        squircle: false,
        fill: Some(scheme.surface_container_high),
        stroke: Some((with_alpha(scheme.primary, 0x88), 1.0)),
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Search,
        rect: UiRect::new(search.x + 14.0, search.y + 12.0, 20.0, 20.0),
        color: scheme.primary,
    });
    list.push(PaintCommand::Text {
        x: search.x + 44.0,
        y: search.y + 13.5,
        max_width: search.w - 160.0,
        size: 14.5,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: format!("{}|", model.launcher_query),
    });
    let filtered = model.filtered_launcher_apps(shell_cfg.launcher.fuzzy_apps);
    let count_text = if filtered.is_empty() {
        "No matching apps".to_string()
    } else if filtered.len() == 1 {
        "1 fuzzy match".to_string()
    } else {
        format!("{} fuzzy matches", filtered.len())
    };
    list.push(PaintCommand::Text {
        x: search.x + search.w - 140.0,
        y: search.y + 15.0,
        max_width: 122.0,
        size: 11.5,
        font: FontRole::Mono,
        align: TextAlign::Right,
        color: scheme.on_surface_variant,
        text: count_text,
    });
    list.register_component(ComponentId::LauncherSearchInput, "launcher", search, true);

    if filtered.is_empty() {
        list.push(PaintCommand::Text {
            x: x + 20.0,
            y: y + 150.0,
            max_width: w - 40.0,
            size: 14.0,
            font: FontRole::UiRegular,
            align: TextAlign::Center,
            color: scheme.on_surface_variant,
            text: "No matching applications".to_string(),
        });
        return;
    }

    for (i, app) in filtered.iter().take(4).enumerate() {
        let ry = y + 74.0 + (i as f32) * 58.0;
        let row = UiRect::new(x + 16.0, ry, w - 32.0, 50.0);
        let selected = i == model.launcher_selected;
        let badge_color = match app.badge {
            AppBadgeRole::Success => scheme.success,
            AppBadgeRole::Primary => scheme.primary,
            AppBadgeRole::Warning => scheme.warning,
            AppBadgeRole::Info => scheme.info,
        };
        list.push(PaintCommand::RoundedRect {
            rect: row,
            radius: 16.0,
            squircle: true,
            fill: Some(if selected {
                scheme.primary_container
            } else {
                scheme.surface_container
            }),
            stroke: if selected {
                Some((with_alpha(scheme.primary, 0x66), 1.0))
            } else {
                None
            },
        });
        list.push(PaintCommand::RoundedRect {
            rect: UiRect::new(row.x + 10.0, row.y + 9.0, 32.0, 32.0),
            radius: 10.0,
            squircle: true,
            fill: Some(with_alpha(badge_color, 0x26)),
            stroke: None,
        });
        list.push(PaintCommand::VectorIcon {
            kind: app.icon,
            rect: UiRect::new(row.x + 17.0, row.y + 16.0, 18.0, 18.0),
            color: badge_color,
        });
        list.push(PaintCommand::Text {
            x: row.x + 52.0,
            y: row.y + 8.5,
            max_width: row.w - 68.0,
            size: 13.5,
            font: FontRole::UiBold,
            align: TextAlign::Left,
            color: if selected {
                scheme.on_primary_container
            } else {
                scheme.on_surface
            },
            text: app.title.clone(),
        });
        list.push(PaintCommand::Text {
            x: row.x + 52.0,
            y: row.y + 27.5,
            max_width: row.w - 68.0,
            size: 11.5,
            font: FontRole::UiRegular,
            align: TextAlign::Left,
            color: if selected {
                scheme.secondary
            } else {
                scheme.on_surface_variant
            },
            text: app.subtitle.clone(),
        });
        list.register_component(ComponentId::LauncherResultRow(i), "launcher", row, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_and_clean_scenes_have_zero_panel_overlaps() -> Result<(), String> {
        let scheme = CaelestiaScheme::caelestia_twilight();
        let cfg = ShellConfig::caelestia_defaults();

        let full = build_scene(1920, 1080, SceneMode::FullOverview, &scheme, &cfg);
        validate_layout_bounds(&full)?;
        assert_eq!(full.panels.len(), 5);

        let clean = build_scene(1920, 1080, SceneMode::CleanDesktop, &scheme, &cfg);
        validate_layout_bounds(&clean)?;
        assert_eq!(clean.panels.len(), 1);
        Ok(())
    }
}
