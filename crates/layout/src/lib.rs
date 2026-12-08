//! Layout for Termantula: turns the document tree from the `dom` crate, with
//! the computed styles from the `style` crate, into lines of styled text.
//!
//! For now the page is shown by a text renderer ([`render_text`]):
//! block-level elements start new lines and text is word-wrapped to a width
//! in columns. Its replacement is being built: [`build_box_tree`] makes the
//! CSS box tree, which will be laid out in CSS pixels.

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
