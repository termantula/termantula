//! Termantula's extractor: the main content of a page, as Markdown.
//!
//! It works from the DOM and the computed styles, not from the painted
//! page: what CSS hides is left out, and the page's own structure
//! (headings, lists, tables, code) becomes Markdown's.
//!
//! The main content is the element the page marks as such (`<main>`,
//! `role="main"`, or its only `<article>`), or else the `<body>`. Inside it,
//! navigation, sidebars, page headers and footers, form controls and hidden
//! elements are left out.

use dom::{Document, Element, NodeId};
use serde::Serialize;
use style::{Display, Styles, UserSelect, Visibility};
use url::Url;

/// The forms `--extract` can give the main content in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Markdown: see [`markdown`].
    Markdown,
    /// Plain text: see [`text`].
    Text,
    /// A JSON object with the Markdown, title and links: see [`json`].
    Json,
}

/// A page to extract from: its document, its styles, and where it is.
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    /// The document.
    pub document: &'a Document,
    /// Its computed styles, as on a screen.
    pub styles: &'a Styles,
    /// Its computed styles for printing, if known: what the page hides
    /// when printed (edit links, feedback forms, sidebars) is left out.
    pub print_styles: Option<&'a Styles>,
    /// The document's base URL, which links and images are resolved
    /// against.
    pub base: &'a Url,
    /// Where the page itself is, so that links to it can be told apart.
    pub url: &'a Url,
}

/// The main content of `source` as Markdown.
pub fn markdown(source: &Source) -> String {
    Extractor::new(*source, false).content()
}

/// The main content of `source` as plain text: as [`markdown`], with
/// its blocks, lists and tables, but without links, emphasis, code fences
/// or escapes.
pub fn text(source: &Source) -> String {
    Extractor::new(*source, true).content()
}

/// The main content of `source` as a JSON object: the page's `url`, its
/// `title` (or `null`), its `content` as Markdown (see [`markdown`]), and
/// the `links` in it, each with its `text` and `url`, once each, leaving
/// out links to the page itself.
pub fn json(source: &Source, title: Option<&str>) -> String {
    let extractor = Extractor::new(*source, false);
    let extraction = Extraction {
        url: source.url.as_str(),
        title,
        content: extractor.content(),
        links: extractor.links(),
    };
    // Writing strings into a `String` can't fail.
    serde_json::to_string_pretty(&extraction).unwrap_or_default() + "\n"
}

/// What `--extract=json` gives. `#[derive(Serialize)]` has serde write the
/// code that turns it into JSON, one key for each field.
#[derive(Serialize)]
struct Extraction<'a> {
    url: &'a str,
    title: Option<&'a str>,
    content: String,
    links: Vec<Link>,
}

/// A link in the main content.
#[derive(Serialize, PartialEq)]
struct Link {
    text: String,
    url: String,
}

/// The element that holds the page's main content: the first `<main>` or
/// element with `role="main"` that is shown, or else the page's only
/// `<article>`, or else the `<body>`. (The document itself if it has no
/// body.)
pub fn main_content(source: &Source) -> NodeId {
    let document = source.document;
    let mut articles = Vec::new();
    let mut body = None;
    let mut stack = vec![document.root()];
    while let Some(node) = stack.pop() {
        if let Some(element) = document.node(node).as_element() {
            if !is_shown(source, node) {
                continue;
            }
            let name = element.name();
            if element.is_html() && (name == "main" || has_role(element, "main")) {
                return node;
            }
            if element.is_html() && name == "article" {
                articles.push(node);
            }
            if element.is_html() && name == "body" && body.is_none() {
                body = Some(node);
            }
        }
        stack.extend(document.flat_children(node).iter().rev());
    }
    match articles.as_slice() {
        [article] => *article,
        _ => body.unwrap_or(document.root()),
    }
}

/// A piece of the Markdown output, separated from the next by a blank
/// line.
struct Block {
    text: String,
    /// Whether it is a list, which goes straight after the text of the
    /// list item it is in, without a blank line.
    is_list: bool,
}

impl Block {
    fn new(text: String) -> Block {
        Block {
            text,
            is_list: false,
        }
    }
}

/// Joins blocks with blank lines between them.
fn join_blocks(blocks: &[Block]) -> String {
    let texts: Vec<&str> = blocks.iter().map(|block| block.text.as_str()).collect();
    texts.join("\n\n")
}

/// Walks the main content, writing Markdown.
struct Extractor<'a> {
    source: Source<'a>,
    document: &'a Document,
    styles: &'a Styles,
    base: &'a Url,
    page: &'a Url,
    /// Whether to write plain text, rather than Markdown.
    plain: bool,
}

impl<'a> Extractor<'a> {
    fn new(source: Source<'a>, plain: bool) -> Extractor<'a> {
        Extractor {
            source,
            document: source.document,
            styles: source.styles,
            base: source.base,
            page: source.url,
            plain,
        }
    }

    /// The main content, ending in a newline (or empty).
    fn content(&self) -> String {
        let root = main_content(&self.source);
        let mut blocks = Vec::new();
        self.flow_element(root, &mut blocks);
        let mut text = join_blocks(&blocks);
        if !text.is_empty() {
            text.push('\n');
        }
        text
    }

    /// The links in the main content, in order, once each, leaving out
    /// links to the page itself, links with no text and those left out
    /// with the content around them.
    fn links(&self) -> Vec<Link> {
        let plain = Extractor {
            plain: true,
            ..*self
        };
        let mut links: Vec<Link> = Vec::new();
        let mut stack = self.shown_children(main_content(&self.source));
        stack.reverse();
        while let Some(node) = stack.pop() {
            let href = self
                .document
                .node(node)
                .as_element()
                .filter(|_| self.element_name(node) == "a")
                .and_then(|element| element.attribute("href"));
            let Some(href) = href else {
                // Not a link: look inside it.
                stack.extend(self.shown_children(node).into_iter().rev());
                continue;
            };
            let text = one_line(&finish_inline(&plain.inline_children(node)));
            let Some(url) = self.url(href) else {
                continue;
            };
            if !text.is_empty()
                && !self.is_this_page(href)
                && !links.iter().any(|link| link.url == url)
            {
                links.push(Link { text, url });
            }
        }
        links
    }

    /// Adds the blocks for the content of element `node`, which is
    /// block-level: its block-level children become blocks of their own,
    /// and each run of inline content between them a paragraph.
    fn flow_element(&self, node: NodeId, blocks: &mut Vec<Block>) {
        let mut paragraph = String::new();
        self.flow_children(node, &mut paragraph, blocks);
        self.push_paragraph(&mut paragraph, blocks);
    }

    /// As [`Extractor::flow_element`], with the paragraph so far in
    /// `paragraph`, which the children's inline content goes on.
    fn flow_children(&self, node: NodeId, paragraph: &mut String, blocks: &mut Vec<Block>) {
        for &child in self.document.flat_children(node).iter() {
            let Some(element) = self.document.node(child).as_element() else {
                paragraph.push_str(&self.inline(child));
                continue;
            };
            if self.is_left_out(child, element) {
                continue;
            }
            let Some(style) = self.styles.get(child) else {
                continue;
            };
            if style.display == Display::Contents {
                // No box of its own: its children are in this one.
                self.flow_children(child, paragraph, blocks);
            } else if is_block_level(style.display)
                || is_structure(element)
                // An inline element around a heading or list is a block
                // too, as its box would be in layout.
                || self.holds_blocks(child)
            {
                self.push_paragraph(paragraph, blocks);
                self.block(child, element, blocks);
            } else {
                paragraph.push_str(&self.inline(child));
            }
        }
    }

    /// Adds the blocks for block-level element `node`.
    fn block(&self, node: NodeId, element: &Element, blocks: &mut Vec<Block>) {
        let name = if element.is_html() {
            element.name()
        } else {
            ""
        };
        match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = name[1..].parse::<usize>().unwrap_or(1);
                let text = one_line(&finish_inline(&self.inline_children(node)));
                if self.plain && !text.is_empty() {
                    blocks.push(Block::new(text));
                } else if !text.is_empty() {
                    blocks.push(Block::new(format!("{} {text}", "#".repeat(level))));
                }
            }
            "pre" => {
                if let Some(code) = self.code_block(node, element) {
                    blocks.push(Block::new(code));
                }
            }
            "ul" | "ol" | "menu" => {
                if let Some(list) = self.list(node, element) {
                    blocks.push(Block {
                        text: list,
                        is_list: true,
                    });
                }
            }
            "blockquote" => {
                let mut inner = Vec::new();
                self.flow_element(node, &mut inner);
                if !inner.is_empty() {
                    blocks.push(Block::new(prefix_lines(&join_blocks(&inner), ">")));
                }
            }
            "hr" => blocks.push(Block::new("---".to_string())),
            "table" => self.table(node, blocks),
            "dt" => {
                let text = finish_inline(&self.inline_children(node));
                if !text.is_empty() {
                    blocks.push(Block::new(if self.plain {
                        text
                    } else {
                        format!("**{text}**")
                    }));
                }
            }
            _ => self.flow_element(node, blocks),
        }
    }

    /// The Markdown for inline content: a text node, or an inline element
    /// and what is in it. Spaces are collapsed later, by
    /// [`finish_inline`].
    fn inline(&self, node: NodeId) -> String {
        let document = self.document;
        if let Some(text) = document.node(node).as_text() {
            let shown = document
                .node(node)
                .parent()
                .and_then(|parent| self.styles.get(parent))
                .is_none_or(|style| style.visibility == Visibility::Visible);
            return if shown {
                self.escape(&collapse_spaces(text))
            } else {
                String::new()
            };
        }
        let Some(element) = document.node(node).as_element() else {
            return String::new();
        };
        if self.is_left_out(node, element) {
            return String::new();
        }
        let Some(style) = self.styles.get(node) else {
            return String::new();
        };
        let name = if element.is_html() {
            element.name()
        } else {
            ""
        };
        let text = match name {
            "br" if self.plain => "\n".to_string(),
            "br" => "\\\n".to_string(),
            "img" => self.image(element),
            _ if self.plain => self.inline_children(node),
            "a" => self.link(node, element),
            "strong" | "b" => wrap(&self.inline_children(node), "**"),
            "em" | "i" => wrap(&self.inline_children(node), "*"),
            "code" | "kbd" | "samp" | "tt" => code_span(&collapse_spaces(&self.raw_text(node))),
            _ => self.inline_children(node),
        };
        // A block in inline content (a `<div>` in a link) is set apart
        // from the text around it.
        if is_block_level(style.display) {
            format!(" {text} ")
        } else {
            text
        }
    }

    /// The Markdown for the content of element `node`, as inline content.
    fn inline_children(&self, node: NodeId) -> String {
        let mut text = String::new();
        for &child in self.document.flat_children(node).iter() {
            text.push_str(&self.inline(child));
        }
        text
    }

    /// A link, `[text](url)`, or just its text if it goes nowhere we can
    /// follow, or is a heading's link to the page itself (a permalink).
    fn link(&self, node: NodeId, element: &Element) -> String {
        let text = self.inline_children(node);
        let label = finish_inline(&text);
        if label.is_empty() {
            return String::new();
        }
        let href = element.attribute("href");
        if href.is_some_and(|href| self.is_this_page(href)) && self.is_in_heading(node) {
            return text;
        }
        match href.and_then(|href| self.url(href)) {
            Some(url) => {
                // Spaces go outside the brackets, as in the text.
                let lead = if text.starts_with(char::is_whitespace) {
                    " "
                } else {
                    ""
                };
                let trail = if text.ends_with(char::is_whitespace) {
                    " "
                } else {
                    ""
                };
                format!("{lead}[{label}]({url}){trail}")
            }
            None => text,
        }
    }

    /// An image, `![alt](url)` (in plain text, its `alt` text), or nothing
    /// if it has no `alt` text. An emoji image is its emoji.
    fn image(&self, element: &Element) -> String {
        if let Some(emoji) = dom::emoji_image(element) {
            return emoji.to_string();
        }
        let alt = self.escape(&collapse_spaces(element.attribute("alt").unwrap_or("")));
        let alt = alt.trim();
        if alt.is_empty() || self.plain {
            return alt.to_string();
        }
        match element.attribute("src").and_then(|src| self.url(src)) {
            Some(url) => format!("![{alt}]({url})"),
            None => alt.to_string(),
        }
    }

    /// `href` resolved against the base URL, if it is a link that can be
    /// followed (not `javascript:`).
    fn url(&self, href: &str) -> Option<String> {
        let url = self.base.join(href.trim()).ok()?;
        if !matches!(url.scheme(), "http" | "https" | "mailto" | "ftp" | "file") {
            return None;
        }
        // Parentheses would end the link early.
        Some(
            url.as_str()
                .replace('(', "%28")
                .replace(')', "%29")
                .replace(' ', "%20"),
        )
    }

    /// A fenced code block for `<pre>` element `node`, with the language
    /// its `language-*` class names, if any.
    fn code_block(&self, node: NodeId, element: &Element) -> Option<String> {
        let text = self.raw_text(node);
        let text = text.trim_end_matches(['\n', ' ', '\t']);
        if text.trim().is_empty() {
            return None;
        }
        let code = self
            .document
            .flat_children(node)
            .iter()
            .find_map(|&child| self.document.node(child).as_element())
            .filter(|child| child.name() == "code");
        let language = language(element)
            .or_else(|| code.and_then(language))
            .unwrap_or_default();
        let fence = "`".repeat(longest_run(text, '`').max(2) + 1);
        if self.plain {
            return Some(text.to_string());
        }
        Some(format!("{fence}{language}\n{text}\n{fence}"))
    }

    /// The text in element `node` as written, without control characters
    /// other than newlines and tabs, leaving out what is hidden and line
    /// numbers: text of digits and spaces that can't be selected
    /// (`user-select: none`), which the page keeps out of a copy. Other
    /// text that can't be selected, such as a doctest's `>>>` prompts, is
    /// kept, as it tells input from output.
    fn raw_text(&self, node: NodeId) -> String {
        let mut text = String::new();
        for &child in self.document.flat_children(node).iter() {
            match self.document.node(child).as_element() {
                Some(element) => {
                    let Some(style) = self.styles.get(child) else {
                        continue;
                    };
                    if self.is_left_out(child, element) {
                        continue;
                    }
                    let inner = self.raw_text(child);
                    let line_number = style.user_select == UserSelect::None
                        && inner
                            .chars()
                            .all(|c| c.is_ascii_digit() || c.is_whitespace());
                    if !line_number {
                        text.push_str(&inner);
                    }
                }
                None => {
                    if let Some(more) = self.document.node(child).as_text() {
                        text.extend(
                            more.chars()
                                .filter(|&c| !c.is_control() || c == '\n' || c == '\t'),
                        );
                    }
                }
            }
        }
        text
    }

    /// A list, one item to a line, with `- ` or numbers.
    fn list(&self, node: NodeId, element: &Element) -> Option<String> {
        let ordered = element.name() == "ol";
        let mut number = element
            .attribute("start")
            .and_then(|start| start.trim().parse::<i64>().ok())
            .unwrap_or(1);
        let mut items = Vec::new();
        for &child in self.document.flat_children(node).iter() {
            let Some(item) = self.document.node(child).as_element() else {
                continue;
            };
            if self.is_left_out(child, item) || self.styles.get(child).is_none() {
                continue;
            }
            let mut blocks = Vec::new();
            self.flow_element(child, &mut blocks);
            if blocks.is_empty() {
                continue;
            }
            let marker = if ordered {
                let marker = format!("{number}. ");
                number = number.saturating_add(1);
                marker
            } else {
                "- ".to_string()
            };
            items.push(list_item(&marker, &blocks));
        }
        if items.is_empty() {
            None
        } else {
            Some(items.join("\n"))
        }
    }

    /// Adds the blocks for `<table>` element `node`: a Markdown table, or,
    /// for a table used for layout (one with headings, paragraphs, lists or
    /// code in its cells), the content of each cell in turn, or, for a
    /// table of facts, a list (see [`Extractor::is_list_of_facts`]).
    fn table(&self, node: NodeId, blocks: &mut Vec<Block>) {
        let rows = self.rows(node);
        let for_layout = rows.iter().flatten().any(|&cell| self.holds_blocks(cell));
        if for_layout {
            for cell in rows.into_iter().flatten() {
                self.flow_element(cell, blocks);
            }
            return;
        }
        if self.is_list_of_facts(&rows) {
            self.facts(&rows, blocks);
            return;
        }
        let mut table: Vec<Vec<String>> = Vec::new();
        for row in rows {
            let mut cells = Vec::new();
            for cell in row {
                let text = one_line(&finish_inline(&self.inline_children(cell)));
                let text = if self.plain {
                    text
                } else {
                    text.replace('|', "\\|")
                };
                let span = self
                    .document
                    .node(cell)
                    .as_element()
                    .and_then(|element| element.attribute("colspan"))
                    .and_then(|span| span.trim().parse::<usize>().ok())
                    .unwrap_or(1)
                    .clamp(1, 50);
                cells.push(text);
                cells.extend(std::iter::repeat_n(String::new(), span - 1));
            }
            if cells.iter().any(|cell| !cell.is_empty()) {
                table.push(cells);
            }
        }
        let columns = table.iter().map(Vec::len).max().unwrap_or(0);
        if columns == 0 {
            return;
        }
        let mut lines = Vec::new();
        for (index, row) in table.iter_mut().enumerate() {
            row.resize(columns, String::new());
            lines.push(format!("| {} |", row.join(" | ")));
            if index == 0 {
                lines.push(format!("|{}", " --- |".repeat(columns)));
            }
        }
        blocks.push(Block::new(lines.join("\n")));
    }

    /// Whether a table with these `rows` is a list of facts, like
    /// Wikipedia's species box: rows of a label and a value, and rows of one
    /// cell across the table (a title or a picture's caption), with no row
    /// of column headings. Markdown tables must have a heading row, so it
    /// is written as a list instead.
    fn is_list_of_facts(&self, rows: &[Vec<NodeId>]) -> bool {
        let pairs = rows.iter().filter(|row| row.len() == 2).count();
        let headed = rows.first().is_some_and(|row| {
            row.len() > 1 && row.iter().all(|&cell| self.element_name(cell) == "th")
        });
        pairs > 0 && !headed && rows.iter().all(|row| row.len() <= 2)
    }

    /// Adds the blocks for a table of facts: each row of one cell as a line
    /// of its own (bold, if it is a heading cell), and each run of rows of
    /// a label and a value as a list, `- Label: value`. A label that is a
    /// number (`1.`) numbers its item instead, and a row with no label goes
    /// on with the item before it, on a line of its own: so search results,
    /// a row of a number and a link then rows of a snippet and an address,
    /// are a numbered list of results.
    fn facts(&self, rows: &[Vec<NodeId>], blocks: &mut Vec<Block>) {
        let cell_text = |cell: NodeId| one_line(&finish_inline(&self.inline_children(cell)));
        // Each item's text, and how wide its marker (`- ` or `10. `) is:
        // the lines that go on with it are indented that far.
        let mut items: Vec<(String, usize)> = Vec::new();
        let end_list = |items: &mut Vec<(String, usize)>, blocks: &mut Vec<Block>| {
            if !items.is_empty() {
                let texts: Vec<&str> = items.iter().map(|(text, _)| text.as_str()).collect();
                blocks.push(Block {
                    text: texts.join("\n"),
                    is_list: true,
                });
                items.clear();
            }
        };
        for row in rows {
            match row.as_slice() {
                [cell] => {
                    end_list(&mut items, blocks);
                    let text = cell_text(*cell);
                    if text.is_empty() {
                        continue;
                    }
                    blocks.push(Block::new(
                        if self.element_name(*cell) == "th" && !self.plain {
                            format!("**{text}**")
                        } else if self.plain {
                            text
                        } else {
                            escape_line_starts(&text)
                        },
                    ));
                }
                [label, value] => {
                    let (label, value) = (cell_text(*label), cell_text(*value));
                    if let (true, false, Some((text, indent))) =
                        (label.is_empty(), value.is_empty(), items.last_mut())
                    {
                        let value = if self.plain {
                            value
                        } else {
                            escape_line_starts(&value)
                        };
                        text.push('\n');
                        text.push_str(&" ".repeat(*indent));
                        text.push_str(&value);
                        continue;
                    }
                    if is_number_label(&label) && !value.is_empty() {
                        items.push((format!("{label} {value}"), label.len() + 1));
                        continue;
                    }
                    let fact = if label.is_empty() || value.is_empty() {
                        format!("{label}{value}")
                    } else if label.ends_with(':') {
                        format!("{label} {value}")
                    } else {
                        format!("{label}: {value}")
                    };
                    if !fact.is_empty() {
                        items.push((format!("- {fact}"), 2));
                    }
                }
                _ => {}
            }
        }
        end_list(&mut items, blocks);
    }

    /// The rows of table `node`, each a list of its shown cells, from the
    /// table itself and its `<thead>`, `<tbody>` and `<tfoot>`.
    fn rows(&self, node: NodeId) -> Vec<Vec<NodeId>> {
        let mut rows = Vec::new();
        for &child in self.shown_children(node).iter() {
            match self.element_name(child) {
                "tr" => rows.push(self.cells(child)),
                "thead" | "tbody" | "tfoot" => {
                    for &row in self.shown_children(child).iter() {
                        if self.element_name(row) == "tr" {
                            rows.push(self.cells(row));
                        }
                    }
                }
                _ => {}
            }
        }
        rows
    }

    /// The shown `<td>` and `<th>` cells of row `row`.
    fn cells(&self, row: NodeId) -> Vec<NodeId> {
        self.shown_children(row)
            .into_iter()
            .filter(|&cell| matches!(self.element_name(cell), "td" | "th"))
            .collect()
    }

    /// The element children of `node` that are shown and not left out.
    fn shown_children(&self, node: NodeId) -> Vec<NodeId> {
        self.document
            .flat_children(node)
            .iter()
            .copied()
            .filter(|&child| {
                self.document
                    .node(child)
                    .as_element()
                    .is_some_and(|element| !self.is_left_out(child, element))
                    && self.styles.get(child).is_some()
            })
            .collect()
    }

    /// The name of element `node`, or "" if it isn't an HTML element.
    fn element_name(&self, node: NodeId) -> &str {
        match self.document.node(node).as_element() {
            Some(element) if element.is_html() => element.name(),
            _ => "",
        }
    }

    /// Whether `node` holds a heading, paragraph, list, code block, quote
    /// or table: content that doesn't fit in a cell of a Markdown table.
    fn holds_blocks(&self, node: NodeId) -> bool {
        let mut stack: Vec<NodeId> = self.shown_children(node);
        while let Some(child) = stack.pop() {
            if matches!(
                self.element_name(child),
                "h1" | "h2"
                    | "h3"
                    | "h4"
                    | "h5"
                    | "h6"
                    | "p"
                    | "ul"
                    | "ol"
                    | "pre"
                    | "blockquote"
                    | "table"
            ) {
                return true;
            }
            stack.extend(self.shown_children(child));
        }
        false
    }

    /// Whether element `node` and what is in it are left out: it is
    /// hidden, or it is navigation, a sidebar, a page header or footer, a
    /// form control, or something with no text to give (a script, an
    /// SVG drawing).
    fn is_left_out(&self, node: NodeId, element: &Element) -> bool {
        if !is_shown(&self.source, node) || element.attribute("aria-hidden") == Some("true") {
            return true;
        }
        let landmark = [
            "navigation",
            "banner",
            "contentinfo",
            "complementary",
            "search",
        ]
        .iter()
        .any(|role| has_role(element, role));
        if landmark {
            return true;
        }
        if !element.is_html() {
            // SVG drawings and MathML; their text is not prose.
            return true;
        }
        match element.name() {
            "nav" | "aside" | "script" | "style" | "template" | "iframe" | "canvas" | "video"
            | "audio" | "object" | "embed" | "input" | "button" | "select" | "textarea" => true,
            // A header or footer is the page's own unless it is in an
            // article, a section, the main content or a sidebar.
            // See https://www.w3.org/TR/html-aam-1.0/#el-header
            "header" | "footer" => !self.is_in_section(node),
            _ => false,
        }
    }

    /// Turns the inline content collected so far into a paragraph, if it
    /// has any text.
    fn push_paragraph(&self, paragraph: &mut String, blocks: &mut Vec<Block>) {
        let text = finish_inline(paragraph);
        paragraph.clear();
        if text.is_empty() {
            return;
        }
        blocks.push(Block::new(if self.plain {
            text
        } else {
            escape_line_starts(&text)
        }));
    }

    /// `text` with what Markdown would read as markup escaped (see
    /// [`escape`]), unless writing plain text.
    fn escape(&self, text: &str) -> String {
        if self.plain {
            text.to_string()
        } else {
            escape(text)
        }
    }

    /// Whether `href` leads to this page (or a part of it).
    fn is_this_page(&self, href: &str) -> bool {
        let Ok(mut url) = self.base.join(href.trim()) else {
            return false;
        };
        let mut page = self.page.clone();
        url.set_fragment(None);
        page.set_fragment(None);
        url == page
    }

    /// Whether `node` is inside a heading.
    fn is_in_heading(&self, node: NodeId) -> bool {
        let mut parent = self.document.node(node).parent();
        while let Some(ancestor) = parent {
            if matches!(
                self.element_name(ancestor),
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
            ) {
                return true;
            }
            parent = self.document.node(ancestor).parent();
        }
        false
    }

    /// Whether `node` is inside an `<article>`, `<aside>`, `<main>`,
    /// `<nav>` or `<section>`, or an element with `role="main"`.
    fn is_in_section(&self, node: NodeId) -> bool {
        let mut parent = self.document.node(node).parent();
        while let Some(ancestor) = parent {
            if let Some(element) = self.document.node(ancestor).as_element()
                && element.is_html()
                && (matches!(
                    element.name(),
                    "article" | "aside" | "main" | "nav" | "section"
                ) || has_role(element, "main"))
            {
                return true;
            }
            parent = self.document.node(ancestor).parent();
        }
        false
    }
}

/// Whether element `node` has a box: it has a computed style, and its
/// `display` is not `none`, on a screen and, if `source` has print styles,
/// in print too.
fn is_shown(source: &Source, node: NodeId) -> bool {
    let has_box = |styles: &Styles| {
        styles
            .get(node)
            .is_some_and(|style| style.display != Display::None)
    };
    has_box(source.styles) && source.print_styles.is_none_or(has_box)
}

/// Whether `element`'s `role` attribute names `role`.
fn has_role(element: &Element, role: &str) -> bool {
    element.attribute("role").is_some_and(|roles| {
        roles
            .split_ascii_whitespace()
            .any(|name| name.eq_ignore_ascii_case(role))
    })
}

/// Whether boxes with this `display` start a new line (are block-level).
fn is_block_level(display: Display) -> bool {
    !matches!(
        display,
        Display::Inline
            | Display::InlineBlock
            | Display::InlineFlex
            | Display::InlineGrid
            | Display::InlineTable
            | Display::Contents
            | Display::None
    )
}

/// Whether `element` is part of a document's structure that Markdown
/// writes as a block of its own (a heading, paragraph, list, code block,
/// table, quote or rule), whatever its `display`: the Rust blog's headings
/// are `inline-block`.
fn is_structure(element: &Element) -> bool {
    element.is_html()
        && matches!(
            element.name(),
            "h1" | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "p"
                | "ul"
                | "ol"
                | "pre"
                | "table"
                | "blockquote"
                | "hr"
        )
}

/// Inline content on one line: its line breaks made spaces.
fn one_line(text: &str) -> String {
    text.replace("\\\n", " ").replace('\n', " ")
}

/// Inline content made tidy: runs of spaces collapsed into one, and none
/// at the start or end of a line.
fn finish_inline(text: &str) -> String {
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            line.split(' ')
                .filter(|word| !word.is_empty())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    let text = lines.join("\n");
    // No hard break at the end, or before another.
    let mut text = text.trim().to_string();
    while let Some(rest) = text.strip_suffix('\\') {
        text = rest.trim_end().to_string();
    }
    text
}

/// Text with each run of whitespace made one space, and control
/// characters removed. A no-break space is kept as a space.
/// See <https://www.w3.org/TR/css-text-3/#white-space-phase-1>
fn collapse_spaces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            space = true;
        } else if !c.is_control() {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(c);
        }
    }
    if space {
        out.push(' ');
    }
    out
}

/// Text with the characters that Markdown would read as markup escaped:
/// `\`, `*`, `` ` ``, `[`, `]`, `<`, and `_` at the edge of a word (inside
/// one, as in `snake_case`, it is not markup).
fn escape(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for (index, &c) in chars.iter().enumerate() {
        let markup = match c {
            '\\' | '*' | '`' | '[' | ']' | '<' => true,
            '_' => {
                let before = index
                    .checked_sub(1)
                    .and_then(|before| chars.get(before))
                    .is_some_and(|c| c.is_alphanumeric());
                let after = chars.get(index + 1).is_some_and(|c| c.is_alphanumeric());
                !(before && after)
            }
            _ => false,
        };
        if markup {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// A paragraph with the starts of its lines escaped where Markdown would
/// read them as a heading, list, quote or rule: `#`, `-`, `+`, `>`, `=`,
/// or a number and a dot.
fn escape_line_starts(text: &str) -> String {
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            let digits = line.chars().take_while(char::is_ascii_digit).count();
            let numbered = digits > 0 && line[digits..].starts_with(['.', ')']);
            if line.starts_with(['#', '-', '+', '>', '=']) {
                format!("\\{line}")
            } else if numbered {
                format!("{}\\{}", &line[..digits], &line[digits..])
            } else {
                line.to_string()
            }
        })
        .collect();
    lines.join("\n")
}

/// `text` between `mark`s (`**` for bold), with the spaces at its edges
/// outside them, as Markdown needs. Nothing if it has no text.
fn wrap(text: &str, mark: &str) -> String {
    let inner = text.trim();
    if inner.is_empty() {
        return text.to_string();
    }
    let lead = if text.starts_with(char::is_whitespace) {
        " "
    } else {
        ""
    };
    let trail = if text.ends_with(char::is_whitespace) {
        " "
    } else {
        ""
    };
    format!("{lead}{mark}{inner}{mark}{trail}")
}

/// Inline code: `text` between backticks, more of them than any run of
/// backticks in it.
fn code_span(text: &str) -> String {
    let inner = text.trim();
    if inner.is_empty() {
        return text.to_string();
    }
    let ticks = "`".repeat(longest_run(inner, '`') + 1);
    // A backtick at an edge needs a space between it and the fence.
    let pad = if inner.starts_with('`') || inner.ends_with('`') {
        " "
    } else {
        ""
    };
    let lead = if text.starts_with(' ') { " " } else { "" };
    let trail = if text.ends_with(' ') { " " } else { "" };
    format!("{lead}{ticks}{pad}{inner}{pad}{ticks}{trail}")
}

/// The longest run of `c` in `text`.
fn longest_run(text: &str, c: char) -> usize {
    let mut longest = 0;
    let mut run = 0;
    for next in text.chars() {
        if next == c {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    longest
}

/// The language a `language-*` or `lang-*` class on `element` names.
fn language(element: &Element) -> Option<String> {
    element
        .attribute("class")?
        .split_ascii_whitespace()
        .find_map(|class| {
            class
                .strip_prefix("language-")
                .or_else(|| class.strip_prefix("lang-"))
        })
        .filter(|name| {
            name.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '+' | '#' | '_'))
        })
        .map(str::to_string)
}

/// A list item: `marker` before its first line, and its other lines
/// indented to line up with the first. A list in the item goes straight
/// after the text before it; other blocks have a blank line between.
fn list_item(marker: &str, blocks: &[Block]) -> String {
    let mut text = String::new();
    for (index, block) in blocks.iter().enumerate() {
        if index > 0 {
            text.push_str(if block.is_list { "\n" } else { "\n\n" });
        }
        text.push_str(&block.text);
    }
    let indent = " ".repeat(marker.len());
    let mut out = String::new();
    for (index, line) in text.split('\n').enumerate() {
        if index == 0 {
            out.push_str(marker);
        } else {
            out.push('\n');
            if !line.is_empty() {
                out.push_str(&indent);
            }
        }
        out.push_str(line);
    }
    out
}

/// `text` with `prefix` and a space before each line (just `prefix` before
/// an empty one).
fn prefix_lines(text: &str, prefix: &str) -> String {
    let lines: Vec<String> = text
        .split('\n')
        .map(|line| {
            if line.is_empty() {
                prefix.to_string()
            } else {
                format!("{prefix} {line}")
            }
        })
        .collect();
    lines.join("\n")
}

/// Whether `label` is an item's number, as `1.` or `10.` is.
fn is_number_label(label: &str) -> bool {
    label
        .strip_suffix('.')
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}
