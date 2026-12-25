//! Borders: the `border` shorthands, styles, widths and colours, side by side.

use super::*;

/// Which sides and parts a `border` property sets. `border` sets every
/// part of every side, `border-top` every part of the top,
/// `border-style` the style of every side, and `border-top-style` one.
/// See <https://www.w3.org/TR/css-backgrounds-3/#borders>
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BorderProperty {
    /// The sides set, top, right, bottom and left.
    pub sides: [bool; 4],
    /// Whether the style (`solid`...) is set.
    pub style: bool,
    /// Whether the width is set.
    pub width: bool,
    /// Whether the colour is set.
    pub color: bool,
}

impl BorderProperty {
    /// The property called `name`, if it is a `border` property we support.
    pub(super) fn from_name(name: &str) -> Option<BorderProperty> {
        let rest = name.strip_prefix("border")?;
        let (sides, rest) = match rest.split_once('-').map_or(("", rest), |(_, after)| {
            after
                .split_once('-')
                .map_or((after, ""), |(side, part)| (side, part))
        }) {
            ("top", part) => ([true, false, false, false], part),
            ("right", part) => ([false, true, false, false], part),
            ("bottom", part) => ([false, false, true, false], part),
            ("left", part) => ([false, false, false, true], part),
            ("", "") => ([true; 4], ""),
            (part, "") => ([true; 4], part),
            _ => return None,
        };
        let (style, width, color) = match rest {
            "" => (true, true, true),
            "style" => (true, false, false),
            "width" => (false, true, false),
            "color" => (false, false, true),
            _ => return None,
        };
        Some(BorderProperty {
            sides,
            style,
            width,
            color,
        })
    }
}

/// The value of a `border` property: for each side (top, right, bottom,
/// left), the parts it sets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BorderValue {
    /// Each side's style, if set.
    pub styles: [Option<BorderStyle>; 4],
    /// Each side's width in pixels, if set.
    pub widths: [Option<f32>; 4],
    /// Each side's colour, if set.
    pub colors: [Option<Color>; 4],
}

/// Values of `border-style`.
/// See <https://www.w3.org/TR/css-backgrounds-3/#border-style>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorderStyle {
    /// `none`: no border.
    None,
    /// `hidden`: no border, and none from the cells around it either.
    Hidden,
    /// `dotted`.
    Dotted,
    /// `dashed`.
    Dashed,
    /// `solid`.
    Solid,
    /// `double`.
    Double,
    /// `groove`.
    Groove,
    /// `ridge`.
    Ridge,
    /// `inset`.
    Inset,
    /// `outset`.
    Outset,
}

impl BorderStyle {
    /// The value as written in CSS, such as `solid`.
    pub fn as_css(self) -> &'static str {
        match self {
            BorderStyle::None => "none",
            BorderStyle::Hidden => "hidden",
            BorderStyle::Dotted => "dotted",
            BorderStyle::Dashed => "dashed",
            BorderStyle::Solid => "solid",
            BorderStyle::Double => "double",
            BorderStyle::Groove => "groove",
            BorderStyle::Ridge => "ridge",
            BorderStyle::Inset => "inset",
            BorderStyle::Outset => "outset",
        }
    }

    /// Whether a border in this style is drawn (given a width).
    pub fn is_drawn(self) -> bool {
        !matches!(self, BorderStyle::None | BorderStyle::Hidden)
    }
}

/// The width `border-width: medium` stands for, and the initial width.
pub const MEDIUM_BORDER: f32 = 3.0;

/// A side of a box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(missing_docs)] // The names say what they are.
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

impl Side {
    /// The sides in the order CSS shorthands list them.
    pub const ALL: [Side; 4] = [Side::Top, Side::Right, Side::Bottom, Side::Left];

    /// The side's position in [`Side::ALL`], and in the arrays of
    /// [`Value::Margins`] and [`Value::Paddings`].
    pub fn index(self) -> usize {
        match self {
            Side::Top => 0,
            Side::Right => 1,
            Side::Bottom => 2,
            Side::Left => 3,
        }
    }
}

/// Parses the value of a `border` property.
pub(super) fn parse_border(
    property: BorderProperty,
    input: &mut Parser,
) -> Result<BorderValue, Error> {
    let mut value = BorderValue {
        styles: [None; 4],
        widths: [None; 4],
        colors: [None; 4],
    };
    let all_sides = property.sides == [true; 4];
    let parts = [property.style, property.width, property.color];
    let (styles, widths, colors) = if parts.iter().filter(|&&part| part).count() == 1 {
        // One part: of every side (up to four values, as for `margin`), or
        // of one side.
        if property.style {
            (
                Some(read_sides(input, all_sides, parse_border_style)?),
                None,
                None,
            )
        } else if property.width {
            (
                None,
                Some(read_sides(input, all_sides, parse_border_width)?),
                None,
            )
        } else {
            (None, None, Some(read_sides(input, all_sides, parse_color)?))
        }
    } else {
        // A shorthand: a width, a style and a colour, in any order, each
        // at most once. Those left out go back to their initial values.
        // See https://www.w3.org/TR/css-backgrounds-3/#border-shorthands
        let mut style = None;
        let mut width = None;
        let mut color = None;
        while !input.is_exhausted() {
            if style.is_none()
                && let Ok(parsed) = input.try_parse(parse_border_style)
            {
                style = Some(parsed);
            } else if width.is_none()
                && let Ok(parsed) = input.try_parse(parse_border_width)
            {
                width = Some(parsed);
            } else if color.is_none()
                && let Ok(parsed) = input.try_parse(parse_color)
            {
                color = Some(parsed);
            } else {
                return Err(input.new_error_for_next_token());
            }
        }
        if style.is_none() && width.is_none() && color.is_none() {
            return Err(input.new_error_for_next_token());
        }
        (
            Some([style.unwrap_or(BorderStyle::None); 4]),
            Some([width.unwrap_or(MEDIUM_BORDER); 4]),
            Some([color.unwrap_or(Color::CurrentColor); 4]),
        )
    };
    for side in 0..4 {
        if property.sides[side] {
            value.styles[side] = styles.map(|styles| styles[side]);
            value.widths[side] = widths.map(|widths| widths[side]);
            value.colors[side] = colors.map(|colors| colors[side]);
        }
    }
    Ok(value)
}

/// Parses one to four values for every side, or one for one side.
pub(super) fn read_sides<T: Copy>(
    input: &mut Parser,
    all_sides: bool,
    parse_one: fn(&mut Parser) -> Result<T, Error>,
) -> Result<[T; 4], Error> {
    if all_sides {
        parse_four(input, parse_one)
    } else {
        parse_one(input).map(|one| [one; 4])
    }
}

pub(super) fn parse_border_style(input: &mut Parser) -> Result<BorderStyle, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "none" => BorderStyle::None,
        "hidden" => BorderStyle::Hidden,
        "dotted" => BorderStyle::Dotted,
        "dashed" => BorderStyle::Dashed,
        "solid" => BorderStyle::Solid,
        "double" => BorderStyle::Double,
        "groove" => BorderStyle::Groove,
        "ridge" => BorderStyle::Ridge,
        "inset" => BorderStyle::Inset,
        "outset" => BorderStyle::Outset,
        _ => return Err(input.new_error_for_next_token()),
    })
}

/// Parses a border width: `thin`, `medium`, `thick`, or a length that is
/// not negative.
pub(super) fn parse_border_width(input: &mut Parser) -> Result<f32, Error> {
    if let Ok(width) = input.try_parse(|input| {
        let ident = input.expect_ident_cloned()?;
        match ident.to_ascii_lowercase().as_str() {
            "thin" => Ok(1.0),
            "medium" => Ok(MEDIUM_BORDER),
            "thick" => Ok(5.0),
            _ => Err(input.new_error_for_next_token::<()>()),
        }
    }) {
        return Ok(width);
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Px(px) if px >= 0.0 => Ok(px),
        _ => Err(input.new_error_for_next_token()),
    }
}
