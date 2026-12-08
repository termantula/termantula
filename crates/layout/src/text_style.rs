//! The style of a stretch of text.

use style::Rgba;

/// How a stretch of text looks: the parts of its computed style that apply
/// to text.
///
/// Colours are the page's own. Making them readable on a particular screen
/// is up to whoever draws the text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextStyle {
    /// The text colour, or `None` for the default (such as the terminal's
    /// own text colour).
    pub color: Option<Rgba>,
    /// The background behind the text, from an inline element such as
    /// `<code>` or `<mark>`, or `None`. Backgrounds of blocks are drawn as
    /// boxes, not with the text.
    pub background: Option<Rgba>,
    /// A font weight of 600 or more.
    pub bold: bool,
    /// Italic (or oblique).
    pub italic: bool,
    /// Underlined, by this element or an ancestor.
    pub underline: bool,
    /// Struck through, by this element or an ancestor.
    pub line_through: bool,
}
