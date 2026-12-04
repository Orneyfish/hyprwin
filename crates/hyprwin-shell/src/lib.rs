//! Caelestia-style native UI shell (`hyprwin-shell`).

#[cfg(target_os = "windows")]
pub mod d2d_backend;
pub mod layout;
pub mod paint;
pub mod raster;
pub mod state;
pub mod theme;
pub mod verify;
#[cfg(target_os = "windows")]
pub mod win32_window;

pub use layout::{
    SceneMode, build_scene, build_scene_with_model, validate_components, validate_layout_bounds,
};
pub use paint::{
    ComponentRegion, FilletCorner, FontRole, IconKind, PaintCommand, PaintList, PanelRegion,
    TextAlign, UiRect,
};
pub use raster::{FontSet, RasterError, rasterize_paint_list, render_to_png_file};
pub use state::{
    AppBadgeRole, ComponentAction, ComponentId, DashboardTab, LauncherApp, MediaState, MediaTrack,
    ShellModel, TelemetryState, WeatherDay, WeatherState,
};
pub use theme::{CaelestiaScheme, SchemeError};
pub use verify::{ComponentCheckReport, run_component_test_suite};
