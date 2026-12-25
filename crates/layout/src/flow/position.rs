//! Positioned boxes: `position: relative` (and `sticky`), which moves a
//! box after the normal flow has placed it, and `absolute` and `fixed`,
//! which take a box out of the normal flow and place it in its containing
//! block.
//!
//! An absolutely positioned box is laid out once its containing block
//! has been, as it may be placed from the block's bottom or right. Until
//! then it waits in [`Flow::absolute`], with where it would have been in
//! the normal flow (its "static position"), for when it gives no `top` or
//! `left`.
//! See <https://www.w3.org/TR/css-position-3/>

use style::{BoxSizing, ComputedStyle, LengthPercentage, LengthPercentageAuto, Position};

use super::{CELL_WIDTH, Flow, Rect, TextStyle, resolve, resolve_auto};
use crate::boxes::BoxId;

/// An absolutely positioned box waiting for its containing block.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pending {
    /// The box.
    id: BoxId,
    /// Where its margin box would have started in the normal flow.
    x: f32,
    y: f32,
    /// The text style and link it is inside.
    text: TextStyle,
    link: Option<usize>,
    /// Whether it is `position: fixed`, which only the page contains.
    fixed: bool,
}

/// Where a block box's content went, and what it is inside: for the
/// positioned boxes in it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Placed {
    /// The left edge of its content box.
    pub(super) x: f32,
    /// The top edge of its content box.
    pub(super) y: f32,
    /// Its text style.
    pub(super) text: TextStyle,
    /// The link it is in, if any.
    pub(super) link: Option<usize>,
}

/// How much had been laid out when a box's layout started, so what it
/// added can be found (to move it).
#[derive(Debug, Clone, Copy)]
pub(super) struct Starts {
    /// The number of lines.
    pub(super) lines: usize,
    /// The number of border lines.
    pub(super) borders: usize,
    /// The number of waiting positioned boxes.
    pub(super) absolute: usize,
}

impl Flow<'_> {
    /// Deals with the positioning around block box `id`, just laid out at
    /// `rect` in `style`, with its content where `content` says: queues its
    /// absolutely positioned boxes, lays out those waiting for it if it is
    /// their containing block, and moves it if it is `relative`.
    pub(super) fn positioned(
        &mut self,
        id: BoxId,
        style: &ComputedStyle,
        rect: Rect,
        content: Placed,
        starts: Starts,
    ) {
        let tree = self.tree;
        for &(after, positioned) in &tree.get(id).positioned {
            // Where it would have been: after the box before it (on the
            // same line, if that is inline), or else at the top.
            let y = after
                .and_then(|after| {
                    let after_rect = self.rects[after.index()]?;
                    Some(if tree.get(after).kind.is_block_level() {
                        after_rect.y + after_rect.height
                    } else {
                        after_rect.y
                    })
                })
                .unwrap_or(content.y);
            self.absolute.push(Pending {
                id: positioned,
                x: content.x,
                y,
                text: content.text,
                link: content.link,
                fixed: tree.get(positioned).style.position == Position::Fixed,
            });
        }

        // A positioned box contains the absolutely positioned boxes in it,
        // and the page (the root's box) contains all the rest.
        let is_root = tree.root() == Some(id);
        let contains = !matches!(style.position, Position::Static | Position::Sticky);
        if is_root {
            // The page, from its very top (above the root's margin).
            let page = Rect {
                x: 0.0,
                y: 0.0,
                width: self.page_width,
                height: rect.y + rect.height,
            };
            self.place_absolute(starts.absolute, page, true);
        } else if contains {
            self.place_absolute(starts.absolute, rect, false);
        }

        // A sticky box stays where the normal flow puts it, except that it
        // keeps `top` pixels from the top of the screen as the page
        // scrolls. Before it does, that only moves a box near the top of
        // the page down to `top`.
        // See https://www.w3.org/TR/css-position-3/#stickypos-insets
        if style.position == Position::Sticky
            && let Some(top) = known_height(style.inset[0])
            && rect.y < top
        {
            self.shift(id, starts, 0.0, top - rect.y);
        }

        if style.position == Position::Relative {
            // `left` wins over `right`, and `top` over `bottom`. A
            // percentage of the height is of a height we don't know.
            let [top, right, bottom, left] = style.inset;
            let dx = resolve_auto(left, rect.width)
                .or_else(|| resolve_auto(right, rect.width).map(|right| -right))
                .unwrap_or(0.0);
            let dy = known_height(top)
                .or_else(|| known_height(bottom).map(|bottom| -bottom))
                .unwrap_or(0.0);
            if dx != 0.0 || dy != 0.0 {
                self.shift(id, starts, dx, dy);
            }
        }
    }

    /// Lays out the boxes waiting in [`Flow::absolute`] from `start` on,
    /// in a containing block whose padding box is `block`: all of them for
    /// the page, and all but the fixed ones otherwise.
    fn place_absolute(&mut self, start: usize, block: Rect, is_page: bool) {
        if self.absolute.len() <= start {
            return;
        }
        let waiting = self.absolute.split_off(start);
        let mut fixed = Vec::new();
        for pending in waiting {
            if pending.fixed && !is_page {
                fixed.push(pending);
            } else {
                self.absolute_box(pending, block);
            }
        }
        // The fixed ones wait for the page.
        self.absolute.extend(fixed);
    }

    /// Lays out absolutely positioned box `pending.id` in a containing
    /// block whose padding box is `block`.
    /// See <https://www.w3.org/TR/CSS2/visudet.html#abs-non-replaced-width>
    fn absolute_box(&mut self, pending: Pending, block: Rect) {
        let id = pending.id;
        let mut style = self.tree.get(id).style.clone();
        let [top, right, bottom, left] = style.inset;
        let (left, right) = (
            resolve_auto(left, block.width),
            resolve_auto(right, block.width),
        );
        let (top, bottom) = (
            resolve_auto(top, block.height),
            resolve_auto(bottom, block.height),
        );
        let margins = style
            .margin
            .map(|margin| resolve_auto(margin, block.width).unwrap_or(0.0));
        let [margin_top, margin_right, margin_bottom, margin_left] = margins;
        let padding = style
            .padding
            .map(|padding| resolve(padding, block.width).max(0.0));
        let horizontal = margin_left + margin_right;

        // The border box's width: as set; or between `left` and `right`;
        // or as wide as its content, in the room there is.
        let width = match resolve_auto(style.width, block.width) {
            Some(width) => match style.box_sizing {
                BoxSizing::ContentBox => width + padding[1] + padding[3],
                BoxSizing::BorderBox => width,
            },
            None => match (left, right) {
                (Some(left), Some(right)) => block.width - left - right - horizontal,
                _ => {
                    let room = match (left, right) {
                        (Some(offset), None) | (None, Some(offset)) => block.width - offset,
                        _ => block.x + block.width - pending.x,
                    };
                    let sizes = self.outer_sizes(id);
                    let narrowest = sizes.min as f32 * CELL_WIDTH;
                    let widest = sizes.max as f32 * CELL_WIDTH;
                    widest.min(room).max(narrowest) - horizontal
                }
            },
        }
        .max(0.0);

        // Where its margin box goes.
        let x = match (left, right) {
            (Some(left), _) => block.x + left,
            (None, Some(right)) => block.x + block.width - right - width - horizontal,
            (None, None) => pending.x,
        };
        let y = top.map_or(pending.y, |top| block.y + top) + margin_top;

        style.padding = padding.map(LengthPercentage::Px);
        let style = sized(style, width, margin_left, margin_right);
        // Its margins don't collapse with its children's.
        self.independent[id.index()] = true;

        let starts = Starts {
            lines: self.lines.len(),
            borders: self.borders.len(),
            absolute: self.absolute.len(),
        };
        let containing = width + horizontal;
        let height = self.block_styled(id, &style, x, containing, y, pending.text, pending.link);
        // Placed from the bottom: moved up once its height is known.
        if top.is_none()
            && let Some(bottom) = bottom
        {
            let to = block.y + block.height - bottom - margin_bottom - height;
            self.shift(id, starts, 0.0, to - y);
        }
    }

    /// Moves box `id` and everything in it by `dx` and `dy`: the lines and
    /// border lines laid out since `starts`, and the rectangles of the box
    /// and the boxes in it.
    pub(super) fn shift(&mut self, id: BoxId, starts: Starts, dx: f32, dy: f32) {
        for line in &mut self.lines[starts.lines..] {
            line.rect.x += dx;
            line.rect.y += dy;
            for run in &mut line.runs {
                run.x += dx;
            }
        }
        for border in &mut self.borders[starts.borders..] {
            border.x += dx;
            border.y += dy;
        }
        // Where the positioned boxes in it, still waiting, would have been.
        for pending in self.absolute.iter_mut().skip(starts.absolute) {
            pending.x += dx;
            pending.y += dy;
        }
        let tree = self.tree;
        let mut stack = vec![id];
        while let Some(box_id) = stack.pop() {
            if let Some(rect) = &mut self.rects[box_id.index()] {
                rect.x += dx;
                rect.y += dy;
            }
            let layout_box = tree.get(box_id);
            stack.extend(&layout_box.children);
            stack.extend(
                layout_box
                    .positioned
                    .iter()
                    .map(|&(_, positioned)| positioned),
            );
        }
    }
}

/// `style` with its border box `width` pixels wide and its margins set:
/// `margin_left` and `margin_right`, and none above or below (the caller
/// places the box below its top margin). Its padding must be in pixels.
pub(super) fn sized(
    mut style: ComputedStyle,
    width: f32,
    margin_left: f32,
    margin_right: f32,
) -> ComputedStyle {
    style.margin = [
        LengthPercentageAuto::Px(0.0),
        LengthPercentageAuto::Px(margin_right),
        LengthPercentageAuto::Px(0.0),
        LengthPercentageAuto::Px(margin_left),
    ];
    style.width = LengthPercentageAuto::Px(width);
    style.box_sizing = BoxSizing::BorderBox;
    style.max_width = None;
    style.min_width = LengthPercentage::Px(0.0);
    style
}

/// A `top` or `bottom` offset of a relatively positioned box, if it has
/// one we can use: percentages are of the containing block's height,
/// which is never set.
fn known_height(value: LengthPercentageAuto) -> Option<f32> {
    match value {
        LengthPercentageAuto::Px(px) => Some(px),
        LengthPercentageAuto::Auto
        | LengthPercentageAuto::Percent(_)
        | LengthPercentageAuto::Calc { .. }
        | LengthPercentageAuto::Clamp { .. } => None,
    }
}
