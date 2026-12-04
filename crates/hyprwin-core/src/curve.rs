//! Deterministic cubic-bezier animation curve evaluation without allocations.

/// A cubic Bezier easing curve defined by control points `P1` and `P2` with
/// fixed endpoints `P0 = (0, 0)` and `P3 = (1, 1)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CubicBezier {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl CubicBezier {
    /// Creates a new cubic Bezier curve from `(x1, y1)` and `(x2, y2)`.
    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        Self { x1, y1, x2, y2 }
    }

    /// Evaluates the curve's output `y` for normalized time `t in [0.0, 1.0]`.
    ///
    /// Uses Newton-Raphson iterations with bisection fallback for guaranteed convergence
    /// and zero heap allocation.
    pub fn sample(self, t: f32) -> f32 {
        if t <= 0.0 {
            return 0.0;
        }
        if t >= 1.0 {
            return 1.0;
        }

        let u = self.solve_u_for_x(t);
        bezier_component(u, self.y1, self.y2)
    }

    fn solve_u_for_x(self, target_x: f32) -> f32 {
        let mut lo = 0.0_f32;
        let mut hi = 1.0_f32;
        let mut u = target_x;

        for _ in 0..8 {
            let x = bezier_component(u, self.x1, self.x2) - target_x;
            if x.abs() < 1e-5 {
                return u;
            }
            if x < 0.0 {
                lo = u;
            } else {
                hi = u;
            }

            let dx = bezier_derivative(u, self.x1, self.x2);
            if dx.abs() < 1e-6 {
                u = f32::midpoint(lo, hi);
            } else {
                let next = u - x / dx;
                u = if next > lo && next < hi {
                    next
                } else {
                    f32::midpoint(lo, hi)
                };
            }
        }

        // Bisection refinement if needed
        for _ in 0..10 {
            let x = bezier_component(u, self.x1, self.x2) - target_x;
            if x.abs() < 1e-5 {
                return u;
            }
            if x < 0.0 {
                lo = u;
            } else {
                hi = u;
            }
            u = f32::midpoint(lo, hi);
        }

        u
    }

    /// Preset matching `expressiveFastSpatial` in `hyprland/general.lua`.
    pub const EXPRESSIVE_FAST_SPATIAL: Self = Self::new(0.42, 1.67, 0.21, 0.90);
    /// Preset matching `expressiveSlowSpatial` in `hyprland/general.lua`.
    pub const EXPRESSIVE_SLOW_SPATIAL: Self = Self::new(0.39, 1.29, 0.35, 0.98);
    /// Preset matching `expressiveDefaultSpatial` in `hyprland/general.lua`.
    pub const EXPRESSIVE_DEFAULT_SPATIAL: Self = Self::new(0.38, 1.21, 0.22, 1.00);
    /// Preset matching `emphasizedDecel` in `hyprland/general.lua`.
    pub const EMPHASIZED_DECEL: Self = Self::new(0.05, 0.70, 0.10, 1.00);
    /// Preset matching `emphasizedAccel` in `hyprland/general.lua`.
    pub const EMPHASIZED_ACCEL: Self = Self::new(0.30, 0.00, 0.80, 0.15);
    /// Preset matching `standardDecel` in `hyprland/general.lua`.
    pub const STANDARD_DECEL: Self = Self::new(0.00, 0.00, 0.00, 1.00);
    /// Preset matching `menu_decel` in `hyprland/general.lua`.
    pub const MENU_DECEL: Self = Self::new(0.10, 1.00, 0.00, 1.00);
    /// Preset matching `menu_accel` in `hyprland/general.lua`.
    pub const MENU_ACCEL: Self = Self::new(0.52, 0.03, 0.72, 0.08);
    /// Preset matching `stall` in `hyprland/general.lua`.
    pub const STALL: Self = Self::new(1.00, -0.10, 0.70, 0.85);
}

#[inline]
fn bezier_component(u: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

#[inline]
fn bezier_derivative(u: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * p1 + 6.0 * inv * u * (p2 - p1) + 3.0 * u * u * (1.0 - p2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_and_monotonic_decel_sample_accurately() {
        let decel = CubicBezier::EMPHASIZED_DECEL;
        assert!((decel.sample(0.0) - 0.0).abs() < 1e-6);
        assert!((decel.sample(1.0) - 1.0).abs() < 1e-6);
        let mid = decel.sample(0.5);
        assert!(mid > 0.75 && mid <= 1.0);
    }

    #[test]
    fn spatial_overshoot_curve_allows_values_above_one() {
        let fast = CubicBezier::EXPRESSIVE_FAST_SPATIAL;
        assert!(fast.sample(0.5) > 1.0);
        assert!((fast.sample(1.0) - 1.0).abs() < 1e-6);
    }
}
