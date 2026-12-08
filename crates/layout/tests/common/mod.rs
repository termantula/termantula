//! Helpers for the layout tests: laying out a page, and reading what
//! went where.

// Each test file uses some of these, and the others would be warned about.
#![allow(dead_code)]

use std::collections::BTreeMap;

use dom::{Document, NodeId};
use style::{StyleSource, Stylesheet, Viewport, compute_styles, style_sources};
use termantula_layout::{BoxId, Images, PageLayout, Rect, layout_page, layout_page_with_images};

/// `html` laid out `width` pixels wide, with images as `images` says.
pub fn lay_out_with_images(html: &str, width: f32, images: &Images) -> (Document, PageLayout) {
    let document = Document::parse(html);
    let styles = compute_styles(&document, &sheets(&document), &Viewport::default());
    let layout = layout_page_with_images(&document, &styles, width, images);
    (document, layout)
}

/// The page's `<style>` sheets.
fn sheets(document: &Document) -> Vec<Stylesheet> {
    style_sources(document)
        .into_iter()
        .filter_map(|source| match source {
            StyleSource::Inline { css, media } => Some(Stylesheet::parse_for_media(&css, &media)),
            StyleSource::Link { .. } => None,
        })
        .collect()
}

/// `html` laid out `width` pixels wide.
pub fn lay_out(html: &str, width: f32) -> (Document, PageLayout) {
    let document = Document::parse(html);
    let sheets: Vec<Stylesheet> = style_sources(&document)
        .into_iter()
        .filter_map(|source| match source {
            StyleSource::Inline { css, media } => Some(Stylesheet::parse_for_media(&css, &media)),
            StyleSource::Link { .. } => None,
        })
        .collect();
    let styles = compute_styles(&document, &sheets, &Viewport::default());
    let layout = layout_page(&document, &styles, width);
    (document, layout)
}

/// The page as rows of text, `width` pixels wide: every line's runs put
/// in place, whichever box they are in.
pub fn screen(html: &str, width: f32) -> Vec<String> {
    screen_of(&lay_out(html, width).1)
}

/// `layout` as rows of text, as [`screen`] gives them.
pub fn screen_of(layout: &PageLayout) -> Vec<String> {
    let mut rows: BTreeMap<i64, Vec<char>> = BTreeMap::new();
    for line in &layout.lines {
        let row = rows.entry((line.rect.y / 16.0).round() as i64).or_default();
        for run in &line.runs {
            let start = (run.x / 8.0).round().max(0.0) as usize;
            for (column, ch) in (start..).zip(run.text.chars()) {
                if row.len() <= column {
                    row.resize(column + 1, ' ');
                }
                row[column] = ch;
            }
        }
    }
    let last = rows.keys().last().copied().unwrap_or(0);
    (0..=last)
        .map(|row| {
            rows.get(&row)
                .map(|chars| chars.iter().collect::<String>().trim_end().to_string())
                .unwrap_or_default()
        })
        .collect()
}

/// The rectangle of the element with this `id` attribute.
pub fn rect(html: &str, width: f32, id: &str) -> Rect {
    let (document, layout) = lay_out(html, width);
    rect_in(&document, &layout, id)
}

/// The rectangle of the element with this `id` attribute in `layout`, of
/// `document`.
pub fn rect_in(document: &Document, layout: &PageLayout, id: &str) -> Rect {
    let node = find(document, id);
    let mut stack: Vec<BoxId> = layout.tree.root().into_iter().collect();
    while let Some(box_id) = stack.pop() {
        if layout.tree.get(box_id).node == Some(node) {
            return layout
                .rect(box_id)
                .unwrap_or_else(|| panic!("#{id} was not placed"));
        }
        let layout_box = layout.tree.get(box_id);
        stack.extend(layout_box.children.iter().copied());
        stack.extend(
            layout_box
                .positioned
                .iter()
                .map(|&(_, positioned)| positioned),
        );
    }
    panic!("no box for #{id}")
}

fn find(document: &Document, wanted: &str) -> NodeId {
    let mut stack = vec![document.root()];
    while let Some(id) = stack.pop() {
        let node = document.node(id);
        if node
            .as_element()
            .is_some_and(|element| element.attribute("id") == Some(wanted))
        {
            return id;
        }
        stack.extend(node.children().iter().rev());
    }
    panic!("no element #{wanted}");
}
