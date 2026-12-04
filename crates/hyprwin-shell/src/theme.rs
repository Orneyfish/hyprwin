//! Caelestia Material 3 tonalspot palette tokens (`~/.local/state/caelestia/scheme.json`).

use std::fmt;

use hyprwin_core::Rgba;
use serde::Deserialize;

/// Material 3 color palette matching the active Caelestia theme.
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
    pub term_green: Rgba,
    pub term_blue: Rgba,
    pub term_yellow: Rgba,
    pub term_red: Rgba,
    pub pinned_amber: Rgba,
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
        Self::espresso_tonalspot()
    }
}

impl CaelestiaScheme {
    /// Exact Material 3 dark tonalspot palette from `~/.local/state/caelestia/scheme.json`.
    pub fn espresso_tonalspot() -> Self {
        Self {
            name: "dynamic".to_string(),
            mode: "dark".to_string(),
            background: Rgba::new(0x13, 0x0d, 0x09, 0xFF),
            surface: Rgba::new(0x13, 0x0d, 0x09, 0xFF),
            surface_container_low: Rgba::new(0x19, 0x12, 0x0c, 0xFF),
            surface_container: Rgba::new(0x21, 0x18, 0x11, 0xFF),
            surface_container_high: Rgba::new(0x27, 0x1e, 0x16, 0xFF),
            surface_container_highest: Rgba::new(0x2f, 0x24, 0x1a, 0xFF),
            on_surface: Rgba::new(0xf7, 0xe2, 0xd3, 0xFF),
            on_surface_variant: Rgba::new(0xba, 0xa8, 0x9b, 0xFF),
            outline: Rgba::new(0x83, 0x72, 0x67, 0xFF),
            outline_variant: Rgba::new(0x53, 0x45, 0x3b, 0xFF),
            primary: Rgba::new(0xf2, 0xbc, 0x90, 0xFF),
            on_primary: Rgba::new(0x5c, 0x38, 0x16, 0xFF),
            primary_container: Rgba::new(0x71, 0x4a, 0x27, 0xFF),
            on_primary_container: Rgba::new(0xff, 0xdd, 0xc4, 0xFF),
            secondary: Rgba::new(0xe3, 0xc0, 0xa5, 0xFF),
            secondary_container: Rgba::new(0x4e, 0x37, 0x23, 0xFF),
            on_secondary_container: Rgba::new(0xdb, 0xb9, 0x9f, 0xFF),
            tertiary: Rgba::new(0xff, 0xfa, 0xdf, 0xFF),
            error: Rgba::new(0xf9, 0x77, 0x58, 0xFF),
            success: Rgba::new(0xb5, 0xcc, 0xba, 0xFF),
            term_green: Rgba::new(0xff, 0xda, 0xa7, 0xFF),
            term_blue: Rgba::new(0xd8, 0xbd, 0x92, 0xFF),
            term_yellow: Rgba::new(0xff, 0xee, 0xe1, 0xFF),
            term_red: Rgba::new(0xff, 0x9b, 0x60, 0xFF),
            pinned_amber: Rgba::new(0xfb, 0xba, 0x73, 0xFF),
        }
    }

    /// Parses a Caelestia `scheme.json` payload, falling back to defaults for optional tokens.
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

        scheme.background = pick("background", scheme.background)?;
        scheme.surface = pick("surface", scheme.surface)?;
        scheme.surface_container_low = pick("surfaceContainerLow", scheme.surface_container_low)?;
        scheme.surface_container = pick("surfaceContainer", scheme.surface_container)?;
        scheme.surface_container_high =
            pick("surfaceContainerHigh", scheme.surface_container_high)?;
        scheme.surface_container_highest =
            pick("surfaceContainerHighest", scheme.surface_container_highest)?;
        scheme.on_surface = pick("onSurface", scheme.on_surface)?;
        scheme.on_surface_variant = pick("onSurfaceVariant", scheme.on_surface_variant)?;
        scheme.outline = pick("outline", scheme.outline)?;
        scheme.outline_variant = pick("outlineVariant", scheme.outline_variant)?;
        scheme.primary = pick("primary", scheme.primary)?;
        scheme.on_primary = pick("onPrimary", scheme.on_primary)?;
        scheme.primary_container = pick("primaryContainer", scheme.primary_container)?;
        scheme.on_primary_container = pick("onPrimaryContainer", scheme.on_primary_container)?;
        scheme.secondary = pick("secondary", scheme.secondary)?;
        scheme.secondary_container = pick("secondaryContainer", scheme.secondary_container)?;
        scheme.on_secondary_container =
            pick("onSecondaryContainer", scheme.on_secondary_container)?;
        scheme.tertiary = pick("tertiary", scheme.tertiary)?;
        scheme.error = pick("error", scheme.error)?;
        scheme.success = pick("success", scheme.success)?;
        Ok(scheme)
    }
}

/// Returns `c` with its alpha channel replaced.
pub const fn with_alpha(c: Rgba, alpha: u8) -> Rgba {
    Rgba::new(c.r, c.g, c.b, alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(parsed.surface_container, Rgba::new(0x21, 0x18, 0x11, 0xFF));
        Ok(())
    }
}
