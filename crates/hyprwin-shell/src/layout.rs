//! Caelestia UI layout builder applying multi-hue material hierarchy,
//! restrained quick-toggle focal cues, and UI-sans vs monospace pairing.

#![allow(clippy::cast_precision_loss, clippy::too_many_lines)]

use hyprwin_core::{
    DrawerTarget, DwindleTree, PhysicalRect, QuickToggleId, Rgba, ShellConfig, StatusIconId,
    WindowId,
};

use crate::paint::{FilletCorner, FontRole, IconKind, PaintCommand, PaintList, TextAlign, UiRect};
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
        rect: UiRect::new(ui.x + 20.0, ui.y + 16.0, 96.0, 24.0),
        radius: 12.0,
        squircle: false,
        fill: Some(scheme.surface_container),
        stroke: Some((with_alpha(scheme.outline_variant, 0x80), 1.0)),
    });
    list.push(PaintCommand::Text {
        x: ui.x + 20.0,
        y: ui.y + 21.0,
        max_width: 96.0,
        size: 11.5,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: scheme.primary,
        text: "kitty".to_string(),
    });

    let lines = [
        (scheme.success, "orneyfish@hyprwin  ~/Hyperland-for-Windows"),
        (scheme.on_surface, "$ hyprwin --check-config"),
        (
            scheme.success,
            "ok: BOE 0x0A69 (2560x1440 @ 240Hz), 9 curves",
        ),
        (
            scheme.on_surface_variant,
            "cpu: i9-12900H  |  gpu: RTX 3070 Ti Laptop",
        ),
        (
            scheme.secondary,
            "mem: 5.2 / 30.0 GiB  |  nvme: 571G / 1.9T (30%)",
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
        text: "NVIDIA RTX 3070 Ti Laptop  ·  Direct3D 11 + DirectComposition".to_string(),
    });
    list.push(PaintCommand::Text {
        x: ui.x + 24.0,
        y: ui.y + 54.0,
        max_width: ui.w - 48.0,
        size: 12.5,
        font: FontRole::Mono,
        align: TextAlign::Left,
        color: scheme.on_surface_variant,
        text: "BOE 0x0A69 2560x1440 @ 240 Hz  |  Winlogon\\Shell  |  ROG Balanced".to_string(),
    });
}

fn bezel_bg(scheme: &CaelestiaScheme) -> Rgba {
    with_alpha(scheme.surface, 0xFB)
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
    let bar_bg = bezel_bg(scheme);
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
        DashboardTab::Dash => (
            (work_w - 120.0).clamp(740.0, 860.0),
            if hf < 860.0 { 324.0 } else { 360.0 },
        ),
        DashboardTab::Media => (
            (work_w - 140.0).clamp(720.0, 840.0),
            if hf < 860.0 { 296.0 } else { 326.0 },
        ),
        DashboardTab::Performance => (
            (work_w - 100.0).clamp(780.0, 920.0),
            if hf < 860.0 { 378.0 } else { 456.0 },
        ),
        DashboardTab::Weather => (
            (work_w - 120.0).clamp(760.0, 880.0),
            if hf < 860.0 { 378.0 } else { 446.0 },
        ),
    };
    let x = work_x + (work_w - w) * 0.5;
    let y = 0.0_f32;
    let rect = UiRect::new(x, y, w, h);
    list.register_panel("top_dashboard", rect);

    let bg = bezel_bg(scheme);
    let radius = 22.0_f32;
    // Square top flush into top bezel + rounded bottom corners + inverted concave fillets
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(x, 0.0, w, (h - radius).max(frame_pad)),
        radius: 0.0,
        squircle: false,
        fill: Some(bg),
        stroke: None,
    });
    list.push(PaintCommand::RoundedRect {
        rect,
        radius,
        squircle: false,
        fill: Some(bg),
        stroke: None,
    });
    let fillet = 18.0_f32;
    list.push(PaintCommand::ConcaveFillet {
        x: x - fillet,
        y: frame_pad,
        r: fillet,
        corner: FilletCorner::TopRight,
        color: bg,
    });
    list.push(PaintCommand::ConcaveFillet {
        x: x + w,
        y: frame_pad,
        r: fillet,
        corner: FilletCorner::TopLeft,
        color: bg,
    });

    // Authentic Caelestia `Tabs.qml`: full-width 4 columns, icon above text, primary underline bar
    let tabs_x = x + 20.0;
    let tabs_w = w - 40.0;
    let col_w = tabs_w / (DashboardTab::ALL.len() as f32);
    let tab_top = frame_pad + 4.0;
    let tab_h = 46.0_f32;

    for (i, tab) in DashboardTab::ALL.iter().enumerate() {
        let tx = tabs_x + (i as f32) * col_w;
        let tab_rect = UiRect::new(tx, tab_top, col_w, tab_h);
        let active = *tab == model.dashboard_tab;
        let fg = if active {
            scheme.primary
        } else {
            scheme.on_surface_variant
        };
        list.push(PaintCommand::VectorIcon {
            kind: tab.icon(),
            rect: UiRect::new(tx + col_w * 0.5 - 9.0, tab_top + 4.0, 18.0, 18.0),
            color: fg,
        });
        list.push(PaintCommand::Text {
            x: tx,
            y: tab_top + 25.0,
            max_width: col_w,
            size: 12.5,
            font: if active {
                FontRole::UiBold
            } else {
                FontRole::UiRegular
            },
            align: TextAlign::Center,
            color: fg,
            text: tab.label().to_string(),
        });
        list.register_component(
            ComponentId::DashboardTab(*tab),
            "top_dashboard",
            tab_rect,
            true,
        );

        if active {
            let ind_w = (col_w * 0.48).clamp(72.0, 112.0);
            list.push(PaintCommand::RoundedRect {
                rect: UiRect::new(
                    tx + (col_w - ind_w) * 0.5,
                    tab_top + tab_h + 1.0,
                    ind_w,
                    3.0,
                ),
                radius: 1.5,
                squircle: false,
                fill: Some(scheme.primary),
                stroke: None,
            });
        }
    }

    let sep_y = tab_top + tab_h + 4.0;
    list.push(PaintCommand::Line {
        x1: tabs_x,
        y1: sep_y,
        x2: tabs_x + tabs_w,
        y2: sep_y,
        color: with_alpha(scheme.outline_variant, 0x88),
        width: 1.0,
    });

    let body = UiRect::new(tabs_x, sep_y + 12.0, tabs_w, h - (sep_y + 12.0) - 16.0);
    match model.dashboard_tab {
        DashboardTab::Dash => draw_dashboard_home_cards(list, scheme, model, body),
        DashboardTab::Media => draw_dashboard_media_tab(list, scheme, model, body),
        DashboardTab::Performance => draw_dashboard_perf_tab(list, scheme, model, body),
        DashboardTab::Weather => draw_dashboard_weather_tab(list, scheme, model, body),
    }
}

#[allow(clippy::too_many_lines)]
fn draw_dashboard_home_cards(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    model: &ShellModel,
    body: UiRect,
) {
    // Faithful 6x2 Bento matching `Dash.qml`:
    // Top-left: SmallWeather + User | Bottom-left: DateTime + Calendar + Resources | Right: tall Media
    let gap = 12.0_f32;
    let media_w = 246.0_f32;
    let left_w = body.w - media_w - gap;
    let top_h = if body.h < 245.0 { 80.0_f32 } else { 92.0_f32 };
    let bot_y = body.y + top_h + gap;
    let bot_h = (body.h - top_h - gap).max(120.0);

    // 1. SmallWeather pill card (`Dash.qml` top-left)
    let weather_w = ((left_w - gap) * 0.40).round();
    let weather_rect = UiRect::new(body.x, body.y, weather_w, top_h);
    list.push(PaintCommand::RoundedRect {
        rect: weather_rect,
        radius: 26.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    list.push(PaintCommand::VectorIcon {
        kind: model.weather.icon,
        rect: UiRect::new(
            weather_rect.x + 22.0,
            weather_rect.y + (weather_rect.h - 36.0) * 0.5,
            36.0,
            36.0,
        ),
        color: scheme.secondary,
    });
    list.push(PaintCommand::Text {
        x: weather_rect.x + 68.0,
        y: weather_rect.y + (weather_rect.h * 0.5) - 24.0,
        max_width: weather_rect.w - 82.0,
        size: 22.0,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.primary,
        text: format!("{}°C", model.weather.temp_c),
    });
    list.push(PaintCommand::Text {
        x: weather_rect.x + 68.0,
        y: weather_rect.y + (weather_rect.h * 0.5) + 4.0,
        max_width: weather_rect.w - 80.0,
        size: 11.0,
        font: FontRole::UiRegular,
        align: TextAlign::Left,
        color: scheme.on_surface_variant,
        text: model.weather.description.clone(),
    });

    // 2. User card (`User.qml`: avatar pill + username + OS/uptime + CPU tag)
    let user_rect = UiRect::new(
        body.x + weather_w + gap,
        body.y,
        left_w - weather_w - gap,
        top_h,
    );
    list.push(PaintCommand::RoundedRect {
        rect: user_rect,
        radius: 22.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    let av_size = (user_rect.h - 24.0).clamp(48.0, 64.0);
    let av_x = user_rect.x + 16.0;
    let av_y = user_rect.y + (user_rect.h - av_size) * 0.5;
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(av_x, av_y, av_size, av_size),
        radius: av_size * 0.5,
        squircle: true,
        fill: Some(scheme.primary_container),
        stroke: None,
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::UserPerson,
        rect: UiRect::new(
            av_x + (av_size - 26.0) * 0.5,
            av_y + (av_size - 26.0) * 0.5,
            26.0,
            26.0,
        ),
        color: scheme.on_primary_container,
    });
    let tx = av_x + av_size + 14.0;
    list.push(PaintCommand::Text {
        x: tx,
        y: user_rect.y + 18.0,
        max_width: user_rect.w - (tx - user_rect.x) - 14.0,
        size: 15.5,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: model.username.clone(),
    });
    list.push(PaintCommand::Text {
        x: tx,
        y: user_rect.y + 40.0,
        max_width: user_rect.w - (tx - user_rect.x) - 14.0,
        size: 11.5,
        font: FontRole::UiRegular,
        align: TextAlign::Left,
        color: scheme.on_surface_variant,
        text: format!("HyprWin  ·  {}", model.uptime_label),
    });
    list.push(PaintCommand::Text {
        x: tx,
        y: user_rect.y + 60.0,
        max_width: user_rect.w - (tx - user_rect.x) - 14.0,
        size: 10.5,
        font: FontRole::Mono,
        align: TextAlign::Left,
        color: scheme.secondary,
        text: model.rss_status.clone(),
    });

    // 3. DateTime vertical card (`DateTime.qml`: HH / ••• / MM)
    let dt_w = 92.0_f32;
    let res_w = 92.0_f32;
    let cal_w = left_w - dt_w - res_w - gap * 2.0;

    let dt_rect = UiRect::new(body.x, bot_y, dt_w, bot_h);
    list.register_component(
        ComponentId::DashboardClockCard,
        "top_dashboard",
        dt_rect,
        false,
    );
    list.push(PaintCommand::RoundedRect {
        rect: dt_rect,
        radius: 18.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    let mid_y = dt_rect.y + dt_rect.h * 0.5;
    list.push(PaintCommand::Text {
        x: dt_rect.x,
        y: mid_y - 42.0,
        max_width: dt_rect.w,
        size: 26.0,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: scheme.secondary,
        text: model.clock_hour.clone(),
    });
    list.push(PaintCommand::Text {
        x: dt_rect.x,
        y: mid_y - 10.0,
        max_width: dt_rect.w,
        size: 13.0,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: scheme.primary,
        text: "•••".to_string(),
    });
    list.push(PaintCommand::Text {
        x: dt_rect.x,
        y: mid_y + 12.0,
        max_width: dt_rect.w,
        size: 26.0,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: scheme.secondary,
        text: model.clock_minute.clone(),
    });

    // 4. Calendar card (`Calendar.qml`: Month header, weekday headers, current day circle)
    let cal_rect = UiRect::new(dt_rect.x + dt_w + gap, bot_y, cal_w, bot_h);
    list.push(PaintCommand::RoundedRect {
        rect: cal_rect,
        radius: 22.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    list.push(PaintCommand::Text {
        x: cal_rect.x + 14.0,
        y: cal_rect.y + 11.0,
        max_width: cal_rect.w - 28.0,
        size: 12.5,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: scheme.primary,
        text: "December 2026".to_string(),
    });
    let days_hdr = ["M", "T", "W", "T", "F", "S", "S"];
    let cell_w = (cal_rect.w - 24.0) / 7.0;
    for (col, d) in days_hdr.iter().enumerate() {
        list.push(PaintCommand::Text {
            x: cal_rect.x + 12.0 + (col as f32) * cell_w,
            y: cal_rect.y + 32.0,
            max_width: cell_w,
            size: 10.5,
            font: FontRole::UiBold,
            align: TextAlign::Center,
            color: scheme.on_surface_variant,
            text: (*d).to_string(),
        });
    }
    let cal_rows: [[u8; 7]; 5] = [
        [30, 1, 2, 3, 4, 5, 6],
        [7, 8, 9, 10, 11, 12, 13],
        [14, 15, 16, 17, 18, 19, 20],
        [21, 22, 23, 24, 25, 26, 27],
        [28, 29, 30, 31, 1, 2, 3],
    ];
    let row_step = ((cal_rect.h - 54.0) / 5.0).clamp(16.0, 22.0);
    for (r_idx, week) in cal_rows.iter().enumerate() {
        let ry = cal_rect.y + 50.0 + (r_idx as f32) * row_step;
        for (c_idx, &day) in week.iter().enumerate() {
            let cx = cal_rect.x + 12.0 + (c_idx as f32) * cell_w;
            let is_today = r_idx == 0 && day == 4;
            let dimmed = (r_idx == 0 && day == 30) || (r_idx == 4 && day < 10);
            if is_today {
                list.push(PaintCommand::Circle {
                    cx: cx + cell_w * 0.5,
                    cy: ry + 7.5,
                    r: 9.5,
                    fill: Some(scheme.primary),
                    stroke: None,
                });
            }
            list.push(PaintCommand::Text {
                x: cx,
                y: ry,
                max_width: cell_w,
                size: 10.5,
                font: if is_today {
                    FontRole::UiBold
                } else {
                    FontRole::UiRegular
                },
                align: TextAlign::Center,
                color: if is_today {
                    scheme.on_primary
                } else if dimmed {
                    with_alpha(scheme.on_surface_variant, 0x55)
                } else {
                    scheme.on_surface
                },
                text: day.to_string(),
            });
        }
    }

    // 5. Resources vertical card (`Resources.qml`: 3 circular Arc rings for CPU, Memory, Storage)
    let res_rect = UiRect::new(cal_rect.x + cal_w + gap, bot_y, res_w, bot_h);
    list.register_component(
        ComponentId::DashboardTelemetryCard,
        "top_dashboard",
        res_rect,
        false,
    );
    list.push(PaintCommand::RoundedRect {
        rect: res_rect,
        radius: 18.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    let ring_step = (res_rect.h - 16.0) / 3.0;
    let ring_r = (ring_step * 0.36).clamp(13.0, 18.0);
    let mini_rings = [
        (
            IconKind::CpuChip,
            (f32::from(model.telemetry.cpu_pct) / 100.0).clamp(0.0, 1.0),
            scheme.primary,
        ),
        (
            IconKind::MemoryRam,
            model.telemetry.ram_frac.clamp(0.0, 1.0),
            scheme.tertiary,
        ),
        (
            IconKind::HardDrive,
            (f32::from(model.telemetry.storage_pct) / 100.0).clamp(0.0, 1.0),
            scheme.secondary,
        ),
    ];
    let rcx = res_rect.x + res_rect.w * 0.5;
    for (idx, (icon, frac, col)) in mini_rings.iter().enumerate() {
        let rcy = res_rect.y + 8.0 + ring_step * (idx as f32 + 0.5);
        list.push(PaintCommand::Arc {
            cx: rcx,
            cy: rcy,
            r: ring_r,
            start_deg: 0.0,
            sweep_deg: 360.0,
            stroke_width: 3.4,
            color: scheme.surface_container_highest,
        });
        if *frac > 0.01 {
            list.push(PaintCommand::Arc {
                cx: rcx,
                cy: rcy,
                r: ring_r,
                start_deg: -90.0,
                sweep_deg: 360.0 * (*frac),
                stroke_width: 3.6,
                color: *col,
            });
        }
        list.push(PaintCommand::VectorIcon {
            kind: *icon,
            rect: UiRect::new(rcx - 7.5, rcy - 7.5, 15.0, 15.0),
            color: *col,
        });
    }

    // 6. Right tall Media card (`dash/Media.qml`)
    let media_rect = UiRect::new(body.x + left_w + gap, body.y, media_w, body.h);
    list.push(PaintCommand::RoundedRect {
        rect: media_rect,
        radius: 30.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    let art_sz = if media_rect.h < 245.0 { 66.0 } else { 84.0 };
    let art_x = media_rect.x + (media_rect.w - art_sz) * 0.5;
    let art_y = media_rect.y + 18.0;
    list.push(PaintCommand::GradientRect {
        rect: UiRect::new(art_x, art_y, art_sz, art_sz),
        radius: art_sz * 0.5,
        squircle: true,
        start: scheme.info,
        end: scheme.tertiary,
        horizontal: false,
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Music,
        rect: UiRect::new(
            art_x + (art_sz - 28.0) * 0.5,
            art_y + (art_sz - 28.0) * 0.5,
            28.0,
            28.0,
        ),
        color: scheme.on_primary,
    });
    let (track_title, track_source) = model
        .media
        .current_track()
        .map_or(("No Media", "-"), |t| (t.title.as_str(), t.source.as_str()));
    list.push(PaintCommand::Text {
        x: media_rect.x + 14.0,
        y: art_y + art_sz + 14.0,
        max_width: media_rect.w - 28.0,
        size: 14.5,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: scheme.on_surface,
        text: track_title.to_string(),
    });
    list.push(PaintCommand::Text {
        x: media_rect.x + 14.0,
        y: art_y + art_sz + 35.0,
        max_width: media_rect.w - 28.0,
        size: 11.5,
        font: FontRole::UiRegular,
        align: TextAlign::Center,
        color: scheme.secondary,
        text: track_source.to_string(),
    });

    let track_w = media_rect.w - 36.0;
    let scrub_y = media_rect.y + media_rect.h - 70.0;
    let progress = model.media.progress.clamp(0.0, 1.0);
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(media_rect.x + 18.0, scrub_y, track_w, 6.0),
        radius: 3.0,
        squircle: false,
        fill: Some(scheme.surface_container_highest),
        stroke: None,
    });
    if progress > 0.01 {
        list.push(PaintCommand::GradientRect {
            rect: UiRect::new(media_rect.x + 18.0, scrub_y, track_w * progress, 6.0),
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
        UiRect::new(media_rect.x + 18.0, scrub_y - 8.0, track_w, 22.0),
        true,
    );

    let btn_cx = media_rect.x + media_rect.w * 0.5;
    let btn_y = media_rect.y + media_rect.h - 32.0;
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Prev,
        rect: UiRect::new(btn_cx - 50.0, btn_y - 10.0, 20.0, 20.0),
        color: scheme.on_surface_variant,
    });
    list.register_component(
        ComponentId::DashboardMediaPrev,
        "top_dashboard",
        UiRect::new(btn_cx - 60.0, btn_y - 16.0, 36.0, 34.0),
        true,
    );
    list.push(PaintCommand::Circle {
        cx: btn_cx,
        cy: btn_y,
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
        rect: UiRect::new(btn_cx - 9.0, btn_y - 9.0, 18.0, 18.0),
        color: scheme.on_primary,
    });
    list.register_component(
        ComponentId::DashboardMediaPlayPause,
        "top_dashboard",
        UiRect::new(btn_cx - 18.0, btn_y - 16.0, 36.0, 34.0),
        true,
    );
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Next,
        rect: UiRect::new(btn_cx + 30.0, btn_y - 10.0, 20.0, 20.0),
        color: scheme.on_surface_variant,
    });
    list.register_component(
        ComponentId::DashboardMediaNext,
        "top_dashboard",
        UiRect::new(btn_cx + 24.0, btn_y - 16.0, 36.0, 34.0),
        true,
    );
}

fn draw_dashboard_media_tab(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    model: &ShellModel,
    body: UiRect,
) {
    // 3-column layout matching `Media.qml`: CoverVisualiser | Details & Controls | LyricsAndSelector
    list.register_component(ComponentId::DashboardTabBody, "top_dashboard", body, false);
    let gap = 14.0_f32;
    let side_w = ((body.w - gap * 2.0) * 0.29).round();
    let mid_w = body.w - side_w * 2.0 - gap * 2.0;

    // 1. Left CoverVisualiser card
    let cover_card = UiRect::new(body.x, body.y, side_w, body.h);
    list.push(PaintCommand::RoundedRect {
        rect: cover_card,
        radius: 24.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    let art_sz = (cover_card.w - 36.0).min(cover_card.h - 46.0).max(80.0);
    list.push(PaintCommand::GradientRect {
        rect: UiRect::new(
            cover_card.x + (cover_card.w - art_sz) * 0.5,
            cover_card.y + 16.0,
            art_sz,
            art_sz,
        ),
        radius: 20.0,
        squircle: true,
        start: scheme.info,
        end: scheme.tertiary,
        horizontal: false,
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Music,
        rect: UiRect::new(
            cover_card.x + cover_card.w * 0.5 - 18.0,
            cover_card.y + 16.0 + art_sz * 0.5 - 18.0,
            36.0,
            36.0,
        ),
        color: scheme.on_primary,
    });
    // Cava visualizer bars at bottom of CoverVisualiser
    let bar_heights = [0.42_f32, 0.78, 0.56, 0.94, 0.68, 0.86, 0.48, 0.74, 0.36];
    let bars_w = art_sz;
    let b_step = bars_w / (bar_heights.len() as f32);
    for (i, &bh) in bar_heights.iter().enumerate() {
        let h_px = bh * 18.0;
        list.push(PaintCommand::RoundedRect {
            rect: UiRect::new(
                cover_card.x + (cover_card.w - bars_w) * 0.5 + (i as f32) * b_step + 2.0,
                cover_card.y + cover_card.h - 14.0 - h_px,
                (b_step - 4.0).max(4.0),
                h_px,
            ),
            radius: 2.0,
            squircle: false,
            fill: Some(if i % 2 == 0 {
                scheme.primary
            } else {
                scheme.secondary
            }),
            stroke: None,
        });
    }

    // 2. Center Details & Controls
    let mid_card = UiRect::new(cover_card.x + side_w + gap, body.y, mid_w, body.h);
    list.push(PaintCommand::RoundedRect {
        rect: mid_card,
        radius: 24.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    let (title, source) = model
        .media
        .current_track()
        .map_or(("Nothing playing", "Idle"), |t| {
            (t.title.as_str(), t.source.as_str())
        });
    list.push(PaintCommand::Text {
        x: mid_card.x + 18.0,
        y: mid_card.y + 26.0,
        max_width: mid_card.w - 36.0,
        size: 18.0,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: scheme.on_surface,
        text: title.to_string(),
    });
    list.push(PaintCommand::Text {
        x: mid_card.x + 18.0,
        y: mid_card.y + 54.0,
        max_width: mid_card.w - 36.0,
        size: 12.5,
        font: FontRole::UiRegular,
        align: TextAlign::Center,
        color: scheme.secondary,
        text: format!(
            "{source}  ·  {}",
            if model.media.playing {
                "Playing"
            } else {
                "Paused"
            }
        ),
    });

    let scrub_w = mid_card.w - 40.0;
    let scrub_y = mid_card.y + mid_card.h - 86.0;
    let progress = model.media.progress.clamp(0.0, 1.0);
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(mid_card.x + 20.0, scrub_y, scrub_w, 7.0),
        radius: 3.5,
        squircle: false,
        fill: Some(scheme.surface_container_highest),
        stroke: None,
    });
    if progress > 0.01 {
        list.push(PaintCommand::GradientRect {
            rect: UiRect::new(mid_card.x + 20.0, scrub_y, scrub_w * progress, 7.0),
            radius: 3.5,
            squircle: false,
            start: scheme.primary,
            end: scheme.secondary,
            horizontal: true,
        });
    }
    list.register_component(
        ComponentId::DashboardMediaScrub,
        "top_dashboard",
        UiRect::new(mid_card.x + 20.0, scrub_y - 8.0, scrub_w, 22.0),
        true,
    );

    let btn_cx = mid_card.x + mid_card.w * 0.5;
    let btn_y = mid_card.y + mid_card.h - 42.0;
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Prev,
        rect: UiRect::new(btn_cx - 56.0, btn_y - 10.0, 20.0, 20.0),
        color: scheme.on_surface_variant,
    });
    list.register_component(
        ComponentId::DashboardMediaPrev,
        "top_dashboard",
        UiRect::new(btn_cx - 66.0, btn_y - 18.0, 38.0, 36.0),
        true,
    );
    list.push(PaintCommand::Circle {
        cx: btn_cx,
        cy: btn_y,
        r: 20.0,
        fill: Some(scheme.primary),
        stroke: None,
    });
    list.push(PaintCommand::VectorIcon {
        kind: if model.media.playing {
            IconKind::Pause
        } else {
            IconKind::Play
        },
        rect: UiRect::new(btn_cx - 9.0, btn_y - 9.0, 18.0, 18.0),
        color: scheme.on_primary,
    });
    list.register_component(
        ComponentId::DashboardMediaPlayPause,
        "top_dashboard",
        UiRect::new(btn_cx - 20.0, btn_y - 18.0, 40.0, 36.0),
        true,
    );
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Next,
        rect: UiRect::new(btn_cx + 36.0, btn_y - 10.0, 20.0, 20.0),
        color: scheme.on_surface_variant,
    });
    list.register_component(
        ComponentId::DashboardMediaNext,
        "top_dashboard",
        UiRect::new(btn_cx + 28.0, btn_y - 18.0, 38.0, 36.0),
        true,
    );

    // 3. Right LyricsAndSelector card
    let lyr_card = UiRect::new(mid_card.x + mid_w + gap, body.y, side_w, body.h);
    list.push(PaintCommand::RoundedRect {
        rect: lyr_card,
        radius: 24.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    list.push(PaintCommand::Text {
        x: lyr_card.x + 14.0,
        y: lyr_card.y + 18.0,
        max_width: lyr_card.w - 28.0,
        size: 12.0,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.primary,
        text: "Queue & Lyrics".to_string(),
    });
    let lyrics = [
        ("Drift over midnight lakes", false),
        ("Lights shimmer on the bay", true),
        ("Hold steady through the cold", false),
        ("Waiting for daybreak", false),
    ];
    for (idx, (line, active_line)) in lyrics.iter().enumerate() {
        list.push(PaintCommand::Text {
            x: lyr_card.x + 14.0,
            y: lyr_card.y + 52.0 + (idx as f32) * 32.0,
            max_width: lyr_card.w - 28.0,
            size: if *active_line { 12.5 } else { 11.0 },
            font: if *active_line {
                FontRole::UiBold
            } else {
                FontRole::UiRegular
            },
            align: TextAlign::Left,
            color: if *active_line {
                scheme.on_surface
            } else {
                scheme.on_surface_variant
            },
            text: (*line).to_string(),
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_m3_circular_progress(
    list: &mut PaintList,
    cx: f32,
    cy: f32,
    radius: f32,
    start_deg: f32,
    sweep_deg: f32,
    stroke_width: f32,
    frac: f32,
    fg: Rgba,
    bg: Rgba,
) {
    let clamped = frac.clamp(0.0, 1.0);
    let gap_deg = (((4.0 + stroke_width) / radius.max(1.0)) * (180.0 / std::f32::consts::PI))
        .clamp(8.0, 32.0);
    let has_active = clamped > 0.01;
    if has_active {
        list.push(PaintCommand::Arc {
            cx,
            cy,
            r: radius,
            start_deg,
            sweep_deg: sweep_deg * clamped,
            stroke_width,
            color: fg,
        });
    }

    let rem_start = start_deg + sweep_deg * clamped + if has_active { gap_deg } else { 0.0 };
    let end_gap = if sweep_deg < 359.5 || !has_active {
        0.0
    } else {
        gap_deg
    };
    let dot_deg = start_deg + sweep_deg - end_gap;
    let rem_sweep = dot_deg - rem_start;
    if rem_sweep > 3.0 {
        list.push(PaintCommand::Arc {
            cx,
            cy,
            r: radius,
            start_deg: rem_start,
            sweep_deg: rem_sweep,
            stroke_width,
            color: bg,
        });
        let dot_rad = dot_deg.to_radians();
        list.push(PaintCommand::Circle {
            cx: cx + radius * dot_rad.cos(),
            cy: cy + radius * dot_rad.sin(),
            r: (stroke_width * 0.42).clamp(1.6, 2.3),
            fill: Some(fg),
            stroke: None,
        });
    }
}

fn draw_m3_progress_bar(list: &mut PaintList, rect: UiRect, frac: f32, fg: Rgba, bg: Rgba) {
    let clamped = frac.clamp(0.0, 1.0);
    let cap_r = rect.h * 0.5;
    let gap = 5.0_f32;
    let active_w = (rect.w * clamped).clamp(0.0, rect.w);
    if active_w >= rect.h {
        list.push(PaintCommand::RoundedRect {
            rect: UiRect::new(rect.x, rect.y, active_w, rect.h),
            radius: cap_r,
            squircle: false,
            fill: Some(fg),
            stroke: None,
        });
    }
    let rem_x = rect.x + active_w + if active_w > 0.0 { gap } else { 0.0 };
    let rem_w = rect.x + rect.w - rem_x;
    if rem_w >= rect.h {
        list.push(PaintCommand::RoundedRect {
            rect: UiRect::new(rem_x, rect.y, rem_w, rect.h),
            radius: cap_r,
            squircle: false,
            fill: Some(bg),
            stroke: None,
        });
        list.push(PaintCommand::Circle {
            cx: rect.x + rect.w - cap_r,
            cy: rect.y + cap_r,
            r: (rect.h * 0.34).min(2.2),
            fill: Some(fg),
            stroke: None,
        });
    }
}

fn draw_dashboard_perf_tab(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    model: &ShellModel,
    body: UiRect,
) {
    list.register_component(ComponentId::DashboardTabBody, "top_dashboard", body, false);

    let gap = 12.0_f32;
    let batt_w = 116.0_f32;
    let main_w = body.w - batt_w - gap;
    let top_h = ((body.h - gap) * 0.44).round();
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
    );

    // 2. Bottom Row: StorageCard + NetworkCard + MemoryCard with Caelestia proportional widths
    let bot_avail = main_w - gap * 2.0;
    let storage_w = (bot_avail * 0.37).round();
    let network_w = (bot_avail * 0.36).round();
    let memory_w = bot_avail - storage_w - network_w;
    let storage_rect = UiRect::new(body.x, bot_y, storage_w, bot_h);
    let network_rect = UiRect::new(body.x + storage_w + gap, bot_y, network_w, bot_h);
    let memory_rect = UiRect::new(
        body.x + storage_w + network_w + gap * 2.0,
        bot_y,
        memory_w,
        bot_h,
    );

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
) {
    list.push(PaintCommand::RoundedRect {
        rect: card,
        radius: 24.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });

    // Top-left M3 Expressive split-gap circular progress ring + inner icon
    let dial_x = card.x + 38.0;
    let dial_y = card.y + 38.0;
    let ring_r = 21.0_f32;
    let usage_frac = (f32::from(usage_pct) / 100.0).clamp(0.0, 1.0);
    draw_m3_circular_progress(
        list,
        dial_x,
        dial_y,
        ring_r,
        -90.0,
        360.0,
        4.2,
        usage_frac,
        accent,
        scheme.secondary_container,
    );
    list.push(PaintCommand::VectorIcon {
        kind: icon,
        rect: UiRect::new(dial_x - 9.0, dial_y - 9.0, 18.0, 18.0),
        color: accent,
    });

    // Right-bottom MaterialShape scalloped usage badge (Cookie4Sided / Sunny / SoftBurst)
    let badge_r = if card.h < 138.0 { 29.0_f32 } else { 35.0_f32 };
    let bcx = card.x + card.w - badge_r - 16.0;
    let bcy = card.y + card.h - badge_r - 12.0;

    // Title & chip sub-label capped cleanly before badge column
    let text_x = card.x + 70.0;
    let text_w = (bcx - badge_r - text_x - 10.0).max(110.0);
    list.push(PaintCommand::Text {
        x: text_x,
        y: dial_y - 21.0,
        max_width: text_w,
        size: 15.5,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: accent,
        text: label.to_string(),
    });
    list.push(PaintCommand::Text {
        x: text_x,
        y: dial_y + 2.0,
        max_width: text_w,
        size: 11.5,
        font: FontRole::UiRegular,
        align: TextAlign::Left,
        color: scheme.on_surface_variant,
        text: sub_label.to_string(),
    });

    let lobes = if usage_pct >= 80 {
        12_u8
    } else if usage_pct >= 40 {
        8_u8
    } else {
        4_u8
    };
    list.push(PaintCommand::Text {
        x: bcx - 36.0,
        y: bcy - badge_r - 17.0,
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
        r: badge_r,
        lobes,
        depth: if lobes == 4 { 0.08 } else { 0.10 },
        fill: scheme.secondary_container,
        stroke: None,
    });
    list.push(PaintCommand::Text {
        x: bcx - 30.0,
        y: bcy - 10.0,
        max_width: 60.0,
        size: 17.0,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: accent,
        text: format!("{usage_pct}%"),
    });

    // Bottom-left sensor temperature + M3 split-gap progress bar
    let temp_color = if temp_c > 90 { scheme.error } else { accent };
    let temp_y = card.y + card.h - 48.0;
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Thermometer,
        rect: UiRect::new(card.x + 17.0, temp_y, 15.0, 15.0),
        color: temp_color,
    });
    list.push(PaintCommand::Text {
        x: card.x + 36.0,
        y: temp_y + 0.5,
        max_width: 90.0,
        size: 13.0,
        font: FontRole::Mono,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: format!("{temp_c}°C"),
    });
    let bar_x = card.x + 18.0;
    let bar_w = (bcx - badge_r - bar_x - 16.0).max(90.0);
    let bar_y = card.y + card.h - 23.0;
    let temp_frac = (f32::from(temp_c) / 100.0).clamp(0.05, 1.0);
    draw_m3_progress_bar(
        list,
        UiRect::new(bar_x, bar_y, bar_w, 6.0),
        temp_frac,
        temp_color,
        scheme.secondary_container,
    );
}

fn draw_perf_storage_card(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    model: &ShellModel,
    card: UiRect,
) {
    list.push(PaintCommand::RoundedRect {
        rect: card,
        radius: 26.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });

    let ring_r = if card.h < 175.0 { 32.0_f32 } else { 38.0_f32 };
    let gcx = card.x + 20.0 + ring_r;
    let gcy = card.y + (card.h - 48.0) * 0.50;
    let frac = (f32::from(model.telemetry.storage_pct) / 100.0).clamp(0.0, 1.0);
    draw_m3_circular_progress(
        list,
        gcx,
        gcy,
        ring_r,
        135.0,
        270.0,
        6.0,
        frac,
        scheme.secondary,
        scheme.secondary_container,
    );
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::HardDrive,
        rect: UiRect::new(gcx - 7.0, gcy - 24.0, 14.0, 14.0),
        color: scheme.secondary,
    });
    list.push(PaintCommand::Text {
        x: gcx - 28.0,
        y: gcy - 6.0,
        max_width: 56.0,
        size: 15.0,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: scheme.secondary,
        text: format!("{}%", model.telemetry.storage_pct),
    });
    list.push(PaintCommand::Text {
        x: gcx - 28.0,
        y: gcy + 14.0,
        max_width: 56.0,
        size: 10.5,
        font: FontRole::UiRegular,
        align: TextAlign::Center,
        color: scheme.on_surface_variant,
        text: "Used".to_string(),
    });

    let info_x = gcx + ring_r + 14.0;
    let info_w = (card.x + card.w - info_x - 12.0).max(76.0);
    list.push(PaintCommand::Text {
        x: info_x,
        y: gcy - 20.0,
        max_width: info_w,
        size: 14.5,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: "Storage".to_string(),
    });
    list.push(PaintCommand::Text {
        x: info_x,
        y: gcy + 4.0,
        max_width: info_w,
        size: 12.0,
        font: FontRole::Mono,
        align: TextAlign::Left,
        color: scheme.secondary,
        text: format!(
            "{} / {} GiB",
            model.telemetry.storage_used_gib, model.telemetry.storage_total_gib
        ),
    });

    // Two-piece Caelestia Tonal SplitButton (`SplitButton.qml`)
    let btn_h = 30.0_f32;
    let gap = 3.0_f32;
    let left_w = (card.w - 64.0).clamp(112.0, 176.0);
    let right_w = btn_h;
    let total_w = left_w + gap + right_w;
    let left_x = card.x + (card.w - total_w) * 0.5;
    let right_x = left_x + left_w + gap;
    let btn_y = card.y + card.h - btn_h - 14.0;

    // Left main pill (fully rounded outer left, 5px inner right corners)
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(left_x, btn_y, left_w, btn_h),
        radius: btn_h * 0.5,
        squircle: false,
        fill: Some(scheme.secondary_container),
        stroke: None,
    });
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(left_x + left_w * 0.5, btn_y, left_w * 0.5, btn_h),
        radius: 5.0,
        squircle: false,
        fill: Some(scheme.secondary_container),
        stroke: None,
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::HardDrive,
        rect: UiRect::new(left_x + 12.0, btn_y + (btn_h - 13.0) * 0.5, 13.0, 13.0),
        color: scheme.on_secondary_container,
    });
    list.push(PaintCommand::Text {
        x: left_x + 28.0,
        y: btn_y + 7.5,
        max_width: left_w - 36.0,
        size: 11.5,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: scheme.on_secondary_container,
        text: model.telemetry.storage_mount.clone(),
    });

    // Right dropdown chip (5px inner left corners, fully rounded outer right)
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(right_x, btn_y, right_w, btn_h),
        radius: btn_h * 0.5,
        squircle: false,
        fill: Some(scheme.secondary_container),
        stroke: None,
    });
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(right_x, btn_y, right_w * 0.5, btn_h),
        radius: 5.0,
        squircle: false,
        fill: Some(scheme.secondary_container),
        stroke: None,
    });
    let chev_x = right_x + right_w * 0.5 - 4.0;
    let chev_y = btn_y + btn_h * 0.5 - 2.0;
    list.push(PaintCommand::Line {
        x1: chev_x,
        y1: chev_y,
        x2: chev_x + 4.0,
        y2: chev_y + 4.5,
        color: scheme.on_secondary_container,
        width: 1.7,
    });
    list.push(PaintCommand::Line {
        x1: chev_x + 4.0,
        y1: chev_y + 4.5,
        x2: chev_x + 8.0,
        y2: chev_y,
        color: scheme.on_secondary_container,
        width: 1.7,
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
        radius: 24.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::SwapVert,
        rect: UiRect::new(card.x + 16.0, card.y + 15.0, 16.0, 16.0),
        color: scheme.primary,
    });
    list.push(PaintCommand::Text {
        x: card.x + 38.0,
        y: card.y + 14.0,
        max_width: card.w - 52.0,
        size: 14.0,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: "Network".to_string(),
    });

    // Floating borderless SparklineItem directly inside card (`NetworkCard.qml`)
    let plot = UiRect::new(
        card.x + 16.0,
        card.y + 42.0,
        card.w - 32.0,
        (card.h - 118.0).max(36.0),
    );
    list.push(PaintCommand::Sparkline {
        rect: plot,
        values: model.telemetry.net_down_history.clone(),
        stroke_color: scheme.tertiary,
        fill_color: with_alpha(scheme.tertiary, 0x34),
        stroke_width: 2.0,
    });
    list.push(PaintCommand::Sparkline {
        rect: plot,
        values: model.telemetry.net_up_history.clone(),
        stroke_color: scheme.secondary,
        fill_color: with_alpha(scheme.secondary, 0x24),
        stroke_width: 1.8,
    });

    let stats = [
        (
            IconKind::DownloadArrow,
            "Download",
            model.telemetry.net_down_label.as_str(),
            scheme.tertiary,
        ),
        (
            IconKind::UploadArrow,
            "Upload",
            model.telemetry.net_up_label.as_str(),
            scheme.secondary,
        ),
        (
            IconKind::HistoryClock,
            "Total",
            model.telemetry.net_total_label.as_str(),
            scheme.on_surface_variant,
        ),
    ];
    let base_y = card.y + card.h - 62.0;
    for (i, (icon, label, val, col)) in stats.iter().enumerate() {
        let ry = base_y + (i as f32) * 18.0;
        list.push(PaintCommand::VectorIcon {
            kind: *icon,
            rect: UiRect::new(card.x + 16.0, ry + 1.0, 13.0, 13.0),
            color: *col,
        });
        list.push(PaintCommand::Text {
            x: card.x + 35.0,
            y: ry,
            max_width: 82.0,
            size: 11.0,
            font: FontRole::UiRegular,
            align: TextAlign::Left,
            color: scheme.on_surface_variant,
            text: (*label).to_string(),
        });
        list.push(PaintCommand::Text {
            x: card.x + 92.0,
            y: ry,
            max_width: card.w - 108.0,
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
        radius: 22.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::MemoryRam,
        rect: UiRect::new(card.x + 16.0, card.y + 15.0, 16.0, 16.0),
        color: scheme.tertiary,
    });
    list.push(PaintCommand::Text {
        x: card.x + 38.0,
        y: card.y + 14.0,
        max_width: card.w - 52.0,
        size: 14.0,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: "Memory".to_string(),
    });

    let gcx = card.x + card.w * 0.5;
    let gcy = card.y + card.h * 0.54;
    let ring_r = (card.h * 0.23).clamp(30.0, 41.0);
    let frac = model.telemetry.ram_frac.clamp(0.0, 1.0);
    draw_m3_circular_progress(
        list,
        gcx,
        gcy,
        ring_r,
        135.0,
        270.0,
        6.0,
        frac,
        scheme.tertiary,
        scheme.secondary_container,
    );
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mem_pct = (frac * 100.0).round() as u8;
    list.push(PaintCommand::Text {
        x: gcx - 32.0,
        y: gcy - 10.0,
        max_width: 64.0,
        size: 15.5,
        font: FontRole::UiBold,
        align: TextAlign::Center,
        color: scheme.tertiary,
        text: format!("{mem_pct}%"),
    });
    list.push(PaintCommand::Text {
        x: gcx - 32.0,
        y: gcy + 11.0,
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
        size: 12.0,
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
        fill: Some(scheme.secondary_container),
        stroke: None,
    });

    let frac = (f32::from(model.telemetry.battery_pct) / 100.0).clamp(0.0, 1.0);
    let fill_h = (tank.h * frac).clamp(0.0, tank.h);
    let liquid_top = tank.y + tank.h - fill_h;
    if fill_h > 4.0 {
        list.push(PaintCommand::RoundedRect {
            rect: UiRect::new(tank.x, liquid_top, tank.w, fill_h),
            radius: 20.0,
            squircle: true,
            fill: Some(scheme.secondary),
            stroke: None,
        });
        if frac < 0.98 && fill_h > 22.0 {
            list.push(PaintCommand::RoundedRect {
                rect: UiRect::new(tank.x, liquid_top, tank.w, (fill_h * 0.45).min(22.0)),
                radius: 6.0,
                squircle: false,
                fill: Some(scheme.secondary),
                stroke: None,
            });
        }
    }

    let header_on_fill = liquid_top < tank.y + 44.0;
    let hdr_icon_col = if header_on_fill {
        scheme.primary_container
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
        size: 12.5,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: hdr_text_col,
        text: "Battery".to_string(),
    });

    let footer_on_fill = fill_h >= 54.0;
    let sub_col = if footer_on_fill {
        scheme.secondary_container
    } else {
        scheme.on_surface_variant
    };
    let pct_col = if footer_on_fill {
        scheme.primary_container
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

fn draw_dashboard_weather_tab(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    model: &ShellModel,
    body: UiRect,
) {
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

    // 2. Hero current temperature pill (`WeatherTab.qml`: radius 32, surfaceContainer)
    let hero = UiRect::new(body.x, body.y + 46.0, body.w, hero_h);
    list.push(PaintCommand::RoundedRect {
        rect: hero,
        radius: 32.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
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
            radius: 18.0,
            squircle: true,
            fill: Some(scheme.surface_container),
            stroke: None,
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
            radius: 18.0,
            squircle: true,
            fill: Some(scheme.surface_container),
            stroke: if i == 0 {
                Some((with_alpha(scheme.primary, 0x66), 1.0))
            } else {
                None
            },
        });
        let compact_card = fcard.h < 92.0;
        list.push(PaintCommand::Text {
            x: fcard.x + 4.0,
            y: fcard.y + if compact_card { 6.0 } else { 8.0 },
            max_width: fcard.w - 8.0,
            size: if compact_card { 11.5 } else { 12.5 },
            font: FontRole::UiBold,
            align: TextAlign::Center,
            color: scheme.primary,
            text: day.day.clone(),
        });
        list.push(PaintCommand::Text {
            x: fcard.x + 4.0,
            y: fcard.y + if compact_card { 20.0 } else { 25.0 },
            max_width: fcard.w - 8.0,
            size: if compact_card { 9.5 } else { 10.5 },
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
        let icon_sz = if compact_card { 18.0 } else { 24.0 };
        let icon_y = if compact_card {
            fcard.y + 34.0
        } else {
            fcard.y + (fcard.h * 0.5) - 9.0
        };
        list.push(PaintCommand::VectorIcon {
            kind: day.icon,
            rect: UiRect::new(
                fcard.x + (fcard.w - icon_sz) * 0.5,
                icon_y,
                icon_sz,
                icon_sz,
            ),
            color: icon_col,
        });
        list.push(PaintCommand::Text {
            x: fcard.x + 4.0,
            y: fcard.y + fcard.h - if compact_card { 18.0 } else { 22.0 },
            max_width: fcard.w - 8.0,
            size: if compact_card { 10.5 } else { 11.5 },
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
    let w = 60.0_f32;
    let h = 204.0_f32;
    let x = wf - w;
    let preferred_y = (hf - h) * 0.42;
    let y = match utilities_top_y {
        Some(uy) => preferred_y.min((uy - 20.0 - h).max(frame_pad + 18.0)),
        None => preferred_y.max(frame_pad + 18.0),
    };
    let rect = UiRect::new(x, y, w, h);
    list.register_panel("osd", rect);
    list.register_component(ComponentId::OsdVolumePill, "osd", rect, true);

    let bg = bezel_bg(scheme);
    let radius = 24.0_f32;
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(x + radius, y, w - radius, h),
        radius: 0.0,
        squircle: false,
        fill: Some(bg),
        stroke: None,
    });
    list.push(PaintCommand::RoundedRect {
        rect,
        radius,
        squircle: false,
        fill: Some(bg),
        stroke: None,
    });
    let fillet = 16.0_f32;
    list.push(PaintCommand::ConcaveFillet {
        x: wf - frame_pad - fillet,
        y: y - fillet,
        r: fillet,
        corner: FilletCorner::BottomRight,
        color: bg,
    });
    list.push(PaintCommand::ConcaveFillet {
        x: wf - frame_pad - fillet,
        y: y + h,
        r: fillet,
        corner: FilletCorner::TopRight,
        color: bg,
    });

    let inner_x = x + 4.0;
    let inner_w = w - frame_pad - 4.0;
    list.push(PaintCommand::VectorIcon {
        kind: if model.audio_muted {
            IconKind::VolumeMuted
        } else {
            IconKind::Volume
        },
        rect: UiRect::new(inner_x + (inner_w - 20.0) * 0.5, y + 16.0, 20.0, 20.0),
        color: if model.audio_muted {
            scheme.error
        } else {
            scheme.secondary
        },
    });
    let track = UiRect::new(inner_x + (inner_w - 12.0) * 0.5, y + 48.0, 12.0, 112.0);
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
        x: inner_x,
        y: y + h - 30.0,
        max_width: inner_w,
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
    let w = 356.0_f32;
    let h = if hf < 860.0 { 356.0_f32 } else { 392.0_f32 };
    let x = wf - w;
    let y = hf - h;
    let rect = UiRect::new(x, y, w, h);
    list.register_panel("quick_access_utilities", rect);

    let bg = bezel_bg(scheme);
    let radius = 24.0_f32;
    list.push(PaintCommand::RoundedRect {
        rect,
        radius,
        squircle: false,
        fill: Some(bg),
        stroke: None,
    });
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(x + radius, y, w - radius, h),
        radius: 0.0,
        squircle: false,
        fill: Some(bg),
        stroke: None,
    });
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(x, y + radius, w, h - radius),
        radius: 0.0,
        squircle: false,
        fill: Some(bg),
        stroke: None,
    });
    let fillet = 18.0_f32;
    list.push(PaintCommand::ConcaveFillet {
        x: wf - frame_pad - fillet,
        y: y - fillet,
        r: fillet,
        corner: FilletCorner::BottomRight,
        color: bg,
    });
    list.push(PaintCommand::ConcaveFillet {
        x: x - fillet,
        y: hf - frame_pad - fillet,
        r: fillet,
        corner: FilletCorner::BottomRight,
        color: bg,
    });

    let pad = 12.0_f32;
    let card_gap = 10.0_f32;
    let inner_w = w - frame_pad - pad * 2.0;
    let cx = x + pad;

    // 1. Keep Awake Card (`IdleInhibit.qml`)
    let awake_rect = UiRect::new(cx, y + pad, inner_w, 54.0);
    list.push(PaintCommand::RoundedRect {
        rect: awake_rect,
        radius: 18.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    list.push(PaintCommand::Circle {
        cx: awake_rect.x + 26.0,
        cy: awake_rect.y + 27.0,
        r: 16.0,
        fill: Some(if model.keep_awake {
            scheme.secondary
        } else {
            scheme.secondary_container
        }),
        stroke: None,
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Coffee,
        rect: UiRect::new(awake_rect.x + 17.0, awake_rect.y + 18.0, 18.0, 18.0),
        color: if model.keep_awake {
            scheme.on_primary
        } else {
            scheme.on_secondary_container
        },
    });
    list.push(PaintCommand::Text {
        x: awake_rect.x + 52.0,
        y: awake_rect.y + 10.0,
        max_width: awake_rect.w - 112.0,
        size: 13.0,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: "Keep awake".to_string(),
    });
    list.push(PaintCommand::Text {
        x: awake_rect.x + 52.0,
        y: awake_rect.y + 28.0,
        max_width: awake_rect.w - 112.0,
        size: 11.0,
        font: FontRole::UiRegular,
        align: TextAlign::Left,
        color: scheme.on_surface_variant,
        text: if model.keep_awake {
            "Preventing sleep mode".to_string()
        } else {
            "Normal power management".to_string()
        },
    });
    let sw_rect = UiRect::new(
        awake_rect.x + awake_rect.w - 54.0,
        awake_rect.y + 15.0,
        42.0,
        24.0,
    );
    list.push(PaintCommand::RoundedRect {
        rect: sw_rect,
        radius: 12.0,
        squircle: false,
        fill: Some(if model.keep_awake {
            scheme.primary
        } else {
            scheme.surface_container_highest
        }),
        stroke: None,
    });
    let knob_x = if model.keep_awake {
        sw_rect.x + sw_rect.w - 12.0
    } else {
        sw_rect.x + 12.0
    };
    list.push(PaintCommand::Circle {
        cx: knob_x,
        cy: sw_rect.y + 12.0,
        r: if model.keep_awake { 8.5 } else { 7.0 },
        fill: Some(if model.keep_awake {
            scheme.on_primary
        } else {
            scheme.outline
        }),
        stroke: None,
    });
    list.register_component(
        ComponentId::KeepAwakeSwitch,
        "quick_access_utilities",
        sw_rect,
        true,
    );

    // 2. Patched AudioCard (`~/.config/caelestia/patches/AudioCard.qml`)
    let audio_y = awake_rect.y + awake_rect.h + card_gap;
    let audio_card = UiRect::new(cx, audio_y, inner_w, 122.0);
    list.push(PaintCommand::RoundedRect {
        rect: audio_card,
        radius: 18.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    let mute_btn = UiRect::new(audio_card.x + 12.0, audio_card.y + 10.0, 34.0, 34.0);
    list.push(PaintCommand::Circle {
        cx: mute_btn.x + 17.0,
        cy: mute_btn.y + 17.0,
        r: 17.0,
        fill: Some(if model.audio_muted {
            scheme.surface_container_highest
        } else {
            scheme.secondary_container
        }),
        stroke: None,
    });
    list.push(PaintCommand::VectorIcon {
        kind: if model.audio_muted {
            IconKind::VolumeMuted
        } else {
            IconKind::Volume
        },
        rect: UiRect::new(mute_btn.x + 8.0, mute_btn.y + 8.0, 18.0, 18.0),
        color: if model.audio_muted {
            scheme.error
        } else {
            scheme.on_secondary_container
        },
    });
    list.register_component(
        ComponentId::AudioMuteToggle,
        "quick_access_utilities",
        mute_btn,
        true,
    );

    list.push(PaintCommand::Text {
        x: audio_card.x + 56.0,
        y: audio_card.y + 10.0,
        max_width: audio_card.w - 92.0,
        size: 13.0,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: "Audio".to_string(),
    });
    list.push(PaintCommand::Text {
        x: audio_card.x + 56.0,
        y: audio_card.y + 28.0,
        max_width: audio_card.w - 92.0,
        size: 11.0,
        font: FontRole::UiRegular,
        align: TextAlign::Left,
        color: scheme.on_surface_variant,
        text: model.audio_device.clone(),
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::ChevronUpDown,
        rect: UiRect::new(
            audio_card.x + audio_card.w - 28.0,
            audio_card.y + 19.0,
            16.0,
            16.0,
        ),
        color: scheme.on_surface_variant,
    });

    let slider_w = audio_card.w - 72.0;
    let slider_track = UiRect::new(audio_card.x + 14.0, audio_card.y + 58.0, slider_w, 12.0);
    list.push(PaintCommand::RoundedRect {
        rect: slider_track,
        radius: 6.0,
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
            rect: UiRect::new(slider_track.x, slider_track.y, slider_w * vol_frac, 12.0),
            radius: 6.0,
            squircle: false,
            start: scheme.primary,
            end: scheme.secondary,
            horizontal: true,
        });
    }
    list.push(PaintCommand::Text {
        x: slider_track.x + slider_w + 6.0,
        y: audio_card.y + 56.0,
        max_width: 44.0,
        size: 12.0,
        font: FontRole::Mono,
        align: TextAlign::Right,
        color: if model.audio_muted {
            scheme.error
        } else {
            scheme.on_surface_variant
        },
        text: if model.audio_muted {
            "Muted".to_string()
        } else {
            format!("{}%", model.volume_percent)
        },
    });
    list.register_component(
        ComponentId::AudioVolumeSlider,
        "quick_access_utilities",
        UiRect::new(slider_track.x, slider_track.y - 5.0, slider_w, 22.0),
        true,
    );

    let mic_row = UiRect::new(
        audio_card.x + 12.0,
        audio_card.y + 84.0,
        audio_card.w - 24.0,
        28.0,
    );
    list.push(PaintCommand::RoundedRect {
        rect: mic_row,
        radius: 10.0,
        squircle: false,
        fill: Some(scheme.surface_container_low),
        stroke: None,
    });
    list.push(PaintCommand::Text {
        x: mic_row.x + 10.0,
        y: mic_row.y + 6.5,
        max_width: mic_row.w - 20.0,
        size: 11.5,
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

    // 3. Quick Toggles Card (`Toggles.qml`: 2 rows of clean circular/morphed IconButtons)
    let toggles_y = audio_y + audio_card.h + card_gap;
    let toggles_h = (hf - frame_pad - pad) - toggles_y;
    let toggles_card = UiRect::new(cx, toggles_y, inner_w, toggles_h);
    list.push(PaintCommand::RoundedRect {
        rect: toggles_card,
        radius: 18.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    list.push(PaintCommand::Text {
        x: toggles_card.x + 14.0,
        y: toggles_card.y + 12.0,
        max_width: toggles_card.w - 28.0,
        size: 13.0,
        font: FontRole::UiBold,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: "Quick toggles".to_string(),
    });

    let toggles = build_toggle_visuals(shell_cfg, scheme, model);
    let cols = 4_usize;
    let gap = 8.0_f32;
    let cell_w = (toggles_card.w - 28.0 - gap * 3.0) / (cols as f32);
    let cell_h = ((toggles_card.h - 48.0 - gap) / 2.0).clamp(36.0, 52.0);

    for (idx, item) in toggles.iter().take(8).enumerate() {
        let row = idx / cols;
        let col = idx % cols;
        let bx = toggles_card.x + 14.0 + (col as f32) * (cell_w + gap);
        let by = toggles_card.y + 38.0 + (row as f32) * (cell_h + gap);
        let btn = UiRect::new(bx, by, cell_w, cell_h);

        list.push(PaintCommand::RoundedRect {
            rect: btn,
            radius: if item.active { 14.0 } else { cell_h * 0.5 },
            squircle: item.active,
            fill: Some(item.bg),
            stroke: item.border.map(|c| (c, 1.0)),
        });
        list.push(PaintCommand::VectorIcon {
            kind: item.icon,
            rect: UiRect::new(
                bx + (cell_w - 20.0) * 0.5,
                by + (cell_h - 20.0) * 0.5,
                20.0,
                20.0,
            ),
            color: item.fg,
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
    bg: Rgba,
    fg: Rgba,
    border: Option<Rgba>,
    active: bool,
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
                    bg: if active {
                        with_alpha(scheme.success, 0x2C)
                    } else {
                        scheme.surface_container_highest
                    },
                    fg: if active {
                        scheme.success
                    } else {
                        scheme.on_surface_variant
                    },
                    border: active.then(|| with_alpha(scheme.success, 0x66)),
                    active,
                },
                QuickToggleId::Bluetooth => ToggleVisual {
                    id: t.id,
                    icon: IconKind::Bluetooth,
                    bg: if active {
                        with_alpha(scheme.info, 0x2C)
                    } else {
                        scheme.surface_container_highest
                    },
                    fg: if active {
                        scheme.info
                    } else {
                        scheme.on_surface_variant
                    },
                    border: active.then(|| with_alpha(scheme.info, 0x66)),
                    active,
                },
                QuickToggleId::Display => ToggleVisual {
                    id: t.id,
                    icon: IconKind::Display,
                    bg: if active {
                        with_alpha(scheme.secondary, 0x2C)
                    } else {
                        scheme.surface_container_highest
                    },
                    fg: if active {
                        scheme.secondary
                    } else {
                        scheme.on_surface_variant
                    },
                    border: active.then(|| with_alpha(scheme.secondary, 0x66)),
                    active,
                },
                QuickToggleId::Rog => ToggleVisual {
                    id: t.id,
                    icon: IconKind::Rog,
                    bg: if active {
                        with_alpha(scheme.warning, 0x28)
                    } else {
                        scheme.surface_container_highest
                    },
                    fg: if active {
                        scheme.warning
                    } else {
                        scheme.on_surface_variant
                    },
                    border: active.then(|| with_alpha(scheme.warning, 0x66)),
                    active,
                },
                QuickToggleId::Mic => ToggleVisual {
                    id: t.id,
                    icon: IconKind::Mic,
                    bg: if active {
                        with_alpha(scheme.error, 0x2C)
                    } else {
                        scheme.surface_container_highest
                    },
                    fg: if active {
                        scheme.error
                    } else {
                        scheme.on_surface_variant
                    },
                    border: active.then(|| with_alpha(scheme.error, 0x66)),
                    active,
                },
                QuickToggleId::Settings => ToggleVisual {
                    id: t.id,
                    icon: IconKind::Settings,
                    bg: if active {
                        scheme.primary_container
                    } else {
                        scheme.surface_container_highest
                    },
                    fg: if active {
                        scheme.on_primary_container
                    } else {
                        scheme.on_surface_variant
                    },
                    border: active.then(|| with_alpha(scheme.primary, 0x66)),
                    active,
                },
                QuickToggleId::GameMode => ToggleVisual {
                    id: t.id,
                    icon: IconKind::GameMode,
                    bg: if active {
                        scheme.primary
                    } else {
                        scheme.surface_container_highest
                    },
                    fg: if active {
                        scheme.on_primary
                    } else {
                        scheme.on_surface_variant
                    },
                    border: None,
                    active,
                },
                QuickToggleId::Dnd => ToggleVisual {
                    id: t.id,
                    icon: IconKind::Dnd,
                    bg: if active {
                        with_alpha(scheme.tertiary, 0x2C)
                    } else {
                        scheme.surface_container_highest
                    },
                    fg: if active {
                        scheme.tertiary
                    } else {
                        scheme.on_surface_variant
                    },
                    border: active.then(|| with_alpha(scheme.tertiary, 0x66)),
                    active,
                },
                QuickToggleId::Vpn => ToggleVisual {
                    id: t.id,
                    icon: IconKind::TrayShield,
                    bg: if active {
                        with_alpha(scheme.secondary, 0x2C)
                    } else {
                        scheme.surface_container_highest
                    },
                    fg: if active {
                        scheme.secondary
                    } else {
                        scheme.on_surface_variant
                    },
                    border: active.then(|| with_alpha(scheme.secondary, 0x66)),
                    active,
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
    let h = 324.0_f32;
    let centered_x = work_x + (work_w - w) * 0.5;
    let x = match utilities_left_x {
        Some(ux) if centered_x + w > ux - 22.0 => (ux - 22.0 - w).max(work_x + 20.0),
        _ => centered_x,
    };
    let y = hf - h;
    let rect = UiRect::new(x, y, w, h);
    list.register_panel("launcher", rect);

    let bg = bezel_bg(scheme);
    let radius = 24.0_f32;
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(x, y + radius, w, h - radius),
        radius: 0.0,
        squircle: false,
        fill: Some(bg),
        stroke: None,
    });
    list.push(PaintCommand::RoundedRect {
        rect,
        radius,
        squircle: false,
        fill: Some(bg),
        stroke: None,
    });
    let fillet = 18.0_f32;
    list.push(PaintCommand::ConcaveFillet {
        x: x - fillet,
        y: hf - frame_pad - fillet,
        r: fillet,
        corner: FilletCorner::BottomRight,
        color: bg,
    });
    list.push(PaintCommand::ConcaveFillet {
        x: x + w,
        y: hf - frame_pad - fillet,
        r: fillet,
        corner: FilletCorner::BottomLeft,
        color: bg,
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
