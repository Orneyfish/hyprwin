//! Platform-agnostic retained `PaintCommand` display list consumed by both
//! the Windows D2D/DirectComposition backend and the `tiny-skia` preview rasterizer.

use hyprwin_core::Rgba;

/// Logical 2D rectangle in shell DIP coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl UiRect {
    /// Creates a new UI rectangle.
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// Returns `true` if `self` and `other` overlap with positive area.
    pub fn overlaps(self, other: Self) -> bool {
        self.x < other.x + other.w
            && self.x + self.w > other.x
            && self.y < other.y + other.h
            && self.y + self.h > other.y
    }
}

/// Vector icons drawn natively without relying on icon-font glyph availability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    OsLogo,
    Wifi,
    Bluetooth,
    Display,
    Rog,
    Mic,
    Settings,
    GameMode,
    Dnd,
    Volume,
    Battery,
    Lock,
    Power,
    Search,
    Play,
    Prev,
    Next,
    Terminal,
    Code,
    Browser,
    Music,
    Folder,
    TraySync,
    TrayShield,
}

/// Horizontal text alignment inside a [`PaintCommand::Text`] box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

/// Display-list primitives shared across Windows D2D/DComp and the headless rasterizer.
#[derive(Debug, Clone, PartialEq)]
pub enum PaintCommand {
    /// Warm Caelestia atmospheric wallpaper + radial accent glow.
    WallpaperBackdrop { width: u32, height: u32 },
    /// Soft multi-step elevation shadow behind floating drawers and panels.
    DropShadow {
        rect: UiRect,
        radius: f32,
        spread: f32,
        alpha: u8,
    },
    /// Rounded rectangle (supports power-2.5 squircle aesthetic when `squircle == true`).
    RoundedRect {
        rect: UiRect,
        radius: f32,
        squircle: bool,
        fill: Option<Rgba>,
        stroke: Option<(Rgba, f32)>,
    },
    /// Solid or stroked circle.
    Circle {
        cx: f32,
        cy: f32,
        r: f32,
        fill: Option<Rgba>,
        stroke: Option<(Rgba, f32)>,
    },
    /// Straight crisp line segment.
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        color: Rgba,
        width: f32,
    },
    /// Styled text run.
    Text {
        x: f32,
        y: f32,
        max_width: f32,
        size: f32,
        bold: bool,
        align: TextAlign,
        color: Rgba,
        text: String,
    },
    /// Crisp vector icon centered in `rect`.
    VectorIcon {
        kind: IconKind,
        rect: UiRect,
        color: Rgba,
    },
}

/// Bounds record for layout collision/safe-area validation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelRegion {
    pub name: &'static str,
    pub rect: UiRect,
}

/// Complete frame display list plus named panel bounds for invariant checking.
#[derive(Debug, Clone, Default)]
pub struct PaintList {
    pub width: u32,
    pub height: u32,
    pub commands: Vec<PaintCommand>,
    pub panels: Vec<PanelRegion>,
}

impl PaintList {
    /// Creates an empty display list for `width x height`.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            commands: Vec::with_capacity(256),
            panels: Vec::with_capacity(8),
        }
    }

    /// Appends a [`PaintCommand`].
    pub fn push(&mut self, cmd: PaintCommand) {
        self.commands.push(cmd);
    }

    /// Registers a named top-level shell panel region for overlap checks.
    pub fn register_panel(&mut self, name: &'static str, rect: UiRect) {
        self.panels.push(PanelRegion { name, rect });
    }
}
