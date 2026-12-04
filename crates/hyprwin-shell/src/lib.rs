//! Caelestia-style native UI shell (`hyprwin-shell`).

#[cfg(target_os = "windows")]
pub mod d2d_backend;
pub mod layout;
pub mod paint;
pub mod raster;
pub mod theme;

pub use layout::{SceneMode, build_scene, validate_layout_bounds};
pub use paint::{FontRole, IconKind, PaintCommand, PaintList, PanelRegion, TextAlign, UiRect};
pub use raster::{FontSet, RasterError, rasterize_paint_list, render_to_png_file};
pub use theme::{CaelestiaScheme, SchemeError};
