//! Layout for Termantula: turns the document tree from `termantula_dom` into
//! lines of text.
//!
//! For milestone 1 this is a simple text renderer ([`render_text`]): block
//! elements start new lines and text is word-wrapped to a width in columns.
//! Milestone 2 replaces it with a real box tree laid out in CSS pixels.

mod text;
mod wrap;

pub use text::{Link, TextPage, render_text};
pub use wrap::{display_width, wrap};
