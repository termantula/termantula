//! Keywords about boxes: `display`, `position`, `float`, `clear`,
//! `overflow`, `visibility`, `box-sizing`, and the properties that can hide
//! an element (`opacity`, `clip`, `clip-path`, `transform`).

use super::*;

/// Values of `box-sizing`: which box `width`, `min-width` and `max-width`
/// measure. See <https://www.w3.org/TR/css-sizing-3/#box-sizing>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxSizing {
    /// `content-box`: the content only.
    ContentBox,
    /// `border-box`: the content, padding and border.
    BorderBox,
}

impl BoxSizing {
    /// The value as written in CSS, such as `border-box`.
    pub fn as_css(self) -> &'static str {
        match self {
            BoxSizing::ContentBox => "content-box",
            BoxSizing::BorderBox => "border-box",
        }
    }
}

/// Values of `visibility`.
/// See <https://www.w3.org/TR/css-display-3/#visibility>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    /// `visible`.
    Visible,
    /// `hidden`: not shown.
    Hidden,
    /// `collapse`: like `hidden`, for what we lay out.
    Collapse,
}

impl Visibility {
    /// The value as written in CSS.
    pub fn as_css(self) -> &'static str {
        match self {
            Visibility::Visible => "visible",
            Visibility::Hidden => "hidden",
            Visibility::Collapse => "collapse",
        }
    }
}

/// Values of `user-select`: whether the text can be selected (and so
/// copied). See <https://www.w3.org/TR/css-ui-4/#content-selection>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserSelect {
    /// `auto`.
    Auto,
    /// `text`.
    Text,
    /// `none`: the element and what is in it can't be selected, such as
    /// a code listing's line numbers.
    None,
    /// `all`.
    All,
    /// `contain`.
    Contain,
}

impl UserSelect {
    /// The value as written in CSS.
    pub fn as_css(self) -> &'static str {
        match self {
            UserSelect::Auto => "auto",
            UserSelect::Text => "text",
            UserSelect::None => "none",
            UserSelect::All => "all",
            UserSelect::Contain => "contain",
        }
    }
}

/// Values of `position`: how a box is placed.
/// See <https://www.w3.org/TR/css-position-3/#position-property>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    /// `static`: where the normal flow puts it.
    Static,
    /// `relative`: where the normal flow puts it, then moved by `top`,
    /// `left` and so on.
    Relative,
    /// `absolute`: out of the normal flow, placed in its nearest
    /// positioned ancestor.
    Absolute,
    /// `fixed`: out of the normal flow, placed in the page.
    Fixed,
    /// `sticky`: where the normal flow puts it (it would stick to the edge
    /// of the screen as the page scrolls, which a terminal page can't).
    Sticky,
}

impl Position {
    /// The value as written in CSS.
    pub fn as_css(self) -> &'static str {
        match self {
            Position::Static => "static",
            Position::Relative => "relative",
            Position::Absolute => "absolute",
            Position::Fixed => "fixed",
            Position::Sticky => "sticky",
        }
    }

    /// Whether it takes the box out of the normal flow.
    pub fn is_out_of_flow(self) -> bool {
        matches!(self, Position::Absolute | Position::Fixed)
    }
}

/// Values of `float`: which side of its container a box is moved to, with
/// text wrapping around it. (`inline-start` and `inline-end` are `left` and
/// `right`, as text runs left to right.)
/// See <https://www.w3.org/TR/CSS2/visuren.html#float-position>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Float {
    /// `none`: not floated.
    None,
    /// `left`.
    Left,
    /// `right`.
    Right,
}

impl Float {
    /// The value as written in CSS.
    pub fn as_css(self) -> &'static str {
        match self {
            Float::None => "none",
            Float::Left => "left",
            Float::Right => "right",
        }
    }
}

/// Values of `clear`: which floats before a box it must go below.
/// See <https://www.w3.org/TR/CSS2/visuren.html#flow-control>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clear {
    /// `none`: it may sit beside floats.
    None,
    /// `left`: below left floats.
    Left,
    /// `right`: below right floats.
    Right,
    /// `both`: below all floats.
    Both,
}

impl Clear {
    /// The value as written in CSS.
    pub fn as_css(self) -> &'static str {
        match self {
            Clear::None => "none",
            Clear::Left => "left",
            Clear::Right => "right",
            Clear::Both => "both",
        }
    }

    /// Whether it clears floats on that side: left if `left`, otherwise
    /// right.
    pub fn clears(self, left: bool) -> bool {
        match self {
            Clear::None => false,
            Clear::Left => left,
            Clear::Right => !left,
            Clear::Both => true,
        }
    }
}

/// Values of `overflow-x` and `overflow-y`: what happens to content too
/// big for its box. Nothing is cut off or scrolled yet; a value other
/// than `visible` or `clip` only makes the box contain its floats.
/// See <https://www.w3.org/TR/css-overflow-3/#overflow-properties>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Overflow {
    /// `visible`.
    Visible,
    /// `hidden`.
    Hidden,
    /// `clip`.
    Clip,
    /// `scroll`.
    Scroll,
    /// `auto`.
    Auto,
}

impl Overflow {
    /// The value as written in CSS.
    pub fn as_css(self) -> &'static str {
        match self {
            Overflow::Visible => "visible",
            Overflow::Hidden => "hidden",
            Overflow::Clip => "clip",
            Overflow::Scroll => "scroll",
            Overflow::Auto => "auto",
        }
    }

    /// Whether a box with it is a scroll container, which lays out its
    /// content on its own and contains the floats in it.
    pub fn is_scroll_container(self) -> bool {
        matches!(self, Overflow::Hidden | Overflow::Scroll | Overflow::Auto)
    }
}

/// Values of `caption-side`: which side of its table a caption goes on.
/// See <https://www.w3.org/TR/css-tables-3/#caption-side>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptionSide {
    /// `top`: above the table.
    Top,
    /// `bottom`: below it.
    Bottom,
}

impl CaptionSide {
    /// The value as written in CSS, such as `bottom`.
    pub fn as_css(self) -> &'static str {
        match self {
            CaptionSide::Top => "top",
            CaptionSide::Bottom => "bottom",
        }
    }
}

/// Values of `display`. See <https://www.w3.org/TR/css-display-3/>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(missing_docs)] // The names say what they are.
pub enum Display {
    None,
    Contents,
    Inline,
    Block,
    InlineBlock,
    FlowRoot,
    ListItem,
    Flex,
    InlineFlex,
    Grid,
    InlineGrid,
    Table,
    InlineTable,
    TableRowGroup,
    TableHeaderGroup,
    TableFooterGroup,
    TableRow,
    TableCell,
    TableColumnGroup,
    TableColumn,
    TableCaption,
}

impl Display {
    /// The value as written in CSS, such as `inline-block`.
    pub fn as_css(self) -> &'static str {
        match self {
            Display::None => "none",
            Display::Contents => "contents",
            Display::Inline => "inline",
            Display::Block => "block",
            Display::InlineBlock => "inline-block",
            Display::FlowRoot => "flow-root",
            Display::ListItem => "list-item",
            Display::Flex => "flex",
            Display::InlineFlex => "inline-flex",
            Display::Grid => "grid",
            Display::InlineGrid => "inline-grid",
            Display::Table => "table",
            Display::InlineTable => "inline-table",
            Display::TableRowGroup => "table-row-group",
            Display::TableHeaderGroup => "table-header-group",
            Display::TableFooterGroup => "table-footer-group",
            Display::TableRow => "table-row",
            Display::TableCell => "table-cell",
            Display::TableColumnGroup => "table-column-group",
            Display::TableColumn => "table-column",
            Display::TableCaption => "table-caption",
        }
    }
}

pub(super) fn parse_caption_side(input: &mut Parser) -> Result<CaptionSide, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        // (`block-start` and `block-end` are the same for horizontal text.)
        "top" | "block-start" => CaptionSide::Top,
        "bottom" | "block-end" => CaptionSide::Bottom,
        _ => return Err(input.new_error_for_next_token()),
    })
}

pub(super) fn parse_visibility(input: &mut Parser) -> Result<Visibility, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "visible" => Visibility::Visible,
        "hidden" => Visibility::Hidden,
        "collapse" => Visibility::Collapse,
        _ => return Err(input.new_error_for_next_token()),
    })
}

pub(super) fn parse_user_select(input: &mut Parser) -> Result<UserSelect, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "auto" => UserSelect::Auto,
        "text" => UserSelect::Text,
        "none" => UserSelect::None,
        "all" => UserSelect::All,
        "contain" | "element" => UserSelect::Contain,
        _ => return Err(input.new_error_for_next_token()),
    })
}

/// Parses `opacity`: a number or percentage, kept between 0 and 1.
pub(super) fn parse_opacity(input: &mut Parser) -> Result<f32, Error> {
    let opacity = match *input.next()? {
        Token::Number { value, .. } => value,
        Token::Percentage { unit_value, .. } => unit_value,
        _ => return Err(input.new_error_for_next_token()),
    };
    Ok(opacity.clamp(0.0, 1.0))
}

/// Parses `clip`, into whether it clips the element away: `rect()` with
/// its top and bottom, or its left and right, at most a pixel apart, as
/// in `rect(0 0 0 0)` or `rect(1px, 1px, 1px, 1px)`.
/// See <https://www.w3.org/TR/css-masking-1/#clip-property>
pub(super) fn parse_clip(input: &mut Parser) -> Result<bool, Error> {
    if input
        .try_parse(|input| input.expect_ident_matching("auto"))
        .is_ok()
    {
        return Ok(false);
    }
    input.expect_function_matching("rect")?;
    input.parse_nested_block(|input| {
        // Each side, `None` for `auto`.
        let mut sides = Vec::new();
        while !input.is_exhausted() {
            if !sides.is_empty() {
                let _ = input.try_parse(|input| input.expect_comma());
            }
            match parse_length_percentage_auto(input)? {
                LengthPercentageAuto::Px(px) => sides.push(Some(px)),
                LengthPercentageAuto::Auto => sides.push(None),
                LengthPercentageAuto::Percent(_)
                | LengthPercentageAuto::Calc { .. }
                | LengthPercentageAuto::Clamp { .. } => {
                    return Err(input.new_error_for_next_token());
                }
            }
        }
        let [top, right, bottom, left] = sides[..] else {
            return Err(input.new_error_for_next_token());
        };
        let empty = |start: Option<f32>, end: Option<f32>| {
            matches!((start, end), (Some(start), Some(end)) if end - start <= 1.0)
        };
        Ok(empty(top, bottom) || empty(left, right))
    })
}

/// Parses `clip-path`, into whether it clips the element away: an
/// `inset()` of 50% or more from both sides, a `circle()` or `ellipse()`
/// of radius 0, or a `polygon()` whose points are all the same. Other
/// shapes, and paths and URLs, are taken to show the element.
/// See <https://www.w3.org/TR/css-masking-1/#the-clip-path>
pub(super) fn parse_clip_path(input: &mut Parser) -> Result<bool, Error> {
    let token = input.next()?.clone();
    let Token::Function(name) = token else {
        // `none`, a box such as `border-box`, or `url(...)`.
        while input.next().is_ok() {}
        return Ok(false);
    };
    let empty = input.parse_nested_block(|input| {
        let empty = match name.to_ascii_lowercase().as_str() {
            "inset" => {
                let mut sides = Vec::new();
                while let Ok(side) = input.try_parse(parse_length_percentage) {
                    sides.push(side);
                }
                let percent = |side: Option<&LengthPercentage>| match side {
                    Some(LengthPercentage::Percent(percent)) => Some(*percent),
                    _ => None,
                };
                // Missing sides copy their opposite, as with `margin`.
                let top = percent(sides.first());
                let right = percent(sides.get(1)).or(top);
                let bottom = percent(sides.get(2)).or(top);
                let left = percent(sides.get(3)).or(right);
                let meet = |a: Option<f32>, b: Option<f32>| {
                    matches!((a, b), (Some(a), Some(b)) if a + b >= 100.0)
                };
                !sides.is_empty() && (meet(top, bottom) || meet(left, right))
            }
            "circle" | "ellipse" => {
                let mut radii = 0;
                let mut zero = true;
                while let Ok(radius) = input.try_parse(parse_length_percentage) {
                    radii += 1;
                    zero &= matches!(radius, LengthPercentage::Px(0.0) | LengthPercentage::Percent(0.0));
                }
                radii > 0 && zero
            }
            "polygon" => {
                let mut points = Vec::new();
                let _ = input.try_parse(|input| {
                    input.expect_ident()?;
                    input.expect_comma()
                });
                loop {
                    let x = input.try_parse(parse_length_percentage);
                    let y = input.try_parse(parse_length_percentage);
                    match (x, y) {
                        (Ok(x), Ok(y)) => points.push((x, y)),
                        _ => break,
                    }
                    if input.try_parse(|input| input.expect_comma()).is_err() {
                        break;
                    }
                }
                points.len() >= 3 && points.iter().all(|point| *point == points[0])
            }
            _ => false,
        };
        while input.next().is_ok() {}
        Ok::<bool, Error>(empty)
    })?;
    // A box (`border-box`) can follow the shape.
    while input.next().is_ok() {}
    Ok(empty)
}

/// How far `transform` moves an element, as far as we read it: with
/// `translate()`, `translateX()`, `translateY()` or `translate3d()`. Other
/// transforms aren't applied.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Translation {
    /// Whether it moves the element by 100% of its own size or more.
    pub by_its_size: bool,
    /// The most pixels it moves the element across, either way.
    pub x_px: f32,
    /// The most pixels it moves the element down or up.
    pub y_px: f32,
}

/// Parses `transform`, into how far it moves the element.
/// See <https://www.w3.org/TR/css-transforms-1/#transform-property>
pub(super) fn parse_transform(input: &mut Parser) -> Result<Translation, Error> {
    let mut translation = Translation::default();
    while !input.is_exhausted() {
        let token = input.next()?.clone();
        let Token::Function(name) = token else {
            // `none`, or what isn't a transform: ignored.
            continue;
        };
        // The axis of each of its arguments, in order: `false` across,
        // `true` down.
        let axes: &[bool] = match name.to_ascii_lowercase().as_str() {
            "translate" | "translate3d" => &[false, true],
            "translatex" => &[false],
            "translatey" => &[true],
            _ => &[],
        };
        input.parse_nested_block(|input| {
            let mut index = 0;
            while !input.is_exhausted() {
                let down = axes.get(index).copied();
                match input.try_parse(parse_length_percentage) {
                    Ok(length) => {
                        index += 1;
                        let Some(down) = down else { continue };
                        let (px, percent) = match length {
                            LengthPercentage::Px(px) => (px, 0.0),
                            LengthPercentage::Percent(percent) => (0.0, percent),
                            LengthPercentage::Calc { px, percent } => (px, percent),
                            LengthPercentage::Clamp { value, .. } => (0.0, value.percent),
                        };
                        translation.by_its_size |= percent.abs() >= 100.0;
                        // Lengths and a percentage together: unknown.
                        if percent == 0.0 {
                            let most = if down {
                                &mut translation.y_px
                            } else {
                                &mut translation.x_px
                            };
                            *most = most.max(px.abs());
                        }
                    }
                    Err(_) => {
                        input.next()?;
                    }
                }
            }
            Ok::<(), Error>(())
        })?;
    }
    Ok(translation)
}

pub(super) fn parse_position(input: &mut Parser) -> Result<Position, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "static" => Position::Static,
        "relative" => Position::Relative,
        "absolute" => Position::Absolute,
        "fixed" => Position::Fixed,
        "sticky" | "-webkit-sticky" => Position::Sticky,
        _ => return Err(input.new_error_for_next_token()),
    })
}

pub(super) fn parse_float(input: &mut Parser) -> Result<Float, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "none" => Float::None,
        "left" | "inline-start" => Float::Left,
        "right" | "inline-end" => Float::Right,
        _ => return Err(input.new_error_for_next_token()),
    })
}

pub(super) fn parse_clear(input: &mut Parser) -> Result<Clear, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "none" => Clear::None,
        "left" | "inline-start" => Clear::Left,
        "right" | "inline-end" => Clear::Right,
        "both" => Clear::Both,
        _ => return Err(input.new_error_for_next_token()),
    })
}

pub(super) fn parse_overflow(input: &mut Parser) -> Result<Overflow, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "visible" => Overflow::Visible,
        "hidden" => Overflow::Hidden,
        "clip" => Overflow::Clip,
        "scroll" => Overflow::Scroll,
        "auto" | "overlay" => Overflow::Auto,
        _ => return Err(input.new_error_for_next_token()),
    })
}

pub(super) fn parse_box_sizing(input: &mut Parser) -> Result<BoxSizing, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "content-box" => BoxSizing::ContentBox,
        "border-box" => BoxSizing::BorderBox,
        _ => return Err(input.new_error_for_next_token()),
    })
}

pub(super) fn parse_display(input: &mut Parser) -> Result<Display, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "none" => Display::None,
        "contents" => Display::Contents,
        "inline" => Display::Inline,
        "block" => Display::Block,
        "inline-block" => Display::InlineBlock,
        "flow-root" => Display::FlowRoot,
        "list-item" => Display::ListItem,
        "flex" => Display::Flex,
        "inline-flex" => Display::InlineFlex,
        "grid" => Display::Grid,
        "inline-grid" => Display::InlineGrid,
        "table" => Display::Table,
        "inline-table" => Display::InlineTable,
        "table-row-group" => Display::TableRowGroup,
        "table-header-group" => Display::TableHeaderGroup,
        "table-footer-group" => Display::TableFooterGroup,
        "table-row" => Display::TableRow,
        "table-cell" => Display::TableCell,
        "table-column-group" => Display::TableColumnGroup,
        "table-column" => Display::TableColumn,
        "table-caption" => Display::TableCaption,
        _ => return Err(input.new_error_for_next_token()),
    })
}
