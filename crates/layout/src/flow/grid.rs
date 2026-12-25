//! Grid layout: the grid properties, for `taffy`. Grid containers are laid
//! out by the same code as flex containers (in `flex.rs`): `taffy` places
//! and sizes the items, asking us how big their content is.
//! See <https://www.w3.org/TR/css-grid-1/>

use style::{
    GridLine, GridStyle, LengthPercentage, Repeat, TrackBreadth, TrackListItem, TrackSize,
};
use taffy::{
    GridAutoFlow, GridPlacement, GridTemplateArea, GridTemplateAreas, GridTemplateComponent,
    GridTemplateRepetition, Line, MaxTrackSizingFunction, MinTrackSizingFunction, RepetitionCount,
    TrackSizingFunction,
};

/// Sets the grid container properties of `taffy_style` from `grid`, for a
/// container `width` pixels wide, if that is known (for `calc()` in its
/// columns).
pub(super) fn container_style(
    grid: &GridStyle,
    taffy_style: &mut taffy::Style,
    width: Option<f32>,
) {
    taffy_style.grid_template_columns = track_list(&grid.template_columns, width);
    taffy_style.grid_template_rows = track_list(&grid.template_rows, None);
    taffy_style.grid_auto_columns = grid
        .auto_columns
        .iter()
        .map(|size| track(size, width))
        .collect();
    taffy_style.grid_auto_rows = grid
        .auto_rows
        .iter()
        .map(|size| track(size, None))
        .collect();
    taffy_style.grid_auto_flow = match (grid.auto_flow.column, grid.auto_flow.dense) {
        (false, false) => GridAutoFlow::Row,
        (true, false) => GridAutoFlow::Column,
        (false, true) => GridAutoFlow::RowDense,
        (true, true) => GridAutoFlow::ColumnDense,
    };
    taffy_style.grid_template_areas = grid.template_areas.as_ref().map(|areas| GridTemplateAreas {
        areas: areas
            .areas
            .iter()
            .map(|area| GridTemplateArea {
                name: area.name.clone(),
                row_start: area.row_start,
                row_end: area.row_end,
                column_start: area.column_start,
                column_end: area.column_end,
            })
            .collect(),
        // The style crate makes at most a thousand rows.
        row_count: areas.rows.len().min(usize::from(u16::MAX)) as u16,
        column_count: areas.columns,
    });
}

/// Sets the grid item properties of `taffy_style` from `grid`: which rows
/// and columns the item goes in.
pub(super) fn item_style(grid: &GridStyle, taffy_style: &mut taffy::Style) {
    taffy_style.grid_column = Line {
        start: placement(&grid.column_start),
        end: placement(&grid.column_end),
    };
    taffy_style.grid_row = Line {
        start: placement(&grid.row_start),
        end: placement(&grid.row_end),
    };
}

/// A grid line, for `taffy`.
fn placement(line: &GridLine) -> GridPlacement {
    match line {
        GridLine::Auto => GridPlacement::Auto,
        GridLine::Line(line) => GridPlacement::Line((*line).into()),
        GridLine::Span(span) => GridPlacement::Span(*span),
        GridLine::Named(name, index) => GridPlacement::NamedLine(name.clone(), *index),
        GridLine::NamedSpan(name, count) => GridPlacement::NamedSpan(name.clone(), *count),
    }
}

/// `grid-template-columns` or `grid-template-rows`, for `taffy`, with
/// `calc()` worked out against `basis` (see [`super::flex::length`]).
fn track_list(list: &[TrackListItem], basis: Option<f32>) -> Vec<GridTemplateComponent<String>> {
    list.iter()
        .map(|item| match item {
            TrackListItem::Track(size) => GridTemplateComponent::Single(track(size, basis)),
            TrackListItem::Repeat(repeat, tracks) => {
                GridTemplateComponent::Repeat(GridTemplateRepetition {
                    count: match repeat {
                        Repeat::Count(count) => RepetitionCount::Count(*count),
                        Repeat::AutoFill => RepetitionCount::AutoFill,
                        Repeat::AutoFit => RepetitionCount::AutoFit,
                    },
                    tracks: tracks.iter().map(|size| track(size, basis)).collect(),
                    // No line names: `taffy` wants none, or one set for
                    // each line.
                    line_names: Vec::new(),
                })
            }
        })
        .collect()
}

/// One track's size, for `taffy`, with `calc()` worked out against
/// `basis`.
fn track(size: &TrackSize, basis: Option<f32>) -> TrackSizingFunction {
    // What `calc()` comes to, in pixels.
    let calc =
        |value: LengthPercentage| basis.map_or(value.px().unwrap_or(0.0), |b| value.resolve(b));
    let min = match size.min {
        TrackBreadth::Length(
            value @ (LengthPercentage::Calc { .. } | LengthPercentage::Clamp { .. }),
        ) => MinTrackSizingFunction::length(calc(value)),
        TrackBreadth::Length(LengthPercentage::Px(px)) => MinTrackSizingFunction::length(px),
        TrackBreadth::Length(LengthPercentage::Percent(percent)) => {
            MinTrackSizingFunction::percent(percent / 100.0)
        }
        TrackBreadth::MinContent => MinTrackSizingFunction::min_content(),
        TrackBreadth::MaxContent => MinTrackSizingFunction::max_content(),
        // The style crate never makes an `fr` least size; `auto` is what
        // it would mean.
        TrackBreadth::Auto | TrackBreadth::Fr(_) | TrackBreadth::FitContent(_) => {
            MinTrackSizingFunction::auto()
        }
    };
    let max = match size.max {
        TrackBreadth::Length(
            value @ (LengthPercentage::Calc { .. } | LengthPercentage::Clamp { .. }),
        ) => MaxTrackSizingFunction::length(calc(value)),
        TrackBreadth::FitContent(
            value @ (LengthPercentage::Calc { .. } | LengthPercentage::Clamp { .. }),
        ) => MaxTrackSizingFunction::fit_content_px(calc(value)),
        TrackBreadth::Length(LengthPercentage::Px(px)) => MaxTrackSizingFunction::length(px),
        TrackBreadth::Length(LengthPercentage::Percent(percent)) => {
            MaxTrackSizingFunction::percent(percent / 100.0)
        }
        TrackBreadth::Fr(fr) => MaxTrackSizingFunction::fr(fr),
        TrackBreadth::Auto => MaxTrackSizingFunction::auto(),
        TrackBreadth::MinContent => MaxTrackSizingFunction::min_content(),
        TrackBreadth::MaxContent => MaxTrackSizingFunction::max_content(),
        TrackBreadth::FitContent(LengthPercentage::Px(px)) => {
            MaxTrackSizingFunction::fit_content_px(px)
        }
        TrackBreadth::FitContent(LengthPercentage::Percent(percent)) => {
            MaxTrackSizingFunction::fit_content_percent(percent / 100.0)
        }
    };
    TrackSizingFunction { min, max }
}
