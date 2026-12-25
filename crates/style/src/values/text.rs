//! Keywords about text: alignment, `white-space`, font weight and style,
//! decorations, list markers and `content`.

use super::*;

/// Values of `text-align`. See <https://www.w3.org/TR/css-text-3/#text-align-property>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlign {
    /// `start` or `left`: lines start at the left (for left-to-right text).
    Start,
    /// `end` or `right`.
    End,
    /// `center`.
    Center,
    /// `justify`: spread lines to fill the width, except the last.
    Justify,
}

impl TextAlign {
    /// The value as written in CSS, such as `center`.
    pub fn as_css(self) -> &'static str {
        match self {
            TextAlign::Start => "start",
            TextAlign::End => "end",
            TextAlign::Center => "center",
            TextAlign::Justify => "justify",
        }
    }
}

/// A part of the `content` of a `::before` or `::after` box.
/// See <https://www.w3.org/TR/css-content-3/#content-property>
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ContentPart {
    /// A string.
    Text(String),
    /// `attr(name)`: the value of the element's attribute.
    Attribute(String),
    /// `open-quote`.
    OpenQuote,
    /// `close-quote`.
    CloseQuote,
}

impl ContentPart {
    /// The part as written in CSS.
    pub fn as_css(&self) -> String {
        match self {
            ContentPart::Text(text) => format!("{text:?}"),
            ContentPart::Attribute(name) => format!("attr({name})"),
            ContentPart::OpenQuote => "open-quote".to_string(),
            ContentPart::CloseQuote => "close-quote".to_string(),
        }
    }
}

/// Values of `list-style-type`: the marker before a list item.
/// See <https://www.w3.org/TR/css-lists-3/#text-markers> and
/// <https://www.w3.org/TR/css-counter-styles-3/#predefined-counters>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListStyleType {
    /// `none`: no marker.
    None,
    /// `disc`, a filled circle, shown as `*`.
    Disc,
    /// `circle`, an empty one, shown as `o`.
    Circle,
    /// `square`, shown as `+`.
    Square,
    /// `decimal`: 1, 2, 3. Also used for the counter styles we don't know,
    /// as the spec says.
    Decimal,
    /// `decimal-leading-zero`: 01, 02, 03.
    DecimalLeadingZero,
    /// `lower-alpha` or `lower-latin`: a, b, c.
    LowerAlpha,
    /// `upper-alpha` or `upper-latin`: A, B, C.
    UpperAlpha,
    /// `lower-roman`: i, ii, iii.
    LowerRoman,
    /// `upper-roman`: I, II, III.
    UpperRoman,
}

impl ListStyleType {
    /// The value as written in CSS, such as `square`.
    pub fn as_css(self) -> &'static str {
        match self {
            ListStyleType::None => "none",
            ListStyleType::Disc => "disc",
            ListStyleType::Circle => "circle",
            ListStyleType::Square => "square",
            ListStyleType::Decimal => "decimal",
            ListStyleType::DecimalLeadingZero => "decimal-leading-zero",
            ListStyleType::LowerAlpha => "lower-alpha",
            ListStyleType::UpperAlpha => "upper-alpha",
            ListStyleType::LowerRoman => "lower-roman",
            ListStyleType::UpperRoman => "upper-roman",
        }
    }

    /// The marker for the item numbered `number` (counted from 1), with
    /// the space after it, such as `* ` or `3. `; `None` for no marker.
    pub fn marker(self, number: i64) -> Option<String> {
        let numbered = |text: String| Some(format!("{text}. "));
        match self {
            ListStyleType::None => None,
            ListStyleType::Disc => Some("* ".to_string()),
            ListStyleType::Circle => Some("o ".to_string()),
            ListStyleType::Square => Some("+ ".to_string()),
            ListStyleType::Decimal => numbered(number.to_string()),
            ListStyleType::DecimalLeadingZero if (0..10).contains(&number) => {
                numbered(format!("0{number}"))
            }
            ListStyleType::DecimalLeadingZero => numbered(number.to_string()),
            ListStyleType::LowerAlpha => numbered(alphabetic(number)),
            ListStyleType::UpperAlpha => numbered(alphabetic(number).to_uppercase()),
            ListStyleType::LowerRoman => numbered(roman(number)),
            ListStyleType::UpperRoman => numbered(roman(number).to_uppercase()),
        }
    }
}

/// `number` in letters: a to z, then aa, ab... Numbers below 1 have no
/// letters, so they are written in digits, as the spec's fallback says.
/// See <https://www.w3.org/TR/css-counter-styles-3/#alphabetic-system>
pub(super) fn alphabetic(number: i64) -> String {
    if number < 1 {
        return number.to_string();
    }
    let mut letters = Vec::new();
    let mut rest = number;
    while rest > 0 {
        rest -= 1;
        letters.push(char::from(b'a' + (rest % 26) as u8));
        rest /= 26;
    }
    letters.iter().rev().collect()
}

/// `number` in lower-case roman numerals, from 1 to 3999; others in
/// digits, as the spec's fallback says.
/// See <https://www.w3.org/TR/css-counter-styles-3/#simple-numeric>
pub(super) fn roman(number: i64) -> String {
    if !(1..=3999).contains(&number) {
        return number.to_string();
    }
    const NUMERALS: [(i64, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut text = String::new();
    let mut rest = number;
    for (value, numeral) in NUMERALS {
        while rest >= value {
            text.push_str(numeral);
            rest -= value;
        }
    }
    text
}

/// Values of `vertical-align`, as they affect table cells: where a cell's
/// content goes in a row taller than it.
/// See <https://www.w3.org/TR/CSS2/tables.html#height-layout>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerticalAlign {
    /// `baseline`: the first lines of the row's cells line up, which in a
    /// terminal, where every line is the same height, is the top. Also
    /// `sub`, `super`, `text-top`, `text-bottom` and lengths, which only
    /// move inline content.
    Baseline,
    /// `top`.
    Top,
    /// `middle`.
    Middle,
    /// `bottom`.
    Bottom,
}

impl VerticalAlign {
    /// The value as written in CSS, such as `middle`.
    pub fn as_css(self) -> &'static str {
        match self {
            VerticalAlign::Baseline => "baseline",
            VerticalAlign::Top => "top",
            VerticalAlign::Middle => "middle",
            VerticalAlign::Bottom => "bottom",
        }
    }
}

/// Values of `white-space`. See <https://www.w3.org/TR/css-text-3/#white-space-property>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhiteSpace {
    /// Collapse spaces and wrap lines.
    Normal,
    /// Keep spaces and line breaks; do not wrap.
    Pre,
    /// Collapse spaces; do not wrap.
    Nowrap,
    /// Keep spaces and line breaks; wrap.
    PreWrap,
    /// Collapse spaces but keep line breaks; wrap.
    PreLine,
    /// Like `pre-wrap`, but spaces at the end of a line take up room.
    BreakSpaces,
}

impl WhiteSpace {
    /// The value as written in CSS, such as `pre-wrap`.
    pub fn as_css(self) -> &'static str {
        match self {
            WhiteSpace::Normal => "normal",
            WhiteSpace::Pre => "pre",
            WhiteSpace::Nowrap => "nowrap",
            WhiteSpace::PreWrap => "pre-wrap",
            WhiteSpace::PreLine => "pre-line",
            WhiteSpace::BreakSpaces => "break-spaces",
        }
    }
}

/// Values of `font-weight`. See <https://www.w3.org/TR/css-fonts-4/#font-weight-prop>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontWeight {
    /// A weight from 1 to 1000. `normal` is 400 and `bold` is 700.
    Weight(u16),
    /// Bolder than the parent.
    Bolder,
    /// Lighter than the parent.
    Lighter,
}

/// Values of `font-style`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FontStyle {
    /// Upright.
    Normal,
    /// `italic` or `oblique`.
    Italic,
}

/// Values of `text-decoration-line`: which lines to draw.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextDecorationLine {
    /// A line under the text.
    pub underline: bool,
    /// A line over the text.
    pub overline: bool,
    /// A line through the text.
    pub line_through: bool,
}

pub(super) fn parse_text_align(input: &mut Parser) -> Result<TextAlign, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "start" | "left" | "match-parent" => TextAlign::Start,
        "end" | "right" => TextAlign::End,
        "center" => TextAlign::Center,
        "justify" => TextAlign::Justify,
        // `-webkit-center` and the like, which some sites use.
        "-webkit-center" | "-moz-center" => TextAlign::Center,
        _ => return Err(input.new_error_for_next_token()),
    })
}

pub(super) fn parse_vertical_align(input: &mut Parser) -> Result<VerticalAlign, Error> {
    if let Ok(ident) = input.try_parse(|input| input.expect_ident_cloned()) {
        return Ok(match ident.to_ascii_lowercase().as_str() {
            "baseline" | "sub" | "super" | "text-top" | "text-bottom" => VerticalAlign::Baseline,
            "top" => VerticalAlign::Top,
            "middle" => VerticalAlign::Middle,
            "bottom" => VerticalAlign::Bottom,
            _ => return Err(input.new_error_for_next_token()),
        });
    }
    // A length or percentage raises or lowers inline content.
    parse_length_percentage(input).map(|_| VerticalAlign::Baseline)
}

/// Parses `content`: `none` or `normal` (no box), or a list of strings,
/// `attr()` and quotes. Counters and images are read but give nothing, as
/// we can't show them; the alternative text after a `/` is skipped.
/// See <https://www.w3.org/TR/css-content-3/#content-property>
pub(super) fn parse_content(input: &mut Parser) -> Result<Option<Vec<ContentPart>>, Error> {
    if input.is_exhausted() {
        return Err(input.new_error_for_next_token());
    }
    if let Ok(ident) = input.try_parse(|input| input.expect_ident_cloned()) {
        match ident.to_ascii_lowercase().as_str() {
            "none" | "normal" if input.is_exhausted() => return Ok(None),
            _ => return parse_content_parts(input, Some(ident.to_string())).map(Some),
        }
    }
    parse_content_parts(input, None).map(Some)
}

/// Parses the parts of `content`, after the keyword `first`, if it was
/// read already.
pub(super) fn parse_content_parts(
    input: &mut Parser,
    first: Option<String>,
) -> Result<Vec<ContentPart>, Error> {
    let mut parts = Vec::new();
    let keyword = |name: &str, parts: &mut Vec<ContentPart>| -> bool {
        match name.to_ascii_lowercase().as_str() {
            "open-quote" => parts.push(ContentPart::OpenQuote),
            "close-quote" => parts.push(ContentPart::CloseQuote),
            "no-open-quote" | "no-close-quote" => {}
            _ => return false,
        }
        true
    };
    if let Some(first) = first
        && !keyword(&first, &mut parts)
    {
        return Err(input.new_error_for_next_token());
    }
    while !input.is_exhausted() {
        match input.next()?.clone() {
            Token::QuotedString(text) => parts.push(ContentPart::Text(text.to_string())),
            Token::Ident(name) if keyword(&name, &mut parts) => {}
            Token::Function(name) if name.eq_ignore_ascii_case("attr") => {
                let attribute = input.parse_nested_block(|input| {
                    let name = input.expect_ident_cloned()?;
                    // A type or a fallback may follow; they are ignored.
                    while input.next().is_ok() {}
                    Ok::<String, Error>(name.to_ascii_lowercase())
                })?;
                parts.push(ContentPart::Attribute(attribute));
            }
            // Counters and images (`counter()`, `url()`, gradients...).
            Token::Function(_) => {
                input.parse_nested_block(|input| {
                    while input.next().is_ok() {}
                    Ok::<(), Error>(())
                })?;
            }
            Token::UnquotedUrl(_) => {}
            // Alternative text for screen readers follows.
            Token::Delim('/') => while input.next().is_ok() {},
            _ => return Err(input.new_error_for_next_token()),
        }
    }
    Ok(parts)
}

/// Parses `list-style-type`: a keyword, or a string to use as the marker,
/// which isn't supported (a bullet is used).
pub(super) fn parse_list_style_type(input: &mut Parser) -> Result<ListStyleType, Error> {
    if input
        .try_parse(|input| input.expect_string_cloned())
        .is_ok()
    {
        return Ok(ListStyleType::Disc);
    }
    let ident = input.expect_ident_cloned()?;
    Ok(list_style_type_named(&ident.to_ascii_lowercase()))
}

/// The `list-style-type` called `name` (in lower case). A counter style we
/// don't know (from `@counter-style`, or another script's numbers) counts
/// in digits, as the spec says.
/// See <https://www.w3.org/TR/css-counter-styles-3/#counter-style-name>
pub(super) fn list_style_type_named(name: &str) -> ListStyleType {
    match name {
        "none" => ListStyleType::None,
        "disc" => ListStyleType::Disc,
        "circle" => ListStyleType::Circle,
        "square" | "disclosure-open" | "disclosure-closed" => ListStyleType::Square,
        "decimal-leading-zero" => ListStyleType::DecimalLeadingZero,
        "lower-alpha" | "lower-latin" => ListStyleType::LowerAlpha,
        "upper-alpha" | "upper-latin" => ListStyleType::UpperAlpha,
        "lower-roman" => ListStyleType::LowerRoman,
        "upper-roman" => ListStyleType::UpperRoman,
        _ => ListStyleType::Decimal,
    }
}

/// Parses the `list-style` shorthand, of which only the type is used:
/// its position and image are skipped. A type left out is `disc`, but
/// `none` with no type means no marker (`list-style: none` turns off the
/// image and the type alike).
/// See <https://www.w3.org/TR/css-lists-3/#list-style-property>
pub(super) fn parse_list_style(input: &mut Parser) -> Result<ListStyleType, Error> {
    let mut kind = None;
    let mut none = false;
    while !input.is_exhausted() {
        match input.next()?.clone() {
            Token::Ident(ident) => match ident.to_ascii_lowercase().as_str() {
                "none" => none = true,
                "inside" | "outside" => {}
                name if kind.is_none() => kind = Some(list_style_type_named(name)),
                _ => return Err(input.new_error_for_next_token()),
            },
            // A string marker isn't supported: a bullet is used.
            Token::QuotedString(_) => kind = Some(ListStyleType::Disc),
            // `url(...)` or `image-set(...)`: an image, not drawn.
            Token::UnquotedUrl(_) => {}
            Token::Function(_) => {
                input.parse_nested_block(|input| {
                    while input.next().is_ok() {}
                    Ok::<(), Error>(())
                })?;
            }
            _ => return Err(input.new_error_for_next_token()),
        }
    }
    Ok(match kind {
        Some(kind) => kind,
        None if none => ListStyleType::None,
        None => ListStyleType::Disc,
    })
}

pub(super) fn parse_white_space(input: &mut Parser) -> Result<WhiteSpace, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "normal" => WhiteSpace::Normal,
        "pre" => WhiteSpace::Pre,
        "nowrap" => WhiteSpace::Nowrap,
        "pre-wrap" => WhiteSpace::PreWrap,
        "pre-line" => WhiteSpace::PreLine,
        "break-spaces" => WhiteSpace::BreakSpaces,
        _ => return Err(input.new_error_for_next_token()),
    })
}

pub(super) fn parse_font_weight(input: &mut Parser) -> Result<FontWeight, Error> {
    let token = input.next()?.clone();
    Ok(match token {
        Token::Ident(ident) => match ident.to_ascii_lowercase().as_str() {
            "normal" => FontWeight::Weight(400),
            "bold" => FontWeight::Weight(700),
            "bolder" => FontWeight::Bolder,
            "lighter" => FontWeight::Lighter,
            _ => return Err(input.new_error_for_next_token()),
        },
        Token::Number { value, .. } if (1.0..=1000.0).contains(&value) => {
            FontWeight::Weight(value.round() as u16)
        }
        _ => return Err(input.new_error_for_next_token()),
    })
}

pub(super) fn parse_font_style(input: &mut Parser) -> Result<FontStyle, Error> {
    let ident = input.expect_ident_cloned()?;
    let style = match ident.to_ascii_lowercase().as_str() {
        "normal" => FontStyle::Normal,
        "italic" | "oblique" => FontStyle::Italic,
        _ => return Err(input.new_error_for_next_token()),
    };
    // `oblique` may be followed by an angle, which we ignore.
    if style == FontStyle::Italic {
        let _ = input.try_parse(|input| match input.next()? {
            Token::Dimension { .. } => Ok(()),
            _ => Err(input.new_error_for_next_token::<()>()),
        });
    }
    Ok(style)
}

/// Parses `text-decoration-line`, or with `shorthand`, `text-decoration`,
/// which may also contain a style (`dotted`), colour and thickness that we
/// do not use yet.
pub(super) fn parse_decoration_line(
    input: &mut Parser,
    shorthand: bool,
) -> Result<TextDecorationLine, Error> {
    let mut line = TextDecorationLine::default();
    let mut any = false;
    let mut seen = Vec::new();
    while !input.is_exhausted() {
        // `try_parse` rewinds if the parse fails, so we can try each kind
        // of part in turn.
        if let Ok(keyword) = input.try_parse(|input| parse_line_keyword(input, shorthand)) {
            // Each keyword may appear once, and `none` only on its own.
            let is_line = |keyword: &str| {
                matches!(keyword, "underline" | "overline" | "line-through" | "blink")
            };
            let clashes = seen.contains(&keyword)
                || (keyword == "none" && seen.iter().any(|seen| is_line(seen)))
                || (is_line(keyword) && seen.contains(&"none"));
            if clashes {
                return Err(input.new_error_for_next_token());
            }
            seen.push(keyword);
            match keyword {
                "underline" => line.underline = true,
                "overline" => line.overline = true,
                "line-through" => line.line_through = true,
                _ => {}
            }
        } else if shorthand
            && (input.try_parse(parse_color).is_ok() || input.try_parse(skip_length).is_ok())
        {
            // A colour or thickness, in the shorthand: not used yet.
        } else {
            return Err(input.new_error_for_next_token());
        }
        any = true;
    }
    if any {
        Ok(line)
    } else {
        Err(input.new_error_for_next_token())
    }
}

/// Parses one keyword of `text-decoration`: a line, or with `shorthand`, a
/// line style. Returns it in lower case.
pub(super) fn parse_line_keyword(
    input: &mut Parser,
    shorthand: bool,
) -> Result<&'static str, Error> {
    let ident = input.expect_ident_cloned()?;
    let keyword = match ident.to_ascii_lowercase().as_str() {
        "none" => "none",
        "underline" => "underline",
        "overline" => "overline",
        "line-through" => "line-through",
        "blink" => "blink",
        "solid" | "double" | "dotted" | "dashed" | "wavy" | "auto" | "from-font" if shorthand => {
            "style"
        }
        _ => return Err(input.new_error_for_next_token()),
    };
    Ok(keyword)
}
