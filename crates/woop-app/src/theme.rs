//! Colours used to draw the terminal.

use iced::Color;
use woop_config::{Colors, Rgb};
use woop_term::Color as CellColor;

/// A terminal colour scheme.
#[derive(Debug, Clone)]
pub struct Palette {
    /// Default text colour.
    pub foreground: Color,
    /// Default background colour.
    pub background: Color,
    /// Cursor colour.
    pub cursor: Color,
    /// Background of selected text.
    pub selection: Color,
    /// Lines between command blocks.
    pub separator: Color,
    /// Commands that succeeded.
    pub success: Color,
    /// Commands that failed.
    pub failure: Color,
    /// Notices that need attention: the theme's yellow.
    pub warning: Color,
    /// The 16 ANSI colours: 8 normal followed by 8 bright.
    pub ansi: [Color; 16],
}

impl Default for Palette {
    fn default() -> Self {
        Self::from(&Colors::dark())
    }
}

impl From<&Colors> for Palette {
    /// The palette for colours from the configuration (ADR 0020).
    fn from(colors: &Colors) -> Self {
        let color = |Rgb(r, g, b): Rgb| Color::from_rgb8(r, g, b);
        Self {
            foreground: color(colors.foreground),
            background: color(colors.background),
            cursor: color(colors.cursor),
            selection: color(colors.selection),
            separator: color(colors.separator),
            success: color(colors.success),
            failure: color(colors.failure),
            warning: color(colors.ansi[3]),
            ansi: colors.ansi.map(color),
        }
    }
}

impl Palette {
    /// Resolves a cell colour. Bold text in one of the 8 normal ANSI colours
    /// is shown in its bright variant.
    pub fn resolve(&self, color: CellColor, bold: bool) -> Color {
        match color {
            CellColor::Foreground => self.foreground,
            CellColor::Background => self.background,
            CellColor::Indexed(index) if index < 8 && bold => self.ansi[usize::from(index) + 8],
            CellColor::Indexed(index) => self.indexed(index),
            CellColor::Rgb(r, g, b) => Color::from_rgb8(r, g, b),
        }
    }

    /// Returns an entry of the 256-colour palette.
    pub fn indexed(&self, index: u8) -> Color {
        match index {
            0..=15 => self.ansi[usize::from(index)],
            16..=231 => {
                let index = index - 16;
                let level = |value: u8| if value == 0 { 0 } else { 55 + value * 40 };
                Color::from_rgb8(level(index / 36), level((index / 6) % 6), level(index % 6))
            }
            232..=255 => {
                let gray = 8 + (index - 232) * 10;
                Color::from_rgb8(gray, gray, gray)
            }
        }
    }
}

/// `a` with the share `amount` of `b` mixed in.
pub fn mix(a: Color, b: Color, amount: f32) -> Color {
    let mix = |a: f32, b: f32| a * (1.0 - amount) + b * amount;
    Color {
        r: mix(a.r, b.r),
        g: mix(a.g, b.g),
        b: mix(a.b, b.b),
        a: a.a,
    }
}

/// How firmly faint text stands back: the share of the background mixed into
/// it. Dark text on a light background fades sooner than the reverse.
#[derive(Debug, Clone, Copy)]
pub enum Faint {
    /// Details, read as any text.
    Detail,
    /// A prompt above the command it was for.
    Prompt,
    /// What is suggested to follow the line.
    Suggestion,
}

/// `text` as it stands back from `background`.
pub fn faint(text: Color, background: Color, what: Faint) -> Color {
    let share = match (what, is_dark(background)) {
        (Faint::Detail, true) => 0.37,
        (Faint::Detail, false) => 0.23,
        (Faint::Prompt, true) => 0.55,
        (Faint::Prompt, false) => 0.46,
        (Faint::Suggestion, true) => 0.58,
        (Faint::Suggestion, false) => 0.49,
    };
    mix(text, background, share)
}

/// Whether `color` is dark, as a background.
pub fn is_dark(color: Color) -> bool {
    0.299 * color.r + 0.587 * color.g + 0.114 * color.b < 0.5
}

/// A surface one step above `background`, towards `foreground`: the
/// command editor's panel and other raised parts (ADR 0026).
pub fn raised(background: Color, foreground: Color) -> Color {
    let mix = |a: f32, b: f32| a * 0.94 + b * 0.06;
    Color {
        r: mix(background.r, foreground.r),
        g: mix(background.g, foreground.g),
        b: mix(background.b, foreground.b),
        a: background.a,
    }
}

/// A faint wash of `color` over `background`, behind text in that colour:
/// the result chips of command blocks (ADR 0027).
pub fn tint(color: Color, background: Color) -> Color {
    let mix = |a: f32, b: f32| a * 0.16 + b * 0.84;
    Color {
        r: mix(color.r, background.r),
        g: mix(color.g, background.g),
        b: mix(color.b, background.b),
        a: background.a,
    }
}

/// Mixes a colour towards the background, used for faint text.
pub fn dim(color: Color, background: Color) -> Color {
    // Firm enough to keep faint text readable on raised surfaces in the
    // light theme (ADR 0029).
    let mix = |a: f32, b: f32| a * 0.7 + b * 0.3;
    Color {
        r: mix(color.r, background.r),
        g: mix(color.g, background.g),
        b: mix(color.b, background.b),
        a: color.a,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How much lighter the lighter of two colours is (WCAG 2): 1 to 21.
    fn contrast(a: Color, b: Color) -> f32 {
        let light = |color: Color| {
            let part = |value: f32| {
                if value <= 0.040_45 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * part(color.r) + 0.7152 * part(color.g) + 0.0722 * part(color.b) + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    #[test]
    fn every_text_of_every_theme_can_be_read() {
        let mut low = Vec::new();
        for (name, colors) in Colors::all() {
            let palette = Palette::from(&colors);
            let style = crate::ui::Style::from(&palette);
            let mut check = |what: &str, text: Color, on: Color, least: f32| {
                let contrast = contrast(text, on);
                if contrast < least {
                    low.push(format!("{name}: {what} {contrast:.2}, not {least}"));
                }
            };
            for (place, on) in [
                ("chrome", style.chrome),
                ("hover", style.hover),
                ("chosen", style.chosen),
                ("panel", style.panel),
                ("card", style.card),
            ] {
                check(&format!("text on {place}"), style.text, on, 7.0);
                check(&format!("details on {place}"), style.muted, on, 4.5);
                check(&format!("failure on {place}"), style.failure, on, 4.4);
                check(&format!("warning on {place}"), style.warning, on, 4.2);
                check(&format!("accent on {place}"), style.accent, on, 3.9);
            }
            let wash = tint(style.warning, style.panel);
            check("a notice", style.warning, wash, 4.4);
            let failed = mix(style.panel, style.failure, 0.1);
            check("a failed command", style.text, failed, 7.0);
            let faint = |on, what| faint(style.text, on, what);
            check(
                "a prompt",
                faint(style.panel, Faint::Prompt),
                style.panel,
                3.0,
            );
            let suggestion = faint(style.card, Faint::Suggestion);
            check("a suggestion", suggestion, style.card, 2.9);
            for color in &palette.ansi[1..7] {
                check("a colour on the panel", *color, style.panel, 4.5);
            }
        }
        assert!(low.is_empty(), "{low:#?}");
    }

    #[test]
    fn resolves_default_colors() {
        let palette = Palette::default();
        assert_eq!(
            palette.resolve(CellColor::Foreground, false),
            palette.foreground
        );
        assert_eq!(
            palette.resolve(CellColor::Background, false),
            palette.background
        );
    }

    #[test]
    fn bold_brightens_normal_ansi_colors() {
        let palette = Palette::default();
        assert_eq!(
            palette.resolve(CellColor::Indexed(1), true),
            palette.ansi[9]
        );
        assert_eq!(
            palette.resolve(CellColor::Indexed(9), true),
            palette.ansi[9]
        );
    }

    #[test]
    fn computes_color_cube_and_grayscale() {
        let palette = Palette::default();
        assert_eq!(palette.indexed(16), Color::from_rgb8(0, 0, 0));
        assert_eq!(palette.indexed(231), Color::from_rgb8(255, 255, 255));
        assert_eq!(palette.indexed(196), Color::from_rgb8(255, 0, 0));
        assert_eq!(palette.indexed(232), Color::from_rgb8(8, 8, 8));
        assert_eq!(palette.indexed(255), Color::from_rgb8(238, 238, 238));
    }

    #[test]
    fn follows_the_configured_colours() {
        let mut colors = Colors::light();
        colors.ansi[3] = Rgb(1, 2, 3);
        let palette = Palette::from(&colors);
        assert_eq!(palette.background, Color::from_rgb8(0xfa, 0xfa, 0xfa));
        assert_eq!(palette.indexed(3), Color::from_rgb8(1, 2, 3));
        // The default palette is the dark theme.
        assert_eq!(
            Palette::default().background,
            Palette::from(&Colors::dark()).background
        );
    }

    #[test]
    fn passes_true_colors_through() {
        let palette = Palette::default();
        assert_eq!(
            palette.resolve(CellColor::Rgb(10, 20, 30), false),
            Color::from_rgb8(10, 20, 30)
        );
    }
}
