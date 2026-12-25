//! How many colours the terminal can show, and making do with 256 when it
//! can't show them all.
//!
//! Most terminals today take any 24-bit colour ("truecolor"). Some, such as
//! macOS's Terminal.app, only take the 256 colours of xterm's palette, and
//! show a 24-bit colour wrongly (or not at all). For those, each colour on
//! screen is changed to the nearest of the palette's 240 fixed colours: a
//! 6×6×6 cube of colours and 24 greys. The first 16 are left out, as each
//! terminal theme sets them to colours of its own.
//! See <https://en.wikipedia.org/wiki/ANSI_escape_code#8-bit>

use ratatui::buffer::{Buffer, CellDiffOption};
use ratatui::style::Color;

/// How many colours the terminal shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ColorDepth {
    /// Any 24-bit colour.
    #[default]
    TrueColor,
    /// The 256 colours of xterm's palette.
    Palette256,
}

impl ColorDepth {
    /// Guesses from the environment: `COLORTERM` is `truecolor` or `24bit`
    /// in terminals that show 24-bit colour (kitty, iTerm2, GNOME Terminal,
    /// Windows Terminal...). Without it, 256 colours, which nearly every
    /// terminal shows.
    pub fn from_environment() -> ColorDepth {
        ColorDepth::from_colorterm(std::env::var("COLORTERM").ok().as_deref())
    }

    /// Reads a `COLORTERM` value, if there is one.
    fn from_colorterm(value: Option<&str>) -> ColorDepth {
        match value.map(str::trim) {
            Some(value)
                if value.eq_ignore_ascii_case("truecolor")
                    || value.eq_ignore_ascii_case("24bit") =>
            {
                ColorDepth::TrueColor
            }
            _ => ColorDepth::Palette256,
        }
    }
}

/// The levels of each of red, green and blue in the palette's colour cube,
/// colours 16 to 231.
const CUBE_LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];

/// The first of the palette's 24 greys, 232 to 255: 8, 18, ... 238.
const FIRST_GREY: u8 = 232;

/// The character kitty draws an image in place of. Its colour says which
/// image, so it must not be changed.
/// See <https://sw.kovidgoyal.net/kitty/graphics-protocol/#unicode-placeholders>
const KITTY_PLACEHOLDER: char = '\u{10EEEE}';

/// Changes every 24-bit colour in `buffer` to the nearest of the 256-colour
/// palette's, except in cells that draw images with a graphics protocol.
pub(crate) fn reduce_to_256(buffer: &mut Buffer) {
    for cell in &mut buffer.content {
        // Cells that graphics protocols draw in are marked so; kitty's
        // placeholders, which draw images too, by their character.
        if cell.diff_option != CellDiffOption::None || cell.symbol().starts_with(KITTY_PLACEHOLDER)
        {
            continue;
        }
        cell.fg = reduce(cell.fg);
        cell.bg = reduce(cell.bg);
        cell.underline_color = reduce(cell.underline_color);
    }
}

/// A colour that is in the 256-colour palette: the nearest one, if it is a
/// 24-bit colour.
fn reduce(color: Color) -> Color {
    match color {
        Color::Rgb(red, green, blue) => Color::Indexed(nearest_256(red, green, blue)),
        other => other,
    }
}

/// The index of the palette colour (16 to 255) nearest to this one: the
/// nearer of the nearest in the cube and the nearest grey.
pub(crate) fn nearest_256(red: u8, green: u8, blue: u8) -> u8 {
    let level = |value: u8| {
        (0..CUBE_LEVELS.len())
            .min_by_key(|&index| CUBE_LEVELS[index].abs_diff(value))
            .unwrap_or(0)
    };
    let (r, g, b) = (level(red), level(green), level(blue));
    let cube = (CUBE_LEVELS[r], CUBE_LEVELS[g], CUBE_LEVELS[b]);
    // As u8: 16 + 36 * 5 + 6 * 5 + 5 is 231 at most.
    let cube_index = (16 + 36 * r + 6 * g + b) as u8;

    let average = (u32::from(red) + u32::from(green) + u32::from(blue)) / 3;
    // Grey `i` is 8 + 10 * i; the nearest, rounding halfway up.
    let grey_step = ((average + 5).saturating_sub(8) / 10).min(23) as u8;
    let grey_value = 8 + 10 * grey_step;
    let grey = (grey_value, grey_value, grey_value);

    let wanted = (red, green, blue);
    if distance(grey, wanted) < distance(cube, wanted) {
        FIRST_GREY + grey_step
    } else {
        cube_index
    }
}

/// How different two colours look, roughly: the distance between them,
/// weighted as in the "redmean" formula, which suits the eye better than
/// plain RGB distance and is cheap.
/// See <https://www.compuphase.com/cmetric.htm>
fn distance(one: (u8, u8, u8), other: (u8, u8, u8)) -> u32 {
    let mean_red = (u32::from(one.0) + u32::from(other.0)) / 2;
    let red = u32::from(one.0.abs_diff(other.0));
    let green = u32::from(one.1.abs_diff(other.1));
    let blue = u32::from(one.2.abs_diff(other.2));
    (((512 + mean_red) * red * red) >> 8)
        + 4 * green * green
        + (((767 - mean_red) * blue * blue) >> 8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::layout::Rect;
    use ratatui::style::Style;

    #[test]
    fn colorterm_says_whether_24_bit_colour_is_shown() {
        assert_eq!(
            ColorDepth::from_colorterm(Some("truecolor")),
            ColorDepth::TrueColor
        );
        assert_eq!(
            ColorDepth::from_colorterm(Some("24bit")),
            ColorDepth::TrueColor
        );
        assert_eq!(
            ColorDepth::from_colorterm(Some("TrueColor ")),
            ColorDepth::TrueColor
        );
        assert_eq!(ColorDepth::from_colorterm(Some("")), ColorDepth::Palette256);
        assert_eq!(ColorDepth::from_colorterm(None), ColorDepth::Palette256);
    }

    #[test]
    fn colours_in_the_cube_are_themselves() {
        assert_eq!(nearest_256(0, 0, 0), 16);
        assert_eq!(nearest_256(255, 255, 255), 231);
        assert_eq!(nearest_256(255, 0, 0), 196);
        assert_eq!(nearest_256(0, 0, 255), 21);
        assert_eq!(nearest_256(95, 135, 175), 16 + 36 + 2 * 6 + 3);
    }

    #[test]
    fn greys_use_the_grey_ramp() {
        assert_eq!(nearest_256(8, 8, 8), 232);
        assert_eq!(nearest_256(238, 238, 238), 255);
        // The viewer's guess at a dark terminal: 28 is closer than 18.
        assert_eq!(nearest_256(24, 24, 24), 234);
        assert_eq!(nearest_256(128, 128, 128), 244);
        // Near enough to a cube grey that it wins.
        assert_eq!(nearest_256(135, 135, 135), 16 + 36 * 2 + 6 * 2 + 2);
    }

    #[test]
    fn other_colours_go_to_the_nearest() {
        // Wikipedia's link blue, #3366cc: (51, 102, 204) is nearest
        // (95, 95, 215).
        assert_eq!(nearest_256(0x33, 0x66, 0xcc), 16 + 36 + 6 + 4);
        // Orange, #ffa500: (255, 175, 0).
        assert_eq!(nearest_256(0xff, 0xa5, 0x00), 16 + 36 * 5 + 6 * 3);
    }

    #[test]
    fn a_screen_is_reduced_but_not_its_kitty_images() {
        let mut buffer = Buffer::empty(Rect::new(0, 0, 3, 1));
        let red = Style::new()
            .fg(Color::Rgb(255, 0, 0))
            .bg(Color::Rgb(0, 0, 255));
        buffer.set_string(0, 0, "ab", red);
        buffer.set_string(2, 0, KITTY_PLACEHOLDER.to_string(), red);
        buffer[(1, 0)].fg = Color::Yellow;
        reduce_to_256(&mut buffer);
        assert_eq!(buffer[(0, 0)].fg, Color::Indexed(196));
        assert_eq!(buffer[(0, 0)].bg, Color::Indexed(21));
        // Not 24-bit: left as it was.
        assert_eq!(buffer[(1, 0)].fg, Color::Yellow);
        assert_eq!(buffer[(2, 0)].fg, Color::Rgb(255, 0, 0));
    }
}
