//! The flexbox properties: how a flex container lays out its items, and
//! how each item grows, shrinks and lines up. The gaps (`gap`, `row-gap`,
//! `column-gap`) and the other alignment properties (`justify-items`,
//! `place-items` and so on) are here too, as grid layout shares them.
//! See https://www.w3.org/TR/css-flexbox-1/ and
//! https://www.w3.org/TR/css-align-3/

use cssparser::{Parser, Token};

use crate::selector::Error;
use crate::values::{LengthPercentage, parse_length_percentage};

/// The flexbox and alignment part of a computed style. None of it is
/// inherited.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlexStyle {
    /// `flex-direction`: which way items go.
    pub direction: FlexDirection,
    /// `flex-wrap`: whether items wrap onto more lines.
    pub wrap: FlexWrap,
    /// `justify-content`: where items go along a line, and what happens to
    /// the room left over.
    pub justify_content: ContentAlign,
    /// `align-content`: where the lines of a wrapping container go.
    pub align_content: ContentAlign,
    /// `align-items`: where items go across their line, by default.
    pub align_items: ItemAlign,
    /// `align-self`: where this item goes across its line. `None` is
    /// `auto`: as its container's `align-items` says.
    pub align_self: Option<ItemAlign>,
    /// `justify-items`: where grid items go across their cell, by
    /// default.
    pub justify_items: ItemAlign,
    /// `justify-self`: where this grid item goes across its cell. `None`
    /// is `auto`: as its container's `justify-items` says.
    pub justify_self: Option<ItemAlign>,
    /// `flex-grow`: its share of spare room.
    pub grow: f32,
    /// `flex-shrink`: how much it gives up when there is too little room.
    pub shrink: f32,
    /// `flex-basis`: its size before growing or shrinking.
    pub basis: FlexBasis,
    /// `order`: items are laid out in this order, lowest first, and in
    /// document order where it is the same.
    pub order: i32,
    /// `row-gap`: the space between rows (lines, for a `row` container).
    pub row_gap: LengthPercentage,
    /// `column-gap`: the space between columns (items, for a `row`
    /// container).
    pub column_gap: LengthPercentage,
}

impl FlexStyle {
    /// Every property's initial value.
    pub const INITIAL: FlexStyle = FlexStyle {
        direction: FlexDirection::Row,
        wrap: FlexWrap::NoWrap,
        justify_content: ContentAlign::Normal,
        align_content: ContentAlign::Normal,
        align_items: ItemAlign::Normal,
        align_self: None,
        justify_items: ItemAlign::Normal,
        justify_self: None,
        grow: 0.0,
        shrink: 1.0,
        basis: FlexBasis::Auto,
        order: 0,
        row_gap: LengthPercentage::Px(0.0),
        column_gap: LengthPercentage::Px(0.0),
    };

    /// The properties not at their initial value, as CSS, for
    /// `--dump-styles`.
    pub(crate) fn describe(&self) -> Vec<String> {
        let initial = FlexStyle::INITIAL;
        let mut parts = Vec::new();
        if self.direction != initial.direction {
            parts.push(format!("flex-direction: {}", self.direction.as_css()));
        }
        if self.wrap != initial.wrap {
            parts.push(format!("flex-wrap: {}", self.wrap.as_css()));
        }
        if self.justify_content != initial.justify_content {
            let css = self.justify_content.as_css();
            parts.push(format!("justify-content: {css}"));
        }
        if self.align_content != initial.align_content {
            parts.push(format!("align-content: {}", self.align_content.as_css()));
        }
        if self.align_items != initial.align_items {
            parts.push(format!("align-items: {}", self.align_items.as_css()));
        }
        if let Some(align_self) = self.align_self {
            parts.push(format!("align-self: {}", align_self.as_css()));
        }
        if self.justify_items != initial.justify_items {
            parts.push(format!("justify-items: {}", self.justify_items.as_css()));
        }
        if let Some(justify_self) = self.justify_self {
            parts.push(format!("justify-self: {}", justify_self.as_css()));
        }
        if self.grow != initial.grow {
            parts.push(format!("flex-grow: {}", self.grow));
        }
        if self.shrink != initial.shrink {
            parts.push(format!("flex-shrink: {}", self.shrink));
        }
        if self.basis != initial.basis {
            parts.push(format!("flex-basis: {}", self.basis.as_css()));
        }
        if self.order != initial.order {
            parts.push(format!("order: {}", self.order));
        }
        if self.row_gap != initial.row_gap {
            parts.push(format!("row-gap: {}", length_css(self.row_gap)));
        }
        if self.column_gap != initial.column_gap {
            parts.push(format!("column-gap: {}", length_css(self.column_gap)));
        }
        parts
    }
}

/// A length or percentage as CSS.
fn length_css(value: LengthPercentage) -> String {
    match value {
        LengthPercentage::Px(px) => format!("{px}px"),
        LengthPercentage::Percent(percent) => format!("{percent}%"),
    }
}

/// Values of `flex-direction`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlexDirection {
    /// `row`: left to right.
    Row,
    /// `row-reverse`: right to left.
    RowReverse,
    /// `column`: top to bottom.
    Column,
    /// `column-reverse`: bottom to top.
    ColumnReverse,
}

impl FlexDirection {
    /// The value as written in CSS.
    pub fn as_css(self) -> &'static str {
        match self {
            FlexDirection::Row => "row",
            FlexDirection::RowReverse => "row-reverse",
            FlexDirection::Column => "column",
            FlexDirection::ColumnReverse => "column-reverse",
        }
    }
}

/// Values of `flex-wrap`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlexWrap {
    /// `nowrap`: one line, however many items.
    NoWrap,
    /// `wrap`: as many lines as needed, top to bottom.
    Wrap,
    /// `wrap-reverse`: as many lines as needed, bottom to top.
    WrapReverse,
}

impl FlexWrap {
    /// The value as written in CSS.
    pub fn as_css(self) -> &'static str {
        match self {
            FlexWrap::NoWrap => "nowrap",
            FlexWrap::Wrap => "wrap",
            FlexWrap::WrapReverse => "wrap-reverse",
        }
    }
}

/// Values of `justify-content` and `align-content`: how room left over is
/// shared out. `flex-start` and `start` are the same here, as are
/// `flex-end` and `end`, as is `left` with `start` and `right` with `end`
/// (pages are laid out left to right).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentAlign {
    /// `normal`: like `start` for `justify-content` and like `stretch` for
    /// `align-content`.
    Normal,
    /// At the start (`start`, `flex-start`, `left`).
    Start,
    /// At the end (`end`, `flex-end`, `right`).
    End,
    /// `center`.
    Center,
    /// `stretch`: as big as there is room for.
    Stretch,
    /// `space-between`: room shared between items, none at the ends.
    SpaceBetween,
    /// `space-around`: room shared around each item, half as much at the ends.
    SpaceAround,
    /// `space-evenly`: equal room between items and at the ends.
    SpaceEvenly,
}

impl ContentAlign {
    /// The value as written in CSS.
    pub fn as_css(self) -> &'static str {
        match self {
            ContentAlign::Normal => "normal",
            ContentAlign::Start => "start",
            ContentAlign::End => "end",
            ContentAlign::Center => "center",
            ContentAlign::Stretch => "stretch",
            ContentAlign::SpaceBetween => "space-between",
            ContentAlign::SpaceAround => "space-around",
            ContentAlign::SpaceEvenly => "space-evenly",
        }
    }
}

/// Values of `align-items` and `align-self` (but `auto`): where an item
/// goes across its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemAlign {
    /// `normal`: `stretch`, for flex and grid items (but those with a size of their own).
    Normal,
    /// `stretch`: as big as there is room for.
    Stretch,
    /// At the start (`start`, `flex-start`, `left`).
    Start,
    /// At the end (`end`, `flex-end`, `right`).
    End,
    /// `center`.
    Center,
    /// Lines up the items' first lines of text. Every line of text in a
    /// terminal is the same height, so this is close to `start`.
    Baseline,
}

impl ItemAlign {
    /// The value as written in CSS.
    pub fn as_css(self) -> &'static str {
        match self {
            ItemAlign::Normal => "normal",
            ItemAlign::Stretch => "stretch",
            ItemAlign::Start => "start",
            ItemAlign::End => "end",
            ItemAlign::Center => "center",
            ItemAlign::Baseline => "baseline",
        }
    }
}

/// Values of `flex-basis`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FlexBasis {
    /// `auto`: the item's `width` (for a row), or else its content's size.
    Auto,
    /// `content`: its content's size.
    Content,
    /// A length or percentage of the container.
    Length(LengthPercentage),
}

impl FlexBasis {
    /// The value as written in CSS.
    pub fn as_css(self) -> String {
        match self {
            FlexBasis::Auto => "auto".to_string(),
            FlexBasis::Content => "content".to_string(),
            FlexBasis::Length(length) => length_css(length),
        }
    }
}

/// The flexbox properties we support, shorthands included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FlexProperty {
    /// `flex-direction`.
    Direction,
    /// `wrap`: as many lines as needed, top to bottom.
    Wrap,
    /// `flex-flow`: direction and wrap.
    Flow,
    /// `justify-content`.
    JustifyContent,
    /// `align-content`.
    AlignContent,
    /// `align-items`.
    AlignItems,
    /// `align-self`.
    AlignSelf,
    /// `justify-items`.
    JustifyItems,
    /// `justify-self`.
    JustifySelf,
    /// `place-content`: `align-content` and `justify-content`.
    PlaceContent,
    /// `place-items`: `align-items` and `justify-items`.
    PlaceItems,
    /// `place-self`: `align-self` and `justify-self`.
    PlaceSelf,
    /// `flex-grow`.
    Grow,
    /// `flex-shrink`.
    Shrink,
    /// `flex-basis`.
    Basis,
    /// `flex`: grow, shrink and basis.
    Flex,
    /// `order`.
    Order,
    /// `row-gap`.
    RowGap,
    /// `column-gap`.
    ColumnGap,
    /// `gap`: row and column gaps.
    Gap,
}

impl FlexProperty {
    /// The property called `name` (in lower case), if it is one of these.
    pub(crate) fn from_name(name: &str) -> Option<FlexProperty> {
        Some(match name {
            "flex-direction" => FlexProperty::Direction,
            "flex-wrap" => FlexProperty::Wrap,
            "flex-flow" => FlexProperty::Flow,
            "justify-content" => FlexProperty::JustifyContent,
            "align-content" => FlexProperty::AlignContent,
            "align-items" => FlexProperty::AlignItems,
            "align-self" => FlexProperty::AlignSelf,
            "justify-items" => FlexProperty::JustifyItems,
            "justify-self" => FlexProperty::JustifySelf,
            "place-content" => FlexProperty::PlaceContent,
            "place-items" => FlexProperty::PlaceItems,
            "place-self" => FlexProperty::PlaceSelf,
            "flex-grow" => FlexProperty::Grow,
            "flex-shrink" => FlexProperty::Shrink,
            "flex-basis" => FlexProperty::Basis,
            "flex" => FlexProperty::Flex,
            "order" => FlexProperty::Order,
            "row-gap" | "grid-row-gap" => FlexProperty::RowGap,
            "column-gap" | "grid-column-gap" => FlexProperty::ColumnGap,
            "gap" | "grid-gap" => FlexProperty::Gap,
            _ => return None,
        })
    }

    /// The value that sets this property's parts to what they are in
    /// `from`: for `inherit` and `initial`.
    pub(crate) fn copy_from(self, from: &FlexStyle) -> FlexValue {
        let mut value = FlexValue::default();
        match self {
            FlexProperty::Direction => value.direction = Some(from.direction),
            FlexProperty::Wrap => value.wrap = Some(from.wrap),
            FlexProperty::Flow => {
                value.direction = Some(from.direction);
                value.wrap = Some(from.wrap);
            }
            FlexProperty::JustifyContent => value.justify_content = Some(from.justify_content),
            FlexProperty::AlignContent => value.align_content = Some(from.align_content),
            FlexProperty::AlignItems => value.align_items = Some(from.align_items),
            FlexProperty::AlignSelf => value.align_self = Some(from.align_self),
            FlexProperty::JustifyItems => value.justify_items = Some(from.justify_items),
            FlexProperty::JustifySelf => value.justify_self = Some(from.justify_self),
            FlexProperty::PlaceContent => {
                value.align_content = Some(from.align_content);
                value.justify_content = Some(from.justify_content);
            }
            FlexProperty::PlaceItems => {
                value.align_items = Some(from.align_items);
                value.justify_items = Some(from.justify_items);
            }
            FlexProperty::PlaceSelf => {
                value.align_self = Some(from.align_self);
                value.justify_self = Some(from.justify_self);
            }
            FlexProperty::Grow => value.grow = Some(from.grow),
            FlexProperty::Shrink => value.shrink = Some(from.shrink),
            FlexProperty::Basis => value.basis = Some(from.basis),
            FlexProperty::Flex => {
                value.grow = Some(from.grow);
                value.shrink = Some(from.shrink);
                value.basis = Some(from.basis);
            }
            FlexProperty::Order => value.order = Some(from.order),
            FlexProperty::RowGap => value.row_gap = Some(from.row_gap),
            FlexProperty::ColumnGap => value.column_gap = Some(from.column_gap),
            FlexProperty::Gap => {
                value.row_gap = Some(from.row_gap);
                value.column_gap = Some(from.column_gap);
            }
        }
        value
    }
}

/// The parts of a [`FlexStyle`] a declaration sets: one for a longhand
/// such as `flex-grow`, several for a shorthand such as `flex`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FlexValue {
    /// `flex-direction`.
    pub direction: Option<FlexDirection>,
    /// `flex-wrap`.
    pub wrap: Option<FlexWrap>,
    /// `justify-content`.
    pub justify_content: Option<ContentAlign>,
    /// `align-content`.
    pub align_content: Option<ContentAlign>,
    /// `align-items`.
    pub align_items: Option<ItemAlign>,
    /// `Some(None)` sets `align-self: auto`.
    pub align_self: Option<Option<ItemAlign>>,
    /// `justify-items`.
    pub justify_items: Option<ItemAlign>,
    /// `Some(None)` sets `justify-self: auto`.
    pub justify_self: Option<Option<ItemAlign>>,
    /// `flex-grow`.
    pub grow: Option<f32>,
    /// `flex-shrink`.
    pub shrink: Option<f32>,
    /// `flex-basis`.
    pub basis: Option<FlexBasis>,
    /// `order`.
    pub order: Option<i32>,
    /// `row-gap`.
    pub row_gap: Option<LengthPercentage>,
    /// `column-gap`.
    pub column_gap: Option<LengthPercentage>,
}

impl FlexValue {
    /// Sets the parts of `style` this value has.
    pub fn apply_to(&self, style: &mut FlexStyle) {
        let FlexValue {
            direction,
            wrap,
            justify_content,
            align_content,
            align_items,
            align_self,
            justify_items,
            justify_self,
            grow,
            shrink,
            basis,
            order,
            row_gap,
            column_gap,
        } = *self;
        set(&mut style.direction, direction);
        set(&mut style.wrap, wrap);
        set(&mut style.justify_content, justify_content);
        set(&mut style.align_content, align_content);
        set(&mut style.align_items, align_items);
        set(&mut style.align_self, align_self);
        set(&mut style.justify_items, justify_items);
        set(&mut style.justify_self, justify_self);
        set(&mut style.grow, grow);
        set(&mut style.shrink, shrink);
        set(&mut style.basis, basis);
        set(&mut style.order, order);
        set(&mut style.row_gap, row_gap);
        set(&mut style.column_gap, column_gap);
    }
}

/// Sets `field` to `value`, if there is one.
fn set<T>(field: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *field = value;
    }
}

/// Parses the value of `property`.
pub(crate) fn parse(property: FlexProperty, input: &mut Parser) -> Result<FlexValue, Error> {
    let mut value = FlexValue::default();
    match property {
        FlexProperty::Direction => value.direction = Some(parse_direction(input)?),
        FlexProperty::Wrap => value.wrap = Some(parse_wrap(input)?),
        FlexProperty::Flow => {
            // Either or both, in either order.
            while !input.is_exhausted() {
                if value.direction.is_none()
                    && let Ok(direction) = input.try_parse(parse_direction)
                {
                    value.direction = Some(direction);
                } else if value.wrap.is_none() {
                    value.wrap = Some(parse_wrap(input)?);
                } else {
                    return Err(input.new_error_for_next_token());
                }
            }
            if value == FlexValue::default() {
                return Err(input.new_error_for_next_token());
            }
            value.direction.get_or_insert(FlexDirection::Row);
            value.wrap.get_or_insert(FlexWrap::NoWrap);
        }
        FlexProperty::JustifyContent => value.justify_content = Some(parse_content(input)?),
        FlexProperty::AlignContent => value.align_content = Some(parse_content(input)?),
        FlexProperty::AlignItems => value.align_items = Some(parse_item(input)?),
        FlexProperty::AlignSelf => value.align_self = Some(parse_self(input)?),
        FlexProperty::JustifyItems => value.justify_items = Some(parse_justify_items(input)?),
        FlexProperty::JustifySelf => value.justify_self = Some(parse_self(input)?),
        // The second value, for `justify-*`, is the first if left out.
        // See https://www.w3.org/TR/css-align-3/#place-content
        FlexProperty::PlaceContent => {
            let align = parse_content(input)?;
            let justify = if input.is_exhausted() {
                align
            } else {
                parse_content(input)?
            };
            value.align_content = Some(align);
            value.justify_content = Some(justify);
        }
        FlexProperty::PlaceItems => {
            let align = parse_item(input)?;
            let justify = if input.is_exhausted() {
                align
            } else {
                parse_justify_items(input)?
            };
            value.align_items = Some(align);
            value.justify_items = Some(justify);
        }
        FlexProperty::PlaceSelf => {
            let align = parse_self(input)?;
            let justify = if input.is_exhausted() {
                align
            } else {
                parse_self(input)?
            };
            value.align_self = Some(align);
            value.justify_self = Some(justify);
        }
        FlexProperty::Grow => value.grow = Some(parse_factor(input)?),
        FlexProperty::Shrink => value.shrink = Some(parse_factor(input)?),
        FlexProperty::Basis => value.basis = Some(parse_basis(input)?),
        FlexProperty::Flex => {
            let (grow, shrink, basis) = parse_flex(input)?;
            value.grow = Some(grow);
            value.shrink = Some(shrink);
            value.basis = Some(basis);
        }
        FlexProperty::Order => value.order = Some(input.expect_integer()?),
        FlexProperty::RowGap => value.row_gap = Some(parse_gap(input)?),
        FlexProperty::ColumnGap => value.column_gap = Some(parse_gap(input)?),
        FlexProperty::Gap => {
            let row = parse_gap(input)?;
            let column = if input.is_exhausted() {
                row
            } else {
                parse_gap(input)?
            };
            value.row_gap = Some(row);
            value.column_gap = Some(column);
        }
    }
    Ok(value)
}

fn parse_direction(input: &mut Parser) -> Result<FlexDirection, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "row" => FlexDirection::Row,
        "row-reverse" => FlexDirection::RowReverse,
        "column" => FlexDirection::Column,
        "column-reverse" => FlexDirection::ColumnReverse,
        _ => return Err(input.new_error_for_next_token()),
    })
}

fn parse_wrap(input: &mut Parser) -> Result<FlexWrap, Error> {
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "nowrap" => FlexWrap::NoWrap,
        "wrap" => FlexWrap::Wrap,
        "wrap-reverse" => FlexWrap::WrapReverse,
        _ => return Err(input.new_error_for_next_token()),
    })
}

/// Skips `safe` or `unsafe` before a position. They say what to do when
/// items overflow, which we don't distinguish.
fn skip_overflow_keyword(input: &mut Parser) {
    let _ = input.try_parse(|input| -> Result<(), Error> {
        let ident = input.expect_ident_cloned()?;
        match ident.to_ascii_lowercase().as_str() {
            "safe" | "unsafe" => Ok(()),
            _ => Err(input.new_error_for_next_token()),
        }
    });
}

fn parse_content(input: &mut Parser) -> Result<ContentAlign, Error> {
    skip_overflow_keyword(input);
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "normal" => ContentAlign::Normal,
        "start" | "flex-start" | "left" | "self-start" => ContentAlign::Start,
        "end" | "flex-end" | "right" | "self-end" => ContentAlign::End,
        "center" => ContentAlign::Center,
        "stretch" => ContentAlign::Stretch,
        "space-between" => ContentAlign::SpaceBetween,
        "space-around" => ContentAlign::SpaceAround,
        "space-evenly" => ContentAlign::SpaceEvenly,
        _ => return Err(input.new_error_for_next_token()),
    })
}

fn parse_item(input: &mut Parser) -> Result<ItemAlign, Error> {
    skip_overflow_keyword(input);
    let ident = input.expect_ident_cloned()?;
    Ok(match ident.to_ascii_lowercase().as_str() {
        "normal" => ItemAlign::Normal,
        "stretch" => ItemAlign::Stretch,
        "start" | "flex-start" | "self-start" | "left" => ItemAlign::Start,
        "end" | "flex-end" | "self-end" | "right" => ItemAlign::End,
        "center" => ItemAlign::Center,
        "baseline" => ItemAlign::Baseline,
        // `first baseline` and `last baseline`.
        "first" | "last" => {
            input.expect_ident_matching("baseline")?;
            ItemAlign::Baseline
        }
        _ => return Err(input.new_error_for_next_token()),
    })
}

/// Parses `align-self` or `justify-self`: `auto` (`None`) or a position.
fn parse_self(input: &mut Parser) -> Result<Option<ItemAlign>, Error> {
    if input
        .try_parse(|input| input.expect_ident_matching("auto"))
        .is_ok()
    {
        return Ok(None);
    }
    Ok(Some(parse_item(input)?))
}

/// Parses `justify-items`, which may also be `legacy`, alone or with a
/// position. That is for the old `<center>` element and `align`
/// attributes, so it is taken as `normal`.
fn parse_justify_items(input: &mut Parser) -> Result<ItemAlign, Error> {
    let legacy = |input: &mut Parser| input.expect_ident_matching("legacy");
    if input.try_parse(legacy).is_ok() {
        let _ = input.try_parse(parse_item);
        return Ok(ItemAlign::Normal);
    }
    let item = parse_item(input)?;
    let _ = input.try_parse(legacy);
    Ok(item)
}

/// Parses `flex-grow` or `flex-shrink`: a number that is not negative.
fn parse_factor(input: &mut Parser) -> Result<f32, Error> {
    let number = input.expect_number()?;
    if number < 0.0 {
        return Err(input.new_error_for_next_token());
    }
    Ok(number)
}

fn parse_basis(input: &mut Parser) -> Result<FlexBasis, Error> {
    if let Ok(ident) = input.try_parse(|input| input.expect_ident_cloned()) {
        return Ok(match ident.to_ascii_lowercase().as_str() {
            "auto" => FlexBasis::Auto,
            "content" => FlexBasis::Content,
            _ => return Err(input.new_error_for_next_token()),
        });
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Px(amount) | LengthPercentage::Percent(amount) if amount < 0.0 => {
            Err(input.new_error_for_next_token())
        }
        length => Ok(FlexBasis::Length(length)),
    }
}

/// Parses the `flex` shorthand: `none`, `auto`, or a grow factor with an
/// optional shrink factor, and a basis, either or both. A grow or shrink
/// factor left out is 1; a basis left out is 0.
/// See https://www.w3.org/TR/css-flexbox-1/#flex-property
fn parse_flex(input: &mut Parser) -> Result<(f32, f32, FlexBasis), Error> {
    if let Ok(keyword) = input.try_parse(|input| -> Result<_, Error> {
        let ident = input.expect_ident_cloned()?;
        match ident.to_ascii_lowercase().as_str() {
            "none" => Ok((0.0, 0.0, FlexBasis::Auto)),
            "auto" => Ok((1.0, 1.0, FlexBasis::Auto)),
            _ => Err(input.new_error_for_next_token()),
        }
        .and_then(|keyword| {
            // `auto` alone; with more after it, it is a basis.
            input.expect_exhausted()?;
            Ok(keyword)
        })
    }) {
        return Ok(keyword);
    }
    let mut factors: Option<(f32, Option<f32>)> = None;
    let mut basis = None;
    while !input.is_exhausted() {
        // A plain number is a factor (even `0`, which could be a length).
        let start = input.state();
        let is_number = matches!(input.next(), Ok(Token::Number { .. }));
        input.reset(&start);
        if factors.is_none() && is_number {
            let grow = parse_factor(input)?;
            let shrink = input.try_parse(parse_factor).ok();
            factors = Some((grow, shrink));
        } else if basis.is_none() {
            basis = Some(parse_basis(input)?);
        } else {
            return Err(input.new_error_for_next_token());
        }
    }
    if factors.is_none() && basis.is_none() {
        return Err(input.new_error_for_next_token());
    }
    let (grow, shrink) = factors.unwrap_or((1.0, None));
    Ok((
        grow,
        shrink.unwrap_or(1.0),
        basis.unwrap_or(FlexBasis::Length(LengthPercentage::Percent(0.0))),
    ))
}

/// Parses a gap: `normal` (no gap), or a length or percentage that is not
/// negative.
fn parse_gap(input: &mut Parser) -> Result<LengthPercentage, Error> {
    if input
        .try_parse(|input| input.expect_ident_matching("normal"))
        .is_ok()
    {
        return Ok(LengthPercentage::Px(0.0));
    }
    match parse_length_percentage(input)? {
        LengthPercentage::Px(amount) | LengthPercentage::Percent(amount) if amount < 0.0 => {
            Err(input.new_error_for_next_token())
        }
        length => Ok(length),
    }
}
