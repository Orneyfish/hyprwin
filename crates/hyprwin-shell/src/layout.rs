//! Caelestia UI layout builder composing the Left Bar/Taskbar, Top Dashboard,
//! Bottom-Right Quick Access Utilities, Bottom-Center Launcher, OSD, and Dwindle windows.

#![allow(clippy::cast_precision_loss, clippy::too_many_lines)]

use hyprwin_core::{
    DwindleTree, PhysicalRect, QuickToggleId, Rgba, ShellConfig, StatusIconId, WindowId,
};

use crate::paint::{IconKind, PaintCommand, PaintList, TextAlign, UiRect};
use crate::theme::{CaelestiaScheme, with_alpha};

/// Preview scene mode rendered by `hyprwin-shell`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneMode {
    /// Full showcase with Left Bar, Top Dashboard, Bottom-Right Quick Access, Launcher, OSD, and tiled windows.
    FullOverview,
    /// Clean desktop with Left Bar, Dwindle tiled windows, and floating `PiP` window.
    CleanDesktop,
}

/// Builds the complete retained [`PaintList`] for `width x height` and `scene`.
pub fn build_scene(
    width: u32,
    height: u32,
    scene: SceneMode,
    scheme: &CaelestiaScheme,
    shell_cfg: &ShellConfig,
) -> PaintList {
    let mut list = PaintList::new(width, height);
    let wf = width as f32;
    let hf = height as f32;

    list.push(PaintCommand::WallpaperBackdrop { width, height });

    let bar_w = 58.0_f32;
    let frame_pad = 10.0_f32;
    let work_x = bar_w;
    let work_y = frame_pad;
    let work_w = (wf - bar_w - frame_pad).max(320.0);
    let work_h = (hf - frame_pad * 2.0).max(240.0);

    // Tiled Dwindle windows inside the desktop work area
    draw_desktop_windows(&mut list, scheme, scene, work_x, work_y, work_w, work_h);

    // Seamless Caelestia outer shell border frame + Left Vertical Bar/Taskbar
    draw_outer_frame_and_bar(&mut list, scheme, shell_cfg, bar_w, frame_pad, wf, hf);

    if scene == SceneMode::FullOverview {
        draw_top_dashboard(&mut list, scheme, work_x, work_w, frame_pad);
        draw_right_osd(&mut list, scheme, wf, hf, frame_pad);
        draw_bottom_right_utilities(&mut list, scheme, shell_cfg, wf, hf, frame_pad);
        draw_bottom_launcher(&mut list, scheme, work_x, work_w, hf, frame_pad);
    }

    list
}

/// Validates that all registered shell panels stay strictly inside viewport bounds
/// and never overlap each other.
///
/// # Errors
/// Returns a descriptive collision/bounds error string if any panel violates invariants.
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

    Ok(())
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn draw_desktop_windows(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    scene: SceneMode,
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
    let active_border = Rgba::new(0x50, 0x45, 0x3a, 0xCC);
    let inactive_border = Rgba::new(0x3a, 0x2f, 0x26, 0x99);

    for (idx, (_, rect)) in placements.iter().enumerate() {
        let ui = UiRect::new(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
        );
        let is_active = idx == 0;
        let border = if is_active {
            active_border
        } else {
            inactive_border
        };
        list.push(PaintCommand::RoundedRect {
            rect: ui,
            radius: 18.0,
            squircle: true,
            fill: Some(with_alpha(scheme.surface_container_low, 0xD8)),
            stroke: Some((border, 1.5)),
        });

        match idx {
            0 => draw_terminal_mock(list, scheme, ui),
            1 => draw_editor_mock(list, scheme, scene, ui),
            _ => draw_telemetry_mock(list, scheme, ui),
        }
    }

    // Floating Picture-in-Picture window (pinned amber border matching rules.lua)
    // In CleanDesktop: bottom-right (72%, 72%); in FullOverview: clear of OSD & Quick Toggles
    let pip = if scene == SceneMode::CleanDesktop {
        UiRect::new(work_x + work_w * 0.72, work_y + work_h * 0.72, 360.0, 204.0)
    } else {
        UiRect::new(work_x + work_w - 442.0, work_y + 276.0, 340.0, 192.0)
    };
    list.push(PaintCommand::DropShadow {
        rect: pip,
        radius: 16.0,
        spread: 14.0,
        alpha: 0x70,
    });
    list.push(PaintCommand::RoundedRect {
        rect: pip,
        radius: 16.0,
        squircle: true,
        fill: Some(with_alpha(scheme.surface_container, 0xEC)),
        stroke: Some((with_alpha(scheme.pinned_amber, 0xCC), 2.0)),
    });
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(pip.x + 12.0, pip.y + 12.0, pip.w - 24.0, pip.h - 54.0),
        radius: 10.0,
        squircle: false,
        fill: Some(with_alpha(scheme.primary_container, 0x66)),
        stroke: None,
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Play,
        rect: UiRect::new(pip.x + pip.w * 0.5 - 14.0, pip.y + 62.0, 28.0, 28.0),
        color: scheme.primary,
    });
    list.push(PaintCommand::Text {
        x: pip.x + 14.0,
        y: pip.y + pip.h - 30.0,
        max_width: pip.w - 28.0,
        size: 13.0,
        bold: true,
        align: TextAlign::Left,
        color: scheme.pinned_amber,
        text: "Picture-in-Picture (Pinned)".to_string(),
    });
}

fn draw_terminal_mock(list: &mut PaintList, scheme: &CaelestiaScheme, ui: UiRect) {
    let lines = [
        (scheme.primary, "orneyfish@hyprwin  ~/Hyperland-for-Windows"),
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
            scheme.term_blue,
            "daemon: 11.4 MB  shell: 38.2 MB  CPU: 0.04%",
        ),
        (
            scheme.on_surface,
            "$ cargo xwin build --target x86_64-pc-windows-msvc",
        ),
        (
            scheme.term_green,
            "   Compiling hyprwin-shell (D2D1 + DComp)",
        ),
        (scheme.term_green, "    Finished `dev` target in 1.82s"),
    ];
    let start_y = ui.y + 28.0;
    for (i, (color, text)) in lines.iter().enumerate() {
        list.push(PaintCommand::Text {
            x: ui.x + 26.0,
            y: start_y + (i as f32) * 26.0,
            max_width: 550.0,
            size: 13.5,
            bold: i == 0 || i == 2,
            align: TextAlign::Left,
            color: *color,
            text: (*text).to_string(),
        });
    }
}

fn draw_editor_mock(list: &mut PaintList, scheme: &CaelestiaScheme, scene: SceneMode, ui: UiRect) {
    let lines = [
        (scheme.primary, "crates/hyprwin/src/compositor.rs"),
        (
            scheme.on_surface_variant,
            "pub fn apply_layout(&mut self) -> Result<()> {",
        ),
        (
            scheme.term_blue,
            "    self.workspaces.layout_workspace_into(",
        ),
        (
            scheme.term_blue,
            "        ws, area, 4, 5, &mut self.scratch);",
        ),
        (
            scheme.term_green,
            "    // Compensate DWMWA_EXTENDED_FRAME_BOUNDS",
        ),
        (
            scheme.on_surface,
            "    for (_, r) in &mut self.scratch { *r = r.expand(insets); }",
        ),
        (scheme.on_surface_variant, "}"),
    ];
    let start_y = if scene == SceneMode::FullOverview {
        ui.y + 276.0
    } else {
        ui.y + 28.0
    };
    for (i, (color, text)) in lines.iter().enumerate() {
        list.push(PaintCommand::Text {
            x: ui.x + 24.0,
            y: start_y + (i as f32) * 24.0,
            max_width: 455.0,
            size: 13.0,
            bold: i == 0,
            align: TextAlign::Left,
            color: *color,
            text: (*text).to_string(),
        });
    }
}

fn draw_telemetry_mock(list: &mut PaintList, scheme: &CaelestiaScheme, ui: UiRect) {
    list.push(PaintCommand::Text {
        x: ui.x + 24.0,
        y: ui.y + 32.0,
        max_width: ui.w - 48.0,
        size: 14.0,
        bold: true,
        align: TextAlign::Left,
        color: scheme.primary,
        text: "NVIDIA RTX  |  D3D11 + DirectComposition".to_string(),
    });
    list.push(PaintCommand::Text {
        x: ui.x + 24.0,
        y: ui.y + 62.0,
        max_width: ui.w - 48.0,
        size: 13.0,
        bold: false,
        align: TextAlign::Left,
        color: scheme.on_surface_variant,
        text: "Shell Mode: Winlogon\\Shell  |  G-Helper: Balanced  |  165 Hz".to_string(),
    });
}

fn draw_outer_frame_and_bar(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    shell_cfg: &ShellConfig,
    bar_w: f32,
    frame_pad: f32,
    wf: f32,
    hf: f32,
) {
    let bar_bg = with_alpha(scheme.surface, 0xEE);
    // Left vertical bar strip + thin top/right/bottom Caelestia frame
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
    // Seamless rounded bezel rim framing the inner desktop viewport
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

    list.register_panel("left_bar", UiRect::new(0.0, 0.0, bar_w, hf));

    let cx = bar_w * 0.5;

    // 1. OS Logo badge
    list.push(PaintCommand::Circle {
        cx,
        cy: 34.0,
        r: 17.0,
        fill: Some(scheme.surface_container),
        stroke: Some((with_alpha(scheme.outline_variant, 0x80), 1.0)),
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::OsLogo,
        rect: UiRect::new(cx - 10.0, 24.0, 20.0, 20.0),
        color: scheme.primary,
    });

    // 2. Workspaces pill (active elongated primary pill + occupied/empty dots)
    let ws_pill = UiRect::new(11.0, 68.0, bar_w - 22.0, 148.0);
    list.push(PaintCommand::RoundedRect {
        rect: ws_pill,
        radius: 18.0,
        squircle: false,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    let ws_ys = [84.0, 114.0, 148.0, 174.0, 198.0];
    for (idx, &wy) in ws_ys.iter().enumerate() {
        if idx == 1 {
            // Active workspace 2 pill
            list.push(PaintCommand::RoundedRect {
                rect: UiRect::new(cx - 5.5, wy - 8.0, 11.0, 26.0),
                radius: 5.5,
                squircle: false,
                fill: Some(scheme.primary),
                stroke: None,
            });
        } else {
            let color = if idx == 0 || idx == 2 {
                scheme.secondary
            } else {
                with_alpha(scheme.outline, 0x88)
            };
            list.push(PaintCommand::Circle {
                cx,
                cy: wy,
                r: if idx < 3 { 4.2 } else { 3.2 },
                fill: Some(color),
                stroke: None,
            });
        }
    }

    // 3. Active window indicator pill
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(11.0, 230.0, bar_w - 22.0, 40.0),
        radius: 16.0,
        squircle: false,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Terminal,
        rect: UiRect::new(cx - 9.0, 241.0, 18.0, 18.0),
        color: scheme.on_surface,
    });

    // 4. Recoloured System Tray pill (4 monochrome icons matching tray.background/recolour)
    let tray_pill = UiRect::new(11.0, hf - 472.0, bar_w - 22.0, 128.0);
    list.push(PaintCommand::RoundedRect {
        rect: tray_pill,
        radius: 18.0,
        squircle: false,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    let tray_icons = [
        IconKind::TraySync,
        IconKind::Music,
        IconKind::Rog,
        IconKind::TrayShield,
    ];
    for (i, icon) in tray_icons.iter().enumerate() {
        list.push(PaintCommand::VectorIcon {
            kind: *icon,
            rect: UiRect::new(cx - 8.5, tray_pill.y + 12.0 + (i as f32) * 27.0, 17.0, 17.0),
            color: scheme.secondary,
        });
    }

    // 5. Stacked Clock
    let clock_y = hf - 328.0;
    list.push(PaintCommand::Text {
        x: 0.0,
        y: clock_y,
        max_width: bar_w,
        size: 16.0,
        bold: true,
        align: TextAlign::Center,
        color: scheme.primary,
        text: "16".to_string(),
    });
    list.push(PaintCommand::Text {
        x: 0.0,
        y: clock_y + 20.0,
        max_width: bar_w,
        size: 16.0,
        bold: true,
        align: TextAlign::Center,
        color: scheme.on_surface,
        text: "08".to_string(),
    });

    // 6. Status Icons pill (driven by shell.json enabled statusIcons)
    let enabled_status: Vec<IconKind> = shell_cfg
        .bar
        .status_icons
        .iter()
        .filter(|e| e.enabled)
        .map(|e| match e.id {
            StatusIconId::LockStatus => IconKind::Lock,
            StatusIconId::Audio => IconKind::Volume,
            StatusIconId::Microphone => IconKind::Mic,
            StatusIconId::KbLayout => IconKind::Display,
            StatusIconId::Network => IconKind::Wifi,
            StatusIconId::Bluetooth => IconKind::Bluetooth,
            StatusIconId::Battery => IconKind::Battery,
        })
        .collect();
    let status_h = (enabled_status.len() as f32) * 28.0 + 20.0;
    let status_y = hf - 64.0 - status_h;
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(11.0, status_y, bar_w - 22.0, status_h),
        radius: 18.0,
        squircle: false,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    for (i, icon) in enabled_status.iter().enumerate() {
        list.push(PaintCommand::VectorIcon {
            kind: *icon,
            rect: UiRect::new(cx - 8.5, status_y + 12.0 + (i as f32) * 28.0, 17.0, 17.0),
            color: scheme.on_surface,
        });
    }

    // 7. Power Button
    let pwr_y = hf - 36.0;
    list.push(PaintCommand::Circle {
        cx,
        cy: pwr_y,
        r: 16.0,
        fill: Some(scheme.surface_container_high),
        stroke: None,
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Power,
        rect: UiRect::new(cx - 8.5, pwr_y - 8.5, 17.0, 17.0),
        color: scheme.error,
    });
}

fn draw_top_dashboard(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    work_x: f32,
    work_w: f32,
    frame_pad: f32,
) {
    let w = 680.0_f32;
    let h = 236.0_f32;
    let x = work_x + (work_w - w) * 0.5;
    let y = frame_pad;
    let rect = UiRect::new(x, y, w, h);
    list.register_panel("top_dashboard", rect);

    list.push(PaintCommand::DropShadow {
        rect,
        radius: 24.0,
        spread: 18.0,
        alpha: 0x85,
    });
    list.push(PaintCommand::RoundedRect {
        rect,
        radius: 24.0,
        squircle: true,
        fill: Some(with_alpha(scheme.surface_container_low, 0xF2)),
        stroke: Some((with_alpha(scheme.outline_variant, 0x99), 1.0)),
    });

    // Tab bar
    let tabs = ["Dash", "Media", "Performance", "Weather"];
    for (i, label) in tabs.iter().enumerate() {
        let tx = x + 18.0 + (i as f32) * 124.0;
        let tab_rect = UiRect::new(tx, y + 14.0, 114.0, 32.0);
        let active = i == 0;
        list.push(PaintCommand::RoundedRect {
            rect: tab_rect,
            radius: 16.0,
            squircle: false,
            fill: Some(if active {
                scheme.primary_container
            } else {
                scheme.surface_container
            }),
            stroke: None,
        });
        list.push(PaintCommand::Text {
            x: tab_rect.x,
            y: tab_rect.y + 8.0,
            max_width: tab_rect.w,
            size: 13.5,
            bold: active,
            align: TextAlign::Center,
            color: if active {
                scheme.on_primary_container
            } else {
                scheme.on_surface_variant
            },
            text: (*label).to_string(),
        });
    }

    // Left Card: Date & User
    let c1 = UiRect::new(x + 18.0, y + 60.0, 198.0, 158.0);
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
        bold: true,
        align: TextAlign::Left,
        color: scheme.primary,
        text: "Friday, Dec 4".to_string(),
    });
    list.push(PaintCommand::Text {
        x: c1.x + 16.0,
        y: c1.y + 44.0,
        max_width: c1.w - 32.0,
        size: 32.0,
        bold: true,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: "16:08".to_string(),
    });
    list.push(PaintCommand::Text {
        x: c1.x + 16.0,
        y: c1.y + 92.0,
        max_width: c1.w - 32.0,
        size: 12.5,
        bold: false,
        align: TextAlign::Left,
        color: scheme.on_surface_variant,
        text: "Shell: Winlogon Ready".to_string(),
    });
    list.push(PaintCommand::Text {
        x: c1.x + 16.0,
        y: c1.y + 118.0,
        max_width: c1.w - 28.0,
        size: 11.5,
        bold: false,
        align: TextAlign::Left,
        color: scheme.success,
        text: "38.2 MB RSS | 0.04% CPU".to_string(),
    });

    // Middle Card: Media Player
    let c2 = UiRect::new(c1.x + c1.w + 14.0, y + 60.0, 214.0, 158.0);
    list.push(PaintCommand::RoundedRect {
        rect: c2,
        radius: 18.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(c2.x + 14.0, c2.y + 16.0, 44.0, 44.0),
        radius: 12.0,
        squircle: true,
        fill: Some(scheme.primary_container),
        stroke: None,
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Music,
        rect: UiRect::new(c2.x + 25.0, c2.y + 27.0, 22.0, 22.0),
        color: scheme.on_primary_container,
    });
    list.push(PaintCommand::Text {
        x: c2.x + 68.0,
        y: c2.y + 19.0,
        max_width: c2.w - 82.0,
        size: 14.0,
        bold: true,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: "Espresso Dusk".to_string(),
    });
    list.push(PaintCommand::Text {
        x: c2.x + 68.0,
        y: c2.y + 40.0,
        max_width: c2.w - 82.0,
        size: 12.0,
        bold: false,
        align: TextAlign::Left,
        color: scheme.on_surface_variant,
        text: "Spotify (SMTC)".to_string(),
    });
    // Progress track
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(c2.x + 14.0, c2.y + 82.0, c2.w - 28.0, 6.0),
        radius: 3.0,
        squircle: false,
        fill: Some(scheme.surface_container_highest),
        stroke: None,
    });
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(c2.x + 14.0, c2.y + 82.0, (c2.w - 28.0) * 0.62, 6.0),
        radius: 3.0,
        squircle: false,
        fill: Some(scheme.primary),
        stroke: None,
    });
    // Media buttons
    let btn_cx = c2.x + c2.w * 0.5;
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Prev,
        rect: UiRect::new(btn_cx - 48.0, c2.y + 108.0, 20.0, 20.0),
        color: scheme.on_surface_variant,
    });
    list.push(PaintCommand::Circle {
        cx: btn_cx,
        cy: c2.y + 118.0,
        r: 18.0,
        fill: Some(scheme.primary),
        stroke: None,
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Play,
        rect: UiRect::new(btn_cx - 9.0, c2.y + 109.0, 18.0, 18.0),
        color: scheme.on_primary,
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Next,
        rect: UiRect::new(btn_cx + 28.0, c2.y + 108.0, 20.0, 20.0),
        color: scheme.on_surface_variant,
    });

    // Right Card: Resource Gauges
    let c3 = UiRect::new(c2.x + c2.w + 14.0, y + 60.0, 204.0, 158.0);
    list.push(PaintCommand::RoundedRect {
        rect: c3,
        radius: 18.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    let meters = [
        ("CPU", 0.14_f32, "14%"),
        ("RTX GPU", 0.09_f32, "9%"),
        ("RAM", 0.24_f32, "49 MB"),
    ];
    for (i, (name, frac, val)) in meters.iter().enumerate() {
        let my = c3.y + 18.0 + (i as f32) * 44.0;
        list.push(PaintCommand::Text {
            x: c3.x + 14.0,
            y: my,
            max_width: 100.0,
            size: 12.5,
            bold: true,
            align: TextAlign::Left,
            color: scheme.on_surface,
            text: (*name).to_string(),
        });
        list.push(PaintCommand::Text {
            x: c3.x + 90.0,
            y: my,
            max_width: c3.w - 104.0,
            size: 12.5,
            bold: false,
            align: TextAlign::Right,
            color: scheme.primary,
            text: (*val).to_string(),
        });
        list.push(PaintCommand::RoundedRect {
            rect: UiRect::new(c3.x + 14.0, my + 20.0, c3.w - 28.0, 7.0),
            radius: 3.5,
            squircle: false,
            fill: Some(scheme.surface_container_highest),
            stroke: None,
        });
        list.push(PaintCommand::RoundedRect {
            rect: UiRect::new(c3.x + 14.0, my + 20.0, (c3.w - 28.0) * (*frac), 7.0),
            radius: 3.5,
            squircle: false,
            fill: Some(scheme.primary),
            stroke: None,
        });
    }
}

fn draw_right_osd(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    wf: f32,
    hf: f32,
    frame_pad: f32,
) {
    let w = 54.0_f32;
    let h = 210.0_f32;
    let x = wf - frame_pad - w - 12.0;
    let y = (hf - h) * 0.44;
    let rect = UiRect::new(x, y, w, h);
    list.register_panel("osd", rect);

    list.push(PaintCommand::DropShadow {
        rect,
        radius: 26.0,
        spread: 14.0,
        alpha: 0x80,
    });
    list.push(PaintCommand::RoundedRect {
        rect,
        radius: 26.0,
        squircle: false,
        fill: Some(with_alpha(scheme.surface_container_low, 0xF2)),
        stroke: Some((with_alpha(scheme.outline_variant, 0x99), 1.0)),
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Volume,
        rect: UiRect::new(x + 17.0, y + 16.0, 20.0, 20.0),
        color: scheme.primary,
    });
    let track = UiRect::new(x + 21.0, y + 48.0, 12.0, 118.0);
    list.push(PaintCommand::RoundedRect {
        rect: track,
        radius: 6.0,
        squircle: false,
        fill: Some(scheme.surface_container_highest),
        stroke: None,
    });
    let fill_h = track.h * 0.68;
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(track.x, track.y + track.h - fill_h, track.w, fill_h),
        radius: 6.0,
        squircle: false,
        fill: Some(scheme.primary),
        stroke: None,
    });
    list.push(PaintCommand::Text {
        x,
        y: y + h - 30.0,
        max_width: w,
        size: 13.0,
        bold: true,
        align: TextAlign::Center,
        color: scheme.on_surface,
        text: "68".to_string(),
    });
}

fn draw_bottom_right_utilities(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    shell_cfg: &ShellConfig,
    wf: f32,
    hf: f32,
    frame_pad: f32,
) {
    let w = 392.0_f32;
    let h = 340.0_f32;
    let x = wf - frame_pad - w - 12.0;
    let y = hf - frame_pad - h;
    let rect = UiRect::new(x, y, w, h);
    list.register_panel("quick_access_utilities", rect);

    list.push(PaintCommand::DropShadow {
        rect,
        radius: 24.0,
        spread: 18.0,
        alpha: 0x90,
    });
    list.push(PaintCommand::RoundedRect {
        rect,
        radius: 24.0,
        squircle: true,
        fill: Some(with_alpha(scheme.surface_container_low, 0xF4)),
        stroke: Some((with_alpha(scheme.outline_variant, 0x99), 1.0)),
    });

    // Audio Card (mirrors utilities/cards/AudioCard.qml)
    let audio_card = UiRect::new(x + 14.0, y + 14.0, w - 28.0, 98.0);
    list.push(PaintCommand::RoundedRect {
        rect: audio_card,
        radius: 18.0,
        squircle: true,
        fill: Some(scheme.surface_container),
        stroke: None,
    });
    list.push(PaintCommand::Text {
        x: audio_card.x + 14.0,
        y: audio_card.y + 12.0,
        max_width: audio_card.w - 80.0,
        size: 13.5,
        bold: true,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: "Audio  |  Speakers (WASAPI)".to_string(),
    });
    list.push(PaintCommand::Text {
        x: audio_card.x + 14.0,
        y: audio_card.y + 12.0,
        max_width: audio_card.w - 28.0,
        size: 13.0,
        bold: true,
        align: TextAlign::Right,
        color: scheme.primary,
        text: "68%".to_string(),
    });
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(
            audio_card.x + 14.0,
            audio_card.y + 42.0,
            audio_card.w - 28.0,
            10.0,
        ),
        radius: 5.0,
        squircle: false,
        fill: Some(scheme.surface_container_highest),
        stroke: None,
    });
    list.push(PaintCommand::RoundedRect {
        rect: UiRect::new(
            audio_card.x + 14.0,
            audio_card.y + 42.0,
            (audio_card.w - 28.0) * 0.68,
            10.0,
        ),
        radius: 5.0,
        squircle: false,
        fill: Some(scheme.primary),
        stroke: None,
    });
    list.push(PaintCommand::Text {
        x: audio_card.x + 14.0,
        y: audio_card.y + 66.0,
        max_width: audio_card.w - 28.0,
        size: 12.0,
        bold: false,
        align: TextAlign::Left,
        color: scheme.on_surface_variant,
        text: "Mic: Array Microphone  (Active)".to_string(),
    });

    // Quick Toggles Card (mirrors utilities/cards/Toggles.qml)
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
        size: 14.0,
        bold: true,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: "Quick toggles".to_string(),
    });

    let enabled_toggles: Vec<(IconKind, &str, bool)> = shell_cfg
        .utilities_toggles_preview()
        .into_iter()
        .take(8)
        .collect();

    let cols = 4_usize;
    let gap = 10.0_f32;
    let cell_w = (toggles_card.w - 28.0 - gap * 3.0) / (cols as f32);
    let cell_h = 64.0_f32;

    for (idx, (icon, label, active)) in enabled_toggles.iter().enumerate() {
        let row = idx / cols;
        let col = idx % cols;
        let bx = toggles_card.x + 14.0 + (col as f32) * (cell_w + gap);
        let by = toggles_card.y + 44.0 + (row as f32) * (cell_h + gap);
        let btn = UiRect::new(bx, by, cell_w, cell_h);

        list.push(PaintCommand::RoundedRect {
            rect: btn,
            radius: 18.0,
            squircle: true,
            fill: Some(if *active {
                scheme.primary
            } else {
                scheme.surface_container_high
            }),
            stroke: None,
        });
        let fg = if *active {
            scheme.on_primary
        } else {
            scheme.on_surface_variant
        };
        list.push(PaintCommand::VectorIcon {
            kind: *icon,
            rect: UiRect::new(bx + cell_w * 0.5 - 10.0, by + 11.0, 20.0, 20.0),
            color: fg,
        });
        list.push(PaintCommand::Text {
            x: bx + 2.0,
            y: by + 39.0,
            max_width: cell_w - 4.0,
            size: 11.5,
            bold: *active,
            align: TextAlign::Center,
            color: fg,
            text: (*label).to_string(),
        });
    }
}

fn draw_bottom_launcher(
    list: &mut PaintList,
    scheme: &CaelestiaScheme,
    work_x: f32,
    work_w: f32,
    hf: f32,
    frame_pad: f32,
) {
    let w = 540.0_f32;
    let h = 326.0_f32;
    let x = work_x + (work_w - w) * 0.5;
    let y = hf - frame_pad - h;
    let rect = UiRect::new(x, y, w, h);
    list.register_panel("launcher", rect);

    list.push(PaintCommand::DropShadow {
        rect,
        radius: 24.0,
        spread: 18.0,
        alpha: 0x90,
    });
    list.push(PaintCommand::RoundedRect {
        rect,
        radius: 24.0,
        squircle: true,
        fill: Some(with_alpha(scheme.surface_container_low, 0xF5)),
        stroke: Some((with_alpha(scheme.outline_variant, 0x99), 1.0)),
    });

    // Search Input Pill
    let search = UiRect::new(x + 16.0, y + 16.0, w - 32.0, 44.0);
    list.push(PaintCommand::RoundedRect {
        rect: search,
        radius: 22.0,
        squircle: false,
        fill: Some(scheme.surface_container_high),
        stroke: Some((with_alpha(scheme.primary, 0x99), 1.0)),
    });
    list.push(PaintCommand::VectorIcon {
        kind: IconKind::Search,
        rect: UiRect::new(search.x + 14.0, search.y + 12.0, 20.0, 20.0),
        color: scheme.primary,
    });
    list.push(PaintCommand::Text {
        x: search.x + 44.0,
        y: search.y + 13.5,
        max_width: search.w - 140.0,
        size: 14.5,
        bold: true,
        align: TextAlign::Left,
        color: scheme.on_surface,
        text: "hypr|".to_string(),
    });
    list.push(PaintCommand::Text {
        x: search.x + search.w - 130.0,
        y: search.y + 15.0,
        max_width: 112.0,
        size: 12.0,
        bold: false,
        align: TextAlign::Right,
        color: scheme.on_surface_variant,
        text: "4 fuzzy matches".to_string(),
    });

    // App list rows
    let apps = [
        (
            IconKind::Terminal,
            "WezTerm",
            "Terminal Emulator  |  SUPER+Return",
            true,
        ),
        (
            IconKind::Code,
            "Antigravity",
            "Code Editor  |  SUPER+C",
            false,
        ),
        (
            IconKind::Rog,
            "G-Helper",
            "ROG Performance & Fans  |  XF86Launch1",
            false,
        ),
        (
            IconKind::Folder,
            "Explorer (SeparateProcess)",
            "File Browser  |  SUPER+E",
            false,
        ),
    ];

    for (i, (icon, title, subtitle, selected)) in apps.iter().enumerate() {
        let ry = y + 74.0 + (i as f32) * 58.0;
        let row = UiRect::new(x + 16.0, ry, w - 32.0, 50.0);
        list.push(PaintCommand::RoundedRect {
            rect: row,
            radius: 16.0,
            squircle: true,
            fill: Some(if *selected {
                scheme.primary_container
            } else {
                scheme.surface_container
            }),
            stroke: None,
        });
        let title_col = if *selected {
            scheme.on_primary_container
        } else {
            scheme.on_surface
        };
        let sub_col = if *selected {
            scheme.primary
        } else {
            scheme.on_surface_variant
        };
        list.push(PaintCommand::VectorIcon {
            kind: *icon,
            rect: UiRect::new(row.x + 14.0, row.y + 14.0, 22.0, 22.0),
            color: title_col,
        });
        list.push(PaintCommand::Text {
            x: row.x + 48.0,
            y: row.y + 9.0,
            max_width: row.w - 64.0,
            size: 14.0,
            bold: true,
            align: TextAlign::Left,
            color: title_col,
            text: (*title).to_string(),
        });
        list.push(PaintCommand::Text {
            x: row.x + 48.0,
            y: row.y + 28.0,
            max_width: row.w - 64.0,
            size: 11.5,
            bold: false,
            align: TextAlign::Left,
            color: sub_col,
            text: (*subtitle).to_string(),
        });
    }
}

trait ShellToggleExt {
    fn utilities_toggles_preview(&self) -> Vec<(IconKind, &'static str, bool)>;
}

impl ShellToggleExt for ShellConfig {
    fn utilities_toggles_preview(&self) -> Vec<(IconKind, &'static str, bool)> {
        self.quick_toggles
            .iter()
            .filter(|t| t.enabled)
            .map(|t| match t.id {
                QuickToggleId::Wifi => (IconKind::Wifi, "Wi-Fi", true),
                QuickToggleId::Bluetooth => (IconKind::Bluetooth, "BT", true),
                QuickToggleId::Display => (IconKind::Display, "Display", true),
                QuickToggleId::Rog => (IconKind::Rog, "ROG", true),
                QuickToggleId::Mic => (IconKind::Mic, "Mic", true),
                QuickToggleId::Settings => (IconKind::Settings, "Nexus", false),
                QuickToggleId::GameMode => (IconKind::GameMode, "Game", true),
                QuickToggleId::Dnd => (IconKind::Dnd, "DND", false),
                QuickToggleId::Vpn => (IconKind::TrayShield, "VPN", false),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_and_clean_scenes_have_zero_panel_overlaps() -> Result<(), String> {
        let scheme = CaelestiaScheme::espresso_tonalspot();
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
