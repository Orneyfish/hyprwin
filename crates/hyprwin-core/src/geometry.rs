//! Platform-independent core geometry, physical/logical pixel separation, and dynamic monitor layout resolution.

use serde::{Deserialize, Serialize};

/// Opaque monitor identifier backed by OS adapter+target LUID on Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MonitorId(pub u64);

/// Axis-aligned rectangle in physical virtual-screen pixels (Win32 `SetWindowPos` / `rcMonitor` space).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PhysicalRect {
    /// Left edge X coordinate in virtual screen space.
    pub x: i32,
    /// Top edge Y coordinate in virtual screen space.
    pub y: i32,
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
}

impl PhysicalRect {
    /// Creates a new physical rectangle.
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Returns the right edge X coordinate (saturating on overflow).
    pub const fn right(self) -> i32 {
        self.x.saturating_add_unsigned(self.width)
    }

    /// Returns the bottom edge Y coordinate (saturating on overflow).
    pub const fn bottom(self) -> i32 {
        self.y.saturating_add_unsigned(self.height)
    }

    /// Shrinks the rectangle uniformly by `insets`, clamping dimensions to zero.
    #[must_use]
    pub fn inset(self, insets: Insets) -> Self {
        let horiz = insets.left.saturating_add(insets.right);
        let vert = insets.top.saturating_add(insets.bottom);
        Self {
            x: self.x.saturating_add_unsigned(insets.left),
            y: self.y.saturating_add_unsigned(insets.top),
            width: self.width.saturating_sub(horiz),
            height: self.height.saturating_sub(vert),
        }
    }

    /// Expands the rectangle outward by `insets` (used to compensate for Win32
    /// `DWMWA_EXTENDED_FRAME_BOUNDS` invisible ~7px shadow borders when calling `SetWindowPos`).
    #[must_use]
    pub fn expand(self, insets: Insets) -> Self {
        Self {
            x: self.x.saturating_sub_unsigned(insets.left),
            y: self.y.saturating_sub_unsigned(insets.top),
            width: self
                .width
                .saturating_add(insets.left)
                .saturating_add(insets.right),
            height: self
                .height
                .saturating_add(insets.top)
                .saturating_add(insets.bottom),
        }
    }

    /// Returns `true` if either dimension is zero.
    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }
}

/// Axis-aligned rectangle in DPI-independent logical pixels (DIPs).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct LogicalRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl LogicalRect {
    /// Creates a new logical rectangle.
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Converts logical DIP coordinates into physical pixels using `dpi_scale` (clamped `>= 0.25`).
    #[must_use]
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn to_physical(self, dpi_scale: f32) -> PhysicalRect {
        let scale = if dpi_scale.is_finite() && dpi_scale >= 0.25 {
            f64::from(dpi_scale)
        } else {
            1.0
        };
        let x = (f64::from(self.x) * scale).round();
        let y = (f64::from(self.y) * scale).round();
        let w = (f64::from(self.width.max(0.0)) * scale).round();
        let h = (f64::from(self.height.max(0.0)) * scale).round();
        PhysicalRect {
            x: clamp_f64_to_i32(x),
            y: clamp_f64_to_i32(y),
            width: if w <= 0.0 {
                0
            } else if w >= f64::from(u32::MAX) {
                u32::MAX
            } else {
                w as u32
            },
            height: if h <= 0.0 {
                0
            } else if h >= f64::from(u32::MAX) {
                u32::MAX
            } else {
                h as u32
            },
        }
    }
}

#[allow(clippy::cast_possible_truncation)]
fn clamp_f64_to_i32(v: f64) -> i32 {
    if v <= f64::from(i32::MIN) {
        i32::MIN
    } else if v >= f64::from(i32::MAX) {
        i32::MAX
    } else {
        v as i32
    }
}

/// Edge insets in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Insets {
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
    pub left: u32,
}

impl Insets {
    /// Creates uniform insets on all four sides.
    pub const fn all(px: u32) -> Self {
        Self {
            top: px,
            right: px,
            bottom: px,
            left: px,
        }
    }

    /// Creates explicit per-side insets.
    pub const fn new(top: u32, right: u32, bottom: u32, left: u32) -> Self {
        Self {
            top,
            right,
            bottom,
            left,
        }
    }
}

/// Desired placement rule for a connected display.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum MonitorPositionRule {
    /// Pin the monitor to explicit virtual-desktop coordinates (e.g. `0x0`).
    Fixed { x: i32, y: i32 },
    /// Automatically place the monitor immediately to the right of the rightmost placed monitor.
    #[default]
    AutoRight,
}

/// Desired mode selection rule for a monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MonitorModeRule {
    /// Native/preferred OS mode.
    #[default]
    Preferred,
    /// Highest available resolution paired with its highest refresh rate.
    HighRes,
}

/// A physical monitor reported by the OS before dynamic layout resolution.
#[derive(Debug, Clone, PartialEq)]
pub struct ConnectedMonitor {
    /// Stable OS monitor identity (adapter + target LUID on Windows).
    pub id: MonitorId,
    /// OS connector or EDID descriptor (e.g. `"eDP-1"` or `"BOE 0x0A69"`).
    pub name: String,
    /// Whether this panel is the built-in laptop/primary display.
    pub is_internal: bool,
    /// Native or selected physical pixel width.
    pub width: u32,
    /// Native or selected physical pixel height.
    pub height: u32,
    /// Refresh rate in millihertz (e.g. `165_000` for 165 Hz).
    pub refresh_mhz: u32,
    /// Current per-monitor DPI scale factor (`1.0` = 96 DPI, `1.5` = 144 DPI).
    pub dpi_scale: f32,
}

/// A dynamic monitor placement rule matching `custom/general.lua`.
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorRule {
    /// `"internal"`, exact name/`"desc:<name>"`, or `""` for wildcard.
    pub output: String,
    pub mode: MonitorModeRule,
    pub position: MonitorPositionRule,
    pub scale: f32,
}

/// Resolved monitor geometry on the virtual desktop.
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorLayout {
    pub id: MonitorId,
    pub name: String,
    pub bounds: PhysicalRect,
    pub scale: f32,
    pub refresh_mhz: u32,
}

/// Resolves connected monitors against ordered dynamic placement rules.
///
/// Mirrors the user's `custom/general.lua` layout: internal panel pinned at `0x0`
/// and any external monitor matched dynamically with `auto-right` placement so
/// hotplug order never breaks desk geometry.
pub fn resolve_monitors(
    connected: &[ConnectedMonitor],
    rules: &[MonitorRule],
) -> Vec<MonitorLayout> {
    let mut fixed_outputs = Vec::with_capacity(connected.len());
    let mut auto_outputs = Vec::with_capacity(connected.len());

    for mon in connected {
        let matched = find_matching_rule(mon, rules);
        let scale = matched.map_or(mon.dpi_scale, |r| r.scale);
        let pos_rule = matched.map_or(MonitorPositionRule::AutoRight, |r| r.position.clone());

        match pos_rule {
            MonitorPositionRule::Fixed { x, y } => {
                fixed_outputs.push(MonitorLayout {
                    id: mon.id,
                    name: mon.name.clone(),
                    bounds: PhysicalRect::new(x, y, mon.width, mon.height),
                    scale,
                    refresh_mhz: mon.refresh_mhz,
                });
            }
            MonitorPositionRule::AutoRight => {
                auto_outputs.push((mon, scale));
            }
        }
    }

    let mut next_x = fixed_outputs
        .iter()
        .map(|m| m.bounds.right())
        .max()
        .unwrap_or(0);

    for (mon, scale) in auto_outputs {
        let layout = MonitorLayout {
            id: mon.id,
            name: mon.name.clone(),
            bounds: PhysicalRect::new(next_x, 0, mon.width, mon.height),
            scale,
            refresh_mhz: mon.refresh_mhz,
        };
        next_x = layout.bounds.right();
        fixed_outputs.push(layout);
    }

    fixed_outputs
}

fn find_matching_rule<'a>(
    mon: &ConnectedMonitor,
    rules: &'a [MonitorRule],
) -> Option<&'a MonitorRule> {
    let specific = rules.iter().find(|r| {
        if r.output.is_empty() {
            return false;
        }
        (r.output.eq_ignore_ascii_case("internal") && mon.is_internal)
            || r.output == mon.name
            || r.output
                .strip_prefix("desc:")
                .is_some_and(|desc| desc == mon.name)
    });
    if specific.is_some() {
        return specific;
    }

    rules.iter().find(|r| r.output.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn internal_keyword_matches_internal_panel_regardless_of_enumeration_order() {
        let rules = vec![
            MonitorRule {
                output: "internal".to_string(),
                mode: MonitorModeRule::Preferred,
                position: MonitorPositionRule::Fixed { x: 0, y: 0 },
                scale: 1.0,
            },
            MonitorRule {
                output: String::new(),
                mode: MonitorModeRule::HighRes,
                position: MonitorPositionRule::AutoRight,
                scale: 1.0,
            },
        ];

        // External reported first by OS enumeration
        let connected = vec![
            ConnectedMonitor {
                id: MonitorId(2),
                name: "DP-1".to_string(),
                is_internal: false,
                width: 2560,
                height: 1440,
                refresh_mhz: 165_000,
                dpi_scale: 1.0,
            },
            ConnectedMonitor {
                id: MonitorId(1),
                name: "BOE 0x0A69".to_string(),
                is_internal: true,
                width: 1920,
                height: 1200,
                refresh_mhz: 165_000,
                dpi_scale: 1.25,
            },
        ];

        let resolved = resolve_monitors(&connected, &rules);
        assert_eq!(resolved.len(), 2);
        assert_eq!(resolved[0].id, MonitorId(1));
        assert_eq!(resolved[0].name, "BOE 0x0A69");
        assert_eq!(resolved[0].bounds, PhysicalRect::new(0, 0, 1920, 1200));
        assert_eq!(resolved[1].id, MonitorId(2));
        assert_eq!(resolved[1].name, "DP-1");
        assert_eq!(resolved[1].bounds, PhysicalRect::new(1920, 0, 2560, 1440));
    }

    #[test]
    fn physical_rect_inset_expand_and_logical_conversion() {
        let visual = PhysicalRect::new(100, 100, 800, 600);
        let win11_invisible_border = Insets::new(0, 7, 7, 7);
        let swp_target = visual.expand(win11_invisible_border);
        assert_eq!(swp_target, PhysicalRect::new(93, 100, 814, 607));
        assert_eq!(swp_target.inset(win11_invisible_border), visual);

        let clipped = PhysicalRect::new(10, 20, 10, 10).inset(Insets::all(8));
        assert_eq!(clipped, PhysicalRect::new(18, 28, 0, 0));
        assert!(clipped.is_empty());

        let logical = LogicalRect::new(10.0, 20.0, 400.0, 300.0);
        assert_eq!(
            logical.to_physical(1.5),
            PhysicalRect::new(15, 30, 600, 450)
        );
    }
}
