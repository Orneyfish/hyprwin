//! Integration tests exercising every individual UI component across
//! left bar/taskbar/sidebar, topbar dashboard, right quick-access sidebar/OSD, and launcher.

use hyprwin_shell::verify::{
    check_bar_active_window, check_bar_clock, check_bar_os_logo, check_bar_power_button,
    check_bar_status_icons, check_bar_system_tray, check_bar_visibility, check_bar_workspaces,
    check_launcher_search_and_rows, check_multi_resolution_and_themes, check_sidebar_audio_and_mic,
    check_sidebar_quick_toggles, check_sidebar_volume_osd, check_topbar_clock_card,
    check_topbar_dashboard_tabs, check_topbar_media_controls, check_topbar_resource_gauges,
};

#[test]
fn left_bar_visibility_hover_and_toggle() -> Result<(), String> {
    check_bar_visibility().map(|_| ())
}

#[test]
fn left_bar_os_logo_toggles_launcher() -> Result<(), String> {
    check_bar_os_logo().map(|_| ())
}

#[test]
fn left_bar_workspaces_switch_and_repaint() -> Result<(), String> {
    check_bar_workspaces().map(|_| ())
}

#[test]
fn left_bar_active_window_pill() -> Result<(), String> {
    check_bar_active_window().map(|_| ())
}

#[test]
fn left_bar_system_tray_items_and_styles() -> Result<(), String> {
    check_bar_system_tray().map(|_| ())
}

#[test]
fn left_bar_clock_toggle_and_repaint() -> Result<(), String> {
    check_bar_clock().map(|_| ())
}

#[test]
fn left_bar_status_icons_matrix() -> Result<(), String> {
    check_bar_status_icons().map(|_| ())
}

#[test]
fn left_bar_power_button_session_toggle() -> Result<(), String> {
    check_bar_power_button().map(|_| ())
}

#[test]
fn topbar_dashboard_tabs_switch() -> Result<(), String> {
    check_topbar_dashboard_tabs().map(|_| ())
}

#[test]
fn topbar_clock_telemetry_card() -> Result<(), String> {
    check_topbar_clock_card().map(|_| ())
}

#[test]
fn topbar_media_controls_and_scrub() -> Result<(), String> {
    check_topbar_media_controls().map(|_| ())
}

#[test]
fn topbar_resource_gauges_0_50_100() -> Result<(), String> {
    check_topbar_resource_gauges().map(|_| ())
}

#[test]
fn sidebar_volume_osd_levels_and_mute() -> Result<(), String> {
    check_sidebar_volume_osd().map(|_| ())
}

#[test]
fn sidebar_audio_slider_mute_and_mic_sync() -> Result<(), String> {
    check_sidebar_audio_and_mic().map(|_| ())
}

#[test]
fn sidebar_all_quick_toggles() -> Result<(), String> {
    check_sidebar_quick_toggles().map(|_| ())
}

#[test]
fn bottom_launcher_search_and_launch() -> Result<(), String> {
    check_launcher_search_and_rows().map(|_| ())
}

#[test]
fn multi_resolution_and_themes_matrix() -> Result<(), String> {
    check_multi_resolution_and_themes().map(|_| ())
}
