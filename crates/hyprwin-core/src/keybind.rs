//! Zero-allocation sorted keybind lookup table and Hyprland combo parser.

use std::fmt;
use std::ops::{BitAnd, BitAndAssign, BitOr, BitOrAssign};

/// Bitmask of modifier keys held during a keybinding chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct ModMask(u8);

impl ModMask {
    /// No modifiers held.
    pub const NONE: Self = Self(0);
    /// Windows / Super key.
    pub const SUPER: Self = Self(1 << 0);
    /// Control key.
    pub const CTRL: Self = Self(1 << 1);
    /// Alt / Menu key.
    pub const ALT: Self = Self(1 << 2);
    /// Shift key.
    pub const SHIFT: Self = Self(1 << 3);

    /// Returns the raw modifier bitflags.
    pub const fn bits(self) -> u8 {
        self.0
    }

    /// Constructs a [`ModMask`] truncating any unknown bits.
    pub const fn from_bits_truncate(bits: u8) -> Self {
        Self(bits & (Self::SUPER.0 | Self::CTRL.0 | Self::ALT.0 | Self::SHIFT.0))
    }

    /// Returns `true` if no modifier bits are set.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Returns `true` if all bits in `other` are present in `self`.
    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    /// Returns the union of `self` and `other`.
    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOr for ModMask {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        Self(self.0 | rhs.0)
    }
}

impl BitOrAssign for ModMask {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

impl BitAnd for ModMask {
    type Output = Self;

    fn bitand(self, rhs: Self) -> Self::Output {
        Self(self.0 & rhs.0)
    }
}

impl BitAndAssign for ModMask {
    fn bitand_assign(&mut self, rhs: Self) {
        self.0 &= rhs.0;
    }
}

/// Platform-independent key code covering base Hyprland and `XF86` media bindings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeyCode {
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    D0,
    D1,
    D2,
    D3,
    D4,
    D5,
    D6,
    D7,
    D8,
    D9,
    Tab,
    Escape,
    Slash,
    Return,
    Backspace,
    Space,
    Minus,
    Equal,
    Print,
    Period,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    XF86AudioRaiseVolume,
    XF86AudioLowerVolume,
    XF86AudioMute,
    XF86AudioMicMute,
    XF86AudioPlay,
    XF86AudioPause,
    XF86AudioNext,
    XF86AudioPrev,
    XF86MonBrightnessUp,
    XF86MonBrightnessDown,
    XF86Launch1,
    Left,
    Right,
    Up,
    Down,
}

impl KeyCode {
    /// Parses a Hyprland/XKB key name (case-insensitive) into a [`KeyCode`].
    ///
    /// # Errors
    /// Returns [`KeybindParseError::UnknownKey`] if `raw` is not a recognized key name.
    pub fn parse(raw: &str) -> Result<Self, KeybindParseError> {
        let token = raw.trim();
        if let Some(code) = parse_alnum_key(token)
            .or_else(|| parse_function_key(token))
            .or_else(|| parse_named_key(token))
            .or_else(|| parse_xf86_key(token))
        {
            return Ok(code);
        }
        Err(KeybindParseError::UnknownKey(token.to_string()))
    }
}

fn parse_alnum_key(token: &str) -> Option<KeyCode> {
    let bytes = token.as_bytes();
    if let [ch] = bytes {
        return match ch.to_ascii_uppercase() {
            b'A' => Some(KeyCode::A),
            b'B' => Some(KeyCode::B),
            b'C' => Some(KeyCode::C),
            b'D' => Some(KeyCode::D),
            b'E' => Some(KeyCode::E),
            b'F' => Some(KeyCode::F),
            b'G' => Some(KeyCode::G),
            b'H' => Some(KeyCode::H),
            b'I' => Some(KeyCode::I),
            b'J' => Some(KeyCode::J),
            b'K' => Some(KeyCode::K),
            b'L' => Some(KeyCode::L),
            b'M' => Some(KeyCode::M),
            b'N' => Some(KeyCode::N),
            b'O' => Some(KeyCode::O),
            b'P' => Some(KeyCode::P),
            b'Q' => Some(KeyCode::Q),
            b'R' => Some(KeyCode::R),
            b'S' => Some(KeyCode::S),
            b'T' => Some(KeyCode::T),
            b'U' => Some(KeyCode::U),
            b'V' => Some(KeyCode::V),
            b'W' => Some(KeyCode::W),
            b'X' => Some(KeyCode::X),
            b'Y' => Some(KeyCode::Y),
            b'Z' => Some(KeyCode::Z),
            b'0' => Some(KeyCode::D0),
            b'1' => Some(KeyCode::D1),
            b'2' => Some(KeyCode::D2),
            b'3' => Some(KeyCode::D3),
            b'4' => Some(KeyCode::D4),
            b'5' => Some(KeyCode::D5),
            b'6' => Some(KeyCode::D6),
            b'7' => Some(KeyCode::D7),
            b'8' => Some(KeyCode::D8),
            b'9' => Some(KeyCode::D9),
            b'/' => Some(KeyCode::Slash),
            b'-' => Some(KeyCode::Minus),
            b'=' => Some(KeyCode::Equal),
            b'.' => Some(KeyCode::Period),
            _ => None,
        };
    }
    if token.eq_ignore_ascii_case("D0") {
        Some(KeyCode::D0)
    } else if token.eq_ignore_ascii_case("D1") {
        Some(KeyCode::D1)
    } else if token.eq_ignore_ascii_case("D2") {
        Some(KeyCode::D2)
    } else if token.eq_ignore_ascii_case("D3") {
        Some(KeyCode::D3)
    } else if token.eq_ignore_ascii_case("D4") {
        Some(KeyCode::D4)
    } else if token.eq_ignore_ascii_case("D5") {
        Some(KeyCode::D5)
    } else if token.eq_ignore_ascii_case("D6") {
        Some(KeyCode::D6)
    } else if token.eq_ignore_ascii_case("D7") {
        Some(KeyCode::D7)
    } else if token.eq_ignore_ascii_case("D8") {
        Some(KeyCode::D8)
    } else if token.eq_ignore_ascii_case("D9") {
        Some(KeyCode::D9)
    } else {
        None
    }
}

fn parse_function_key(token: &str) -> Option<KeyCode> {
    if token.eq_ignore_ascii_case("F1") {
        Some(KeyCode::F1)
    } else if token.eq_ignore_ascii_case("F2") {
        Some(KeyCode::F2)
    } else if token.eq_ignore_ascii_case("F3") {
        Some(KeyCode::F3)
    } else if token.eq_ignore_ascii_case("F4") {
        Some(KeyCode::F4)
    } else if token.eq_ignore_ascii_case("F5") {
        Some(KeyCode::F5)
    } else if token.eq_ignore_ascii_case("F6") {
        Some(KeyCode::F6)
    } else if token.eq_ignore_ascii_case("F7") {
        Some(KeyCode::F7)
    } else if token.eq_ignore_ascii_case("F8") {
        Some(KeyCode::F8)
    } else if token.eq_ignore_ascii_case("F9") {
        Some(KeyCode::F9)
    } else if token.eq_ignore_ascii_case("F10") {
        Some(KeyCode::F10)
    } else if token.eq_ignore_ascii_case("F11") {
        Some(KeyCode::F11)
    } else if token.eq_ignore_ascii_case("F12") {
        Some(KeyCode::F12)
    } else {
        None
    }
}

fn parse_named_key(token: &str) -> Option<KeyCode> {
    if token.eq_ignore_ascii_case("Tab") {
        Some(KeyCode::Tab)
    } else if token.eq_ignore_ascii_case("Escape") || token.eq_ignore_ascii_case("Esc") {
        Some(KeyCode::Escape)
    } else if token.eq_ignore_ascii_case("Slash") {
        Some(KeyCode::Slash)
    } else if token.eq_ignore_ascii_case("Return") || token.eq_ignore_ascii_case("Enter") {
        Some(KeyCode::Return)
    } else if token.eq_ignore_ascii_case("Backspace") {
        Some(KeyCode::Backspace)
    } else if token.eq_ignore_ascii_case("Space") {
        Some(KeyCode::Space)
    } else if token.eq_ignore_ascii_case("Minus") {
        Some(KeyCode::Minus)
    } else if token.eq_ignore_ascii_case("Equal") {
        Some(KeyCode::Equal)
    } else if token.eq_ignore_ascii_case("Print") || token.eq_ignore_ascii_case("PrintScreen") {
        Some(KeyCode::Print)
    } else if token.eq_ignore_ascii_case("Period") {
        Some(KeyCode::Period)
    } else if token.eq_ignore_ascii_case("Left") {
        Some(KeyCode::Left)
    } else if token.eq_ignore_ascii_case("Right") {
        Some(KeyCode::Right)
    } else if token.eq_ignore_ascii_case("Up") {
        Some(KeyCode::Up)
    } else if token.eq_ignore_ascii_case("Down") {
        Some(KeyCode::Down)
    } else {
        None
    }
}

fn parse_xf86_key(token: &str) -> Option<KeyCode> {
    if token.eq_ignore_ascii_case("XF86AudioRaiseVolume") {
        Some(KeyCode::XF86AudioRaiseVolume)
    } else if token.eq_ignore_ascii_case("XF86AudioLowerVolume") {
        Some(KeyCode::XF86AudioLowerVolume)
    } else if token.eq_ignore_ascii_case("XF86AudioMute") {
        Some(KeyCode::XF86AudioMute)
    } else if token.eq_ignore_ascii_case("XF86AudioMicMute") {
        Some(KeyCode::XF86AudioMicMute)
    } else if token.eq_ignore_ascii_case("XF86AudioPlay") {
        Some(KeyCode::XF86AudioPlay)
    } else if token.eq_ignore_ascii_case("XF86AudioPause") {
        Some(KeyCode::XF86AudioPause)
    } else if token.eq_ignore_ascii_case("XF86AudioNext") {
        Some(KeyCode::XF86AudioNext)
    } else if token.eq_ignore_ascii_case("XF86AudioPrev") {
        Some(KeyCode::XF86AudioPrev)
    } else if token.eq_ignore_ascii_case("XF86MonBrightnessUp") {
        Some(KeyCode::XF86MonBrightnessUp)
    } else if token.eq_ignore_ascii_case("XF86MonBrightnessDown") {
        Some(KeyCode::XF86MonBrightnessDown)
    } else if token.eq_ignore_ascii_case("XF86Launch1") {
        Some(KeyCode::XF86Launch1)
    } else {
        None
    }
}

fn parse_modifier(token: &str) -> Option<ModMask> {
    if token.eq_ignore_ascii_case("SUPER")
        || token.eq_ignore_ascii_case("WIN")
        || token.eq_ignore_ascii_case("META")
        || token.eq_ignore_ascii_case("MOD4")
    {
        Some(ModMask::SUPER)
    } else if token.eq_ignore_ascii_case("CTRL")
        || token.eq_ignore_ascii_case("CONTROL")
        || token.eq_ignore_ascii_case("LCTRL")
        || token.eq_ignore_ascii_case("RCTRL")
    {
        Some(ModMask::CTRL)
    } else if token.eq_ignore_ascii_case("ALT")
        || token.eq_ignore_ascii_case("MOD1")
        || token.eq_ignore_ascii_case("LALT")
        || token.eq_ignore_ascii_case("RALT")
    {
        Some(ModMask::ALT)
    } else if token.eq_ignore_ascii_case("SHIFT")
        || token.eq_ignore_ascii_case("LSHIFT")
        || token.eq_ignore_ascii_case("RSHIFT")
    {
        Some(ModMask::SHIFT)
    } else {
        None
    }
}

/// Error returned when parsing a keybind string such as `"SUPER + SHIFT + S"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeybindParseError {
    EmptyCombo,
    EmptyToken,
    MissingKey,
    MultipleKeys,
    UnknownKey(String),
}

impl fmt::Display for KeybindParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyCombo => f.write_str("empty keybind combination"),
            Self::EmptyToken => f.write_str("empty token in keybind combination"),
            Self::MissingKey => f.write_str("keybind combination has modifiers but no key"),
            Self::MultipleKeys => f.write_str("keybind combination specifies more than one key"),
            Self::UnknownKey(key) => write!(f, "unknown key in keybind combination: `{key}`"),
        }
    }
}

impl std::error::Error for KeybindParseError {}

/// Canonical `(ModMask, KeyCode)` keybinding chord.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeybindCombo {
    pub mods: ModMask,
    pub key: KeyCode,
}

impl KeybindCombo {
    /// Creates a new keybind combination.
    pub const fn new(mods: ModMask, key: KeyCode) -> Self {
        Self { mods, key }
    }

    /// Parses a chord string like `"SUPER + SHIFT + S"` or `"ALT+Tab"`.
    ///
    /// # Errors
    /// Returns [`KeybindParseError`] when the string is empty, omits a primary key,
    /// contains multiple primary keys, or contains an unrecognized key name.
    pub fn parse(input: &str) -> Result<Self, KeybindParseError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(KeybindParseError::EmptyCombo);
        }

        let mut mods = ModMask::NONE;
        let mut key: Option<KeyCode> = None;

        for part in trimmed.split('+') {
            let token = part.trim();
            if token.is_empty() {
                return Err(KeybindParseError::EmptyToken);
            }
            if let Some(m) = parse_modifier(token) {
                mods |= m;
            } else {
                if key.is_some() {
                    return Err(KeybindParseError::MultipleKeys);
                }
                key = Some(KeyCode::parse(token)?);
            }
        }

        let Some(primary_key) = key else {
            return Err(KeybindParseError::MissingKey);
        };

        Ok(Self {
            mods,
            key: primary_key,
        })
    }
}

/// Entry stored inside a sorted [`KeybindTable`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeybindEntry<A> {
    pub combo: KeybindCombo,
    pub action: A,
    pub release: bool,
    pub locked: bool,
    pub repeating: bool,
}

impl<A> KeybindEntry<A> {
    /// Creates a standard press-triggered [`KeybindEntry`] (`release = false`, `locked = false`, `repeating = false`).
    pub const fn new(combo: KeybindCombo, action: A) -> Self {
        Self {
            combo,
            action,
            release: false,
            locked: false,
            repeating: false,
        }
    }
}

/// Sorted lookup table enabling `O(log N)` zero-allocation hotkey dispatch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeybindTable<A> {
    entries: Vec<KeybindEntry<A>>,
}

impl<A> Default for KeybindTable<A> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl<A> KeybindTable<A> {
    /// Builds a sorted lookup table from `entries`.
    ///
    /// If multiple entries bind the exact same `(mods, key, release)` tuple, the later entry wins.
    pub fn new(mut entries: Vec<KeybindEntry<A>>) -> Self {
        entries.sort_by_key(|e| (e.combo.mods, e.combo.key, e.release));
        entries.dedup_by(|later, earlier| {
            let same = (later.combo.mods, later.combo.key, later.release)
                == (earlier.combo.mods, earlier.combo.key, earlier.release);
            if same {
                std::mem::swap(earlier, later);
                true
            } else {
                false
            }
        });
        Self { entries }
    }

    /// Number of unique bindings in the table.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` if no bindings are registered.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Returns all sorted keybinding entries.
    pub fn entries(&self) -> &[KeybindEntry<A>] {
        &self.entries
    }

    /// Performs an `O(log N)` zero-allocation binary search for `(mods, key, release)`.
    pub fn lookup(&self, mods: ModMask, key: KeyCode, release: bool) -> Option<&KeybindEntry<A>> {
        let idx = self
            .entries
            .binary_search_by(|e| (e.combo.mods, e.combo.key, e.release).cmp(&(mods, key, release)))
            .ok()?;
        self.entries.get(idx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_base_and_media_keybind_combos() -> Result<(), KeybindParseError> {
        assert_eq!(
            KeybindCombo::parse("SUPER + SHIFT + S")?,
            KeybindCombo::new(ModMask::SUPER | ModMask::SHIFT, KeyCode::S)
        );
        assert_eq!(
            KeybindCombo::parse("ALT + Tab")?,
            KeybindCombo::new(ModMask::ALT, KeyCode::Tab)
        );
        assert_eq!(
            KeybindCombo::parse("SUPER + Escape")?,
            KeybindCombo::new(ModMask::SUPER, KeyCode::Escape)
        );
        assert_eq!(
            KeybindCombo::parse("SUPER + Slash")?,
            KeybindCombo::new(ModMask::SUPER, KeyCode::Slash)
        );
        assert_eq!(
            KeybindCombo::parse("CTRL + ALT + F12")?,
            KeybindCombo::new(ModMask::CTRL | ModMask::ALT, KeyCode::F12)
        );
        assert_eq!(
            KeybindCombo::parse("XF86AudioRaiseVolume")?,
            KeybindCombo::new(ModMask::NONE, KeyCode::XF86AudioRaiseVolume)
        );
        assert_eq!(
            KeybindCombo::parse("super+1")?,
            KeybindCombo::new(ModMask::SUPER, KeyCode::D1)
        );
        Ok(())
    }

    #[test]
    fn rejects_malformed_keybind_combos() {
        assert_eq!(KeybindCombo::parse(""), Err(KeybindParseError::EmptyCombo));
        assert_eq!(
            KeybindCombo::parse("SUPER + "),
            Err(KeybindParseError::EmptyToken)
        );
        assert_eq!(
            KeybindCombo::parse("SUPER + SHIFT"),
            Err(KeybindParseError::MissingKey)
        );
        assert_eq!(
            KeybindCombo::parse("SUPER + A + B"),
            Err(KeybindParseError::MultipleKeys)
        );
        assert!(matches!(
            KeybindCombo::parse("SUPER + NonExistentKey"),
            Err(KeybindParseError::UnknownKey(_))
        ));
    }

    #[test]
    fn sorted_table_performs_binary_search_lookup() -> Result<(), KeybindParseError> {
        let entries = vec![
            KeybindEntry::new(KeybindCombo::parse("SUPER + J")?, "bar"),
            KeybindEntry::new(KeybindCombo::parse("ALT + Tab")?, "cyclenext"),
            KeybindEntry::new(KeybindCombo::parse("SUPER + SHIFT + S")?, "snip"),
            KeybindEntry {
                combo: KeybindCombo::parse("SUPER + J")?,
                action: "bar_release",
                release: true,
                locked: false,
                repeating: false,
            },
            KeybindEntry::new(KeybindCombo::parse("SUPER + J")?, "bar_override"),
        ];

        let table = KeybindTable::new(entries);
        assert_eq!(table.len(), 4);

        let press_j = table.lookup(ModMask::SUPER, KeyCode::J, false);
        assert_eq!(press_j.map(|e| e.action), Some("bar_override"));

        let release_j = table.lookup(ModMask::SUPER, KeyCode::J, true);
        assert_eq!(release_j.map(|e| e.action), Some("bar_release"));

        let snip = table.lookup(ModMask::SUPER | ModMask::SHIFT, KeyCode::S, false);
        assert_eq!(snip.map(|e| e.action), Some("snip"));

        assert_eq!(table.lookup(ModMask::CTRL, KeyCode::J, false), None);
        Ok(())
    }
}
