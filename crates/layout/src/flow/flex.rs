//! Flex layout: places the items of a flex container in rows or columns,
//! growing and shrinking them to fit, with the `taffy` crate.
//!
//! `taffy` works out where each item goes and how big it is. It knows
//! nothing about text, so it asks us how big an item's content is: how
//! narrow and how wide it can be (its min- and max-content widths), and
//! how tall it is at a given width. We answer by laying the item out and
//! throwing the result away. Once `taffy` is done, each item is laid out
//! for real where it said.
//! See https://www.w3.org/TR/css-flexbox-1/

use style::{
    BoxSizing, ComputedStyle, ContentAlign, Display, FlexBasis, FlexDirection, FlexWrap, ItemAlign,
    LengthPercentage, LengthPercentageAuto,
};
use taffy::{
    AlignContent, AlignItems, AvailableSpace, Dimension, LayoutOutput, Rect as Sides, Size,
    TaffyTree, compute_leaf_layout,
};

use super::table::Sizes;
use super::{CELL_WIDTH, Flow, TextStyle, resolve};
use crate::boxes::BoxId;

/// How deeply flex containers may nest before the ones inside are laid
/// out as plain blocks. Each level of flex layout takes much more stack
/// than a block (our layout calls `taffy`, which calls back to measure the
/// items, which may be flex containers...), so a page nesting hundreds
/// could run out of it. Real pages nest a handful.
const MAX_FLEX_DEPTH: usize = 32;

impl Flow<'_> {
    /// Whether box `id` is laid out as a flex container.
    pub(super) fn is_flex(&self, id: BoxId) -> bool {
        let layout_box = self.tree.get(id);
        layout_box.style.display == Display::Flex && !layout_box.children.is_empty()
    }

    /// Lays out the items of flex container `id`, whose content box starts
    /// at `x` and `y` and is `width` pixels wide, and returns the height
    /// they take.
    pub(super) fn flex(
        &mut self,
        id: BoxId,
        x: f32,
        width: f32,
        y: f32,
        text: TextStyle,
        link: Option<usize>,
    ) -> f32 {
        if self.flex_depth >= MAX_FLEX_DEPTH {
            return self.block_children(id, x, width, y, text, link);
        }
        self.flex_depth += 1;
        let height = self.flex_items(id, x, width, y, text, link);
        self.flex_depth -= 1;
        height
    }

    /// Lays out the items of flex container `id`, as [`Flow::flex`] says.
    fn flex_items(
        &mut self,
        id: BoxId,
        x: f32,
        width: f32,
        y: f32,
        text: TextStyle,
        link: Option<usize>,
    ) -> f32 {
        let tree = self.tree;
        let container = tree.get(id);
        // Items go in `order`, and in document order where that is the
        // same (a stable sort keeps it).
        let mut items = container.children.clone();
        items.sort_by_key(|&item| tree.get(item).style.flex.order);
        for &item in &items {
            self.independent[item.index()] = true;
        }

        let mut taffy: TaffyTree<BoxId> = TaffyTree::new();
        let nodes: Option<Vec<_>> = items
            .iter()
            .map(|&item| {
                taffy
                    .new_leaf_with_context(item_style(&tree.get(item).style), item)
                    .ok()
            })
            .collect();
        let root = nodes.and_then(|nodes| {
            let root = taffy
                .new_with_children(container_style(&container.style, width), &nodes)
                .ok()?;
            Some((root, nodes))
        });
        let Some((root, nodes)) = root else {
            // `taffy` only fails for nodes it doesn't know, which can't
            // happen here; but if it does, stack the items instead.
            return self.block_children(id, x, width, y, text, link);
        };

        // Text in an item is wrapped at the item's width, however narrow:
        // `taffy` has already made it as wide as its longest word, if it
        // could.
        let outer_min_columns = std::mem::replace(&mut self.min_columns, 1);
        let available = Size {
            width: AvailableSpace::Definite(width),
            height: AvailableSpace::MaxContent,
        };
        let computed =
            taffy.compute_layout_with_measure(root, available, |inputs, _node, context, style| {
                match context {
                    Some(item) => {
                        let item = *item;
                        compute_leaf_layout(
                            inputs,
                            style,
                            |_, _| 0.0,
                            |known, available| self.measure(item, known, available),
                        )
                    }
                    None => LayoutOutput::HIDDEN,
                }
            });
        let height = match computed {
            Ok(()) => {
                for (&item, &node) in items.iter().zip(&nodes) {
                    if let Ok(placed) = taffy.layout(node) {
                        let (location, size) = (placed.location, placed.size);
                        self.flex_item(
                            item,
                            x + location.x,
                            y + location.y,
                            size,
                            width,
                            text,
                            link,
                        );
                    }
                }
                taffy.layout(root).map_or(0.0, |placed| placed.size.height)
            }
            Err(_) => self.block_children(id, x, width, y, text, link),
        };
        self.min_columns = outer_min_columns;
        height
    }

    /// Lays out flex item `id` with its border box at `x` and `y` and as
    /// big as `size`, in a container `containing` pixels wide.
    #[allow(clippy::too_many_arguments)]
    fn flex_item(
        &mut self,
        id: BoxId,
        x: f32,
        y: f32,
        size: Size<f32>,
        containing: f32,
        text: TextStyle,
        link: Option<usize>,
    ) {
        // The width `taffy` chose, as if set on the item. Its padding is
        // fixed first, as percentages are of the container's width, not
        // the item's.
        let mut style = self.tree.get(id).style;
        style.padding = style
            .padding
            .map(|padding| LengthPercentage::Px(resolve(padding, containing)));
        style.width = LengthPercentageAuto::Px(size.width);
        style.box_sizing = BoxSizing::BorderBox;
        style.margin = [LengthPercentageAuto::Px(0.0); 4];
        style.max_width = None;
        style.min_width = LengthPercentage::Px(0.0);
        let height = self.block_styled(id, style, x, size.width, y, text, link);
        // An item stretched taller than its content (to match the others
        // in its row, say) has its background drawn all the way down.
        if size.height > height
            && let Some(rect) = &mut self.rects[id.index()]
        {
            rect.height = size.height;
        }
    }

    /// The size of flex item `id`'s content box, for `taffy`: its width is
    /// `known` or fits in `available`, and its height is that of its
    /// content at that width.
    fn measure(
        &mut self,
        id: BoxId,
        known: Size<Option<f32>>,
        available: Size<AvailableSpace>,
    ) -> Size<f32> {
        let sizes = self.content_sizes(id);
        let min = sizes.min as f32 * CELL_WIDTH;
        let max = sizes.max as f32 * CELL_WIDTH;
        let width = match (known.width, available.width) {
            // A known width is the border box's; the room available is
            // the content box's.
            (Some(_), AvailableSpace::Definite(room)) => room.max(0.0),
            (_, AvailableSpace::MinContent) => min,
            (_, AvailableSpace::MaxContent) => max,
            // As wide as its content, within the room, but never narrower
            // than its longest word.
            (_, AvailableSpace::Definite(room)) => room.min(max).max(min),
        };
        let height = match known.height {
            Some(height) => height,
            None => self.content_height(id, width),
        };
        Size { width, height }
    }

    /// How tall box `id`'s content is when laid out `width` pixels wide,
    /// found by laying it out and then undoing that.
    fn content_height(&mut self, id: BoxId, width: f32) -> f32 {
        let key = (id.index(), width.to_bits());
        if let Some(&height) = self.heights.get(&key) {
            return height;
        }
        let (lines, borders) = (self.lines.len(), self.borders.len());
        let markers = std::mem::take(&mut self.markers);
        let height = self.content(id, 0.0, width, 0.0, TextStyle::default(), None);
        self.lines.truncate(lines);
        self.borders.truncate(borders);
        self.markers = markers;
        self.heights.insert(key, height);
        height
    }

    /// The narrowest and widest flex container `id`'s content can be: for a
    /// row, its items side by side (or, if they wrap, its widest item at
    /// the narrowest); for a column, its widest item.
    pub(super) fn flex_sizes(&mut self, id: BoxId) -> Sizes {
        let layout_box = self.tree.get(id);
        let flex = layout_box.style.flex;
        let mut sizes = Sizes::default();
        let row = matches!(
            flex.direction,
            FlexDirection::Row | FlexDirection::RowReverse
        );
        let gap = match flex.column_gap {
            LengthPercentage::Px(px) => (px / CELL_WIDTH).ceil().max(0.0) as usize,
            LengthPercentage::Percent(_) => 0,
        };
        for (index, &item) in layout_box.children.iter().enumerate() {
            let item_sizes = self.outer_sizes(item);
            if row {
                let gap = if index == 0 { 0 } else { gap };
                sizes.max += item_sizes.max + gap;
                if flex.wrap == FlexWrap::NoWrap {
                    sizes.min += item_sizes.min + gap;
                } else {
                    sizes.min = sizes.min.max(item_sizes.min);
                }
            } else {
                sizes.min = sizes.min.max(item_sizes.min);
                sizes.max = sizes.max.max(item_sizes.max);
            }
        }
        sizes.max = sizes.max.max(sizes.min);
        sizes
    }
}

/// The `taffy` style for a flex container whose content box is `width`
/// pixels wide. Its own margins and padding are left out: we place its
/// content box, and `taffy` lays out what is inside.
fn container_style(style: &ComputedStyle, width: f32) -> taffy::Style {
    let flex = &style.flex;
    taffy::Style {
        display: taffy::Display::Flex,
        size: Size {
            width: Dimension::length(width),
            height: Dimension::auto(),
        },
        flex_direction: match flex.direction {
            FlexDirection::Row => taffy::FlexDirection::Row,
            FlexDirection::RowReverse => taffy::FlexDirection::RowReverse,
            FlexDirection::Column => taffy::FlexDirection::Column,
            FlexDirection::ColumnReverse => taffy::FlexDirection::ColumnReverse,
        },
        flex_wrap: match flex.wrap {
            FlexWrap::NoWrap => taffy::FlexWrap::NoWrap,
            FlexWrap::Wrap => taffy::FlexWrap::Wrap,
            FlexWrap::WrapReverse => taffy::FlexWrap::WrapReverse,
        },
        justify_content: content_align(flex.justify_content),
        align_content: content_align(flex.align_content),
        align_items: item_align(flex.align_items),
        gap: Size {
            width: length(flex.column_gap),
            height: length(flex.row_gap),
        },
        ..taffy::Style::default()
    }
}

/// The `taffy` style for a flex item.
fn item_style(style: &ComputedStyle) -> taffy::Style {
    let flex = &style.flex;
    let [top, right, bottom, left] = style.margin.map(length_auto);
    let [padding_top, padding_right, padding_bottom, padding_left] = style.padding.map(length);
    // A minimum width of 0 is how `auto` is parsed. For a flex item, `auto`
    // means it won't shrink narrower than its longest word; so does an
    // explicit 0 here, as text squeezed narrower would run into the next
    // item.
    // See https://www.w3.org/TR/css-flexbox-1/#min-size-auto
    let min_width = match style.min_width {
        LengthPercentage::Px(0.0) => taffy::LengthPercentageAuto::auto(),
        other => length(other).into(),
    };
    taffy::Style {
        margin: Sides {
            left,
            right,
            top,
            bottom,
        },
        padding: Sides {
            left: padding_left,
            right: padding_right,
            top: padding_top,
            bottom: padding_bottom,
        },
        size: Size {
            width: length_auto(style.width).into(),
            height: Dimension::auto(),
        },
        min_size: Size {
            width: min_width,
            height: taffy::LengthPercentageAuto::auto(),
        },
        max_size: Size {
            width: style
                .max_width
                .map_or(taffy::LengthPercentageAuto::auto(), |max| {
                    length(max).into()
                }),
            height: taffy::LengthPercentageAuto::auto(),
        },
        box_sizing: match style.box_sizing {
            BoxSizing::ContentBox => taffy::BoxSizing::ContentBox,
            BoxSizing::BorderBox => taffy::BoxSizing::BorderBox,
        },
        flex_grow: flex.grow,
        flex_shrink: flex.shrink,
        flex_basis: match flex.basis {
            FlexBasis::Auto | FlexBasis::Content => Dimension::auto(),
            FlexBasis::Length(basis) => taffy::LengthPercentageAuto::from(length(basis)).into(),
        },
        align_self: flex.align_self.map(item_align),
        ..taffy::Style::default()
    }
}

/// A length or percentage, for `taffy`.
fn length(value: LengthPercentage) -> taffy::LengthPercentage {
    match value {
        LengthPercentage::Px(px) => taffy::LengthPercentage::length(px),
        LengthPercentage::Percent(percent) => taffy::LengthPercentage::percent(percent / 100.0),
    }
}

/// A length, percentage or `auto`, for `taffy`.
fn length_auto(value: LengthPercentageAuto) -> taffy::LengthPercentageAuto {
    match value {
        LengthPercentageAuto::Auto => taffy::LengthPercentageAuto::auto(),
        LengthPercentageAuto::Px(px) => taffy::LengthPercentageAuto::length(px),
        LengthPercentageAuto::Percent(percent) => {
            taffy::LengthPercentageAuto::percent(percent / 100.0)
        }
    }
}

/// `justify-content` or `align-content`, for `taffy`.
fn content_align(value: ContentAlign) -> AlignContent {
    match value {
        ContentAlign::Normal => AlignContent::NORMAL,
        ContentAlign::Start => AlignContent::FLEX_START,
        ContentAlign::End => AlignContent::FLEX_END,
        ContentAlign::Center => AlignContent::CENTER,
        ContentAlign::Stretch => AlignContent::STRETCH,
        ContentAlign::SpaceBetween => AlignContent::SPACE_BETWEEN,
        ContentAlign::SpaceAround => AlignContent::SPACE_AROUND,
        ContentAlign::SpaceEvenly => AlignContent::SPACE_EVENLY,
    }
}

/// `align-items` or `align-self`, for `taffy`.
fn item_align(value: ItemAlign) -> AlignItems {
    match value {
        ItemAlign::Normal => AlignItems::NORMAL,
        ItemAlign::Stretch => AlignItems::STRETCH,
        ItemAlign::Start => AlignItems::FLEX_START,
        ItemAlign::End => AlignItems::FLEX_END,
        ItemAlign::Center => AlignItems::CENTER,
        ItemAlign::Baseline => AlignItems::BASELINE,
    }
}
