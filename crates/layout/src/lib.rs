//! Layout for Termantula: turns the document tree from the `dom` crate, with
//! the computed styles from the `style` crate, into positioned boxes and
//! lines of styled text.
//!
//! [`build_box_tree`] makes the CSS box tree, and [`layout`] places it, in
//! CSS pixels ([`layout_page`] does both). The `paint` crate snaps the
//! result to character cells. The old text renderer ([`render_text`]) is
//! no longer used, and is about to be removed.

mod boxes;
mod flow;
mod text;
mod wrap;

pub use boxes::{BoxId, BoxKind, BoxTree, LayoutBox, build_box_tree};
pub use flow::{CELL_WIDTH, LINE_HEIGHT, LineBox, PageLayout, Rect, TextRun, layout, layout_page};
pub use text::{Link, Span, StyledSpan, TextPage, TextStyle, document_base_url, render_text};
pub use wrap::{display_width, wrap};

/// A colour, as used in [`TextStyle`].
pub use style::Rgba;
