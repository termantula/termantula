//! Renders a document as plain, word-wrapped text.
//!
//! This is the milestone 1 renderer. It knows a fixed list of block
//! elements and a few special cases (lists, headings, `<pre>`, links); there
//! is no CSS yet.

use std::fmt::Write;

use termantula_dom::{Document, Element, NodeData, NodeId};
use url::Url;

use crate::wrap::{display_width, wrap};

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
}

/// A link (`<a href="...">`) on a [`TextPage`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// Where the link goes: an absolute URL if the `href` could be resolved
    /// against the page's address, otherwise the `href` exactly as written.
    pub url: String,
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
}

/// Renders `document` as text wrapped to `width` columns.
///
/// `base` is the address the page was loaded from; relative links are
/// resolved against it (or against the page's `<base href>`, if it has one).
pub fn render_text(document: &Document, base: &Url, width: usize) -> TextPage {
    let base = document_base_url(document, base);
    let mut renderer = Renderer::new(base, width);
    renderer.walk_children(document, document.root());
    renderer.finish()
}

/// The URL that relative links are resolved against: the `href` of the
/// first `<base>` element, if there is one, otherwise the page's address.
/// See https://html.spec.whatwg.org/multipage/urls-and-fetching.html#document-base-url
fn document_base_url(document: &Document, page_url: &Url) -> Url {
    let mut stack = vec![document.root()];
    while let Some(id) = stack.pop() {
        let node = document.node(id);
        if let Some(element) = node.as_element() {
            if element.is_html() && element.name() == "base" {
                if let Some(href) = element.attribute("href") {
                    if let Ok(url) = page_url.join(href) {
                        return url;
                    }
                }
            }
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
struct Renderer {
    base: Url,
    width: usize,
    lines: Vec<String>,
    links: Vec<Link>,
    /// Text collected for the current block, not yet wrapped.
    inline: String,
    /// Whether a space should go before the next piece of text. Runs of
    /// whitespace in HTML collapse into one space.
    pending_space: bool,
    /// How many columns the current block is indented by.
    indent: usize,
    /// A list marker (such as `* ` or `3. `) to put before the next line.
    marker: Option<String>,
    /// Whether there should be a blank line before the next line, for the
    /// space around paragraphs, headings and lists.
    blank_line_wanted: bool,
    /// How many `<pre>` elements we are inside. In a `<pre>`, whitespace is
    /// kept as it is and lines are not wrapped.
    pre_depth: usize,
    /// The lists we are inside, innermost last.
    lists: Vec<List>,
}

impl Renderer {
    fn new(base: Url, width: usize) -> Renderer {
        Renderer {
            base,
            width,
            lines: Vec::new(),
            links: Vec::new(),
            inline: String::new(),
            pending_space: false,
            indent: 0,
            marker: None,
            blank_line_wanted: false,
            pre_depth: 0,
            lists: Vec::new(),
        }
    }

    fn finish(mut self) -> TextPage {
        self.flush_inline();
        while self.lines.last().is_some_and(|line| line.is_empty()) {
            self.lines.pop();
        }
        TextPage {
            lines: self.lines,
            links: self.links,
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

        if !element.is_html() {
            // SVG drawings are skipped. MathML is shown as its text.
            if name != "svg" {
                self.walk_children(document, id);
            }
            return;
        }
        if is_hidden(element) {
            return;
        }

        match name {
            "br" => self.line_break(),
            "hr" => {
                self.start_block(true);
                let rule = "─".repeat(self.text_width());
                self.emit_line(&rule);
                self.end_block(true);
            }
            "img" => {
                if let Some(alt) = element.attribute("alt") {
                    self.add_text(alt);
                }
            }
            "a" => {
                if let Some(href) = element.attribute("href") {
                    self.add_link(href);
                }
                self.walk_children(document, id);
            }
            "td" | "th" => {
                // Tables come in milestone 3. For now, cells in a row are
                // separated by spaces.
                self.pending_space = true;
                self.walk_children(document, id);
                self.pending_space = true;
            }
            "pre" | "listing" | "xmp" | "plaintext" => {
                self.start_block(true);
                self.pre_depth += 1;
                self.walk_children(document, id);
                self.flush_inline();
                self.pre_depth -= 1;
                self.end_block(true);
            }
            "ul" | "ol" | "menu" | "dir" => self.list(document, id, element),
            "li" => self.list_item(document, id),
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => self.heading(document, id, name),
            "blockquote" | "dd" => {
                let margin = name == "blockquote";
                self.start_block(margin);
                self.indent += BLOCK_INDENT;
                self.walk_children(document, id);
                self.flush_inline();
                self.indent -= BLOCK_INDENT;
                self.end_block(margin);
            }
            "details" => self.details(document, id, element),
            _ if is_block(name) => {
                let margin = has_margin(name);
                self.start_block(margin);
                self.walk_children(document, id);
                self.end_block(margin);
            }
            // Everything else (span, b, em, code, unknown elements...) is
            // inline: its text flows with the text around it.
            _ => self.walk_children(document, id),
        }
    }

    /// Adds the text of a text node to the current block.
    fn add_text(&mut self, text: &str) {
        for ch in text.chars() {
            if self.pre_depth > 0 {
                match ch {
                    '\n' | '\t' => self.inline.push(ch),
                    // Drop control characters (including \r), so a page
                    // cannot send escape sequences to the terminal.
                    _ if ch.is_control() => {}
                    _ => self.inline.push(ch),
                }
                continue;
            }

            // Collapse runs of HTML whitespace into one space.
            // See https://html.spec.whatwg.org/multipage/infrastructure.html#space-characters
            if matches!(ch, ' ' | '\t' | '\n' | '\r' | '\u{c}') {
                self.pending_space = true;
                continue;
            }
            if ch.is_control() {
                continue;
            }
            // No space at the start of a block.
            if self.pending_space && !self.inline.is_empty() {
                self.inline.push(' ');
            }
            self.pending_space = false;
            self.inline.push(ch);
        }
    }

    /// Records a link and shows its number, like `[3]`, in the text.
    fn add_link(&mut self, href: &str) {
        // `href` values often have stray spaces around them, which browsers
        // ignore.
        let href = href.trim();
        let url = match self.base.join(href) {
            Ok(url) => url.to_string(),
            Err(_) => href.to_string(),
        };
        self.links.push(Link { url });
        self.add_text(&format!("[{}]", self.links.len()));
    }

    /// Handles `<br>`: ends the current line without starting a new block.
    fn line_break(&mut self) {
        if self.pre_depth > 0 {
            self.inline.push('\n');
        } else if self.inline.is_empty() {
            // `<br>` on an empty line makes a blank line.
            self.emit_line("");
        } else {
            self.flush_inline();
        }
    }

    fn list(&mut self, document: &Document, id: NodeId, element: &Element) {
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

        self.walk_children(document, id);
        self.flush_inline();

        self.indent -= LIST_INDENT;
        self.lists.pop();
        self.end_block(margin);
    }

    fn list_item(&mut self, document: &Document, id: NodeId) {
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

        self.walk_children(document, id);
        self.flush_inline();
        // An empty item still shows its marker.
        if self.marker.is_some() {
            self.emit_line("");
        }
        self.indent -= marker_width;
    }

    fn heading(&mut self, document: &Document, id: NodeId, name: &str) {
        self.start_block(true);
        self.walk_children(document, id);

        let first_line = self.lines.len();
        self.flush_inline();

        // Underline top-level headings, like this:   Title
        //                                            =====
        let underline = match name {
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

    /// `<details>` shows only its `<summary>` until it is opened.
    /// See https://html.spec.whatwg.org/multipage/interactive-elements.html#the-details-element
    fn details(&mut self, document: &Document, id: NodeId, element: &Element) {
        self.start_block(false);
        if element.attribute("open").is_some() {
            self.walk_children(document, id);
        } else {
            for &child in document.node(id).children() {
                let is_summary = document
                    .node(child)
                    .as_element()
                    .is_some_and(|child| child.name() == "summary");
                if is_summary {
                    self.walk(document, child);
                }
            }
        }
        self.end_block(false);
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

    /// Turns the collected text of the current block into lines.
    fn flush_inline(&mut self) {
        let text = std::mem::take(&mut self.inline);
        self.pending_space = false;
        if text.is_empty() {
            return;
        }

        if self.pre_depth > 0 {
            // Keep preformatted text exactly, one line per line, unwrapped.
            let text = text.strip_suffix('\n').unwrap_or(&text);
            for line in text.split('\n') {
                self.emit_line(&expand_tabs(line));
            }
            return;
        }

        for line in wrap(&text, self.text_width()) {
            // Non-breaking spaces did their job in `wrap`; show them as spaces.
            self.emit_line(&line.replace('\u{a0}', " "));
        }
    }

    /// Adds one finished line, with the current indent and list marker.
    fn emit_line(&mut self, text: &str) {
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
        line.push_str(text);
        line.truncate(line.trim_end().len());
        self.lines.push(line);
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

/// Whether an HTML element and everything inside it is not shown.
fn is_hidden(element: &Element) -> bool {
    // The `hidden` attribute hides any element.
    if element.attribute("hidden").is_some() {
        return true;
    }
    match element.name() {
        // A <dialog> is only shown when it is open.
        "dialog" => element.attribute("open").is_none(),
        // Not part of the page's visible text. (`select`, `textarea` and
        // `iframe` are skipped until forms and frames are supported.)
        "head" | "title" | "script" | "style" | "template" | "datalist" | "noembed"
        | "noframes" | "rp" | "select" | "textarea" | "iframe" | "area" | "base" | "link"
        | "meta" | "param" | "source" | "track" => true,
        _ => false,
    }
}

/// Whether an HTML element starts on a new line, from the HTML spec's
/// default styles: https://html.spec.whatwg.org/multipage/rendering.html
fn is_block(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "article"
            | "aside"
            | "body"
            | "caption"
            | "center"
            | "dialog"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "header"
            | "hgroup"
            | "html"
            | "legend"
            | "main"
            | "nav"
            | "p"
            | "search"
            | "section"
            | "summary"
            | "table"
            | "tr"
    )
}

/// Whether a block element has blank lines around it (in CSS terms, a
/// vertical margin of about one line).
fn has_margin(name: &str) -> bool {
    matches!(name, "p" | "dl" | "figure")
}
