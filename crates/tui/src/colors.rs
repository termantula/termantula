//! Turning a page's text styles into terminal styles, with colours that are
//! readable on the terminal's background.
//!
//! Most pages assume black text on a white page. On a dark terminal that
//! text would be close to invisible, so each colour is checked against the
//! background it will be drawn on, and moved towards white (or, on a light
//! terminal, black) until it is readable. Its hue stays the same, so a blue
//! link is still blue.
//!
//! Readability is measured as WCAG contrast.
//! See https://www.w3.org/TR/WCAG21/#dfn-contrast-ratio

use layout::{Rgba, TextStyle};
use ratatui::style::{Color, Modifier, Style};

/// The contrast text needs against its background: WCAG's level AA for
/// normal text.
const MIN_TEXT_CONTRAST: f32 = 4.5;
/// The most a background behind text (such as `<code>`'s) may stand out
/// from the terminal's own. More than this and it is toned down, so it
/// does not glare.
const MAX_BACKGROUND_CONTRAST: f32 = 1.6;
/// How far each step moves a colour, from 0.0 to 1.0.
const STEP: f32 = 0.05;
/// Colours whose channels differ by at most this much are greys.
const GREY_SPREAD: u8 = 24;

/// Whether the terminal's background is dark or light.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Background {
    /// Light text on a dark background: the default.
    #[default]
    Dark,
    /// Dark text on a light background.
    Light,
}

impl Background {
    /// Guesses the background from the `COLORFGBG` environment variable,
    /// which some terminals set (like `15;0`: white text, background colour
    /// 0, black). Without it, assumes a dark background.
    pub fn from_environment() -> Background {
        std::env::var("COLORFGBG")
            .ok()
            .and_then(|value| Background::from_colorfgbg(&value))
            .unwrap_or_default()
    }

    /// Reads a `COLORFGBG` value: the last number is the background's
    /// colour from the terminal's 16-colour palette.
    fn from_colorfgbg(value: &str) -> Option<Background> {
        let background: u8 = value.rsplit(';').next()?.trim().parse().ok()?;
        // 7 is light grey and 15 white; 9 to 14 are bright colours, but a
        // background set to one of those is rare.
        Some(match background {
            7 | 15 => Background::Light,
            _ => Background::Dark,
        })
    }

    /// The colour we assume the terminal's background is. The real one is
    /// not known, so this is a typical one.
    fn color(self) -> Rgba {
        match self {
            Background::Dark => rgb(24, 24, 24),
            Background::Light => rgb(255, 255, 255),
        }
    }

    /// The colour that colours are moved towards to stand out from the
    /// background.
    fn opposite(self) -> Rgba {
        match self {
            Background::Dark => rgb(255, 255, 255),
            Background::Light => rgb(0, 0, 0),
        }
    }
}

/// The terminal style to draw text in `text_style` with, on a terminal with
/// `background`.
pub(crate) fn terminal_style(text_style: &TextStyle, background: Background) -> Style {
    let terminal_background = background.color();
    let mut style = Style::new();

    // A background behind the text, toned down to sit near the terminal's.
    let behind = match text_style.background {
        Some(color) => {
            let color = blend(color, terminal_background);
            let color = move_until(color, terminal_background, |color| {
                contrast(color, terminal_background) <= MAX_BACKGROUND_CONTRAST
            });
            style = style.bg(to_terminal(color));
            color
        }
        None => terminal_background,
    };

    if let Some(color) = text_style.color {
        let color = blend(color, behind);
        if contrast(color, behind) >= MIN_TEXT_CONTRAST {
            style = style.fg(to_terminal(color));
        } else if is_grey(color) {
            // Dark grey body text, say: the terminal's own text colour
            // suits the reader's theme better than a grey we pick.
        } else {
            let readable = move_until(color, background.opposite(), |color| {
                contrast(color, behind) >= MIN_TEXT_CONTRAST
            });
            style = style.fg(to_terminal(readable));
        }
    }

    let modifiers = [
        (text_style.bold, Modifier::BOLD),
        (text_style.italic, Modifier::ITALIC),
        (text_style.underline, Modifier::UNDERLINED),
        (text_style.line_through, Modifier::CROSSED_OUT),
    ];
    for (on, modifier) in modifiers {
        if on {
            style = style.add_modifier(modifier);
        }
    }
    style
}

/// Moves `color` towards `target` a step at a time, until `good_enough`
/// says to stop (or it reaches `target`).
fn move_until(color: Rgba, target: Rgba, good_enough: impl Fn(Rgba) -> bool) -> Rgba {
    let mut amount = 0.0;
    loop {
        let moved = mix(color, target, amount);
        if good_enough(moved) || amount >= 1.0 {
            return moved;
        }
        amount += STEP;
    }
}

/// `from` moved `amount` (0.0 to 1.0) of the way to `to`.
fn mix(from: Rgba, to: Rgba, amount: f32) -> Rgba {
    let amount = amount.clamp(0.0, 1.0);
    let channel = |from: u8, to: u8| {
        (f32::from(from) + (f32::from(to) - f32::from(from)) * amount).round() as u8
    };
    rgb(
        channel(from.red, to.red),
        channel(from.green, to.green),
        channel(from.blue, to.blue),
    )
}

/// A colour that may be see-through, drawn over `behind`: the colour seen.
fn blend(color: Rgba, behind: Rgba) -> Rgba {
    mix(
        behind,
        Rgba {
            alpha: 255,
            ..color
        },
        f32::from(color.alpha) / 255.0,
    )
}

/// Whether `color` is a grey (or nearly).
fn is_grey(color: Rgba) -> bool {
    let channels = [color.red, color.green, color.blue];
    let (Some(high), Some(low)) = (channels.iter().max(), channels.iter().min()) else {
        return false;
    };
    high - low <= GREY_SPREAD
}

/// The WCAG contrast ratio of two colours, from 1.0 (the same) to 21.0
/// (black and white).
fn contrast(one: Rgba, other: Rgba) -> f32 {
    let (one, other) = (luminance(one), luminance(other));
    let (lighter, darker) = if one > other {
        (one, other)
    } else {
        (other, one)
    };
    (lighter + 0.05) / (darker + 0.05)
}

/// How bright a colour looks, from 0.0 (black) to 1.0 (white).
/// See https://www.w3.org/TR/WCAG21/#dfn-relative-luminance
fn luminance(color: Rgba) -> f32 {
    let linear = |channel: u8| {
        let value = f32::from(channel) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.red) + 0.7152 * linear(color.green) + 0.0722 * linear(color.blue)
}

fn rgb(red: u8, green: u8, blue: u8) -> Rgba {
    Rgba {
        red,
        green,
        blue,
        alpha: 255,
    }
}

fn to_terminal(color: Rgba) -> Color {
    Color::Rgb(color.red, color.green, color.blue)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colored(color: Rgba) -> TextStyle {
        TextStyle {
            color: Some(color),
            ..TextStyle::default()
        }
    }

    fn rgb_of(color: Option<Color>) -> Rgba {
        match color {
            Some(Color::Rgb(red, green, blue)) => rgb(red, green, blue),
            other => panic!("expected an RGB colour, got {other:?}"),
        }
    }

    #[test]
    fn contrast_matches_wcag() {
        assert!((contrast(rgb(0, 0, 0), rgb(255, 255, 255)) - 21.0).abs() < 0.01);
        assert!((contrast(rgb(0x77, 0x77, 0x77), rgb(255, 255, 255)) - 4.48).abs() < 0.01);
        assert_eq!(contrast(rgb(9, 9, 9), rgb(9, 9, 9)), 1.0);
    }

    #[test]
    fn readable_colours_are_kept() {
        let style = terminal_style(&colored(rgb(0xff, 0xa5, 0)), Background::Dark);
        assert_eq!(style.fg, Some(Color::Rgb(0xff, 0xa5, 0)));
        let style = terminal_style(&colored(rgb(0, 0, 0xee)), Background::Light);
        assert_eq!(style.fg, Some(Color::Rgb(0, 0, 0xee)));
    }

    #[test]
    fn dark_colours_are_lightened_on_a_dark_terminal() {
        // Wikipedia's link blue.
        let style = terminal_style(&colored(rgb(0x33, 0x66, 0xcc)), Background::Dark);
        let color = rgb_of(style.fg);
        assert!(contrast(color, Background::Dark.color()) >= MIN_TEXT_CONTRAST);
        assert!(
            color.blue > color.red && color.blue > color.green,
            "still blue: {color:?}"
        );
    }

    #[test]
    fn light_colours_are_darkened_on_a_light_terminal() {
        let style = terminal_style(&colored(rgb(0xff, 0xff, 0x66)), Background::Light);
        let color = rgb_of(style.fg);
        assert!(contrast(color, rgb(255, 255, 255)) >= MIN_TEXT_CONTRAST);
    }

    #[test]
    fn unreadable_greys_use_the_terminal_text_colour() {
        let style = terminal_style(&colored(rgb(0x20, 0x21, 0x22)), Background::Dark);
        assert_eq!(style.fg, None);
    }

    #[test]
    fn bright_backgrounds_are_toned_down_and_text_stays_readable() {
        let code = TextStyle {
            color: Some(rgb(0x33, 0x33, 0x33)),
            background: Some(rgb(0xee, 0xee, 0xee)),
            ..TextStyle::default()
        };
        let style = terminal_style(&code, Background::Dark);
        let behind = rgb_of(style.bg);
        assert!(contrast(behind, Background::Dark.color()) <= MAX_BACKGROUND_CONTRAST);
        // The grey text is unreadable there, so the terminal's own colour
        // is used.
        assert_eq!(style.fg, None);

        let mark = TextStyle {
            color: Some(rgb(0xc8, 0, 0)),
            background: Some(rgb(0xff, 0xff, 0)),
            ..TextStyle::default()
        };
        let style = terminal_style(&mark, Background::Dark);
        let (text, behind) = (rgb_of(style.fg), rgb_of(style.bg));
        assert!(contrast(text, behind) >= MIN_TEXT_CONTRAST);
    }

    #[test]
    fn see_through_colours_are_blended() {
        let faint = Rgba {
            alpha: 0,
            ..rgb(255, 0, 0)
        };
        let style = terminal_style(&colored(faint), Background::Dark);
        assert_eq!(style.fg, None, "invisible text is the background: a grey");
    }

    #[test]
    fn modifiers() {
        let style = terminal_style(
            &TextStyle {
                bold: true,
                italic: true,
                underline: true,
                line_through: true,
                ..TextStyle::default()
            },
            Background::Dark,
        );
        assert_eq!(
            style.add_modifier,
            Modifier::BOLD | Modifier::ITALIC | Modifier::UNDERLINED | Modifier::CROSSED_OUT
        );
        assert_eq!(style.fg, None);
        assert_eq!(style.bg, None);
    }

    #[test]
    fn colorfgbg() {
        assert_eq!(Background::from_colorfgbg("15;0"), Some(Background::Dark));
        assert_eq!(Background::from_colorfgbg("0;15"), Some(Background::Light));
        assert_eq!(
            Background::from_colorfgbg("0;default;7"),
            Some(Background::Light)
        );
        assert_eq!(Background::from_colorfgbg("rubbish"), None);
    }
}
