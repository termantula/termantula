//! Colours as values: `#hex`, names, `rgb()` and `hsl()`, and `background`
//! and `color` paints. (The newer colour functions are in `crate::color`.)

use super::*;

/// A colour, as red, green, blue and alpha (opacity) from 0 to 255.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba {
    /// Red.
    pub red: u8,
    /// Green.
    pub green: u8,
    /// Blue.
    pub blue: u8,
    /// Alpha: 0 is fully transparent, 255 fully opaque.
    pub alpha: u8,
}

/// A colour value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    /// A fixed colour.
    Rgba(Rgba),
    /// `currentcolor`: the element's `color`.
    CurrentColor,
}

/// How an SVG shape is painted, with `fill` or `stroke`.
/// See <https://svgwg.org/svg2-draft/painting.html#SpecifyingPaint>
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Paint {
    /// `none`: not painted.
    None,
    /// A colour.
    Color(Rgba),
    /// `currentColor`: the element's `color`, where it is used (an element
    /// inside that sets its own `color` paints in that).
    CurrentColor,
}

impl Paint {
    /// The paint as an SVG attribute value.
    pub fn as_svg(self) -> String {
        match self {
            Paint::None => "none".to_string(),
            Paint::CurrentColor => "currentColor".to_string(),
            Paint::Color(color) => format!(
                "rgba({},{},{},{})",
                color.red,
                color.green,
                color.blue,
                f32::from(color.alpha) / 255.0
            ),
        }
    }
}

/// Parses `fill` or `stroke`: `none` or a colour. Paint servers
/// (`url(#gradient)`) and `context-fill` aren't supported, so make the
/// declaration invalid.
pub(super) fn parse_paint(input: &mut Parser) -> Result<Paint, Error> {
    if input
        .try_parse(|input| input.expect_ident_matching("none"))
        .is_ok()
    {
        return Ok(Paint::None);
    }
    Ok(match parse_color(input)? {
        Color::Rgba(rgba) => Paint::Color(rgba),
        Color::CurrentColor => Paint::CurrentColor,
    })
}

/// Parses the `background` shorthand, keeping its colour and whether it
/// has an image. Positions, sizes and the rest are skipped for now.
/// See <https://www.w3.org/TR/css-backgrounds-3/#background>
pub(super) fn parse_background_shorthand(input: &mut Parser) -> Result<(Color, bool), Error> {
    let mut color = None;
    let mut image = false;
    while !input.is_exhausted() {
        if let Ok(found) = input.try_parse(parse_color) {
            color = Some(found);
            continue;
        }
        image |= skip_value_token(input)?;
    }
    // `background: url(x.png)` with no colour resets the colour to
    // transparent.
    Ok((color.unwrap_or(Color::Rgba(TRANSPARENT)), image))
}

/// Parses `background-image`: whether it names an image (`url()` or a
/// gradient) rather than `none`. The image itself is not kept.
pub(super) fn parse_background_image(input: &mut Parser) -> Result<bool, Error> {
    if input
        .try_parse(|input| input.expect_ident_matching("none"))
        .is_ok()
    {
        input.expect_exhausted()?;
        return Ok(false);
    }
    let mut image = false;
    while !input.is_exhausted() {
        image |= skip_value_token(input)?;
    }
    if image {
        Ok(true)
    } else {
        Err(input.new_error_for_next_token())
    }
}

/// Skips one token of a value, with the whole of a function or block, and
/// says whether it was an image: `url()` or a function such as
/// `linear-gradient()` or `image-set()`.
fn skip_value_token(input: &mut Parser) -> Result<bool, Error> {
    let token = input.next()?.clone();
    let image = match &token {
        Token::UnquotedUrl(_) => true,
        Token::Function(name) => {
            let name = name.to_ascii_lowercase();
            name == "url" || name.ends_with("gradient") || name.ends_with("image-set")
        }
        _ => false,
    };
    if matches!(
        token,
        Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock
    ) {
        input.parse_nested_block(|input| {
            while input.next().is_ok() {}
            Ok::<(), Error>(())
        })?;
    }
    Ok(image)
}

/// Fully transparent black, the initial `background-color`.
pub const TRANSPARENT: Rgba = Rgba {
    red: 0,
    green: 0,
    blue: 0,
    alpha: 0,
};

/// Parses a colour: a name (`red`), `#rgb`, `#rrggbb` (with optional alpha),
/// `rgb()`/`rgba()`, `hsl()`/`hsla()`, `transparent` or `currentcolor`, or
/// one of the functions in [`crate::color`], such as `oklch()`.
/// See <https://www.w3.org/TR/css-color-4/>
pub(crate) fn parse_color(input: &mut Parser) -> Result<Color, Error> {
    let token = input.next()?.clone();
    match token {
        Token::Hash(hex) | Token::IDHash(hex) => cssparser::color::parse_hash_color(hex.as_bytes())
            .map(|(red, green, blue, alpha)| rgba(red, green, blue, alpha))
            .map_err(|()| input.new_error_for_next_token()),
        Token::Ident(name) => match name.to_ascii_lowercase().as_str() {
            "transparent" => Ok(Color::Rgba(TRANSPARENT)),
            "currentcolor" => Ok(Color::CurrentColor),
            name => cssparser::color::parse_named_color(name)
                .map(|(red, green, blue)| rgba(red, green, blue, 1.0))
                .map_err(|()| input.new_error_for_next_token()),
        },
        Token::Function(name) if matches!(name.to_ascii_lowercase().as_str(), "rgb" | "rgba") => {
            input.parse_nested_block(parse_rgb_arguments)
        }
        Token::Function(name) if matches!(name.to_ascii_lowercase().as_str(), "hsl" | "hsla") => {
            input.parse_nested_block(parse_hsl_arguments)
        }
        Token::Function(name) if crate::color::is_color_function(&name) => {
            input.parse_nested_block(|input| crate::color::parse_color_function(&name, input))
        }
        _ => Err(input.new_error_for_next_token()),
    }
}

/// Parses the inside of `rgb(...)`, in either the old comma syntax
/// (`255, 0, 0, 0.5`) or the new space syntax (`255 0 0 / 50%`).
pub(super) fn parse_rgb_arguments(input: &mut Parser) -> Result<Color, Error> {
    let red = parse_channel(input)?;
    let commas = input.try_parse(|input| input.expect_comma()).is_ok();
    let green = parse_channel(input)?;
    if commas {
        input.expect_comma()?;
    }
    let blue = parse_channel(input)?;

    let alpha = parse_alpha(input, commas)?;
    input.expect_exhausted()?;
    Ok(rgba(red, green, blue, alpha))
}

/// Parses the optional alpha at the end of `rgb()` or `hsl()`: `, 0.5` in
/// the comma syntax, `/ 50%` in the space syntax. Without one, the colour
/// is opaque (1.0).
pub(crate) fn parse_alpha(input: &mut Parser, commas: bool) -> Result<f32, Error> {
    let has_alpha = if commas {
        input.try_parse(|input| input.expect_comma()).is_ok()
    } else {
        input.try_parse(|input| input.expect_delim('/')).is_ok()
    };
    if !has_alpha {
        return Ok(1.0);
    }
    match input.next()?.clone() {
        Token::Number { value, .. } => Ok(value),
        Token::Percentage { unit_value, .. } => Ok(unit_value),
        _ => Err(input.new_error_for_next_token()),
    }
}

/// Parses the inside of `hsl(...)`: a hue, then saturation and lightness,
/// in either the old comma syntax (`120, 100%, 50%, 0.5`) or the new space
/// syntax (`120deg 100% 50% / 50%`, where `none` means 0 and plain numbers
/// are percentages).
/// See <https://www.w3.org/TR/css-color-4/#the-hsl-notation>
pub(super) fn parse_hsl_arguments(input: &mut Parser) -> Result<Color, Error> {
    let hue = parse_hue(input)?;
    let commas = input.try_parse(|input| input.expect_comma()).is_ok();
    let saturation = parse_hsl_percentage(input, commas)?;
    if commas {
        input.expect_comma()?;
    }
    let lightness = parse_hsl_percentage(input, commas)?;
    let alpha = parse_alpha(input, commas)?;
    input.expect_exhausted()?;
    let (red, green, blue) = hsl_to_rgb(hue, saturation, lightness);
    Ok(rgba(red, green, blue, alpha))
}

/// Parses a hue, in degrees: a number, an angle (`deg`, `grad`, `rad`,
/// `turn`) or `none`.
pub(crate) fn parse_hue(input: &mut Parser) -> Result<f32, Error> {
    let token = input.next()?.clone();
    match token {
        Token::Number { value, .. } => Ok(value),
        Token::Dimension { value, unit, .. } => match unit.to_ascii_lowercase().as_str() {
            "deg" => Ok(value),
            "grad" => Ok(value * 360.0 / 400.0),
            "rad" => Ok(value.to_degrees()),
            "turn" => Ok(value * 360.0),
            _ => Err(input.new_error_for_next_token()),
        },
        Token::Ident(name) if name.eq_ignore_ascii_case("none") => Ok(0.0),
        _ => Err(input.new_error_for_next_token()),
    }
}

/// Parses `hsl()`'s saturation or lightness, from 0 to 100. The comma
/// syntax takes only percentages; the space syntax also takes plain
/// numbers and `none`.
pub(super) fn parse_hsl_percentage(input: &mut Parser, commas: bool) -> Result<f32, Error> {
    let token = input.next()?.clone();
    match token {
        Token::Percentage { unit_value, .. } => Ok(unit_value * 100.0),
        Token::Number { value, .. } if !commas => Ok(value),
        Token::Ident(name) if !commas && name.eq_ignore_ascii_case("none") => Ok(0.0),
        _ => Err(input.new_error_for_next_token()),
    }
}

/// Converts a hue in degrees and a saturation and lightness from 0 to 100
/// to 0–255 red, green and blue, as the spec's sample code does.
/// See <https://www.w3.org/TR/css-color-4/#hsl-to-rgb>
pub(super) fn hsl_to_rgb(hue: f32, saturation: f32, lightness: f32) -> (u8, u8, u8) {
    let hue = hue.rem_euclid(360.0);
    let saturation = saturation.clamp(0.0, 100.0) / 100.0;
    let lightness = lightness.clamp(0.0, 100.0) / 100.0;
    let channel = |n: f32| {
        let k = (n + hue / 30.0) % 12.0;
        let a = saturation * lightness.min(1.0 - lightness);
        let value = lightness - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        (value * 255.0).round().clamp(0.0, 255.0) as u8
    };
    (channel(0.0), channel(8.0), channel(4.0))
}

/// Parses one of `rgb()`'s colour channels: a number from 0 to 255 or a
/// percentage.
pub(super) fn parse_channel(input: &mut Parser) -> Result<u8, Error> {
    let value = match input.next()?.clone() {
        Token::Number { value, .. } => value,
        Token::Percentage { unit_value, .. } => unit_value * 255.0,
        _ => return Err(input.new_error_for_next_token()),
    };
    Ok(value.round().clamp(0.0, 255.0) as u8)
}

/// Builds a colour from 0–255 channels and an alpha from 0.0 to 1.0.
pub(super) fn rgba(red: u8, green: u8, blue: u8, alpha: f32) -> Color {
    Color::Rgba(Rgba {
        red,
        green,
        blue,
        alpha: (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    })
}
