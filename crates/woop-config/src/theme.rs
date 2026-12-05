//! Colour themes: the built-in ones and the user's overrides.

use serde::Deserialize;

use crate::ConfigError;

/// A colour as red, green and blue components.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    const fn hex(value: u32) -> Self {
        let [_, r, g, b] = value.to_be_bytes();
        Self(r, g, b)
    }

    /// Parses `#rrggbb`.
    fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix('#')?;
        if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(digits, 16).ok().map(Self::hex)
    }
}

/// Every colour Woop draws with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Colors {
    /// Default text.
    pub foreground: Rgb,
    /// Default background.
    pub background: Rgb,
    /// The cursor, the focused pane's outline and the active editor.
    pub cursor: Rgb,
    /// Selected text.
    pub selection: Rgb,
    /// Lines between command blocks.
    pub separator: Rgb,
    /// Commands that succeeded.
    pub success: Rgb,
    /// Commands that failed. Notices use the yellow of `ansi`.
    pub failure: Rgb,
    /// The 16 ANSI colours: 8 normal followed by 8 bright.
    pub ansi: [Rgb; 16],
}

/// Names of the built-in themes, the first being the default.
pub const THEMES: [&str; 11] = [
    "dark", "ink", "dusk", "forest", "mist", "ember", "midnight", "light", "paper", "frost", "sage",
];

impl Colors {
    /// The default dark theme: a neutral graphite (ADR 0035).
    pub const fn dark() -> Self {
        Self {
            foreground: Rgb::hex(0xd9dadd),
            background: Rgb::hex(0x1d1f22),
            cursor: Rgb::hex(0x7fa7e0),
            selection: Rgb::hex(0x34415a),
            separator: Rgb::hex(0x2f3236),
            success: Rgb::hex(0x62b58a),
            failure: Rgb::hex(0xe0736b),
            ansi: [
                Rgb::hex(0x2b2d31),
                Rgb::hex(0xe0736b),
                Rgb::hex(0x62b58a),
                Rgb::hex(0xe5a35b),
                Rgb::hex(0x7fa7e0),
                Rgb::hex(0xb79ad6),
                Rgb::hex(0x6fb8b8),
                Rgb::hex(0xc8cacf),
                Rgb::hex(0x85888f),
                Rgb::hex(0xec9089),
                Rgb::hex(0x84cba5),
                Rgb::hex(0xefbd85),
                Rgb::hex(0xa1bfec),
                Rgb::hex(0xcdb7e4),
                Rgb::hex(0x8fd0d0),
                Rgb::hex(0xf2f3f5),
            ],
        }
    }

    /// A light theme, with the dark theme's teal accent.
    pub const fn light() -> Self {
        Self {
            foreground: Rgb::hex(0x24292f),
            background: Rgb::hex(0xfafafa),
            cursor: Rgb::hex(0x0a6e74),
            selection: Rgb::hex(0xc6e6e8),
            separator: Rgb::hex(0xd8dce1),
            success: Rgb::hex(0x1a7f37),
            failure: Rgb::hex(0xb42318),
            ansi: [
                Rgb::hex(0x24292f),
                Rgb::hex(0xcf222e),
                Rgb::hex(0x116329),
                Rgb::hex(0x7d4e00),
                Rgb::hex(0x0550ae),
                Rgb::hex(0x8250df),
                Rgb::hex(0x1b7c83),
                Rgb::hex(0x6e7781),
                Rgb::hex(0x57606a),
                Rgb::hex(0xa40e26),
                Rgb::hex(0x1a7f37),
                Rgb::hex(0x633c01),
                Rgb::hex(0x0969da),
                Rgb::hex(0x6639ba),
                Rgb::hex(0x3192aa),
                Rgb::hex(0x8c959f),
            ],
        }
    }

    /// Every built-in theme, with its name.
    pub fn all() -> impl Iterator<Item = (&'static str, Self)> {
        THEMES
            .into_iter()
            .filter_map(|name| Self::named(name).map(|colors| (name, colors)))
    }

    /// A deep blue-black theme with a teal accent.
    const fn ink() -> Self {
        Self {
            foreground: Rgb::hex(0xd8dee9),
            background: Rgb::hex(0x0e1116),
            cursor: Rgb::hex(0x3ddbd9),
            selection: Rgb::hex(0x1d3b4a),
            separator: Rgb::hex(0x232a33),
            success: Rgb::hex(0x57d38c),
            failure: Rgb::hex(0xff6b7a),
            ansi: [
                Rgb::hex(0x161b22),
                Rgb::hex(0xff6b7a),
                Rgb::hex(0x57d38c),
                Rgb::hex(0xf2cc60),
                Rgb::hex(0x58a6ff),
                Rgb::hex(0xd2a8ff),
                Rgb::hex(0x3ddbd9),
                Rgb::hex(0xc9d1d9),
                Rgb::hex(0x6e7681),
                Rgb::hex(0xff8f9b),
                Rgb::hex(0x7ee2a8),
                Rgb::hex(0xf7da84),
                Rgb::hex(0x82bcff),
                Rgb::hex(0xe2c5ff),
                Rgb::hex(0x74e8e6),
                Rgb::hex(0xf0f3f6),
            ],
        }
    }

    /// A warm dark theme, plum and copper.
    const fn dusk() -> Self {
        Self {
            foreground: Rgb::hex(0xe6dcd8),
            background: Rgb::hex(0x231c22),
            cursor: Rgb::hex(0xe39a72),
            selection: Rgb::hex(0x4a3540),
            separator: Rgb::hex(0x382d35),
            success: Rgb::hex(0x9dbf7a),
            failure: Rgb::hex(0xe8786f),
            ansi: [
                Rgb::hex(0x382d35),
                Rgb::hex(0xe8786f),
                Rgb::hex(0x9dbf7a),
                Rgb::hex(0xe6b566),
                Rgb::hex(0x8fa8d8),
                Rgb::hex(0xc993c0),
                Rgb::hex(0x7fbcb0),
                Rgb::hex(0xd6cac6),
                Rgb::hex(0x93838b),
                Rgb::hex(0xf09a92),
                Rgb::hex(0xb7d398),
                Rgb::hex(0xf0c98a),
                Rgb::hex(0xaec1e6),
                Rgb::hex(0xdbb1d4),
                Rgb::hex(0xa2d2c8),
                Rgb::hex(0xf7efec),
            ],
        }
    }

    /// A light theme on warm paper.
    const fn paper() -> Self {
        Self {
            foreground: Rgb::hex(0x33302a),
            background: Rgb::hex(0xfbf8f1),
            cursor: Rgb::hex(0x9a5a12),
            selection: Rgb::hex(0xeadfc6),
            separator: Rgb::hex(0xe3dccb),
            success: Rgb::hex(0x47702a),
            failure: Rgb::hex(0xad3426),
            ansi: [
                Rgb::hex(0x33302a),
                Rgb::hex(0xad3426),
                Rgb::hex(0x47702a),
                Rgb::hex(0x8a5a00),
                Rgb::hex(0x2c5d94),
                Rgb::hex(0x84477f),
                Rgb::hex(0x1f6f6c),
                Rgb::hex(0x7a7466),
                Rgb::hex(0x645e52),
                Rgb::hex(0x8c2418),
                Rgb::hex(0x35581d),
                Rgb::hex(0x6d4600),
                Rgb::hex(0x1e4a7a),
                Rgb::hex(0x6b3567),
                Rgb::hex(0x125654),
                Rgb::hex(0x948d7d),
            ],
        }
    }

    /// A deep green-black theme with a moss accent.
    const fn forest() -> Self {
        Self {
            foreground: Rgb::hex(0xd5ded6),
            background: Rgb::hex(0x0f1512),
            cursor: Rgb::hex(0x8fd18a),
            selection: Rgb::hex(0x24392c),
            separator: Rgb::hex(0x1f2a23),
            success: Rgb::hex(0x7fc8a9),
            failure: Rgb::hex(0xef8a7f),
            ansi: [
                Rgb::hex(0x1a221d),
                Rgb::hex(0xef8a7f),
                Rgb::hex(0x8fd18a),
                Rgb::hex(0xe8c46a),
                Rgb::hex(0x7fb0d8),
                Rgb::hex(0xc6a3d6),
                Rgb::hex(0x7fc8a9),
                Rgb::hex(0xc3cdc4),
                Rgb::hex(0x6a7a6f),
                Rgb::hex(0xf5a59c),
                Rgb::hex(0xa9dfa5),
                Rgb::hex(0xf0d48c),
                Rgb::hex(0x9cc4e4),
                Rgb::hex(0xd8bce4),
                Rgb::hex(0x9cd8be),
                Rgb::hex(0xeef3ee),
            ],
        }
    }

    /// A cool slate theme with a lavender accent.
    const fn mist() -> Self {
        Self {
            foreground: Rgb::hex(0xd6dbe6),
            background: Rgb::hex(0x151a22),
            cursor: Rgb::hex(0xa3b3ff),
            selection: Rgb::hex(0x2c3550),
            separator: Rgb::hex(0x252c38),
            success: Rgb::hex(0x8ccf9f),
            failure: Rgb::hex(0xf28f8f),
            ansi: [
                Rgb::hex(0x1e2430),
                Rgb::hex(0xf28f8f),
                Rgb::hex(0x8ccf9f),
                Rgb::hex(0xe9c97a),
                Rgb::hex(0x8fb4f0),
                Rgb::hex(0xc4a8f5),
                Rgb::hex(0x82cfd6),
                Rgb::hex(0xc4cad6),
                Rgb::hex(0x6b7587),
                Rgb::hex(0xf7aaaa),
                Rgb::hex(0xa8dfb7),
                Rgb::hex(0xf2d898),
                Rgb::hex(0xaac8f7),
                Rgb::hex(0xd6c2fa),
                Rgb::hex(0xa0dde2),
                Rgb::hex(0xeef1f6),
            ],
        }
    }

    /// A warm charcoal theme with an amber accent.
    const fn ember() -> Self {
        Self {
            foreground: Rgb::hex(0xe4ddd3),
            background: Rgb::hex(0x141210),
            cursor: Rgb::hex(0xf0a040),
            selection: Rgb::hex(0x3d3024),
            separator: Rgb::hex(0x2a2520),
            success: Rgb::hex(0x9ccf74),
            failure: Rgb::hex(0xf07a6a),
            ansi: [
                Rgb::hex(0x1f1b18),
                Rgb::hex(0xf07a6a),
                Rgb::hex(0x9ccf74),
                Rgb::hex(0xf0c070),
                Rgb::hex(0x8ab4e0),
                Rgb::hex(0xd8a0c8),
                Rgb::hex(0x7cc8b8),
                Rgb::hex(0xd2c9bd),
                Rgb::hex(0x75695e),
                Rgb::hex(0xf79888),
                Rgb::hex(0xb5de94),
                Rgb::hex(0xf6d192),
                Rgb::hex(0xa8c8ea),
                Rgb::hex(0xe5bcd9),
                Rgb::hex(0x9cd8cb),
                Rgb::hex(0xf6f1ea),
            ],
        }
    }

    /// Pure black, for the most contrast.
    const fn midnight() -> Self {
        Self {
            foreground: Rgb::hex(0xf2f2f2),
            background: Rgb::hex(0x000000),
            cursor: Rgb::hex(0x4fe3ff),
            selection: Rgb::hex(0x203a48),
            separator: Rgb::hex(0x262626),
            success: Rgb::hex(0x5af08a),
            failure: Rgb::hex(0xff6b78),
            ansi: [
                Rgb::hex(0x1a1a1a),
                Rgb::hex(0xff6b78),
                Rgb::hex(0x5af08a),
                Rgb::hex(0xffd84f),
                Rgb::hex(0x6cb4ff),
                Rgb::hex(0xe09cff),
                Rgb::hex(0x4fe3ff),
                Rgb::hex(0xdcdcdc),
                Rgb::hex(0x8a8a8a),
                Rgb::hex(0xff8f99),
                Rgb::hex(0x86f5a8),
                Rgb::hex(0xffe384),
                Rgb::hex(0x98caff),
                Rgb::hex(0xebbcff),
                Rgb::hex(0x86ecff),
                Rgb::hex(0xffffff),
            ],
        }
    }

    /// A cool light theme with a blue accent.
    const fn frost() -> Self {
        Self {
            foreground: Rgb::hex(0x1f2630),
            background: Rgb::hex(0xf5f7fa),
            cursor: Rgb::hex(0x1f5bbf),
            selection: Rgb::hex(0xd6e3f7),
            separator: Rgb::hex(0xdfe4eb),
            success: Rgb::hex(0x1f7a3a),
            failure: Rgb::hex(0xa82a22),
            ansi: [
                Rgb::hex(0x1f2630),
                Rgb::hex(0xb8322a),
                Rgb::hex(0x1f7a3a),
                Rgb::hex(0x7d5a00),
                Rgb::hex(0x2a62c4),
                Rgb::hex(0x7a43b6),
                Rgb::hex(0x16707a),
                Rgb::hex(0x6b7685),
                Rgb::hex(0x56606e),
                Rgb::hex(0x9a241d),
                Rgb::hex(0x16612d),
                Rgb::hex(0x634700),
                Rgb::hex(0x1f4e9e),
                Rgb::hex(0x613392),
                Rgb::hex(0x0f5961),
                Rgb::hex(0x8a95a5),
            ],
        }
    }

    /// A soft light theme with a hint of green.
    const fn sage() -> Self {
        Self {
            foreground: Rgb::hex(0x283026),
            background: Rgb::hex(0xf2f4ef),
            cursor: Rgb::hex(0x3b6a2a),
            selection: Rgb::hex(0xdce6d2),
            separator: Rgb::hex(0xdde2d6),
            success: Rgb::hex(0x3a6f2a),
            failure: Rgb::hex(0xab352a),
            ansi: [
                Rgb::hex(0x283026),
                Rgb::hex(0xab352a),
                Rgb::hex(0x3a6f2a),
                Rgb::hex(0x765800),
                Rgb::hex(0x2f5e8c),
                Rgb::hex(0x7a4573),
                Rgb::hex(0x1d6b5e),
                Rgb::hex(0x6e7768),
                Rgb::hex(0x5a6356),
                Rgb::hex(0x8e2a20),
                Rgb::hex(0x2e5a20),
                Rgb::hex(0x5c4400),
                Rgb::hex(0x234a70),
                Rgb::hex(0x60365a),
                Rgb::hex(0x14564b),
                Rgb::hex(0x8b9584),
            ],
        }
    }

    fn named(name: &str) -> Option<Self> {
        match name {
            "dark" => Some(Self::dark()),
            "light" => Some(Self::light()),
            "ink" => Some(Self::ink()),
            "dusk" => Some(Self::dusk()),
            "paper" => Some(Self::paper()),
            "forest" => Some(Self::forest()),
            "mist" => Some(Self::mist()),
            "ember" => Some(Self::ember()),
            "midnight" => Some(Self::midnight()),
            "frost" => Some(Self::frost()),
            "sage" => Some(Self::sage()),
            _ => None,
        }
    }
}

/// The `[colors]` table as written in the file.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawColors {
    theme: Option<String>,
    foreground: Option<String>,
    background: Option<String>,
    cursor: Option<String>,
    selection: Option<String>,
    ansi: Option<Vec<String>>,
}

impl RawColors {
    /// The name of the theme, if given.
    pub(crate) fn theme(&self) -> Option<&str> {
        self.theme.as_deref()
    }

    /// The named theme (the default one if none), with the overrides.
    pub(crate) fn resolve(self) -> Result<Colors, ConfigError> {
        let mut colors = match self.theme.as_deref() {
            None => Colors::dark(),
            Some(name) => Colors::named(name).ok_or_else(|| {
                crate::invalid(format!(
                    "colors.theme must be one of: {}",
                    THEMES.join(", ")
                ))
            })?,
        };
        let color = |name: &str, value: Option<String>, current: Rgb| match value {
            None => Ok(current),
            Some(text) => Rgb::parse(&text)
                .ok_or_else(|| crate::invalid(format!("colors.{name} must be written as #rrggbb"))),
        };
        colors.foreground = color("foreground", self.foreground, colors.foreground)?;
        colors.background = color("background", self.background, colors.background)?;
        colors.cursor = color("cursor", self.cursor, colors.cursor)?;
        colors.selection = color("selection", self.selection, colors.selection)?;
        if let Some(ansi) = self.ansi {
            if ansi.len() != 16 {
                return Err(crate::invalid(
                    "colors.ansi must list 16 colours: 8 normal, then 8 bright".into(),
                ));
            }
            for (slot, text) in colors.ansi.iter_mut().zip(ansi) {
                *slot = color("ansi", Some(text), *slot)?;
            }
        }
        Ok(colors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_colours() {
        assert_eq!(Rgb::parse("#0a1B2c"), Some(Rgb(0x0a, 0x1b, 0x2c)));
        for bad in ["0a1b2c", "#0a1b2", "#0a1b2c0", "#0a1b2g", "#+a1b2c", ""] {
            assert_eq!(Rgb::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn every_theme_is_listed() {
        for name in THEMES {
            assert!(Colors::named(name).is_some(), "{name}");
        }
    }
}
