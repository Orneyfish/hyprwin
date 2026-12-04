//! Platform-agnostic retained `PaintCommand` display list consumed by both
//! the Windows D2D/DirectComposition backend and the `tiny-skia` preview rasterizer.

use hyprwin_core::Rgba;

use crate::state::ComponentId;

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

    /// Returns `true` if `(x, y)` lies inside `self` (inclusive).
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }

    /// Returns the center point `(cx, cy)` of `self`.
    pub fn center(self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    /// Returns `true` if `self` and `other` overlap with positive area.
    pub fn overlaps(self, other: Self) -> bool {
        self.x < other.x + other.w
            && self.x + self.w > other.x
            && self.y < other.y + other.h
            && self.y + self.h > other.y
    }
}

/// Font pairing role separating proportional UI typography from monospace code/telemetry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontRole {
    UiRegular,
    UiBold,
    Mono,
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
    VolumeMuted,
    Battery,
    Lock,
    Power,
    Search,
    Play,
    Pause,
    Prev,
    Next,
    Terminal,
    Code,
    Browser,
    Music,
    Folder,
    TraySync,
    TrayShield,
    CpuChip,
    Thermometer,
    HardDrive,
    SwapVert,
    MemoryRam,
    Bolt,
    Sun,
    MoonStars,
    PartlyCloudy,
    Cloud,
    Rain,
    Sunrise,
    WaterDrop,
    Wind,
    DashboardGrid,
    SpeedGauge,
    Coffee,
    UserPerson,
    ChevronUpDown,
    DownloadArrow,
    UploadArrow,
    HistoryClock,
}

/// Which corner of an `r x r` square holds the filled bezel spandrel of a concave quarter-circle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilletCorner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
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
    /// Atmospheric multi-hue wallpaper gradient + aurora/horizon radial blooms.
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
    /// Linear-gradient rounded fill for album art, `PiP` preview, and slider bars.
    GradientRect {
        rect: UiRect,
        radius: f32,
        squircle: bool,
        start: Rgba,
        end: Rgba,
        horizontal: bool,
    },
    /// Crisp 1px top specular glass rim ("light catching the translucent material").
    SpecularRim {
        rect: UiRect,
        radius: f32,
        color: Rgba,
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
    /// Styled text run with explicit [`FontRole`].
    Text {
        x: f32,
        y: f32,
        max_width: f32,
        size: f32,
        font: FontRole,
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
    /// Circular or open-bottom gauge arc stroke (`start_deg` clockwise in screen coords).
    Arc {
        cx: f32,
        cy: f32,
        r: f32,
        start_deg: f32,
        sweep_deg: f32,
        stroke_width: f32,
        color: Rgba,
    },
    /// Material 3 scalloped/flower badge shape (`Cookie4Sided` / `Sunny` / `SoftBurst`).
    ScallopedBadge {
        cx: f32,
        cy: f32,
        r: f32,
        lobes: u8,
        depth: f32,
        fill: Rgba,
        stroke: Option<(Rgba, f32)>,
    },
    /// Smooth timeseries sparkline polyline with translucent area fill beneath.
    Sparkline {
        rect: UiRect,
        values: Vec<f32>,
        stroke_color: Rgba,
        fill_color: Rgba,
        stroke_width: f32,
    },
    /// Inverted concave quarter-circle spandrel merging a drawer seamlessly into the outer bezel.
    ConcaveFillet {
        x: f32,
        y: f32,
        r: f32,
        corner: FilletCorner,
        color: Rgba,
    },
}

/// Bounds record for layout collision/safe-area validation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelRegion {
    pub name: &'static str,
    pub rect: UiRect,
}

/// Interactive or inspectable sub-component hitbox within a named panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ComponentRegion {
    pub id: ComponentId,
    pub panel: &'static str,
    pub rect: UiRect,
    pub interactive: bool,
}

/// Complete frame display list plus named panel and component bounds for invariant checking & hit-testing.
#[derive(Debug, Clone, Default)]
pub struct PaintList {
    pub width: u32,
    pub height: u32,
    pub backdrop_top: Rgba,
    pub backdrop_mid: Rgba,
    pub backdrop_bottom: Rgba,
    pub glow_cool: Rgba,
    pub glow_warm: Rgba,
    pub commands: Vec<PaintCommand>,
    pub panels: Vec<PanelRegion>,
    pub components: Vec<ComponentRegion>,
}

impl PaintList {
    /// Creates an empty display list for `width x height`.
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            backdrop_top: Rgba::new(0x0b, 0x0e, 0x1a, 0xFF),
            backdrop_mid: Rgba::new(0x12, 0x1c, 0x33, 0xFF),
            backdrop_bottom: Rgba::new(0x0d, 0x10, 0x18, 0xFF),
            glow_cool: Rgba::new(0x38, 0xbd, 0xf8, 0x44),
            glow_warm: Rgba::new(0xfb, 0x71, 0x85, 0x2C),
            commands: Vec::with_capacity(320),
            panels: Vec::with_capacity(8),
            components: Vec::with_capacity(64),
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

    /// Registers a named UI component hitbox inside `panel`.
    pub fn register_component(
        &mut self,
        id: ComponentId,
        panel: &'static str,
        rect: UiRect,
        interactive: bool,
    ) {
        self.components.push(ComponentRegion {
            id,
            panel,
            rect,
            interactive,
        });
    }

    /// Finds the registered region for `id`.
    pub fn find_component(&self, id: ComponentId) -> Option<&ComponentRegion> {
        self.components.iter().find(|c| c.id == id)
    }

    /// Returns the topmost interactive [`ComponentRegion`] containing `(x, y)`.
    pub fn hit_test(&self, x: f32, y: f32) -> Option<&ComponentRegion> {
        self.components
            .iter()
            .rev()
            .find(|c| c.interactive && c.rect.contains(x, y))
    }
}
