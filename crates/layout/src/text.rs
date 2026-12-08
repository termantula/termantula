//! Renders a document as word-wrapped text, with the style of each part
//! of it (colours, bold, italic and lines).
//!
//! Which elements are hidden, which start a new line, which are list items
//! or table cells, and how spaces and line breaks are treated, all come from
//! each element's computed style (`display` and `white-space`). Blank lines
//! around paragraphs, indents and heading underlines are still decided by
//! tag name, until margins and padding are supported.

use std::collections::HashMap;
use std::fmt::Write;
use std::ops::Range;

use dom::{Document, Element, NodeData, NodeId};
use style::{ComputedStyle, Display, Rgba, Styles, WhiteSpace};
use url::Url;

use crate::wrap::{display_width, wrap_ranges};

/// How many columns a `<blockquote>` or `<dd>` is indented by.
const BLOCK_INDENT: usize = 4;
/// How many columns each level of list is indented by, before its markers.
const LIST_INDENT: usize = 2;
/// Text is never wrapped narrower than this, however deeply it is indented.
const MIN_TEXT_WIDTH: usize = 10;

/// A document rendered as lines of plain text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextPage {
    /// The lines of text, without trailing spaces or newlines.
    pub lines: Vec<String>,
    /// The page's links, in order. A link is shown in the text as `[n]`,
    /// where `n` is its position in this list plus one.
    pub links: Vec<Link>,
    /// The line each element `id` (and `<a name>`) is on, for links to a
    /// place in the page such as `#history`.
    pub anchors: HashMap<String, usize>,
    /// The stretches of text that are not in the default style, in order.
    /// They never overlap.
    pub styled: Vec<StyledSpan>,
}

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
    /// `<code>` or `<mark>`, or `None`. Backgrounds of blocks are not drawn
    /// yet.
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

/// A stretch of text in a [`TextStyle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StyledSpan {
    /// Where the text is.
    pub span: Span,
    /// How it looks.
    pub style: TextStyle,
}

/// A link (`<a href="...">`) on a [`TextPage`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// Where the link goes: an absolute URL if the `href` could be resolved
    /// against the page's address, otherwise the `href` exactly as written.
    pub url: String,
    /// Where the link's text (including its `[n]`) is on the page. Usually
    /// one span, but a link that wraps onto the next line has one per line.
    pub spans: Vec<Span>,
}

/// A stretch of one line of a [`TextPage`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// The line's index in [`TextPage::lines`].
    pub line: usize,
    /// The first column of the span, counting from 0. Columns are terminal
    /// cells, so a wide character takes two.
    pub start: usize,
    /// The column just after the span.
    pub end: usize,
}

impl TextPage {
    /// The page as one string, as printed by `termantula --dump`: the text,
    /// then a numbered list of the links' URLs.
    pub fn dump(&self) -> String {
        let mut out = String::new();
        for line in &self.lines {
            out.push_str(line);
            out.push('\n');
        }
        if !self.links.is_empty() {
            if !self.lines.is_empty() {
                out.push('\n');
            }
            out.push_str("References\n\n");
            let number_width = self.links.len().to_string().len();
            for (index, link) in self.links.iter().enumerate() {
                // Writing to a String cannot fail, so the result is ignored.
                let _ = writeln!(out, "  {:>number_width$}. {}", index + 1, link.url);
            }
        }
        out
    }

    /// The styled stretches of text, one per line, for debugging and
    /// snapshot tests: where each is (line and column, counting from 1), its
    /// text, and its style.
    pub fn dump_styles(&self) -> String {
        let mut out = String::new();
        for styled in &self.styled {
            let span = styled.span;
            let line = self.lines.get(span.line).map_or("", String::as_str);
            let text = columns_of(line, span.start, span.end);
            let _ = writeln!(
                out,
                "{}:{} {:?}  {}",
                span.line + 1,
                span.start + 1,
                text,
                describe(&styled.style)
            );
        }
        out
    }
}

/// The part of `line` from column `start` up to column `end`.
fn columns_of(line: &str, start: usize, end: usize) -> &str {
    let mut column = 0;
    let mut start_byte = line.len();
    let mut end_byte = line.len();
    for (byte, ch) in line.char_indices() {
        if column == start && start_byte == line.len() {
            start_byte = byte;
        }
        if column >= end {
            end_byte = byte;
            break;
        }
        column += display_width(ch.encode_utf8(&mut [0; 4]));
    }
    &line[start_byte.min(end_byte)..end_byte]
}

/// A text style as a short description, like `#3366cc underline`.
fn describe(style: &TextStyle) -> String {
    let hex = |color: Rgba| {
        let Rgba {
            red,
            green,
            blue,
            alpha,
        } = color;
        if alpha == 255 {
            format!("#{red:02x}{green:02x}{blue:02x}")
        } else {
            format!("#{red:02x}{green:02x}{blue:02x}{alpha:02x}")
        }
    };
    let mut parts = Vec::new();
    if let Some(color) = style.color {
        parts.push(hex(color));
    }
    if let Some(background) = style.background {
        parts.push(format!("on {}", hex(background)));
    }
    for (on, name) in [
        (style.bold, "bold"),
        (style.italic, "italic"),
        (style.underline, "underline"),
        (style.line_through, "line-through"),
    ] {
        if on {
            parts.push(name.to_string());
        }
    }
    parts.join(" ")
}

/// Renders `document` as text wrapped to `width` columns, using its computed
/// `styles`.
///
/// `base` is the address the page was loaded from; relative links are
/// resolved against it (or against the page's `<base href>`, if it has one).
pub fn render_text(document: &Document, styles: &Styles, base: &Url, width: usize) -> TextPage {
    let base = document_base_url(document, base);
    let mut renderer = Renderer::new(styles, base, width);
    renderer.walk_children(document, document.root());
    renderer.finish()
}

/// The URL that relative links are resolved against: the `href` of the
/// first `<base>` element, if there is one, otherwise `page_url`, the
/// address the page was loaded from.
/// See https://html.spec.whatwg.org/multipage/urls-and-fetching.html#document-base-url
pub fn document_base_url(document: &Document, page_url: &Url) -> Url {
    let mut stack = vec![document.root()];
    while let Some(id) = stack.pop() {
        let node = document.node(id);
        if let Some(element) = node.as_element()
            && element.is_html()
            && element.name() == "base"
            && let Some(href) = element.attribute("href")
            && let Ok(url) = page_url.join(href)
        {
            return url;
        }
        stack.extend(node.children().iter().rev());
    }
    page_url.clone()
}

/// The kind of list we are inside, and for numbered lists the next number.
enum List {
    Unordered,
    Ordered { next: i64 },
}

/// Walks the document and builds up the lines of text.
///
/// Text inside a block (a paragraph, say) is collected into `inline` as one
/// long string with whitespace collapsed. When the block ends, `inline` is
/// word-wrapped and becomes lines.
///
/// The `'a` is the lifetime of the borrowed `styles`: a `Renderer` cannot
/// outlive the styles it reads.
struct Renderer<'a> {
    styles: &'a Styles,
    base: Url,
    width: usize,
    lines: Vec<String>,
    links: Vec<Link>,
    /// Text collected for the current block, not yet wrapped.
    inline: String,
    /// Whether a space should go before the next piece of text. Runs of
    /// whitespace in HTML collapse into one space.
    pending_space: bool,
    /// The style of the whitespace that `pending_space` stands for.
    pending_space_style: TextStyle,
    /// How many columns the current block is indented by.
    indent: usize,
    /// A list marker (such as `* ` or `3. `) to put before the next line.
    marker: Option<String>,
    /// Whether there should be a blank line before the next line, for the
    /// space around paragraphs, headings and lists.
    blank_line_wanted: bool,
    /// The `white-space` of the element whose text we are reading. While a
    /// block's text is being turned into lines, its own `white-space`.
    white_space: WhiteSpace,
    /// The lists we are inside, innermost last.
    lists: Vec<List>,
    /// Links that have started but not ended yet: their index in `links`,
    /// and where in `inline` their text starts.
    open_links: Vec<(usize, usize)>,
    /// Links that ended in the current block: their index in `links`, and
    /// the part of `inline` that holds their text.
    link_ranges: Vec<(usize, Range<usize>)>,
    /// Element ids seen but not yet placed on a line, and where in `inline`
    /// the element started.
    pending_anchors: Vec<(String, usize)>,
    anchors: HashMap<String, usize>,
    /// The style of the text being read: that of the innermost element.
    text_style: TextStyle,
    /// Where each style starts in `inline`, in order. Never empty: the first
    /// is at 0.
    style_runs: Vec<(usize, TextStyle)>,
    styled: Vec<StyledSpan>,
}

impl<'a> Renderer<'a> {
    fn new(styles: &'a Styles, base: Url, width: usize) -> Renderer<'a> {
        Renderer {
            styles,
            base,
            width,
            lines: Vec::new(),
            links: Vec::new(),
            inline: String::new(),
            pending_space: false,
            pending_space_style: TextStyle::default(),
            indent: 0,
            marker: None,
            blank_line_wanted: false,
            white_space: WhiteSpace::Normal,
            lists: Vec::new(),
            open_links: Vec::new(),
            link_ranges: Vec::new(),
            pending_anchors: Vec::new(),
            anchors: HashMap::new(),
            text_style: TextStyle::default(),
            style_runs: vec![(0, TextStyle::default())],
            styled: Vec::new(),
        }
    }

    fn finish(mut self) -> TextPage {
        self.flush_inline();
        while self.lines.last().is_some_and(|line| line.is_empty()) {
            self.lines.pop();
        }
        // Ids at the very end of the page, with no text after them.
        let last_line = self.lines.len().saturating_sub(1);
        for (id, _) in std::mem::take(&mut self.pending_anchors) {
            self.anchors.entry(id).or_insert(last_line);
        }
        TextPage {
            lines: self.lines,
            links: self.links,
            anchors: self.anchors,
            styled: self.styled,
        }
    }

    fn walk_children(&mut self, document: &Document, id: NodeId) {
        for &child in document.node(id).children() {
            self.walk(document, child);
        }
    }

    fn walk(&mut self, document: &Document, id: NodeId) {
        match document.node(id).data() {
            NodeData::Text(text) => self.add_text(text),
            NodeData::Element(element) => self.element(document, id, element),
            // Comments and doctypes are not shown.
            _ => {}
        }
    }

    fn element(&mut self, document: &Document, id: NodeId, element: &Element) {
        let name = element.name();
        let style = self
            .styles
            .get(id)
            .copied()
            .unwrap_or(ComputedStyle::INITIAL);
        if style.display == Display::None {
            return;
        }
        if !element.is_html() {
            // SVG drawings are skipped. MathML is shown as its text.
            if name != "svg" {
                self.inline(document, id, element, &style);
            }
            return;
        }
        if not_rendered_yet(name) {
            return;
        }

        let text_style = text_style(&style, &self.text_style);
        let outer = std::mem::replace(&mut self.text_style, text_style);
        self.element_box(document, id, element, &style);
        self.text_style = outer;
    }

    /// Lays out a shown HTML element, depending on its `display`.
    fn element_box(
        &mut self,
        document: &Document,
        id: NodeId,
        element: &Element,
        style: &ComputedStyle,
    ) {
        let name = element.name();

        // Remember where elements with an id are, for `#id` links.
        // See https://html.spec.whatwg.org/multipage/browsing-the-web.html#find-a-potential-indicated-element
        let old_style_name = if name == "a" {
            element.attribute("name")
        } else {
            None
        };
        let anchor = element.attribute("id").or(old_style_name);
        if let Some(anchor) = anchor.filter(|anchor| !anchor.is_empty()) {
            self.pending_anchors
                .push((anchor.to_string(), self.inline.len()));
        }

        // Elements that are drawn specially, whatever their `display`.
        match name {
            "br" => return self.line_break(),
            "hr" => {
                self.start_block(true);
                let rule = "─".repeat(self.text_width());
                self.emit_line(&rule);
                self.end_block(true);
                return;
            }
            "img" => {
                if let Some(alt) = element.attribute("alt") {
                    self.add_text(alt);
                }
                return;
            }
            _ => {}
        }

        let style = *style;
        match style.display {
            // A `<summary>` is a list item only to show a disclosure
            // triangle, which we do not draw yet.
            Display::ListItem if name != "summary" => {
                self.list_item(document, id, element, &style);
            }
            Display::TableCell => {
                // Tables come in milestone 3. For now, cells in a row are
                // separated by spaces.
                self.collapsible_space();
                self.inline(document, id, element, &style);
                self.collapsible_space();
            }
            display if is_block_level(display) => match name {
                "ul" | "ol" | "menu" | "dir" => self.list(document, id, element, &style),
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    self.heading(document, id, element, &style);
                }
                "blockquote" => self.block(document, id, element, &style, true, BLOCK_INDENT),
                "dd" => self.block(document, id, element, &style, false, BLOCK_INDENT),
                _ => self.block(document, id, element, &style, has_margin(name), 0),
            },
            // Inline elements (span, b, em, code...) and the rest: their text
            // flows with the text around them.
            _ => self.inline(document, id, element, &style),
        }
    }

    /// Lays out an inline element: its contents join the current block.
    fn inline(
        &mut self,
        document: &Document,
        id: NodeId,
        element: &Element,
        style: &ComputedStyle,
    ) {
        let outer = std::mem::replace(&mut self.white_space, style.white_space);
        self.contents(document, id, element);
        self.white_space = outer;
    }

    /// Lays out a block element: it starts on a new line, with a blank line
    /// around it if `margin` is set, and its lines are indented by `indent`
    /// more columns.
    fn block(
        &mut self,
        document: &Document,
        id: NodeId,
        element: &Element,
        style: &ComputedStyle,
        margin: bool,
        indent: usize,
    ) {
        // The text before the block is laid out with the outer
        // `white-space`, and the block's own text with its own.
        self.start_block(margin);
        self.indent += indent;
        let outer = std::mem::replace(&mut self.white_space, style.white_space);
        self.contents(document, id, element);
        self.flush_inline();
        self.white_space = outer;
        self.indent -= indent;
        self.end_block(margin);
    }

    /// Walks an element's children. Links (`<a href>`) show their number
    /// first, and a closed `<details>` shows only its `<summary>`.
    fn contents(&mut self, document: &Document, id: NodeId, element: &Element) {
        let link = match element.name() {
            "a" => element.attribute("href").map(|href| self.add_link(href)),
            _ => None,
        };

        // See https://html.spec.whatwg.org/multipage/interactive-elements.html#the-details-element
        if element.name() == "details" && element.attribute("open").is_none() {
            for &child in document.node(id).children() {
                let is_summary = document
                    .node(child)
                    .as_element()
                    .is_some_and(|child| child.name() == "summary");
                if is_summary {
                    self.walk(document, child);
                }
            }
        } else {
            self.walk_children(document, id);
        }

        if let Some(link) = link {
            self.end_link(link);
        }
    }

    /// Adds the text of a text node to the current block, following the
    /// current `white-space`.
    /// See https://www.w3.org/TR/css-text-3/#white-space-phase-1
    fn add_text(&mut self, text: &str) {
        let keep_spaces = keeps_spaces(self.white_space);
        let keep_newlines = keep_spaces || self.white_space == WhiteSpace::PreLine;
        for ch in text.chars() {
            if keep_spaces {
                match ch {
                    '\n' => self.inline.push(ch),
                    // Drop control characters (including \r), so a page
                    // cannot send escape sequences to the terminal.
                    _ if ch.is_control() && ch != '\t' => {}
                    _ => {
                        self.mark_style();
                        self.inline.push(ch);
                    }
                }
                continue;
            }
            if ch == '\n' && keep_newlines {
                // `pre-line`: the line break stays, and spaces around it go.
                self.pending_space = false;
                self.inline.push('\n');
                continue;
            }

            // Collapse runs of HTML whitespace into one space.
            // See https://html.spec.whatwg.org/multipage/infrastructure.html#space-characters
            if matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{c}') {
                self.collapsible_space();
                continue;
            }
            if ch.is_control() {
                continue;
            }
            // No space at the start of a block or of a line. The space
            // keeps the style of the text it was in.
            if self.pending_space && !self.inline.is_empty() && !self.inline.ends_with('\n') {
                self.mark_style_as(self.pending_space_style);
                self.inline.push(' ');
            }
            self.pending_space = false;
            self.mark_style();
            self.inline.push(ch);
        }
    }

    /// Notes some whitespace that collapses: one space will go before the
    /// next text, unless it starts a line. The first whitespace in a run is
    /// the one kept, with its style.
    fn collapsible_space(&mut self) {
        if !self.pending_space {
            self.pending_space = true;
            self.pending_space_style = self.text_style;
        }
    }

    /// Notes that text added from here on is in the current text style.
    fn mark_style(&mut self) {
        self.mark_style_as(self.text_style);
    }

    /// Notes that text added from here on is in `new_style`.
    fn mark_style_as(&mut self, new_style: TextStyle) {
        let position = self.inline.len();
        match self.style_runs.last_mut() {
            Some((_, style)) if *style == new_style => {}
            // Nothing was added in the last style: replace it.
            Some((start, style)) if *start == position => *style = new_style,
            _ => self.style_runs.push((position, new_style)),
        }
    }

    /// Records a link, shows its number (like `[3]`) in the text, and
    /// returns the link's index in `links`.
    fn add_link(&mut self, href: &str) -> usize {
        // `href` values often have stray spaces around them, which browsers
        // ignore.
        let href = href.trim();
        let url = match self.base.join(href) {
            Ok(url) => url.to_string(),
            Err(_) => href.to_string(),
        };
        self.links.push(Link {
            url,
            spans: Vec::new(),
        });
        let index = self.links.len() - 1;

        let marker = format!("[{}]", index + 1);
        self.add_text(&marker);
        // The link starts at its marker (after any space `add_text` added).
        let start = self.inline.len() - marker.len();
        self.open_links.push((index, start));
        index
    }

    /// Marks the end of link `index`'s text.
    fn end_link(&mut self, index: usize) {
        let position = self.open_links.iter().position(|(open, _)| *open == index);
        if let Some(position) = position {
            let (_, start) = self.open_links.remove(position);
            if start < self.inline.len() {
                self.link_ranges.push((index, start..self.inline.len()));
            }
        }
    }

    /// Handles `<br>`: ends the current line without starting a new block.
    fn line_break(&mut self) {
        if keeps_spaces(self.white_space) || self.white_space == WhiteSpace::PreLine {
            self.inline.push('\n');
        } else if self.inline.is_empty() {
            // `<br>` on an empty line makes a blank line.
            self.emit_line("");
        } else {
            self.flush_inline();
        }
    }

    fn list(&mut self, document: &Document, id: NodeId, element: &Element, style: &ComputedStyle) {
        // Lists inside lists have no blank lines around them.
        let margin = self.lists.is_empty();
        self.start_block(margin);

        let list = if element.name() == "ol" {
            // `<ol start="5">` starts counting at 5. A bad value means 1.
            let start = element
                .attribute("start")
                .and_then(|start| start.trim().parse().ok())
                .unwrap_or(1);
            List::Ordered { next: start }
        } else {
            List::Unordered
        };
        self.lists.push(list);
        self.indent += LIST_INDENT;

        let outer = std::mem::replace(&mut self.white_space, style.white_space);
        self.contents(document, id, element);
        self.flush_inline();
        self.white_space = outer;

        self.indent -= LIST_INDENT;
        self.lists.pop();
        self.end_block(margin);
    }

    fn list_item(
        &mut self,
        document: &Document,
        id: NodeId,
        element: &Element,
        style: &ComputedStyle,
    ) {
        self.flush_inline();
        // An item that starts with a nested list still shows its own marker.
        if self.marker.is_some() {
            self.emit_line("");
        }

        let marker = match self.lists.last_mut() {
            Some(List::Ordered { next }) => {
                let marker = format!("{next}. ");
                *next += 1;
                marker
            }
            _ => "* ".to_string(),
        };
        // The item's text lines up after the marker, including when it wraps.
        let marker_width = display_width(&marker);
        self.indent += marker_width;
        self.marker = Some(marker);

        let outer = std::mem::replace(&mut self.white_space, style.white_space);
        self.contents(document, id, element);
        self.flush_inline();
        self.white_space = outer;
        // An empty item still shows its marker.
        if self.marker.is_some() {
            self.emit_line("");
        }
        self.indent -= marker_width;
    }

    fn heading(
        &mut self,
        document: &Document,
        id: NodeId,
        element: &Element,
        style: &ComputedStyle,
    ) {
        self.start_block(true);
        let outer = std::mem::replace(&mut self.white_space, style.white_space);
        self.contents(document, id, element);

        let first_line = self.lines.len();
        self.flush_inline();
        self.white_space = outer;

        // Underline top-level headings, like this:   Title
        //                                            =====
        let underline = match element.name() {
            "h1" => Some("="),
            "h2" => Some("-"),
            _ => None,
        };
        if let Some(underline) = underline {
            let heading_width = self.lines[first_line..]
                .iter()
                .map(|line| display_width(line).saturating_sub(self.indent))
                .max()
                .unwrap_or(0);
            if heading_width > 0 {
                self.emit_line(&underline.repeat(heading_width));
            }
        }
        self.end_block(true);
    }

    /// Ends the text before a block starts, and adds space before it if
    /// `margin` is set.
    fn start_block(&mut self, margin: bool) {
        self.flush_inline();
        if margin {
            self.blank_line_wanted = true;
        }
    }

    /// Ends the block's text, and adds space after it if `margin` is set.
    fn end_block(&mut self, margin: bool) {
        self.flush_inline();
        if margin {
            self.blank_line_wanted = true;
        }
    }

    /// How many columns text can use at the current indent.
    fn text_width(&self) -> usize {
        self.width.saturating_sub(self.indent).max(MIN_TEXT_WIDTH)
    }

    /// Turns the collected text of the current block into lines, and works
    /// out where its links and anchors ended up.
    fn flush_inline(&mut self) {
        let text = std::mem::take(&mut self.inline);
        self.pending_space = false;

        // A link still open (one containing a block, say) carries on in the
        // next block: end its range here and restart it at the next text.
        for (index, start) in &mut self.open_links {
            if *start < text.len() {
                self.link_ranges.push((*index, *start..text.len()));
            }
            *start = 0;
        }
        let link_ranges = std::mem::take(&mut self.link_ranges);
        let style_runs = std::mem::replace(&mut self.style_runs, vec![(0, self.text_style)]);
        // Each style's part of `text`, leaving out the default style.
        let style_ranges: Vec<(TextStyle, Range<usize>)> = style_runs
            .iter()
            .enumerate()
            .map(|(index, &(start, style))| {
                let end = style_runs
                    .get(index + 1)
                    .map_or(text.len(), |&(next, _)| next);
                (style, start..end)
            })
            .filter(|(style, range)| *style != TextStyle::default() && !range.is_empty())
            .collect();
        if text.is_empty() {
            // Anchors wait for the next line of text.
            for (_, offset) in &mut self.pending_anchors {
                *offset = 0;
            }
            return;
        }

        let line_ranges = self.line_ranges(&text);
        let mut emitted = Vec::new();
        for range in line_ranges {
            let slice = &text[range.clone()];
            // Non-breaking spaces did their job in `wrap`; show them as
            // spaces.
            let line_text = expand_tabs(slice).replace('\u{a0}', " ");
            let (line, prefix_width) = self.emit_line(&line_text);
            emitted.push((line, range.clone()));
            let columns = |to: usize| {
                let before = &text[range.start..to];
                prefix_width + display_width(&expand_tabs(before))
            };

            // The styled parts of this line. Spaces trimmed from the end of
            // the line are left out.
            let line_width = self.lines.get(line).map_or(0, |line| display_width(line));
            for (style, style_range) in &style_ranges {
                let start = style_range.start.max(range.start);
                let end = style_range.end.min(range.end);
                if start >= end {
                    continue;
                }
                let span = Span {
                    line,
                    start: columns(start),
                    end: columns(end).min(line_width),
                };
                if span.start < span.end {
                    self.styled.push(StyledSpan {
                        span,
                        style: *style,
                    });
                }
            }

            // The parts of links on this line.
            for (index, link_range) in &link_ranges {
                let start = link_range.start.max(range.start);
                let end = link_range.end.min(range.end);
                if start >= end {
                    continue;
                }
                let span = Span {
                    line,
                    start: columns(start),
                    end: columns(end),
                };
                if let Some(link) = self.links.get_mut(*index) {
                    link.spans.push(span);
                }
            }
        }

        // Each anchor is on the line holding the text that followed it.
        for (id, offset) in std::mem::take(&mut self.pending_anchors) {
            let line = emitted
                .iter()
                .find(|(_, range)| offset < range.end)
                .or(emitted.last())
                .map(|(line, _)| *line);
            if let Some(line) = line {
                self.anchors.entry(id).or_insert(line);
            }
        }
    }

    /// Where each line of a block's `text` is: it is split at the line
    /// breaks kept by `white-space` (ignoring one at the very end), and each
    /// part is wrapped unless `white-space` says not to.
    fn line_ranges(&self, text: &str) -> Vec<Range<usize>> {
        let wraps = !matches!(self.white_space, WhiteSpace::Pre | WhiteSpace::Nowrap);
        let text = text.strip_suffix('\n').unwrap_or(text);
        let mut ranges = Vec::new();
        let mut start = 0;
        for part in text.split('\n') {
            let part_range = start..start + part.len();
            start = part_range.end + 1;
            if !wraps {
                ranges.push(part_range);
                continue;
            }
            // Collapsed text has single spaces only, which `keep_spaces`
            // treats just the same, so it can always be on.
            let wrapped = wrap_ranges(part, self.text_width(), true);
            if wrapped.is_empty() {
                // An empty line, or one with only spaces.
                ranges.push(part_range.start..part_range.start);
            }
            for line in wrapped {
                ranges.push(part_range.start + line.start..part_range.start + line.end);
            }
        }
        ranges
    }

    /// Adds one finished line, with the current indent and list marker.
    /// Returns the line's index, and how many columns come before `text`.
    fn emit_line(&mut self, text: &str) -> (usize, usize) {
        if self.blank_line_wanted && self.lines.last().is_some_and(|line| !line.is_empty()) {
            self.lines.push(String::new());
        }
        self.blank_line_wanted = false;

        let mut line = String::new();
        match self.marker.take() {
            // The marker hangs in the indent, to the left of the text.
            Some(marker) => {
                let padding = self.indent.saturating_sub(display_width(&marker));
                line.push_str(&" ".repeat(padding));
                line.push_str(&marker);
            }
            None => line.push_str(&" ".repeat(self.indent)),
        }
        let prefix_width = display_width(&line);
        line.push_str(text);
        line.truncate(line.trim_end().len());
        self.lines.push(line);
        (self.lines.len() - 1, prefix_width)
    }
}

/// The text style of an element with computed style `style`, whose parent's
/// text is in `parent`.
fn text_style(style: &ComputedStyle, parent: &TextStyle) -> TextStyle {
    let visible = |color: Rgba| color.alpha > 0;
    // A background is drawn behind an inline element's text, and the text
    // of the inline elements in it. Block backgrounds need the box tree.
    let background = if is_block_level(style.display) || style.display == Display::TableCell {
        None
    } else {
        Some(style.background_color)
            .filter(|color| visible(*color))
            .or(parent.background)
    };
    let line = style.text_decoration_line;
    TextStyle {
        color: style.color,
        background,
        bold: style.font_weight >= 600,
        italic: style.font_style == style::FontStyle::Italic,
        // Lines go through the text of every descendant too.
        // See https://www.w3.org/TR/css-text-decor-3/#line-decoration
        underline: parent.underline || line.underline,
        line_through: parent.line_through || line.line_through,
    }
}

/// Replaces tabs with spaces, to the next multiple of 8 columns.
fn expand_tabs(line: &str) -> String {
    let mut out = String::new();
    let mut column = 0;
    for ch in line.chars() {
        if ch == '\t' {
            let spaces = 8 - column % 8;
            out.push_str(&" ".repeat(spaces));
            column += spaces;
        } else {
            out.push(ch);
            column += display_width(ch.encode_utf8(&mut [0; 4]));
        }
    }
    out
}

/// Whether `white-space` keeps spaces as they are (rather than collapsing
/// them).
fn keeps_spaces(white_space: WhiteSpace) -> bool {
    matches!(
        white_space,
        WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::BreakSpaces
    )
}

/// HTML elements we cannot show yet, though CSS does not hide them: form
/// fields that hold text (forms come in milestone 3), frames, and the
/// sources of audio and video.
fn not_rendered_yet(name: &str) -> bool {
    matches!(name, "select" | "textarea" | "iframe" | "source" | "track")
}

/// Whether a `display` value makes a block-level box: one that starts on a
/// new line, and ends the line after it.
fn is_block_level(display: Display) -> bool {
    matches!(
        display,
        Display::Block
            | Display::FlowRoot
            | Display::ListItem
            | Display::Flex
            | Display::Grid
            | Display::Table
            | Display::TableRowGroup
            | Display::TableHeaderGroup
            | Display::TableFooterGroup
            | Display::TableRow
            | Display::TableCaption
    )
}

/// Whether a block element has blank lines around it (in CSS terms, a
/// vertical margin of about one line).
fn has_margin(name: &str) -> bool {
    matches!(
        name,
        "p" | "dl" | "figure" | "pre" | "listing" | "xmp" | "plaintext"
    )
}
