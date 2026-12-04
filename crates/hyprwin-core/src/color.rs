//! RGBA color representation and Hyprland `rgba(RRGGBBAA)` parser.

use std::fmt;

/// An 8-bit-per-channel RGBA color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

/// Errors returned when parsing a Hyprland color string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ColorParseError {
    UnsupportedFormat,
    InvalidLength,
    InvalidHex,
}

impl fmt::Display for ColorParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedFormat => f.write_str("expected `rgba(...)` or `#RRGGBB[AA]` format"),
            Self::InvalidLength => f.write_str("expected 6 or 8 hex digits"),
            Self::InvalidHex => f.write_str("invalid hexadecimal digit in color"),
        }
    }
}

impl std::error::Error for ColorParseError {}

impl Rgba {
    /// Creates an RGBA color from raw channel bytes.
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Parses Hyprland-style `rgba(RRGGBBAA)` or `#RRGGBB[AA]` strings.
    ///
    /// # Errors
    /// Returns [`ColorParseError`] when the input does not match a valid color format.
    pub fn parse_hypr_rgba(input: &str) -> Result<Self, ColorParseError> {
        let trimmed = input.trim();
        let hex = if let Some(inner) = trimmed
            .strip_prefix("rgba(")
            .and_then(|s| s.strip_suffix(')'))
        {
            inner.trim()
        } else if let Some(rest) = trimmed.strip_prefix('#') {
            rest.trim()
        } else {
            return Err(ColorParseError::UnsupportedFormat);
        };

        let bytes = hex.as_bytes();
        match bytes.len() {
            6 => Ok(Self {
                r: parse_hex_pair(&bytes[0..2])?,
                g: parse_hex_pair(&bytes[2..4])?,
                b: parse_hex_pair(&bytes[4..6])?,
                a: 0xFF,
            }),
            8 => Ok(Self {
                r: parse_hex_pair(&bytes[0..2])?,
                g: parse_hex_pair(&bytes[2..4])?,
                b: parse_hex_pair(&bytes[4..6])?,
                a: parse_hex_pair(&bytes[6..8])?,
            }),
            _ => Err(ColorParseError::InvalidLength),
        }
    }

    /// Converts to a Win32 `COLORREF` (`0x00BBGGRR`, ignoring alpha).
    pub const fn to_colorref(self) -> u32 {
        (self.b as u32) << 16 | (self.g as u32) << 8 | (self.r as u32)
    }

    /// Converts to normalized `[0.0, 1.0]` RGBA floats for GPU rendering.
    pub fn to_f32_array(self) -> [f32; 4] {
        [
            f32::from(self.r) / 255.0,
            f32::from(self.g) / 255.0,
            f32::from(self.b) / 255.0,
            f32::from(self.a) / 255.0,
        ]
    }
}

fn parse_hex_pair(pair: &[u8]) -> Result<u8, ColorParseError> {
    let hi = hex_nibble(pair[0])?;
    let lo = hex_nibble(pair[1])?;
    Ok((hi << 4) | lo)
}

const fn hex_nibble(byte: u8) -> Result<u8, ColorParseError> {
    match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        b'A'..=b'F' => Ok(byte - b'A' + 10),
        _ => Err(ColorParseError::InvalidHex),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_base_setup_colors() -> Result<(), ColorParseError> {
        let active = Rgba::parse_hypr_rgba("rgba(50453a77)")?;
        assert_eq!(active, Rgba::new(0x50, 0x45, 0x3a, 0x77));

        let bg = Rgba::parse_hypr_rgba("rgba(19120cFF)")?;
        assert_eq!(bg, Rgba::new(0x19, 0x12, 0x0c, 0xFF));

        let pin = Rgba::parse_hypr_rgba("#fbba73AA")?;
        assert_eq!(pin, Rgba::new(0xfb, 0xba, 0x73, 0xAA));
        assert_eq!(pin.to_colorref(), 0x0073_bafb);
        Ok(())
    }

    #[test]
    fn rejects_invalid_color_strings() {
        assert_eq!(
            Rgba::parse_hypr_rgba("rgb(123456)"),
            Err(ColorParseError::UnsupportedFormat)
        );
        assert_eq!(
            Rgba::parse_hypr_rgba("rgba(12345)"),
            Err(ColorParseError::InvalidLength)
        );
        assert_eq!(
            Rgba::parse_hypr_rgba("rgba(zzzzzzzz)"),
            Err(ColorParseError::InvalidHex)
        );
    }
}
