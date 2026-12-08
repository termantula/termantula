//! The grid properties: the rows and columns of a grid container, and
//! where each item goes in them. The gaps and alignment are with the
//! flexbox properties, which share them.
//! See https://www.w3.org/TR/css-grid-1/

use cssparser::{Parser, Token};

use crate::selector::Error;
use crate::values::{LengthPercentage, parse_length_percentage};

/// The most tracks a `repeat()` makes, so a page can't ask for millions.
/// Browsers have limits like this too.
const MAX_REPEAT: u16 = 1000;

/// The grid part of a computed style. None of it is inherited.
#[derive(Debug, Clone, PartialEq)]
pub struct GridStyle {
    /// `grid-template-columns`: the explicit columns. Empty is `none`.
    pub template_columns: Vec<TrackListItem>,
    /// `grid-template-rows`: the explicit rows. Empty is `none`.
    pub template_rows: Vec<TrackListItem>,
    /// `grid-template-areas`: named areas of the grid. `None` is `none`.
    pub template_areas: Option<GridAreas>,
    /// `grid-auto-columns`: the size of columns made as items need them,
    /// in turn. Empty is `auto`.
    pub auto_columns: Vec<TrackSize>,
    /// `grid-auto-rows`: the size of rows made as items need them, in
    /// turn. Empty is `auto`.
    pub auto_rows: Vec<TrackSize>,
    /// `grid-auto-flow`: how items without a place are placed.
    pub auto_flow: GridAutoFlow,
    /// `grid-column-start`: where an item starts across the columns.
    pub column_start: GridLine,
    /// `grid-column-end`.
    pub column_end: GridLine,
    /// `grid-row-start`.
    pub row_start: GridLine,
    /// `grid-row-end`.
    pub row_end: GridLine,
}

impl GridStyle {
    /// Every property's initial value.
    pub const INITIAL: GridStyle = GridStyle {
        template_columns: Vec::new(),
        template_rows: Vec::new(),
        template_areas: None,
        auto_columns: Vec::new(),
        auto_rows: Vec::new(),
        auto_flow: GridAutoFlow {
            column: false,
            dense: false,
        },
        column_start: GridLine::Auto,
        column_end: GridLine::Auto,
        row_start: GridLine::Auto,
        row_end: GridLine::Auto,
    };

    /// The properties not at their initial value, as CSS, for
    /// `--dump-styles`.
    pub(crate) fn describe(&self) -> Vec<String> {
        let mut parts = Vec::new();
        if !self.template_columns.is_empty() {
            let css = track_list_css(&self.template_columns);
            parts.push(format!("grid-template-columns: {css}"));
        }
        if !self.template_rows.is_empty() {
            let css = track_list_css(&self.template_rows);
            parts.push(format!("grid-template-rows: {css}"));
        }
        if let Some(areas) = &self.template_areas {
            let rows: Vec<String> = areas.rows.iter().map(|row| format!("\"{row}\"")).collect();
            parts.push(format!("grid-template-areas: {}", rows.join(" ")));
        }
        if !self.auto_columns.is_empty() {
            let css = tracks_css(&self.auto_columns);
            parts.push(format!("grid-auto-columns: {css}"));
        }
        if !self.auto_rows.is_empty() {
            parts.push(format!("grid-auto-rows: {}", tracks_css(&self.auto_rows)));
        }
        if self.auto_flow != GridStyle::INITIAL.auto_flow {
            parts.push(format!("grid-auto-flow: {}", self.auto_flow.as_css()));
        }
        let lines = [
            ("grid-column-start", &self.column_start),
            ("grid-column-end", &self.column_end),
            ("grid-row-start", &self.row_start),
            ("grid-row-end", &self.row_end),
        ];
        for (name, line) in lines {
            if *line != GridLine::Auto {
                parts.push(format!("{name}: {}", line.as_css()));
            }
        }
        parts
    }
}

/// One entry in a `grid-template-columns` or `grid-template-rows` list.
#[derive(Debug, Clone, PartialEq)]
pub enum TrackListItem {
    /// A single track.
    Track(TrackSize),
    /// `repeat()`: tracks repeated a number of times, or as many times as
    /// fit.
    Repeat(Repeat, Vec<TrackSize>),
}

/// How many times `repeat()` repeats its tracks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    /// A number of times.
    Count(u16),
    /// `auto-fill`: as many times as fit.
    AutoFill,
    /// `auto-fit`: as many times as fit, with the empty ones collapsed.
    AutoFit,
}

/// The size of a track: the least and most it may be. A plain size such
/// as `100px` is both; `minmax(100px, 1fr)` is two.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackSize {
    /// The least it may be. Never [`TrackBreadth::Fr`].
    pub min: TrackBreadth,
    /// The most it may be.
    pub max: TrackBreadth,
}

/// One side of a [`TrackSize`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TrackBreadth {
    /// A length, or a percentage of the grid container.
    Length(LengthPercentage),
    /// A share of the room left over (`1fr`).
    Fr(f32),
    /// `auto`: as big as its content needs, and stretched if there is room.
    Auto,
    /// `min-content`: as narrow as its content can be.
    MinContent,
    /// `max-content`: as wide as its content wants.
    MaxContent,
    /// `fit-content(limit)`: as its content needs, but no more than the
    /// limit (unless its content can't be narrower).
    FitContent(LengthPercentage),
}

/// `grid-template-areas`: names given to rectangles of grid cells.
#[derive(Debug, Clone, PartialEq)]
pub struct GridAreas {
    /// The rows as written, for `--dump-styles`.
    pub rows: Vec<String>,
    /// How many columns the template has.
    pub columns: u16,
    /// Each named area.
    pub areas: Vec<GridArea>,
}

/// A named rectangle of grid cells. The lines are numbered from 1, as in
/// `grid-column: 2 / 4`, and the end is the line after the last cell.
#[derive(Debug, Clone, PartialEq)]
pub struct GridArea {
    /// The name.
    pub name: String,
    /// The first row line.
    pub row_start: u16,
    /// The last row line.
    pub row_end: u16,
    /// The first column line.
    pub column_start: u16,
    /// The last column line.
    pub column_end: u16,
}

/// `grid-auto-flow`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridAutoFlow {
    /// Items fill each column in turn (`column`), rather than each row.
    pub column: bool,
    /// Items fill holes left earlier in the grid (`dense`).
    pub dense: bool,
}

impl GridAutoFlow {
    /// The value as written in CSS.
    pub fn as_css(self) -> &'static str {
        match (self.column, self.dense) {
            (false, false) => "row",
            (true, false) => "column",
            (false, true) => "row dense",
            (true, true) => "column dense",
        }
    }
}

/// Where an item starts or ends along the rows or columns.
/// See https://www.w3.org/TR/css-grid-1/#line-placement
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GridLine {
    /// `auto`: wherever it is placed.
    Auto,
    /// A line by number, from 1; negative numbers count from the end.
    /// Never 0.
    Line(i16),
    /// `span n`: so many tracks from the other end.
    Span(u16),
    /// A named line or area. The number says which line of that name
    /// (negative from the end); 0 is none given.
    Named(String, i16),
    /// `span name`: up to the next line of that name.
    NamedSpan(String, u16),
}

impl GridLine {
    /// The value as written in CSS.
    pub fn as_css(&self) -> String {
        match self {
            GridLine::Auto => "auto".to_string(),
            GridLine::Line(line) => line.to_string(),
            GridLine::Span(span) => format!("span {span}"),
            GridLine::Named(name, 0) => name.clone(),
            GridLine::Named(name, index) => format!("{index} {name}"),
            GridLine::NamedSpan(name, 1) => format!("span {name}"),
            GridLine::NamedSpan(name, count) => format!("span {count} {name}"),
        }
    }
}

/// A track list as CSS.
fn track_list_css(list: &[TrackListItem]) -> String {
    let parts: Vec<String> = list
        .iter()
        .map(|item| match item {
            TrackListItem::Track(track) => track.as_css(),
            TrackListItem::Repeat(repeat, tracks) => {
                let count = match repeat {
                    Repeat::Count(count) => count.to_string(),
                    Repeat::AutoFill => "auto-fill".to_string(),
                    Repeat::AutoFit => "auto-fit".to_string(),
                };
                format!("repeat({count}, {})", tracks_css(tracks))
            }
        })
        .collect();
    parts.join(" ")
}

/// Track sizes as CSS.
fn tracks_css(tracks: &[TrackSize]) -> String {
    let parts: Vec<String> = tracks.iter().map(|track| track.as_css()).collect();
    parts.join(" ")
}

impl TrackSize {
    /// A track as big as `breadth`.
    fn single(breadth: TrackBreadth) -> TrackSize {
        match breadth {
            // A flexible track's least size is `auto`, and so is a
            // `fit-content()` track's.
            TrackBreadth::Fr(_) | TrackBreadth::FitContent(_) => TrackSize {
                min: TrackBreadth::Auto,
                max: breadth,
            },
            _ => TrackSize {
                min: breadth,
                max: breadth,
            },
        }
    }

    /// The track as written in CSS.
    pub fn as_css(&self) -> String {
        if *self == TrackSize::single(self.max) {
            self.max.as_css()
        } else {
            format!("minmax({}, {})", self.min.as_css(), self.max.as_css())
        }
    }

    /// Whether its size is fixed at one end, as `repeat(auto-fill, ...)`
    /// needs to know how many fit.
    /// See https://www.w3.org/TR/css-grid-1/#typedef-fixed-size
    fn is_fixed(&self) -> bool {
        matches!(self.min, TrackBreadth::Length(_)) || matches!(self.max, TrackBreadth::Length(_))
    }
}

impl TrackBreadth {
    /// The value as written in CSS.
    pub fn as_css(&self) -> String {
        match self {
            TrackBreadth::Length(length) => length_css(*length),
            TrackBreadth::Fr(fr) => format!("{fr}fr"),
            TrackBreadth::Auto => "auto".to_string(),
            TrackBreadth::MinContent => "min-content".to_string(),
            TrackBreadth::MaxContent => "max-content".to_string(),
            TrackBreadth::FitContent(limit) => format!("fit-content({})", length_css(*limit)),
        }
    }
}

/// A length or percentage as CSS.
fn length_css(value: LengthPercentage) -> String {
    match value {
        LengthPercentage::Px(px) => format!("{px}px"),
        LengthPercentage::Percent(percent) => format!("{percent}%"),
    }
}

/// The grid properties we support, shorthands included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GridProperty {
    /// `grid-template-columns`.
    TemplateColumns,
    /// `grid-template-rows`.
    TemplateRows,
    /// `grid-template-areas`.
    TemplateAreas,
    /// `grid-auto-columns`.
    AutoColumns,
    /// `grid-auto-rows`.
    AutoRows,
    /// `grid-auto-flow`.
    AutoFlow,
    /// `grid-column-start`.
    ColumnStart,
    /// `grid-column-end`.
    ColumnEnd,
    /// `grid-row-start`.
    RowStart,
    /// `grid-row-end`.
    RowEnd,
    /// `grid-column`: start and end.
    Column,
    /// `grid-row`: start and end.
    Row,
    /// `grid-area`: where an item starts and ends both ways.
    Area,
}

impl GridProperty {
    /// The property called `name` (in lower case), if it is one of these.
    pub(crate) fn from_name(name: &str) -> Option<GridProperty> {
        Some(match name {
            "grid-template-columns" => GridProperty::TemplateColumns,
            "grid-template-rows" => GridProperty::TemplateRows,
            "grid-template-areas" => GridProperty::TemplateAreas,
            "grid-auto-columns" => GridProperty::AutoColumns,
            "grid-auto-rows" => GridProperty::AutoRows,
            "grid-auto-flow" => GridProperty::AutoFlow,
            "grid-column-start" => GridProperty::ColumnStart,
            "grid-column-end" => GridProperty::ColumnEnd,
            "grid-row-start" => GridProperty::RowStart,
            "grid-row-end" => GridProperty::RowEnd,
            "grid-column" => GridProperty::Column,
            "grid-row" => GridProperty::Row,
            "grid-area" => GridProperty::Area,
            _ => return None,
        })
    }

    /// The value that sets this property's parts to what they are in
    /// `from`: for `inherit` and `initial`.
    pub(crate) fn copy_from(self, from: &GridStyle) -> GridValue {
        let mut value = GridValue::default();
        let columns = || (from.column_start.clone(), from.column_end.clone());
        let rows = || (from.row_start.clone(), from.row_end.clone());
        match self {
            GridProperty::TemplateColumns => {
                value.template_columns = Some(from.template_columns.clone());
            }
            GridProperty::TemplateRows => value.template_rows = Some(from.template_rows.clone()),
            GridProperty::TemplateAreas => {
                value.template_areas = Some(from.template_areas.clone());
            }
            GridProperty::AutoColumns => value.auto_columns = Some(from.auto_columns.clone()),
            GridProperty::AutoRows => value.auto_rows = Some(from.auto_rows.clone()),
            GridProperty::AutoFlow => value.auto_flow = Some(from.auto_flow),
            GridProperty::ColumnStart => value.column_start = Some(from.column_start.clone()),
            GridProperty::ColumnEnd => value.column_end = Some(from.column_end.clone()),
            GridProperty::RowStart => value.row_start = Some(from.row_start.clone()),
            GridProperty::RowEnd => value.row_end = Some(from.row_end.clone()),
            GridProperty::Column => value.set_columns(columns()),
            GridProperty::Row => value.set_rows(rows()),
            GridProperty::Area => {
                value.set_columns(columns());
                value.set_rows(rows());
            }
        }
        value
    }
}

/// The parts of a [`GridStyle`] a declaration sets: one for a longhand
/// such as `grid-row-start`, several for a shorthand such as `grid-area`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GridValue {
    /// `grid-template-columns`.
    pub template_columns: Option<Vec<TrackListItem>>,
    /// `grid-template-rows`.
    pub template_rows: Option<Vec<TrackListItem>>,
    /// `Some(None)` sets `grid-template-areas: none`.
    pub template_areas: Option<Option<GridAreas>>,
    /// `grid-auto-columns`.
    pub auto_columns: Option<Vec<TrackSize>>,
    /// `grid-auto-rows`.
    pub auto_rows: Option<Vec<TrackSize>>,
    /// `grid-auto-flow`.
    pub auto_flow: Option<GridAutoFlow>,
    /// `grid-column-start`.
    pub column_start: Option<GridLine>,
    /// `grid-column-end`.
    pub column_end: Option<GridLine>,
    /// `grid-row-start`.
    pub row_start: Option<GridLine>,
    /// `grid-row-end`.
    pub row_end: Option<GridLine>,
}

impl GridValue {
    /// Sets the parts of `style` this value has.
    pub fn apply_to(&self, style: &mut GridStyle) {
        let GridValue {
            template_columns,
            template_rows,
            template_areas,
            auto_columns,
            auto_rows,
            auto_flow,
            column_start,
            column_end,
            row_start,
            row_end,
        } = self;
        set(&mut style.template_columns, template_columns);
        set(&mut style.template_rows, template_rows);
        set(&mut style.template_areas, template_areas);
        set(&mut style.auto_columns, auto_columns);
        set(&mut style.auto_rows, auto_rows);
        set(&mut style.auto_flow, auto_flow);
        set(&mut style.column_start, column_start);
        set(&mut style.column_end, column_end);
        set(&mut style.row_start, row_start);
        set(&mut style.row_end, row_end);
    }

    fn set_columns(&mut self, (start, end): (GridLine, GridLine)) {
        self.column_start = Some(start);
        self.column_end = Some(end);
    }

    fn set_rows(&mut self, (start, end): (GridLine, GridLine)) {
        self.row_start = Some(start);
        self.row_end = Some(end);
    }
}

/// Sets `field` to a copy of `value`, if there is one.
fn set<T: Clone>(field: &mut T, value: &Option<T>) {
    if let Some(value) = value {
        *field = value.clone();
    }
}

/// Parses the value of `property`.
pub(crate) fn parse(property: GridProperty, input: &mut Parser) -> Result<GridValue, Error> {
    let mut value = GridValue::default();
    match property {
        GridProperty::TemplateColumns => value.template_columns = Some(parse_track_list(input)?),
        GridProperty::TemplateRows => value.template_rows = Some(parse_track_list(input)?),
        GridProperty::TemplateAreas => value.template_areas = Some(parse_areas(input)?),
        GridProperty::AutoColumns => value.auto_columns = Some(parse_auto_tracks(input)?),
        GridProperty::AutoRows => value.auto_rows = Some(parse_auto_tracks(input)?),
        GridProperty::AutoFlow => value.auto_flow = Some(parse_auto_flow(input)?),
        GridProperty::ColumnStart => value.column_start = Some(parse_line(input)?),
        GridProperty::ColumnEnd => value.column_end = Some(parse_line(input)?),
        GridProperty::RowStart => value.row_start = Some(parse_line(input)?),
        GridProperty::RowEnd => value.row_end = Some(parse_line(input)?),
        GridProperty::Column => value.set_columns(parse_start_end(input)?),
        GridProperty::Row => value.set_rows(parse_start_end(input)?),
        GridProperty::Area => {
            // row-start / column-start / row-end / column-end. One left
            // out is the same name as its opposite, if that is a name,
            // or else `auto`.
            // See https://www.w3.org/TR/css-grid-1/#propdef-grid-area
            let mut lines = vec![parse_line(input)?];
            while lines.len() < 4 && input.try_parse(|input| input.expect_delim('/')).is_ok() {
                lines.push(parse_line(input)?);
            }
            let row_start = lines[0].clone();
            let column_start = match lines.get(1) {
                Some(line) => line.clone(),
                None => same_name(&row_start),
            };
            let row_end = match lines.get(2) {
                Some(line) => line.clone(),
                None => same_name(&row_start),
            };
            let column_end = match lines.get(3) {
                Some(line) => line.clone(),
                None => same_name(&column_start),
            };
            value.set_rows((row_start, row_end));
            value.set_columns((column_start, column_end));
        }
    }
    Ok(value)
}

/// What a line left out of a shorthand is, given the one opposite it.
fn same_name(line: &GridLine) -> GridLine {
    match line {
        GridLine::Named(name, 0) => GridLine::Named(name.clone(), 0),
        _ => GridLine::Auto,
    }
}

/// Parses `grid-column` or `grid-row`: a start line and, after a `/`, an
/// end line.
fn parse_start_end(input: &mut Parser) -> Result<(GridLine, GridLine), Error> {
    let start = parse_line(input)?;
    let end = if input.try_parse(|input| input.expect_delim('/')).is_ok() {
        parse_line(input)?
    } else {
        same_name(&start)
    };
    Ok((start, end))
}

/// Parses a grid line: `auto`, a number, a name, a number and a name, or
/// `span` and a number or name or both.
/// See https://www.w3.org/TR/css-grid-1/#typedef-grid-row-start-grid-line
fn parse_line(input: &mut Parser) -> Result<GridLine, Error> {
    if input
        .try_parse(|input| input.expect_ident_matching("auto"))
        .is_ok()
    {
        return Ok(GridLine::Auto);
    }
    let mut span = false;
    let mut number: Option<i32> = None;
    let mut name: Option<String> = None;
    for _ in 0..3 {
        let start = input.state();
        match input.next() {
            Ok(Token::Ident(ident)) if ident.eq_ignore_ascii_case("span") && !span => span = true,
            Ok(Token::Ident(ident)) if name.is_none() && !is_reserved(ident) => {
                name = Some(ident.to_string());
            }
            Ok(&Token::Number {
                int_value: Some(int),
                ..
            }) if number.is_none() => number = Some(int),
            _ => {
                input.reset(&start);
                break;
            }
        }
    }
    let mut invalid = || input.new_error_for_next_token();
    match (span, number, name) {
        (false, None, None) => Err(invalid()),
        // Line 0 doesn't exist.
        (false, Some(0), _) => Err(invalid()),
        (false, Some(number), None) => Ok(GridLine::Line(clamp_i16(number))),
        (false, number, Some(name)) => Ok(GridLine::Named(name, number.map_or(0, clamp_i16))),
        // A span needs a number or a name, and is at least 1.
        (true, None, None) => Err(invalid()),
        (true, Some(number), _) if number < 1 => Err(invalid()),
        (true, number, None) => Ok(GridLine::Span(number.map_or(1, clamp_u16))),
        (true, number, Some(name)) => Ok(GridLine::NamedSpan(name, number.map_or(1, clamp_u16))),
    }
}

/// Whether `ident` is a keyword that can't be a line name.
fn is_reserved(ident: &str) -> bool {
    ["auto", "span", "inherit", "initial", "unset", "default"]
        .iter()
        .any(|reserved| ident.eq_ignore_ascii_case(reserved))
}

fn clamp_i16(number: i32) -> i16 {
    number.clamp(i16::MIN.into(), i16::MAX.into()) as i16
}

fn clamp_u16(number: i32) -> u16 {
    number.clamp(0, u16::MAX.into()) as u16
}

/// Parses `grid-template-columns` or `grid-template-rows`: `none`, or a
/// list of tracks and `repeat()`s. Line names in brackets are skipped.
/// See https://www.w3.org/TR/css-grid-1/#track-sizing
fn parse_track_list(input: &mut Parser) -> Result<Vec<TrackListItem>, Error> {
    if input
        .try_parse(|input| input.expect_ident_matching("none"))
        .is_ok()
    {
        return Ok(Vec::new());
    }
    let mut list = Vec::new();
    let mut auto_repeat = false;
    loop {
        skip_line_names(input);
        if input.is_exhausted() {
            break;
        }
        let repeat = input.try_parse(|input| {
            input.expect_function_matching("repeat")?;
            input.parse_nested_block(parse_repeat)
        });
        match repeat {
            Ok((repeat, tracks)) => {
                if repeat != Repeat::AutoFill && repeat != Repeat::AutoFit {
                    list.push(TrackListItem::Repeat(repeat, tracks));
                } else if auto_repeat {
                    // Only one `repeat()` may fill the room.
                    return Err(input.new_error_for_next_token());
                } else {
                    auto_repeat = true;
                    list.push(TrackListItem::Repeat(repeat, tracks));
                }
            }
            Err(_) => list.push(TrackListItem::Track(parse_track(input)?)),
        }
    }
    if list.is_empty() {
        return Err(input.new_error_for_next_token());
    }
    // A list that repeats to fill the room may only have sizes it can
    // count with.
    let fixed = list.iter().all(|item| match item {
        TrackListItem::Track(track) => track.is_fixed(),
        TrackListItem::Repeat(_, tracks) => tracks.iter().all(TrackSize::is_fixed),
    });
    if auto_repeat && !fixed {
        return Err(input.new_error_for_next_token());
    }
    Ok(list)
}

/// Parses the inside of `repeat()`: how many times, a comma, and the
/// tracks.
fn parse_repeat(input: &mut Parser) -> Result<(Repeat, Vec<TrackSize>), Error> {
    let repeat = match input.next()?.clone() {
        Token::Number {
            int_value: Some(count),
            ..
        } if count >= 1 => Repeat::Count(clamp_u16(count).min(MAX_REPEAT)),
        Token::Ident(ident) if ident.eq_ignore_ascii_case("auto-fill") => Repeat::AutoFill,
        Token::Ident(ident) if ident.eq_ignore_ascii_case("auto-fit") => Repeat::AutoFit,
        _ => return Err(input.new_error_for_next_token()),
    };
    input.expect_comma()?;
    let mut tracks = Vec::new();
    loop {
        skip_line_names(input);
        if input.is_exhausted() {
            break;
        }
        tracks.push(parse_track(input)?);
    }
    if tracks.is_empty() {
        return Err(input.new_error_for_next_token());
    }
    Ok((repeat, tracks))
}

/// Skips a list of line names in brackets, such as `[sidebar-start]`.
/// Named lines aren't supported yet; named areas are.
fn skip_line_names(input: &mut Parser) {
    let _ = input.try_parse(|input| -> Result<(), Error> {
        input.expect_square_bracket_block()?;
        input.parse_nested_block(|input| {
            while input.next().is_ok() {}
            Ok(())
        })
    });
}

/// Parses `grid-auto-columns` or `grid-auto-rows`: one or more tracks.
fn parse_auto_tracks(input: &mut Parser) -> Result<Vec<TrackSize>, Error> {
    let mut tracks = vec![parse_track(input)?];
    while !input.is_exhausted() {
        tracks.push(parse_track(input)?);
    }
    Ok(tracks)
}

/// Parses one track: a size, `minmax(least, most)` or
/// `fit-content(limit)`.
fn parse_track(input: &mut Parser) -> Result<TrackSize, Error> {
    if input
        .try_parse(|input| input.expect_function_matching("minmax"))
        .is_ok()
    {
        return input.parse_nested_block(|input| {
            let min = parse_breadth(input)?;
            input.expect_comma()?;
            let max = parse_breadth(input)?;
            // The least can't be a share of the room.
            if matches!(min, TrackBreadth::Fr(_)) {
                return Err(input.new_error_for_next_token());
            }
            Ok(TrackSize { min, max })
        });
    }
    if input
        .try_parse(|input| input.expect_function_matching("fit-content"))
        .is_ok()
    {
        let limit = input.parse_nested_block(parse_not_negative)?;
        return Ok(TrackSize::single(TrackBreadth::FitContent(limit)));
    }
    Ok(TrackSize::single(parse_breadth(input)?))
}

/// Parses a size for one side of a track.
fn parse_breadth(input: &mut Parser) -> Result<TrackBreadth, Error> {
    let start = input.state();
    match input.next()?.clone() {
        Token::Dimension { value, unit, .. } if unit.eq_ignore_ascii_case("fr") => {
            if value < 0.0 {
                return Err(input.new_error_for_next_token());
            }
            return Ok(TrackBreadth::Fr(value));
        }
        Token::Ident(ident) => {
            return Ok(match ident.to_ascii_lowercase().as_str() {
                "auto" => TrackBreadth::Auto,
                "min-content" => TrackBreadth::MinContent,
                "max-content" => TrackBreadth::MaxContent,
                _ => return Err(input.new_error_for_next_token()),
            });
        }
        _ => input.reset(&start),
    }
    Ok(TrackBreadth::Length(parse_not_negative(input)?))
}

/// Parses a length or percentage that is not negative.
fn parse_not_negative(input: &mut Parser) -> Result<LengthPercentage, Error> {
    match parse_length_percentage(input)? {
        LengthPercentage::Px(amount) | LengthPercentage::Percent(amount) if amount < 0.0 => {
            Err(input.new_error_for_next_token())
        }
        length => Ok(length),
    }
}

/// Parses `grid-auto-flow`: `row` or `column`, `dense`, or both.
fn parse_auto_flow(input: &mut Parser) -> Result<GridAutoFlow, Error> {
    let mut direction: Option<bool> = None;
    let mut dense = false;
    while !input.is_exhausted() {
        let ident = input.expect_ident_cloned()?;
        match ident.to_ascii_lowercase().as_str() {
            "row" if direction.is_none() => direction = Some(false),
            "column" if direction.is_none() => direction = Some(true),
            "dense" if !dense => dense = true,
            _ => return Err(input.new_error_for_next_token()),
        }
    }
    if direction.is_none() && !dense {
        return Err(input.new_error_for_next_token());
    }
    Ok(GridAutoFlow {
        column: direction.unwrap_or(false),
        dense,
    })
}

/// Parses `grid-template-areas`: `none`, or a string for each row, with
/// a name or a `.` (no area) for each cell. Each name must make a
/// rectangle, and every row must have as many cells.
/// See https://www.w3.org/TR/css-grid-1/#grid-template-areas-property
fn parse_areas(input: &mut Parser) -> Result<Option<GridAreas>, Error> {
    if input
        .try_parse(|input| input.expect_ident_matching("none"))
        .is_ok()
    {
        return Ok(None);
    }
    let mut rows = Vec::new();
    let mut cells: Vec<Vec<Option<String>>> = Vec::new();
    while !input.is_exhausted() {
        let row = input.expect_string()?.to_string();
        let row_cells = area_cells(&row);
        if row_cells.is_empty()
            || cells
                .first()
                .is_some_and(|first| first.len() != row_cells.len())
        {
            return Err(input.new_error_for_next_token());
        }
        rows.push(row);
        cells.push(row_cells);
    }
    let Some(first) = cells.first() else {
        return Err(input.new_error_for_next_token());
    };
    let columns = first.len();
    if cells.len() > usize::from(MAX_REPEAT) || columns > usize::from(MAX_REPEAT) {
        return Err(input.new_error_for_next_token());
    }
    let mut areas: Vec<GridArea> = Vec::new();
    for (row, row_cells) in cells.iter().enumerate() {
        for (column, cell) in row_cells.iter().enumerate() {
            let Some(name) = cell else { continue };
            // Indexes are below `MAX_REPEAT`, so they fit.
            let (row, column) = (row as u16 + 1, column as u16 + 1);
            match areas.iter_mut().find(|area| area.name == *name) {
                Some(area) => {
                    area.row_start = area.row_start.min(row);
                    area.row_end = area.row_end.max(row + 1);
                    area.column_start = area.column_start.min(column);
                    area.column_end = area.column_end.max(column + 1);
                }
                None => areas.push(GridArea {
                    name: name.clone(),
                    row_start: row,
                    row_end: row + 1,
                    column_start: column,
                    column_end: column + 1,
                }),
            }
        }
    }
    // Each area must be filled with its name, which also means its
    // cells are all together.
    for area in &areas {
        for row in area.row_start..area.row_end {
            for column in area.column_start..area.column_end {
                let cell = &cells[usize::from(row - 1)][usize::from(column - 1)];
                if cell.as_ref() != Some(&area.name) {
                    return Err(input.new_error_for_next_token());
                }
            }
        }
    }
    Ok(Some(GridAreas {
        rows,
        // At most `MAX_REPEAT`, so it fits.
        columns: columns as u16,
        areas,
    }))
}

/// The cells of one row of `grid-template-areas`: a name each, or `None`
/// for a `.` (or several, written together).
fn area_cells(row: &str) -> Vec<Option<String>> {
    let mut cells = Vec::new();
    for word in row.split_ascii_whitespace() {
        // Dots and names may touch: `a..b` is three cells.
        let mut rest = word;
        while !rest.is_empty() {
            if rest.starts_with('.') {
                let end = rest.find(|c| c != '.').unwrap_or(rest.len());
                cells.push(None);
                rest = &rest[end..];
            } else {
                let end = rest.find('.').unwrap_or(rest.len());
                cells.push(Some(rest[..end].to_string()));
                rest = &rest[end..];
            }
        }
    }
    cells
}
