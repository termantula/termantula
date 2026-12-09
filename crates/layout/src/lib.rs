//! Layout for Termantula: turns the document tree from the `dom` crate, with
//! the computed styles from the `style` crate, into positioned boxes and
//! lines of styled text.
//!
//! [`build_box_tree`] makes the CSS box tree, and [`layout`] places it, in
//! CSS pixels ([`layout_page`] does both). The `paint` crate snaps the
//! result to character cells.

mod boxes;
mod flow;
mod images;
mod text_style;
mod wrap;

pub use boxes::{
    BoxId, BoxKind, BoxTree, LayoutBox, Target, build_box_tree, build_box_tree_with_images,
};
pub use flow::{
    BorderLine, CELL_WIDTH, LINE_HEIGHT, LineBox, PageLayout, Rect, TextRun, layout, layout_page,
    layout_page_with_images,
};
pub use images::{ImageBox, Images, Readable, ScreenColors};
pub use text_style::TextStyle;
pub use wrap::{display_width, wrap};

/// A colour, as used in [`TextStyle`].
pub use style::Rgba;
