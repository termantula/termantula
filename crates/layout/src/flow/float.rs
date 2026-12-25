//! Floats: boxes moved to the left or right of their container, with the
//! lines of text after them wrapping around them, and `clear`, which moves
//! a box down below them.
//!
//! The floats placed so far are kept in [`Flow::floats`], in page
//! coordinates, for as long as the block formatting context they are in
//! is being laid out: the boxes that lay out their content on their own
//! (table cells, flex items, floats themselves...) start a new list, and
//! grow to hold the floats in them.
//!
//! A float wider than half its container is laid out as a block instead,
//! in the normal flow: beside it, the text would be squeezed into a few
//! columns, as browsers' text is on a phone's screen.
//! See <https://www.w3.org/TR/CSS2/visuren.html#floats>

use style::{BoxSizing, Clear, ComputedStyle, Display, Float, LengthPercentage};

use super::{
    CELL_WIDTH, Flow, InlineFloat, LINE_HEIGHT, Starts, columns_in, resolve, resolve_auto,
};
use crate::boxes::{BoxId, BoxKind};
use crate::wrap::LineRoom;

/// How many times a box may be moved down past floats, looking for room.
const MAX_TRIES: usize = 1000;

/// Where a float is: its margin box, in CSS pixels on the page.
#[derive(Debug, Clone, Copy)]
pub(super) struct FloatArea {
    /// Whether it floats left (or is a block, across the whole width).
    left: bool,
    /// Its left edge.
    x: f32,
    /// Its width.
    width: f32,
    /// Its top edge.
    top: f32,
    /// Its bottom edge.
    bottom: f32,
}

impl FloatArea {
    /// Whether it is beside any of the rows from `y` down, `height` pixels.
    fn is_beside(&self, y: f32, height: f32) -> bool {
        self.top < y + height && self.bottom > y
    }
}

/// The room for a line of text, beside the floats there.
#[derive(Debug, Clone, Copy)]
pub(super) struct Room {
    /// Its left edge.
    pub(super) x: f32,
    /// Its width.
    pub(super) width: f32,
    /// How many columns of text fit in it.
    pub(super) columns: usize,
    /// Whether floats make it narrower than its container.
    narrowed: bool,
}

impl Room {
    /// The room, for line wrapping.
    pub(super) fn line_room(self) -> LineRoom {
        LineRoom {
            columns: self.columns,
            narrowed: self.narrowed,
        }
    }
}

impl Flow<'_> {
    /// The left and right edges of the room between the floats beside the
    /// rows from `y` down, `height` pixels, in a container from `x`,
    /// `width` pixels wide. For text (`for_text`), the edges of floats are
    /// rounded out to whole cells, so it doesn't touch them; floats fit
    /// beside each other exactly.
    fn free_between(&self, x: f32, width: f32, y: f32, height: f32, for_text: bool) -> (f32, f32) {
        let (mut left, mut right) = (x, x + width);
        for float in self
            .floats
            .iter()
            .filter(|float| float.is_beside(y, height))
        {
            let snap = |edge: f32, round: fn(f32) -> f32| {
                if for_text {
                    round(edge / CELL_WIDTH) * CELL_WIDTH
                } else {
                    edge
                }
            };
            if float.left {
                left = left.max(snap(float.x + float.width, f32::ceil));
            } else {
                right = right.min(snap(float.x, f32::floor));
            }
        }
        (left, right.max(left))
    }

    /// The room for a line of text at `y`, in a container from `x`,
    /// `width` pixels wide.
    pub(super) fn room(&self, x: f32, width: f32, y: f32) -> Room {
        let (left, right) = self.free_between(x, width, y, LINE_HEIGHT, true);
        let narrowed = left > x || right < x + width;
        let columns = columns_in(right - left);
        // Text is never squeezed narrower than `min_columns`: beside the
        // floats, the line is left empty instead.
        let columns = if !narrowed {
            columns.max(self.min_columns)
        } else if columns < self.min_columns {
            0
        } else {
            columns
        };
        Room {
            x: left,
            width: right - left,
            columns,
            narrowed,
        }
    }

    /// The top of the first row below the floats that `clear` says to go
    /// below, if there are any.
    pub(super) fn clearance(&self, clear: Clear) -> Option<f32> {
        self.floats
            .iter()
            .filter(|float| clear.clears(float.left))
            .map(|float| float.bottom)
            .reduce(f32::max)
    }

    /// The bottom of the first float beside the rows from `y` down,
    /// `height` pixels, that ends below `y`: where to look next for room.
    fn next_bottom(&self, y: f32, height: f32) -> Option<f32> {
        self.floats
            .iter()
            .filter(|float| float.is_beside(y, height) && float.bottom > y)
            .map(|float| float.bottom)
            .reduce(f32::min)
    }

    /// Whether box `id`, in `style`, lays out its content on its own (it
    /// is a "block formatting context root"): the floats in it stay in it,
    /// and it grows to hold them.
    /// See <https://www.w3.org/TR/CSS2/visuren.html#block-formatting>
    pub(super) fn is_formatting_root(&self, id: BoxId, style: &ComputedStyle) -> bool {
        self.tree.root() == Some(id)
            || self.tree.get(id).kind == BoxKind::Float
            || self.independent[id.index()]
            || style.position.is_out_of_flow()
            || style
                .overflow
                .iter()
                .any(|overflow| overflow.is_scroll_container())
            || matches!(
                style.display,
                Display::FlowRoot
                    | Display::Table
                    | Display::InlineTable
                    | Display::TableCell
                    | Display::TableCaption
                    | Display::Flex
                    | Display::InlineFlex
                    | Display::Grid
                    | Display::InlineGrid
            )
    }

    /// Starts a new block formatting context: the floats laid out from
    /// now on are kept apart from those before, which are returned, to be
    /// given back to [`Flow::end_context`].
    ///
    /// (Two calls around the layout, rather than one taking the layout as
    /// a closure: nested boxes call these for every level, and fewer
    /// function calls per level leave room on the stack for more levels.)
    pub(super) fn start_context(&mut self) -> Vec<FloatArea> {
        std::mem::take(&mut self.floats)
    }

    /// Ends the block formatting context started by
    /// [`Flow::start_context`], which returned `outer`, whose content
    /// starts at `top` and is `height` pixels high. Returns its height,
    /// made tall enough to hold the floats in it.
    pub(super) fn end_context(&mut self, outer: Vec<FloatArea>, top: f32, height: f32) -> f32 {
        let inner = std::mem::replace(&mut self.floats, outer);
        inner
            .iter()
            .map(|float| float.bottom - top)
            .fold(height, f32::max)
    }

    /// Where block-level box `id` goes, in a container from `x`, `width`
    /// pixels wide, with its top at `y`: its container's left edge and
    /// width, and its top. Most boxes go there, under any floats (their
    /// lines of text wrap around them). A box that lays out its content on
    /// its own, or a rule, can't go under a float: it is narrowed to the
    /// room beside the floats, or if that is too narrow for it, moved down
    /// below them.
    pub(super) fn beside_floats(
        &mut self,
        id: BoxId,
        x: f32,
        width: f32,
        y: f32,
    ) -> (f32, f32, f32) {
        if self.floats.is_empty() {
            return (x, width, y);
        }
        let layout_box = self.tree.get(id);
        let needed = if layout_box.kind == BoxKind::Rule {
            CELL_WIDTH
        } else if self.is_formatting_root(id, &layout_box.style) {
            self.outer_sizes(id).min as f32 * CELL_WIDTH
        } else {
            return (x, width, y);
        };
        let mut y = y;
        for _ in 0..MAX_TRIES {
            let (left, right) = self.free_between(x, width, y, LINE_HEIGHT, true);
            let free = left <= x && right >= x + width;
            if free || right - left >= needed {
                return (left, right - left, y);
            }
            match self.next_bottom(y, LINE_HEIGHT) {
                Some(bottom) => y = bottom,
                None => break,
            }
        }
        (x, width, y)
    }

    /// The width float `id` takes, margins included, in a container
    /// `width` pixels wide: as set, or as wide as its content, in the room
    /// there is.
    /// See <https://www.w3.org/TR/CSS2/visudet.html#float-width>
    pub(super) fn float_width(&mut self, id: BoxId, width: f32) -> f32 {
        // (The tree, not `self`, holds the style: `outer_sizes` borrows
        // `self` mutably.)
        let tree = self.tree;
        let style = &tree.get(id).style;
        let margin = |side: usize| resolve_auto(style.margin[side], width).unwrap_or(0.0);
        let padding = |side: usize| resolve(style.padding[side], width).max(0.0);
        let horizontal = margin(1) + margin(3);
        let border_width = match resolve_auto(style.width, width) {
            Some(set) => match style.box_sizing {
                BoxSizing::ContentBox => set + padding(1) + padding(3),
                BoxSizing::BorderBox => set,
            },
            None => {
                let sizes = self.outer_sizes(id);
                let narrowest = sizes.min as f32 * CELL_WIDTH;
                let widest = sizes.max as f32 * CELL_WIDTH;
                widest.min(width).max(narrowest) - horizontal
            }
        }
        .max(0.0);
        border_width + horizontal
    }

    /// Lays out `float`, which came in the line at `y` of a container from
    /// `x`, `width` pixels wide, on that line, if it fits in the line's
    /// `room` beside the `used` columns of its text, and makes `room` the
    /// room left beside it. Returns false, placing nothing, if it doesn't
    /// fit, or would not float (too wide, or clearing floats).
    pub(super) fn float_on_line(
        &mut self,
        float: InlineFloat,
        x: f32,
        width: f32,
        y: f32,
        room: &mut Room,
        used: usize,
    ) -> bool {
        let outer_width = self.float_width(float.id, width);
        let needed = super::columns_for(outer_width);
        if outer_width > width / 2.0
            || self.tree.get(float.id).style.clear != Clear::None
            || used + needed > room.columns
        {
            return false;
        }
        self.float(float, x, width, y);
        *room = self.room(x, width, y);
        true
    }

    /// Lays out `float`, which comes in a line at `y` of a container
    /// from `x`, `width` pixels wide, and notes where it went. If it is
    /// too wide to float, it is laid out as a block, and the bottom of its
    /// margin box is returned, as it takes room in the normal flow.
    /// See <https://www.w3.org/TR/CSS2/visuren.html#float-position>
    pub(super) fn float(&mut self, float: InlineFloat, x: f32, width: f32, y: f32) -> Option<f32> {
        let id = float.id;
        let mut style = self.tree.get(id).style.clone();
        let left = style.float != Float::Right;
        // Below the floats it clears, and not above those before it.
        let mut y = y;
        if let Some(clear) = self.clearance(style.clear) {
            y = y.max(clear);
        }
        if let Some(top) = self.floats.iter().map(|float| float.top).reduce(f32::max) {
            y = y.max(top);
        }

        let margins = style
            .margin
            .map(|margin| resolve_auto(margin, width).unwrap_or(0.0));
        let [margin_top, margin_right, margin_bottom, margin_left] = margins;
        let padding = style
            .padding
            .map(|padding| resolve(padding, width).max(0.0));
        let horizontal = margin_left + margin_right;
        let outer_width = self.float_width(id, width);
        let border_width = outer_width - horizontal;

        // The lines a float makes are its own, not the next line's: list
        // markers wait.
        let markers = std::mem::take(&mut self.markers);
        // Its margins don't collapse with its children's.
        self.independent[id.index()] = true;

        // Beside floats already there, with room for it: the floats make
        // a row (an RFC's label and value), and no text is squeezed.
        let (room_left, room_right) = self.free_between(x, width, y, 1.0, false);
        let beside_floats = room_left > x || room_right < x + width;
        let fits_beside = beside_floats && room_right - room_left >= outer_width - 0.01;
        if outer_width > width / 2.0 && !fits_beside {
            // Too wide: a block, below the floats before it, that the
            // lines after it go below too.
            if let Some(clear) = self.clearance(Clear::Both) {
                y = y.max(clear);
            }
            let height = self.block(id, x, width, y + margin_top, float.text, float.link);
            self.markers = markers;
            let bottom = y + margin_top + height + margin_bottom;
            self.floats.push(FloatArea {
                left: true,
                x,
                width,
                top: y,
                bottom,
            });
            return Some(bottom);
        }

        style.padding = padding.map(LengthPercentage::Px);
        let style = super::position::sized(style, border_width, margin_left, margin_right);
        // Laid out where it might go, then moved, once its height is known.
        let starts = Starts {
            lines: self.lines.len(),
            borders: self.borders.len(),
            absolute: self.absolute.len(),
        };
        let first_x = if left { x } else { x + width - outer_width };
        let first_y = y;
        let height = self.block_styled(
            id,
            &style,
            first_x,
            outer_width,
            first_y + margin_top,
            float.text,
            float.link,
        );
        self.markers = markers;
        let outer_height = margin_top + height + margin_bottom;

        // As high as it can go, then as far to its side as it can.
        let band = outer_height.max(1.0);
        let mut place = (first_x, y);
        for _ in 0..MAX_TRIES {
            let (room_left, room_right) = self.free_between(x, width, y, band, false);
            let free = room_left <= x && room_right >= x + width;
            // (Allowing for rounding: widths in percentages that add up to the
            // whole may come to a hair more.)
            if free || room_right - room_left >= outer_width - 0.01 {
                let to_x = if left {
                    room_left
                } else {
                    room_right - outer_width
                };
                place = (to_x, y);
                break;
            }
            match self.next_bottom(y, band) {
                Some(bottom) => y = bottom,
                None => {
                    place = (first_x, y);
                    break;
                }
            }
        }
        let (to_x, to_y) = place;
        if to_x != first_x || to_y != first_y {
            self.shift(id, starts, to_x - first_x, to_y - first_y);
        }
        self.floats.push(FloatArea {
            left,
            x: to_x,
            width: outer_width,
            top: to_y,
            bottom: to_y + outer_height,
        });
        None
    }
}
