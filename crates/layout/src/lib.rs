//! Layout for Termantula: turns the document tree from the `dom` crate, with
//! the computed styles from the `style` crate, into lines of text.
//!
//! For now this is a text renderer ([`render_text`]): block-level elements
//! start new lines and text is word-wrapped to a width in columns. Later in
//! milestone 2 it gets a real box tree laid out in CSS pixels.

mod text;
mod wrap;

pub use text::{Link, TextPage, document_base_url, render_text};
pub use wrap::{display_width, wrap};
