//! Caelestia Material 3 palette tokens with neutral obsidian surfaces and
//! multi-hue semantic & syntax accents (`twilight` default + `espresso` / JSON import).

use std::fmt;

use hyprwin_core::Rgba;
use serde::Deserialize;

/// Material 3 + semantic color palette powering `hyprwin-shell`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaelestiaScheme {
    pub name: String,
    pub mode: String,
    pub background: Rgba,
    pub surface: Rgba,
    pub surface_container_low: Rgba,
    pub surface_container: Rgba,
    pub surface_container_high: Rgba,
    pub surface_container_highest: Rgba,
    /// Distinct neutral dark surface for user application windows (separates apps from shell chrome).
    pub app_surface: Rgba,
    pub on_surface: Rgba,
    pub on_surface_variant: Rgba,
    pub outline: Rgba,
    pub outline_variant: Rgba,
    pub primary: Rgba,
    pub on_primary: Rgba,
    pub primary_container: Rgba,
    pub on_primary_container: Rgba,
    pub secondary: Rgba,
    pub secondary_container: Rgba,
    pub on_secondary_container: Rgba,
    pub tertiary: Rgba,
    pub error: Rgba,
    pub success: Rgba,
    pub info: Rgba,
    pub warning: Rgba,
    pub syntax_keyword: Rgba,
    pub syntax_fn: Rgba,
    pub syntax_string: Rgba,
    pub syntax_comment: Rgba,
    pub syntax_type: Rgba,
    pub pinned_amber: Rgba,
    pub wallpaper_top: Rgba,
    pub wallpaper_mid: Rgba,
    pub wallpaper_bottom: Rgba,
    pub wallpaper_glow_cool: Rgba,
    pub wallpaper_glow_warm: Rgba,
}

/// Error returned when parsing a Caelestia `scheme.json` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemeError {
    Json(String),
    Color(String),
}

impl fmt::Display for SchemeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Json(msg) => write!(f, "invalid scheme JSON: {msg}"),
            Self::Color(msg) => write!(f, "invalid scheme color: {msg}"),
        }
    }
}

impl std::error::Error for SchemeError {}

#[derive(Deserialize)]
struct RawSchemeFile {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    mode: Option<String>,
    colours: std::collections::HashMap<String, String>,
}

impl Default for CaelestiaScheme {
    fn default() -> Self {
        Self::caelestia_twilight()
    }
}

impl CaelestiaScheme {
    /// Luminous multi-hue Caelestia Twilight palette: neutral cool-obsidian surfaces
    /// paired with distinct periwinkle, sky-cyan, mint-emerald, orchid, gold, and coral roles.
    pub fn caelestia_twilight() -> Self {
        Self {
            name: "caelestia-twilight".to_string(),
            mode: "dark".to_string(),
            background: Rgba::new(0x0c, 0x0e, 0x14, 0xFF),
            surface: Rgba::new(0x0c, 0x0e, 0x14, 0xFF),
            surface_container_low: Rgba::new(0x13, 0x16, 0x20, 0xFF),
            surface_container: Rgba::new(0x1a, 0x1e, 0x2c, 0xFF),
            surface_container_high: Rgba::new(0x23, 0x28, 0x3a, 0xFF),
            surface_container_highest: Rgba::new(0x2e, 0x35, 0x4d, 0xFF),
            app_surface: Rgba::new(0x0f, 0x11, 0x17, 0xFF),
            on_surface: Rgba::new(0xee, 0xf2, 0xfa, 0xFF),
            on_surface_variant: Rgba::new(0x94, 0xa0, 0xb8, 0xFF),
            outline: Rgba::new(0x5c, 0x67, 0x82, 0xFF),
            outline_variant: Rgba::new(0x32, 0x3a, 0x50, 0xFF),
            primary: Rgba::new(0xb4, 0xbe, 0xfe, 0xFF),
            on_primary: Rgba::new(0x18, 0x1c, 0x30, 0xFF),
            primary_container: Rgba::new(0x32, 0x3a, 0x64, 0xFF),
            on_primary_container: Rgba::new(0xe6, 0xea, 0xff, 0xFF),
            secondary: Rgba::new(0x89, 0xdc, 0xeb, 0xFF),
            secondary_container: Rgba::new(0x1d, 0x3c, 0x4a, 0xFF),
            on_secondary_container: Rgba::new(0xcd, 0xf4, 0xfb, 0xFF),
            tertiary: Rgba::new(0xf5, 0xc2, 0xe7, 0xFF),
            error: Rgba::new(0xf3, 0x8b, 0xa8, 0xFF),
            success: Rgba::new(0xa6, 0xe3, 0xa1, 0xFF),
            info: Rgba::new(0x89, 0xb4, 0xfa, 0xFF),
            warning: Rgba::new(0xf9, 0xe2, 0xaf, 0xFF),
            syntax_keyword: Rgba::new(0xcb, 0xa6, 0xf7, 0xFF),
            syntax_fn: Rgba::new(0x89, 0xb4, 0xfa, 0xFF),
            syntax_string: Rgba::new(0xa6, 0xe3, 0xa1, 0xFF),
            syntax_comment: Rgba::new(0x6c, 0x78, 0x96, 0xFF),
            syntax_type: Rgba::new(0xf9, 0xe2, 0xaf, 0xFF),
            pinned_amber: Rgba::new(0xf9, 0xe2, 0xaf, 0xFF),
            wallpaper_top: Rgba::new(0x0b, 0x0e, 0x1a, 0xFF),
            wallpaper_mid: Rgba::new(0x12, 0x1c, 0x33, 0xFF),
            wallpaper_bottom: Rgba::new(0x0d, 0x10, 0x18, 0xFF),
            wallpaper_glow_cool: Rgba::new(0x38, 0xbd, 0xf8, 0x44),
            wallpaper_glow_warm: Rgba::new(0xfb, 0x71, 0x85, 0x2C),
        }
    }

    /// Warm espresso tonalspot palette (`~/.local/state/caelestia/scheme.json`) with
    /// restrained neutral surfaces so semantic accents still pop cleanly.
    pub fn espresso_tonalspot() -> Self {
        Self {
            name: "dynamic".to_string(),
            mode: "dark".to_string(),
            background: Rgba::new(0x13, 0x0f, 0x0c, 0xFF),
            surface: Rgba::new(0x13, 0x0f, 0x0c, 0xFF),
            surface_container_low: Rgba::new(0x19, 0x14, 0x10, 0xFF),
            surface_container: Rgba::new(0x21, 0x1b, 0x16, 0xFF),
            surface_container_high: Rgba::new(0x2a, 0x22, 0x1c, 0xFF),
            surface_container_highest: Rgba::new(0x36, 0x2c, 0x24, 0xFF),
            app_surface: Rgba::new(0x11, 0x10, 0x10, 0xFF),
            on_surface: Rgba::new(0xf7, 0xe8, 0xdc, 0xFF),
            on_surface_variant: Rgba::new(0xba, 0xa8, 0x9b, 0xFF),
            outline: Rgba::new(0x83, 0x72, 0x67, 0xFF),
            outline_variant: Rgba::new(0x53, 0x45, 0x3b, 0xFF),
            primary: Rgba::new(0xf2, 0xbc, 0x90, 0xFF),
            on_primary: Rgba::new(0x4b, 0x2a, 0x0a, 0xFF),
            primary_container: Rgba::new(0x6d, 0x46, 0x24, 0xFF),
            on_primary_container: Rgba::new(0xff, 0xdd, 0xc4, 0xFF),
            secondary: Rgba::new(0x89, 0xdc, 0xeb, 0xFF),
            secondary_container: Rgba::new(0x22, 0x3d, 0x47, 0xFF),
            on_secondary_container: Rgba::new(0xcd, 0xf4, 0xfb, 0xFF),
            tertiary: Rgba::new(0xf5, 0xc2, 0xe7, 0xFF),
            error: Rgba::new(0xf9, 0x77, 0x58, 0xFF),
            success: Rgba::new(0xa6, 0xe3, 0xa1, 0xFF),
            info: Rgba::new(0x89, 0xb4, 0xfa, 0xFF),
            warning: Rgba::new(0xf9, 0xe2, 0xaf, 0xFF),
            syntax_keyword: Rgba::new(0xcb, 0xa6, 0xf7, 0xFF),
            syntax_fn: Rgba::new(0x89, 0xb4, 0xfa, 0xFF),
            syntax_string: Rgba::new(0xa6, 0xe3, 0xa1, 0xFF),
            syntax_comment: Rgba::new(0x83, 0x72, 0x67, 0xFF),
            syntax_type: Rgba::new(0xf9, 0xe2, 0xaf, 0xFF),
            pinned_amber: Rgba::new(0xfb, 0xba, 0x73, 0xFF),
            wallpaper_top: Rgba::new(0x1c, 0x11, 0x0d, 0xFF),
            wallpaper_mid: Rgba::new(0x3a, 0x1d, 0x14, 0xFF),
            wallpaper_bottom: Rgba::new(0x13, 0x0d, 0x09, 0xFF),
            wallpaper_glow_cool: Rgba::new(0x63, 0x66, 0xf1, 0x30),
            wallpaper_glow_warm: Rgba::new(0xf2, 0x9b, 0x50, 0x58),
        }
    }

    /// Parses a Caelestia `scheme.json` payload, clamping excessive surface tinting
    /// while preserving crisp multi-hue semantic tokens.
    ///
    /// # Errors
    /// Returns [`SchemeError`] when JSON or hex colors are malformed.
    pub fn from_scheme_json(input: &str) -> Result<Self, SchemeError> {
        let raw: RawSchemeFile =
            serde_json::from_str(input).map_err(|e| SchemeError::Json(e.to_string()))?;
        let mut scheme = Self::espresso_tonalspot();
        if let Some(name) = raw.name {
            scheme.name = name;
        }
        if let Some(mode) = raw.mode {
            scheme.mode = mode;
        }

        let pick = |key: &str, current: Rgba| -> Result<Rgba, SchemeError> {
            let Some(hex) = raw.colours.get(key) else {
                return Ok(current);
            };
            let formatted = if hex.starts_with('#') || hex.starts_with("rgba(") {
                hex.clone()
            } else {
                format!("#{hex}")
            };
            Rgba::parse_hypr_rgba(&formatted)
                .map_err(|e| SchemeError::Color(format!("{key}={hex}: {e}")))
        };

        scheme.background = clamp_surface_chroma(pick("background", scheme.background)?);
        scheme.surface = clamp_surface_chroma(pick("surface", scheme.surface)?);
        scheme.surface_container_low =
            clamp_surface_chroma(pick("surfaceContainerLow", scheme.surface_container_low)?);
        scheme.surface_container =
            clamp_surface_chroma(pick("surfaceContainer", scheme.surface_container)?);
        scheme.surface_container_high =
            clamp_surface_chroma(pick("surfaceContainerHigh", scheme.surface_container_high)?);
        scheme.surface_container_highest = clamp_surface_chroma(pick(
            "surfaceContainerHighest",
            scheme.surface_container_highest,
        )?);
        scheme.on_surface = pick("onSurface", scheme.on_surface)?;
        scheme.on_surface_variant = pick("onSurfaceVariant", scheme.on_surface_variant)?;
        scheme.outline = pick("outline", scheme.outline)?;
        scheme.outline_variant = pick("outlineVariant", scheme.outline_variant)?;
        scheme.primary = pick("primary", scheme.primary)?;
        scheme.on_primary = pick("onPrimary", scheme.on_primary)?;
        scheme.primary_container = pick("primaryContainer", scheme.primary_container)?;
        scheme.on_primary_container = pick("onPrimaryContainer", scheme.on_primary_container)?;
        scheme.tertiary = pick("tertiary", scheme.tertiary)?;
        scheme.error = pick("error", scheme.error)?;
        Ok(scheme)
    }
}

/// Gently pulls overly warm/saturated neutral surfaces toward neutral charcoal so
/// app chrome and syntax colors retain strong contrast across any dynamic wallpaper.
fn clamp_surface_chroma(c: Rgba) -> Rgba {
    let avg = (u16::from(c.r) + u16::from(c.g) + u16::from(c.b)) / 3;
    let blend = |ch: u8| -> u8 {
        let v = (u16::from(ch) * 3 + avg * 2) / 5;
        u8::try_from(v.min(255)).unwrap_or(ch)
    };
    Rgba::new(blend(c.r), blend(c.g), blend(c.b), c.a)
}

/// Returns `c` with its alpha channel replaced.
pub const fn with_alpha(c: Rgba, alpha: u8) -> Rgba {
    Rgba::new(c.r, c.g, c.b, alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twilight_default_has_distinct_multi_hue_semantic_tokens() {
        let s = CaelestiaScheme::caelestia_twilight();
        assert_ne!(s.primary, s.secondary);
        assert_ne!(s.secondary, s.success);
        assert_ne!(s.success, s.warning);
        assert_ne!(s.warning, s.error);
        assert_ne!(s.app_surface, s.surface_container_low);
    }

    #[test]
    fn parses_caelestia_scheme_json_tokens() -> Result<(), SchemeError> {
        let json = r#"{
            "name": "dynamic",
            "mode": "dark",
            "colours": {
                "background": "130d09",
                "surfaceContainer": "211811",
                "primary": "f2bc90",
                "onPrimary": "5c3816",
                "onSurface": "f7e2d3"
            }
        }"#;
        let parsed = CaelestiaScheme::from_scheme_json(json)?;
        assert_eq!(parsed.primary, Rgba::new(0xf2, 0xbc, 0x90, 0xFF));
        assert_eq!(parsed.on_surface, Rgba::new(0xf7, 0xe2, 0xd3, 0xFF));
        Ok(())
    }
}
