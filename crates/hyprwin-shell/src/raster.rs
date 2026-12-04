//! Headless `tiny-skia` + `ab_glyph` rasterizer rendering a [`PaintList`] to RGBA / PNG.

#![allow(clippy::cast_precision_loss)]

use std::fmt;
use std::path::Path as FsPath;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use hyprwin_core::Rgba;
use tiny_skia::{
    Color, FillRule, GradientStop, LineCap, LinearGradient, Paint, Path, PathBuilder, Pixmap,
    Point, RadialGradient, SpreadMode, Stroke, Transform,
};

use crate::paint::{FilletCorner, FontRole, IconKind, PaintCommand, PaintList, TextAlign, UiRect};

/// Optional TTF font slices for UI regular, UI bold, and monospace code/numbers.
#[derive(Debug, Clone, Copy, Default)]
pub struct FontSet<'a> {
    pub ui_regular: Option<&'a [u8]>,
    pub ui_bold: Option<&'a [u8]>,
    pub mono: Option<&'a [u8]>,
}

/// Errors produced when rasterizing or saving a shell preview PNG.
#[derive(Debug)]
pub enum RasterError {
    InvalidDimensions(u32, u32),
    FontLoad(String),
    PngEncode(String),
    Io(std::io::Error),
}

impl fmt::Display for RasterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDimensions(w, h) => write!(f, "invalid raster dimensions {w}x{h}"),
            Self::FontLoad(msg) => write!(f, "failed to load font: {msg}"),
            Self::PngEncode(msg) => write!(f, "PNG encode failed: {msg}"),
            Self::Io(err) => write!(f, "I/O error: {err}"),
        }
    }
}

impl std::error::Error for RasterError {}

impl From<std::io::Error> for RasterError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

struct LoadedFonts<'a> {
    ui_regular: Option<FontRef<'a>>,
    ui_bold: Option<FontRef<'a>>,
    mono: Option<FontRef<'a>>,
}

impl<'a> LoadedFonts<'a> {
    fn from_set(set: FontSet<'a>) -> Result<Self, RasterError> {
        let parse = |opt: Option<&'a [u8]>| -> Result<Option<FontRef<'a>>, RasterError> {
            match opt {
                Some(b) => Ok(Some(
                    FontRef::try_from_slice(b).map_err(|e| RasterError::FontLoad(e.to_string()))?,
                )),
                None => Ok(None),
            }
        };
        Ok(Self {
            ui_regular: parse(set.ui_regular)?,
            ui_bold: parse(set.ui_bold)?,
            mono: parse(set.mono)?,
        })
    }

    fn resolve(&self, role: FontRole) -> Option<&FontRef<'a>> {
        match role {
            FontRole::UiRegular => self
                .ui_regular
                .as_ref()
                .or(self.mono.as_ref())
                .or(self.ui_bold.as_ref()),
            FontRole::UiBold => self
                .ui_bold
                .as_ref()
                .or(self.ui_regular.as_ref())
                .or(self.mono.as_ref()),
            FontRole::Mono => self
                .mono
                .as_ref()
                .or(self.ui_regular.as_ref())
                .or(self.ui_bold.as_ref()),
        }
    }
}

/// Rasterizes `list` into an RGBA [`Pixmap`] using `fonts`.
///
/// # Errors
/// Returns [`RasterError`] if dimensions are invalid or font bytes cannot be parsed.
#[allow(clippy::too_many_lines)]
pub fn rasterize_paint_list(list: &PaintList, fonts: FontSet<'_>) -> Result<Pixmap, RasterError> {
    let mut pixmap = Pixmap::new(list.width, list.height)
        .ok_or(RasterError::InvalidDimensions(list.width, list.height))?;
    let loaded = LoadedFonts::from_set(fonts)?;

    for cmd in &list.commands {
        match cmd {
            PaintCommand::WallpaperBackdrop { width, height } => {
                draw_wallpaper(&mut pixmap, list, *width, *height);
            }
            PaintCommand::DropShadow {
                rect,
                radius,
                spread,
                alpha,
            } => draw_shadow(&mut pixmap, *rect, *radius, *spread, *alpha),
            PaintCommand::RoundedRect {
                rect,
                radius,
                squircle,
                fill,
                stroke,
            } => draw_rounded_rect(&mut pixmap, *rect, *radius, *squircle, *fill, *stroke),
            PaintCommand::GradientRect {
                rect,
                radius,
                squircle,
                start,
                end,
                horizontal,
            } => draw_gradient_rect(
                &mut pixmap,
                *rect,
                *radius,
                *squircle,
                *start,
                *end,
                *horizontal,
            ),
            PaintCommand::SpecularRim {
                rect,
                radius,
                color,
            } => {
                let inset = *radius * 0.55;
                draw_line(
                    &mut pixmap,
                    rect.x + inset,
                    rect.y + 1.0,
                    rect.x + rect.w - inset,
                    rect.y + 1.0,
                    *color,
                    1.0,
                );
            }
            PaintCommand::Circle {
                cx,
                cy,
                r,
                fill,
                stroke,
            } => draw_circle(&mut pixmap, *cx, *cy, *r, *fill, *stroke),
            PaintCommand::Line {
                x1,
                y1,
                x2,
                y2,
                color,
                width,
            } => draw_line(&mut pixmap, *x1, *y1, *x2, *y2, *color, *width),
            PaintCommand::Text {
                x,
                y,
                max_width,
                size,
                font,
                align,
                color,
                text,
            } => draw_text(
                &mut pixmap,
                loaded.resolve(*font),
                &TextRun {
                    x: *x,
                    y: *y,
                    max_width: *max_width,
                    size: *size,
                    bold: *font == FontRole::UiBold,
                    align: *align,
                    color: *color,
                    text,
                },
            ),
            PaintCommand::VectorIcon { kind, rect, color } => {
                draw_icon(&mut pixmap, *kind, *rect, *color);
            }
            PaintCommand::Arc {
                cx,
                cy,
                r,
                start_deg,
                sweep_deg,
                stroke_width,
                color,
            } => draw_arc(
                &mut pixmap,
                *cx,
                *cy,
                *r,
                *start_deg,
                *sweep_deg,
                *stroke_width,
                *color,
            ),
            PaintCommand::ScallopedBadge {
                cx,
                cy,
                r,
                lobes,
                depth,
                fill,
                stroke,
            } => draw_scalloped_badge(&mut pixmap, *cx, *cy, *r, *lobes, *depth, *fill, *stroke),
            PaintCommand::Sparkline {
                rect,
                values,
                stroke_color,
                fill_color,
                stroke_width,
            } => draw_sparkline(
                &mut pixmap,
                *rect,
                values,
                *stroke_color,
                *fill_color,
                *stroke_width,
            ),
            PaintCommand::ConcaveFillet {
                x,
                y,
                r,
                corner,
                color,
            } => draw_concave_fillet(&mut pixmap, *x, *y, *r, *corner, *color),
        }
    }

    Ok(pixmap)
}

/// Rasterizes `list` and writes an RGBA PNG file to `out_path`.
///
/// # Errors
/// Returns [`RasterError`] on invalid dimensions, font parse failure, or PNG write failure.
pub fn render_to_png_file(
    list: &PaintList,
    fonts: FontSet<'_>,
    out_path: &FsPath,
) -> Result<(), RasterError> {
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let pixmap = rasterize_paint_list(list, fonts)?;
    pixmap
        .save_png(out_path)
        .map_err(|e| RasterError::PngEncode(e.to_string()))
}

fn to_skia_color(c: Rgba) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a)
}

fn draw_wallpaper(pixmap: &mut Pixmap, list: &PaintList, width: u32, height: u32) {
    let wf = width as f32;
    let hf = height as f32;

    if let Some(grad) = LinearGradient::new(
        Point::from_xy(0.0, 0.0),
        Point::from_xy(wf, hf),
        vec![
            GradientStop::new(0.0, to_skia_color(list.backdrop_top)),
            GradientStop::new(0.5, to_skia_color(list.backdrop_mid)),
            GradientStop::new(1.0, to_skia_color(list.backdrop_bottom)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let paint = Paint {
            shader: grad,
            ..Paint::default()
        };
        if let Some(rect) = tiny_skia::Rect::from_xywh(0.0, 0.0, wf, hf) {
            pixmap.fill_rect(rect, &paint, Transform::identity(), None);
        }
    }

    // Cool aurora bloom upper-right
    if let Some(cool) = RadialGradient::new(
        Point::from_xy(wf * 0.72, hf * 0.28),
        Point::from_xy(wf * 0.72, hf * 0.28),
        wf * 0.45,
        vec![
            GradientStop::new(0.0, to_skia_color(list.glow_cool)),
            GradientStop::new(
                0.55,
                Color::from_rgba8(
                    list.glow_cool.r,
                    list.glow_cool.g,
                    list.glow_cool.b,
                    list.glow_cool.a / 3,
                ),
            ),
            GradientStop::new(1.0, Color::from_rgba8(0, 0, 0, 0)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let paint = Paint {
            shader: cool,
            ..Paint::default()
        };
        if let Some(rect) = tiny_skia::Rect::from_xywh(0.0, 0.0, wf, hf) {
            pixmap.fill_rect(rect, &paint, Transform::identity(), None);
        }
    }

    // Subtle warm horizon bloom lower-left
    if let Some(warm) = RadialGradient::new(
        Point::from_xy(wf * 0.28, hf * 0.78),
        Point::from_xy(wf * 0.28, hf * 0.78),
        wf * 0.38,
        vec![
            GradientStop::new(0.0, to_skia_color(list.glow_warm)),
            GradientStop::new(1.0, Color::from_rgba8(0, 0, 0, 0)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let paint = Paint {
            shader: warm,
            ..Paint::default()
        };
        if let Some(rect) = tiny_skia::Rect::from_xywh(0.0, 0.0, wf, hf) {
            pixmap.fill_rect(rect, &paint, Transform::identity(), None);
        }
    }
}

fn draw_shadow(pixmap: &mut Pixmap, rect: UiRect, radius: f32, spread: f32, alpha: u8) {
    const STEPS: u32 = 4;
    for step in 0..STEPS {
        let t = (step as f32 + 1.0) / (STEPS as f32);
        let expand = spread * t;
        let step_alpha = u8::try_from((u32::from(alpha) / (STEPS + 1)).max(4)).unwrap_or(16);
        let r = UiRect::new(
            rect.x - expand * 0.5,
            rect.y - expand * 0.35 + 4.0,
            rect.w + expand,
            rect.h + expand,
        );
        draw_rounded_rect(
            pixmap,
            r,
            radius + expand * 0.3,
            false,
            Some(Rgba::new(0, 0, 0, step_alpha)),
            None,
        );
    }
}

fn draw_rounded_rect(
    pixmap: &mut Pixmap,
    rect: UiRect,
    radius: f32,
    squircle: bool,
    fill: Option<Rgba>,
    stroke: Option<(Rgba, f32)>,
) {
    let Some(path) = build_rounded_rect_path(rect, radius, squircle) else {
        return;
    };
    if let Some(color) = fill {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(to_skia_color(color));
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    if let Some((color, width)) = stroke {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(to_skia_color(color));
        let stroke_style = Stroke {
            width,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint, &stroke_style, Transform::identity(), None);
    }
}

fn draw_gradient_rect(
    pixmap: &mut Pixmap,
    rect: UiRect,
    radius: f32,
    squircle: bool,
    start: Rgba,
    end: Rgba,
    horizontal: bool,
) {
    let Some(path) = build_rounded_rect_path(rect, radius, squircle) else {
        return;
    };
    let (p0, p1) = if horizontal {
        (
            Point::from_xy(rect.x, rect.y),
            Point::from_xy(rect.x + rect.w, rect.y),
        )
    } else {
        (
            Point::from_xy(rect.x, rect.y),
            Point::from_xy(rect.x, rect.y + rect.h),
        )
    };
    if let Some(grad) = LinearGradient::new(
        p0,
        p1,
        vec![
            GradientStop::new(0.0, to_skia_color(start)),
            GradientStop::new(1.0, to_skia_color(end)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    ) {
        let paint = Paint {
            anti_alias: true,
            shader: grad,
            ..Paint::default()
        };
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn build_rounded_rect_path(rect: UiRect, radius: f32, squircle: bool) -> Option<Path> {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return None;
    }
    let r = radius.min(rect.w * 0.5).min(rect.h * 0.5).max(0.0);
    let mut pb = PathBuilder::new();
    if r <= 0.5 {
        pb.push_rect(tiny_skia::Rect::from_xywh(rect.x, rect.y, rect.w, rect.h)?);
        return pb.finish();
    }

    let k = if squircle { 0.68 } else { 0.552_28 };
    let c = r * k;
    let x0 = rect.x;
    let y0 = rect.y;
    let x1 = rect.x + rect.w;
    let y1 = rect.y + rect.h;

    pb.move_to(x0 + r, y0);
    pb.line_to(x1 - r, y0);
    pb.cubic_to(x1 - r + c, y0, x1, y0 + r - c, x1, y0 + r);
    pb.line_to(x1, y1 - r);
    pb.cubic_to(x1, y1 - r + c, x1 - r + c, y1, x1 - r, y1);
    pb.line_to(x0 + r, y1);
    pb.cubic_to(x0 + r - c, y1, x0, y1 - r + c, x0, y1 - r);
    pb.line_to(x0, y0 + r);
    pb.cubic_to(x0, y0 + r - c, x0 + r - c, y0, x0 + r, y0);
    pb.close();
    pb.finish()
}

fn draw_circle(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    r: f32,
    fill: Option<Rgba>,
    stroke: Option<(Rgba, f32)>,
) {
    let Some(path) = PathBuilder::from_circle(cx, cy, r) else {
        return;
    };
    if let Some(color) = fill {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(to_skia_color(color));
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    if let Some((color, width)) = stroke {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(to_skia_color(color));
        let style = Stroke {
            width,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &paint, &style, Transform::identity(), None);
    }
}

fn draw_line(pixmap: &mut Pixmap, x1: f32, y1: f32, x2: f32, y2: f32, color: Rgba, width: f32) {
    let mut pb = PathBuilder::new();
    pb.move_to(x1, y1);
    pb.line_to(x2, y2);
    let Some(path) = pb.finish() else {
        return;
    };
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(to_skia_color(color));
    let style = Stroke {
        width,
        line_cap: LineCap::Round,
        ..Stroke::default()
    };
    pixmap.stroke_path(&path, &paint, &style, Transform::identity(), None);
}

#[allow(clippy::too_many_arguments)]
fn draw_arc(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    r: f32,
    start_deg: f32,
    sweep_deg: f32,
    stroke_width: f32,
    color: Rgba,
) {
    const SEGMENTS: usize = 48;
    if r <= 0.5 || sweep_deg.abs() <= 0.5 {
        return;
    }
    let mut pb = PathBuilder::new();
    for i in 0..=SEGMENTS {
        let t = (i as f32) / (SEGMENTS as f32);
        let rad = (start_deg + sweep_deg * t).to_radians();
        let px = cx + r * rad.cos();
        let py = cy + r * rad.sin();
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
    let Some(path) = pb.finish() else {
        return;
    };
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(to_skia_color(color));
    let style = Stroke {
        width: stroke_width,
        line_cap: LineCap::Round,
        ..Stroke::default()
    };
    pixmap.stroke_path(&path, &paint, &style, Transform::identity(), None);
}

#[allow(clippy::too_many_arguments)]
fn draw_scalloped_badge(
    pixmap: &mut Pixmap,
    cx: f32,
    cy: f32,
    r: f32,
    lobes: u8,
    depth: f32,
    fill: Rgba,
    stroke: Option<(Rgba, f32)>,
) {
    const SAMPLES: usize = 96;
    if r <= 1.0 {
        return;
    }
    let lobe_f = f32::from(lobes.max(3));
    let phase = if lobes == 4 {
        std::f32::consts::FRAC_PI_4
    } else {
        0.0
    };
    let mut pb = PathBuilder::new();
    for i in 0..SAMPLES {
        let theta = ((i as f32) / (SAMPLES as f32)) * std::f32::consts::TAU;
        let radial = r * (1.0 + depth * (lobe_f * (theta - phase)).cos());
        let px = cx + radial * theta.cos();
        let py = cy + radial * theta.sin();
        if i == 0 {
            pb.move_to(px, py);
        } else {
            pb.line_to(px, py);
        }
    }
    pb.close();
    let Some(path) = pb.finish() else {
        return;
    };

    let mut fill_paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    fill_paint.set_color(to_skia_color(fill));
    pixmap.fill_path(
        &path,
        &fill_paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );

    if let Some((col, sw)) = stroke {
        let mut stroke_paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        stroke_paint.set_color(to_skia_color(col));
        let style = Stroke {
            width: sw,
            ..Stroke::default()
        };
        pixmap.stroke_path(&path, &stroke_paint, &style, Transform::identity(), None);
    }
}

fn draw_sparkline(
    pixmap: &mut Pixmap,
    rect: UiRect,
    values: &[f32],
    stroke_color: Rgba,
    fill_color: Rgba,
    stroke_width: f32,
) {
    if values.len() < 2 || rect.w <= 2.0 || rect.h <= 2.0 {
        return;
    }
    let bottom = rect.y + rect.h;
    let step = rect.w / ((values.len() - 1) as f32);

    let point_at = |idx: usize, val: f32| -> (f32, f32) {
        let clamped = val.clamp(0.0, 1.0);
        let px = rect.x + (idx as f32) * step;
        let py = rect.y + (1.0 - clamped) * (rect.h - 2.0) + 1.0;
        (px, py)
    };

    let mut fill_pb = PathBuilder::new();
    let mut line_pb = PathBuilder::new();
    for (idx, &val) in values.iter().enumerate() {
        let (px, py) = point_at(idx, val);
        if idx == 0 {
            fill_pb.move_to(px, bottom);
            fill_pb.line_to(px, py);
            line_pb.move_to(px, py);
        } else {
            fill_pb.line_to(px, py);
            line_pb.line_to(px, py);
        }
    }
    fill_pb.line_to(rect.x + rect.w, bottom);
    fill_pb.close();

    if let Some(fill_path) = fill_pb.finish() {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(to_skia_color(fill_color));
        pixmap.fill_path(
            &fill_path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }

    if let Some(line_path) = line_pb.finish() {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(to_skia_color(stroke_color));
        let style = Stroke {
            width: stroke_width,
            line_cap: LineCap::Round,
            ..Stroke::default()
        };
        pixmap.stroke_path(&line_path, &paint, &style, Transform::identity(), None);
    }
}

fn draw_concave_fillet(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    r: f32,
    corner: FilletCorner,
    color: Rgba,
) {
    if r <= 0.5 {
        return;
    }
    let k = r * 0.552_28;
    let mut pb = PathBuilder::new();
    match corner {
        FilletCorner::TopLeft => {
            pb.move_to(x, y);
            pb.line_to(x + r, y);
            pb.cubic_to(x + r - k, y, x, y + r - k, x, y + r);
        }
        FilletCorner::TopRight => {
            pb.move_to(x + r, y);
            pb.line_to(x + r, y + r);
            pb.cubic_to(x + r, y + r - k, x + k, y, x, y);
        }
        FilletCorner::BottomLeft => {
            pb.move_to(x, y + r);
            pb.line_to(x, y);
            pb.cubic_to(x, y + k, x + r - k, y + r, x + r, y + r);
        }
        FilletCorner::BottomRight => {
            pb.move_to(x + r, y + r);
            pb.line_to(x, y + r);
            pb.cubic_to(x + k, y + r, x + r, y + k, x + r, y);
        }
    }
    pb.close();
    if let Some(path) = pb.finish() {
        let mut paint = Paint {
            anti_alias: true,
            ..Paint::default()
        };
        paint.set_color(to_skia_color(color));
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

struct TextRun<'a> {
    x: f32,
    y: f32,
    max_width: f32,
    size: f32,
    bold: bool,
    align: TextAlign,
    color: Rgba,
    text: &'a str,
}

fn draw_text(pixmap: &mut Pixmap, font: Option<&FontRef<'_>>, run: &TextRun<'_>) {
    let Some(f) = font else {
        draw_fallback_text_blocks(pixmap, run);
        return;
    };

    let px = PxScale::from(run.size * 1.18);
    let scaled = f.as_scaled(px);
    let mut glyphs = Vec::with_capacity(run.text.len());
    let mut pen_x = 0.0_f32;
    let mut prev_id = None;

    for ch in run.text.chars() {
        let id = scaled.glyph_id(ch);
        if let Some(prev) = prev_id {
            pen_x += scaled.kern(prev, id);
        }
        let adv = scaled.h_advance(id);
        if pen_x + adv > run.max_width && run.max_width > 24.0 {
            break;
        }
        glyphs.push(id.with_scale_and_position(px, ab_glyph::point(pen_x, scaled.ascent())));
        pen_x += adv;
        prev_id = Some(id);
    }

    let offset_x = match run.align {
        TextAlign::Left => run.x,
        TextAlign::Center => run.x + (run.max_width - pen_x).max(0.0) * 0.5,
        TextAlign::Right => run.x + (run.max_width - pen_x).max(0.0),
    };

    let pw = pixmap.width();
    let ph = pixmap.height();
    let data = pixmap.data_mut();

    for glyph in glyphs {
        if let Some(outlined) = f.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, cov| {
                let boosted = if run.bold { (cov * 1.15).min(1.0) } else { cov };
                let px_x = (offset_x + bounds.min.x + gx as f32).round();
                let px_y = (run.y + bounds.min.y + gy as f32).round();
                if px_x < 0.0 || px_y < 0.0 {
                    return;
                }
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                let (ux, uy) = (px_x as u32, px_y as u32);
                if ux < pw && uy < ph {
                    blend_pixel(data, pw, ux, uy, run.color, boosted);
                }
            });
        }
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn blend_pixel(data: &mut [u8], width: u32, x: u32, y: u32, color: Rgba, coverage: f32) {
    let idx = ((y * width + x) * 4) as usize;
    if idx + 3 >= data.len() {
        return;
    }
    let a = (f32::from(color.a) / 255.0) * coverage.clamp(0.0, 1.0);
    if a <= 0.002 {
        return;
    }
    let inv = 1.0 - a;
    data[idx] = (f32::from(color.r) * a + f32::from(data[idx]) * inv).round() as u8;
    data[idx + 1] = (f32::from(color.g) * a + f32::from(data[idx + 1]) * inv).round() as u8;
    data[idx + 2] = (f32::from(color.b) * a + f32::from(data[idx + 2]) * inv).round() as u8;
    data[idx + 3] = (255.0 * a + f32::from(data[idx + 3]) * inv).round() as u8;
}

fn draw_fallback_text_blocks(pixmap: &mut Pixmap, run: &TextRun<'_>) {
    let w = ((run.text.len() as f32) * (run.size * 0.52))
        .min(run.max_width)
        .max(8.0);
    let rx = match run.align {
        TextAlign::Left => run.x,
        TextAlign::Center => run.x + (run.max_width - w).max(0.0) * 0.5,
        TextAlign::Right => run.x + (run.max_width - w).max(0.0),
    };
    let max_h = (run.size * 0.65).max(4.0);
    let color = Rgba::new(run.color.r, run.color.g, run.color.b, run.color.a / 2);
    let count = run.text.chars().count().clamp(1, 24);
    let step = w / (count as f32);
    let seg_w = (step * 0.72).max(2.0);

    for (idx, ch) in run.text.chars().take(count).enumerate() {
        let code = u32::from(ch);
        let h_frac = 0.45 + ((code % 5) as f32) * 0.12;
        let seg_h = (max_h * h_frac).max(2.5);
        let y_off = if (code & 1) == 0 {
            0.12 * run.size
        } else {
            0.22 * run.size
        };
        draw_rounded_rect(
            pixmap,
            UiRect::new(rx + (idx as f32) * step, run.y + y_off, seg_w, seg_h),
            1.5,
            false,
            Some(color),
            None,
        );
    }
}

#[allow(clippy::too_many_lines)]
fn draw_icon(pixmap: &mut Pixmap, kind: IconKind, r: UiRect, color: Rgba) {
    let cx = r.x + r.w * 0.5;
    let cy = r.y + r.h * 0.5;
    let s = r.w.min(r.h);
    let sw = (s * 0.11).max(1.5);

    match kind {
        IconKind::OsLogo => {
            draw_circle(pixmap, cx, cy, s * 0.38, None, Some((color, sw)));
            draw_line(
                pixmap,
                cx - s * 0.16,
                cy - s * 0.16,
                cx + s * 0.16,
                cy + s * 0.16,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx + s * 0.16,
                cy - s * 0.16,
                cx - s * 0.16,
                cy + s * 0.16,
                color,
                sw,
            );
        }
        IconKind::Wifi => {
            draw_circle(pixmap, cx, cy + s * 0.25, sw * 0.9, Some(color), None);
            draw_line(
                pixmap,
                cx - s * 0.25,
                cy + s * 0.05,
                cx,
                cy - s * 0.08,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx,
                cy - s * 0.08,
                cx + s * 0.25,
                cy + s * 0.05,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx - s * 0.38,
                cy - s * 0.12,
                cx,
                cy - s * 0.30,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx,
                cy - s * 0.30,
                cx + s * 0.38,
                cy - s * 0.12,
                color,
                sw,
            );
        }
        IconKind::Bluetooth => {
            draw_line(pixmap, cx, cy - s * 0.38, cx, cy + s * 0.38, color, sw);
            draw_line(
                pixmap,
                cx,
                cy - s * 0.38,
                cx + s * 0.22,
                cy - s * 0.16,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx + s * 0.22,
                cy - s * 0.16,
                cx - s * 0.20,
                cy + s * 0.16,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx - s * 0.20,
                cy - s * 0.16,
                cx + s * 0.22,
                cy + s * 0.16,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx + s * 0.22,
                cy + s * 0.16,
                cx,
                cy + s * 0.38,
                color,
                sw,
            );
        }
        IconKind::Display => {
            draw_rounded_rect(
                pixmap,
                UiRect::new(r.x + s * 0.1, r.y + s * 0.14, s * 0.8, s * 0.56),
                2.5,
                false,
                None,
                Some((color, sw)),
            );
            draw_line(
                pixmap,
                cx - s * 0.18,
                r.y + s * 0.84,
                cx + s * 0.18,
                r.y + s * 0.84,
                color,
                sw,
            );
        }
        IconKind::Rog | IconKind::GameMode => {
            draw_rounded_rect(
                pixmap,
                UiRect::new(r.x + s * 0.12, r.y + s * 0.24, s * 0.76, s * 0.52),
                6.0,
                false,
                None,
                Some((color, sw)),
            );
            draw_circle(pixmap, cx - s * 0.16, cy, sw * 0.8, Some(color), None);
            draw_circle(pixmap, cx + s * 0.16, cy, sw * 0.8, Some(color), None);
        }
        IconKind::Mic => {
            draw_rounded_rect(
                pixmap,
                UiRect::new(cx - s * 0.16, r.y + s * 0.12, s * 0.32, s * 0.48),
                s * 0.16,
                false,
                Some(color),
                None,
            );
            draw_line(pixmap, cx, r.y + s * 0.65, cx, r.y + s * 0.86, color, sw);
            draw_line(
                pixmap,
                cx - s * 0.2,
                r.y + s * 0.86,
                cx + s * 0.2,
                r.y + s * 0.86,
                color,
                sw,
            );
        }
        IconKind::Settings => {
            draw_circle(pixmap, cx, cy, s * 0.28, None, Some((color, sw)));
            draw_circle(pixmap, cx, cy, s * 0.10, Some(color), None);
        }
        IconKind::Dnd => {
            draw_circle(pixmap, cx, cy, s * 0.32, None, Some((color, sw)));
            draw_line(
                pixmap,
                cx - s * 0.22,
                cy - s * 0.22,
                cx + s * 0.22,
                cy + s * 0.22,
                color,
                sw,
            );
        }
        IconKind::Volume => {
            draw_rounded_rect(
                pixmap,
                UiRect::new(r.x + s * 0.15, cy - s * 0.18, s * 0.26, s * 0.36),
                2.0,
                false,
                Some(color),
                None,
            );
            draw_line(
                pixmap,
                cx + s * 0.08,
                cy - s * 0.25,
                cx + s * 0.26,
                cy,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx + s * 0.26,
                cy,
                cx + s * 0.08,
                cy + s * 0.25,
                color,
                sw,
            );
        }
        IconKind::VolumeMuted => {
            draw_rounded_rect(
                pixmap,
                UiRect::new(r.x + s * 0.15, cy - s * 0.18, s * 0.26, s * 0.36),
                2.0,
                false,
                Some(color),
                None,
            );
            draw_line(
                pixmap,
                r.x + s * 0.16,
                r.y + s * 0.16,
                r.x + s * 0.84,
                r.y + s * 0.84,
                color,
                sw,
            );
        }
        IconKind::Battery => {
            draw_rounded_rect(
                pixmap,
                UiRect::new(r.x + s * 0.12, r.y + s * 0.26, s * 0.68, s * 0.48),
                2.5,
                false,
                None,
                Some((color, sw)),
            );
            draw_rounded_rect(
                pixmap,
                UiRect::new(r.x + s * 0.20, r.y + s * 0.34, s * 0.44, s * 0.32),
                1.5,
                false,
                Some(color),
                None,
            );
        }
        IconKind::Lock | IconKind::TrayShield => {
            draw_rounded_rect(
                pixmap,
                UiRect::new(cx - s * 0.26, cy - s * 0.05, s * 0.52, s * 0.42),
                3.0,
                false,
                Some(color),
                None,
            );
            draw_circle(pixmap, cx, cy - s * 0.14, s * 0.18, None, Some((color, sw)));
        }
        IconKind::Power => {
            draw_circle(pixmap, cx, cy + s * 0.04, s * 0.30, None, Some((color, sw)));
            draw_line(pixmap, cx, r.y + s * 0.10, cx, cy, color, sw);
        }
        IconKind::Search => {
            draw_circle(
                pixmap,
                cx - s * 0.08,
                cy - s * 0.08,
                s * 0.26,
                None,
                Some((color, sw)),
            );
            draw_line(
                pixmap,
                cx + s * 0.10,
                cy + s * 0.10,
                cx + s * 0.34,
                cy + s * 0.34,
                color,
                sw,
            );
        }
        IconKind::Play => {
            let mut pb = PathBuilder::new();
            pb.move_to(cx - s * 0.18, cy - s * 0.26);
            pb.line_to(cx + s * 0.28, cy);
            pb.line_to(cx - s * 0.18, cy + s * 0.26);
            pb.close();
            if let Some(path) = pb.finish() {
                let mut paint = Paint {
                    anti_alias: true,
                    ..Paint::default()
                };
                paint.set_color(to_skia_color(color));
                pixmap.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
        IconKind::Pause => {
            let bar_w = (s * 0.16).max(2.0);
            let bar_h = s * 0.52;
            draw_rounded_rect(
                pixmap,
                UiRect::new(cx - s * 0.22, cy - bar_h * 0.5, bar_w, bar_h),
                1.5,
                false,
                Some(color),
                None,
            );
            draw_rounded_rect(
                pixmap,
                UiRect::new(cx + s * 0.06, cy - bar_h * 0.5, bar_w, bar_h),
                1.5,
                false,
                Some(color),
                None,
            );
        }
        IconKind::Prev => {
            draw_line(
                pixmap,
                cx - s * 0.22,
                cy - s * 0.22,
                cx - s * 0.22,
                cy + s * 0.22,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx + s * 0.20,
                cy - s * 0.20,
                cx - s * 0.12,
                cy,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx - s * 0.12,
                cy,
                cx + s * 0.20,
                cy + s * 0.20,
                color,
                sw,
            );
        }
        IconKind::Next => {
            draw_line(
                pixmap,
                cx + s * 0.22,
                cy - s * 0.22,
                cx + s * 0.22,
                cy + s * 0.22,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx - s * 0.20,
                cy - s * 0.20,
                cx + s * 0.12,
                cy,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx + s * 0.12,
                cy,
                cx - s * 0.20,
                cy + s * 0.20,
                color,
                sw,
            );
        }
        IconKind::Terminal => {
            draw_rounded_rect(
                pixmap,
                UiRect::new(r.x + s * 0.10, r.y + s * 0.16, s * 0.80, s * 0.68),
                3.0,
                false,
                None,
                Some((color, sw)),
            );
            draw_line(
                pixmap,
                r.x + s * 0.26,
                r.y + s * 0.38,
                r.x + s * 0.44,
                cy,
                color,
                sw,
            );
            draw_line(
                pixmap,
                r.x + s * 0.44,
                cy,
                r.x + s * 0.26,
                r.y + s * 0.62,
                color,
                sw,
            );
        }
        IconKind::Code | IconKind::TraySync => {
            draw_line(
                pixmap,
                cx - s * 0.14,
                cy - s * 0.24,
                cx - s * 0.34,
                cy,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx - s * 0.34,
                cy,
                cx - s * 0.14,
                cy + s * 0.24,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx + s * 0.14,
                cy - s * 0.24,
                cx + s * 0.34,
                cy,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx + s * 0.34,
                cy,
                cx + s * 0.14,
                cy + s * 0.24,
                color,
                sw,
            );
        }
        IconKind::Browser => {
            let rad = s * 0.36;
            draw_circle(pixmap, cx, cy, rad, None, Some((color, sw)));
            draw_line(pixmap, cx - rad, cy, cx + rad, cy, color, sw);
            draw_line(pixmap, cx, cy - rad, cx, cy + rad, color, sw);
        }
        IconKind::Music => {
            draw_circle(
                pixmap,
                cx - s * 0.16,
                cy + s * 0.22,
                s * 0.14,
                Some(color),
                None,
            );
            draw_line(
                pixmap,
                cx - s * 0.04,
                cy + s * 0.22,
                cx - s * 0.04,
                cy - s * 0.28,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx - s * 0.04,
                cy - s * 0.28,
                cx + s * 0.24,
                cy - s * 0.16,
                color,
                sw,
            );
        }
        IconKind::Folder => {
            draw_rounded_rect(
                pixmap,
                UiRect::new(r.x + s * 0.10, r.y + s * 0.26, s * 0.80, s * 0.56),
                3.0,
                false,
                None,
                Some((color, sw)),
            );
            draw_line(
                pixmap,
                r.x + s * 0.14,
                r.y + s * 0.22,
                r.x + s * 0.44,
                r.y + s * 0.22,
                color,
                sw,
            );
        }
        IconKind::CpuChip => {
            draw_rounded_rect(
                pixmap,
                UiRect::new(r.x + s * 0.24, r.y + s * 0.24, s * 0.52, s * 0.52),
                2.5,
                false,
                None,
                Some((color, sw)),
            );
            draw_rounded_rect(
                pixmap,
                UiRect::new(cx - s * 0.10, cy - s * 0.10, s * 0.20, s * 0.20),
                1.0,
                false,
                Some(color),
                None,
            );
            for offset in [-0.14_f32, 0.14_f32] {
                draw_line(
                    pixmap,
                    cx + s * offset,
                    r.y + s * 0.10,
                    cx + s * offset,
                    r.y + s * 0.22,
                    color,
                    sw,
                );
                draw_line(
                    pixmap,
                    cx + s * offset,
                    r.y + s * 0.78,
                    cx + s * offset,
                    r.y + s * 0.90,
                    color,
                    sw,
                );
                draw_line(
                    pixmap,
                    r.x + s * 0.10,
                    cy + s * offset,
                    r.x + s * 0.22,
                    cy + s * offset,
                    color,
                    sw,
                );
                draw_line(
                    pixmap,
                    r.x + s * 0.78,
                    cy + s * offset,
                    r.x + s * 0.90,
                    cy + s * offset,
                    color,
                    sw,
                );
            }
        }
        IconKind::Thermometer => {
            draw_line(
                pixmap,
                cx,
                r.y + s * 0.14,
                cx,
                cy + s * 0.18,
                color,
                (sw * 1.1).max(1.8),
            );
            draw_circle(pixmap, cx, cy + s * 0.22, s * 0.16, Some(color), None);
        }
        IconKind::HardDrive => {
            draw_rounded_rect(
                pixmap,
                UiRect::new(r.x + s * 0.14, r.y + s * 0.22, s * 0.72, s * 0.56),
                3.0,
                false,
                None,
                Some((color, sw)),
            );
            draw_line(
                pixmap,
                r.x + s * 0.20,
                cy + s * 0.08,
                r.x + s * 0.80,
                cy + s * 0.08,
                color,
                sw,
            );
            draw_circle(
                pixmap,
                r.x + s * 0.68,
                cy + s * 0.20,
                sw * 0.75,
                Some(color),
                None,
            );
        }
        IconKind::SwapVert => {
            draw_line(
                pixmap,
                cx - s * 0.18,
                r.y + s * 0.20,
                cx - s * 0.18,
                r.y + s * 0.78,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx - s * 0.30,
                r.y + s * 0.34,
                cx - s * 0.18,
                r.y + s * 0.18,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx + s * 0.18,
                r.y + s * 0.22,
                cx + s * 0.18,
                r.y + s * 0.80,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx + s * 0.18,
                r.y + s * 0.82,
                cx + s * 0.30,
                r.y + s * 0.66,
                color,
                sw,
            );
        }
        IconKind::MemoryRam => {
            draw_rounded_rect(
                pixmap,
                UiRect::new(r.x + s * 0.12, r.y + s * 0.28, s * 0.76, s * 0.42),
                2.5,
                false,
                None,
                Some((color, sw)),
            );
            for slot in [-0.18_f32, 0.0, 0.18_f32] {
                draw_rounded_rect(
                    pixmap,
                    UiRect::new(cx + s * slot - s * 0.05, cy - s * 0.10, s * 0.10, s * 0.18),
                    1.0,
                    false,
                    Some(color),
                    None,
                );
            }
        }
        IconKind::Bolt => {
            draw_line(
                pixmap,
                cx + s * 0.12,
                r.y + s * 0.12,
                cx - s * 0.16,
                cy + s * 0.04,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx - s * 0.16,
                cy + s * 0.04,
                cx + s * 0.14,
                cy + s * 0.04,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx + s * 0.14,
                cy + s * 0.04,
                cx - s * 0.10,
                r.y + s * 0.88,
                color,
                sw,
            );
        }
        IconKind::Sun => {
            draw_circle(pixmap, cx, cy, s * 0.20, Some(color), None);
            for step in 0..8_u8 {
                let rad = (f32::from(step) * 45.0).to_radians();
                draw_line(
                    pixmap,
                    cx + rad.cos() * (s * 0.30),
                    cy + rad.sin() * (s * 0.30),
                    cx + rad.cos() * (s * 0.42),
                    cy + rad.sin() * (s * 0.42),
                    color,
                    sw,
                );
            }
        }
        IconKind::MoonStars => {
            let rad = s * 0.36;
            let mut pb = PathBuilder::new();
            let steps = 28_usize;
            for i in 0..=steps {
                let t = (i as f32) / (steps as f32);
                let ang = (295.0 - t * 240.0).to_radians();
                let px = cx + rad * ang.cos();
                let py = cy + rad * ang.sin();
                if i == 0 {
                    pb.move_to(px, py);
                } else {
                    pb.line_to(px, py);
                }
            }
            let start_ang = 295.0_f32.to_radians();
            pb.quad_to(
                cx - s * 0.08,
                cy + s * 0.04,
                cx + rad * start_ang.cos(),
                cy + rad * start_ang.sin(),
            );
            pb.close();
            if let Some(path) = pb.finish() {
                let mut paint = Paint {
                    anti_alias: true,
                    ..Paint::default()
                };
                paint.set_color(to_skia_color(color));
                pixmap.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
            let sx = cx + s * 0.22;
            let sy = cy - s * 0.16;
            let sr = (s * 0.10).max(2.0);
            draw_line(pixmap, sx - sr, sy, sx + sr, sy, color, (sw * 0.9).max(1.2));
            draw_line(pixmap, sx, sy - sr, sx, sy + sr, color, (sw * 0.9).max(1.2));
        }
        IconKind::PartlyCloudy => {
            draw_circle(
                pixmap,
                cx - s * 0.16,
                cy - s * 0.14,
                s * 0.16,
                Some(color),
                None,
            );
            draw_rounded_rect(
                pixmap,
                UiRect::new(cx - s * 0.12, cy - s * 0.02, s * 0.48, s * 0.28),
                s * 0.14,
                false,
                Some(color),
                None,
            );
        }
        IconKind::Cloud => {
            draw_circle(
                pixmap,
                cx - s * 0.14,
                cy + s * 0.04,
                s * 0.18,
                Some(color),
                None,
            );
            draw_circle(
                pixmap,
                cx + s * 0.06,
                cy - s * 0.04,
                s * 0.22,
                Some(color),
                None,
            );
            draw_rounded_rect(
                pixmap,
                UiRect::new(cx - s * 0.28, cy + s * 0.02, s * 0.62, s * 0.26),
                s * 0.13,
                false,
                Some(color),
                None,
            );
        }
        IconKind::Rain => {
            draw_rounded_rect(
                pixmap,
                UiRect::new(cx - s * 0.26, r.y + s * 0.20, s * 0.56, s * 0.28),
                s * 0.14,
                false,
                Some(color),
                None,
            );
            for dx in [-0.14_f32, 0.02_f32, 0.18_f32] {
                draw_line(
                    pixmap,
                    cx + s * dx,
                    cy + s * 0.10,
                    cx + s * (dx - 0.08),
                    r.y + s * 0.84,
                    color,
                    sw,
                );
            }
        }
        IconKind::Sunrise => {
            draw_arc(pixmap, cx, cy + s * 0.10, s * 0.24, 180.0, 180.0, sw, color);
            draw_line(
                pixmap,
                r.x + s * 0.14,
                cy + s * 0.18,
                r.x + s * 0.86,
                cy + s * 0.18,
                color,
                sw,
            );
            draw_line(pixmap, cx, r.y + s * 0.16, cx, r.y + s * 0.34, color, sw);
        }
        IconKind::WaterDrop => {
            draw_circle(pixmap, cx, cy + s * 0.12, s * 0.22, Some(color), None);
            draw_line(
                pixmap,
                cx - s * 0.16,
                cy + s * 0.04,
                cx,
                r.y + s * 0.16,
                color,
                sw * 1.15,
            );
            draw_line(
                pixmap,
                cx + s * 0.16,
                cy + s * 0.04,
                cx,
                r.y + s * 0.16,
                color,
                sw * 1.15,
            );
        }
        IconKind::Wind => {
            draw_line(
                pixmap,
                r.x + s * 0.14,
                cy - s * 0.16,
                r.x + s * 0.78,
                cy - s * 0.16,
                color,
                sw,
            );
            draw_line(pixmap, r.x + s * 0.14, cy, r.x + s * 0.86, cy, color, sw);
            draw_line(
                pixmap,
                r.x + s * 0.22,
                cy + s * 0.16,
                r.x + s * 0.68,
                cy + s * 0.16,
                color,
                sw,
            );
        }
        IconKind::DashboardGrid => {
            let gap = s * 0.12;
            let cell = s * 0.28;
            draw_rounded_rect(
                pixmap,
                UiRect::new(r.x + s * 0.14, r.y + s * 0.14, cell, cell * 1.15),
                2.0,
                false,
                Some(color),
                None,
            );
            draw_rounded_rect(
                pixmap,
                UiRect::new(
                    r.x + s * 0.14 + cell + gap,
                    r.y + s * 0.14,
                    cell,
                    cell * 0.78,
                ),
                2.0,
                false,
                Some(color),
                None,
            );
            draw_rounded_rect(
                pixmap,
                UiRect::new(
                    r.x + s * 0.14,
                    r.y + s * 0.14 + cell * 1.15 + gap,
                    cell,
                    cell * 0.78,
                ),
                2.0,
                false,
                Some(color),
                None,
            );
            draw_rounded_rect(
                pixmap,
                UiRect::new(
                    r.x + s * 0.14 + cell + gap,
                    r.y + s * 0.14 + cell * 0.78 + gap,
                    cell,
                    cell * 1.15,
                ),
                2.0,
                false,
                Some(color),
                None,
            );
        }
        IconKind::SpeedGauge => {
            draw_arc(pixmap, cx, cy + s * 0.08, s * 0.34, 150.0, 240.0, sw, color);
            draw_line(
                pixmap,
                cx,
                cy + s * 0.08,
                cx + s * 0.20,
                cy - s * 0.14,
                color,
                sw * 1.1,
            );
            draw_circle(
                pixmap,
                cx,
                cy + s * 0.08,
                (s * 0.08).max(1.5),
                Some(color),
                None,
            );
        }
        IconKind::Coffee => {
            draw_rounded_rect(
                pixmap,
                UiRect::new(r.x + s * 0.16, cy - s * 0.14, s * 0.48, s * 0.42),
                3.5,
                false,
                Some(color),
                None,
            );
            draw_arc(
                pixmap,
                r.x + s * 0.64,
                cy + s * 0.04,
                s * 0.14,
                -90.0,
                180.0,
                sw,
                color,
            );
            draw_line(
                pixmap,
                r.x + s * 0.14,
                cy + s * 0.36,
                r.x + s * 0.76,
                cy + s * 0.36,
                color,
                sw,
            );
        }
        IconKind::UserPerson => {
            draw_circle(pixmap, cx, cy - s * 0.16, s * 0.18, Some(color), None);
            draw_arc(
                pixmap,
                cx,
                cy + s * 0.36,
                s * 0.32,
                195.0,
                150.0,
                sw * 1.5,
                color,
            );
        }
        IconKind::ChevronUpDown => {
            draw_line(
                pixmap,
                cx - s * 0.18,
                cy - s * 0.12,
                cx,
                cy - s * 0.28,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx,
                cy - s * 0.28,
                cx + s * 0.18,
                cy - s * 0.12,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx - s * 0.18,
                cy + s * 0.12,
                cx,
                cy + s * 0.28,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx,
                cy + s * 0.28,
                cx + s * 0.18,
                cy + s * 0.12,
                color,
                sw,
            );
        }
        IconKind::DownloadArrow => {
            let tip_y = cy + s * 0.14;
            draw_line(pixmap, cx, r.y + s * 0.18, cx, tip_y, color, sw);
            draw_line(
                pixmap,
                cx - s * 0.18,
                tip_y - s * 0.18,
                cx,
                tip_y,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx + s * 0.18,
                tip_y - s * 0.18,
                cx,
                tip_y,
                color,
                sw,
            );
            draw_line(
                pixmap,
                r.x + s * 0.20,
                r.y + s * 0.80,
                r.x + s * 0.80,
                r.y + s * 0.80,
                color,
                sw,
            );
        }
        IconKind::UploadArrow => {
            let tip_y = r.y + s * 0.18;
            draw_line(pixmap, cx, cy + s * 0.16, cx, tip_y, color, sw);
            draw_line(
                pixmap,
                cx - s * 0.18,
                tip_y + s * 0.18,
                cx,
                tip_y,
                color,
                sw,
            );
            draw_line(
                pixmap,
                cx + s * 0.18,
                tip_y + s * 0.18,
                cx,
                tip_y,
                color,
                sw,
            );
            draw_line(
                pixmap,
                r.x + s * 0.20,
                r.y + s * 0.80,
                r.x + s * 0.80,
                r.y + s * 0.80,
                color,
                sw,
            );
        }
        IconKind::HistoryClock => {
            let arc_r = s * 0.30;
            draw_arc(pixmap, cx, cy, arc_r, -60.0, 300.0, sw, color);
            // Tiny rewind arrowhead at the top-left arc start (-120° = 240° in screen coords, or arc end at 240°)
            // Note: start_deg = -60 -> sweep 300 -> end is 240 deg (top-left). Let's place rewind tick at top-left start of gap (-120 deg)
            let tick_x = cx - arc_r * 0.50;
            let tick_y = cy - arc_r * 0.866;
            draw_line(
                pixmap,
                tick_x - s * 0.08,
                tick_y - s * 0.12,
                tick_x - s * 0.10,
                tick_y + s * 0.06,
                color,
                sw,
            );
            draw_line(
                pixmap,
                tick_x - s * 0.10,
                tick_y + s * 0.06,
                tick_x + s * 0.08,
                tick_y + s * 0.06,
                color,
                sw,
            );
            // Clock hands
            draw_line(pixmap, cx, cy, cx, cy - s * 0.16, color, sw);
            draw_line(pixmap, cx, cy, cx + s * 0.14, cy + s * 0.06, color, sw);
        }
    }
}

#[cfg(test)]
mod tests {
    use hyprwin_core::ShellConfig;

    use super::*;
    use crate::layout::{SceneMode, build_scene};
    use crate::theme::CaelestiaScheme;

    #[test]
    fn rasterizes_full_overview_scene_to_non_empty_pixmap() -> Result<(), RasterError> {
        let scheme = CaelestiaScheme::caelestia_twilight();
        let cfg = ShellConfig::caelestia_defaults();
        let list = build_scene(640, 360, SceneMode::FullOverview, &scheme, &cfg);
        let pixmap = rasterize_paint_list(&list, FontSet::default())?;
        assert_eq!(pixmap.width(), 640);
        assert_eq!(pixmap.height(), 360);
        assert!(pixmap.data().iter().any(|&b| b != 0));
        Ok(())
    }
}
