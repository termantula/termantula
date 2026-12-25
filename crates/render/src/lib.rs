//! Rendering HTML that is already at hand to text, offline: for programs
//! that show HTML from elsewhere, such as feed readers and mail clients.
//!
//! It needs neither scripts nor the network, so it builds without them:
//! a program that uses this crate alone doesn't compile a JavaScript
//! engine or a TLS stack. (`termantula-engine`, which loads pages from the
//! web, re-exports it.)
//!
//! ```
//! use termantula_render::{RenderOptions, render};
//!
//! let base = url::Url::parse("https://example.org/post/").unwrap();
//! let rendered = render(
//!     "<p>Hello, <a href=world>world</a></p>",
//!     &base,
//!     &RenderOptions::default().columns(72),
//! );
//! assert_eq!(rendered.text(), "Hello, [1]world\n");
//! assert_eq!(rendered.links()[0].url, "https://example.org/post/world");
//! ```

use dom::Document;
use style::{StyleSource, Stylesheet, Viewport};
use url::Url;

/// How [`render`] lays out the HTML.
///
/// Start from the defaults and change what you need. More settings may
/// be added later, each with a default that keeps today's behaviour, so
/// code written now keeps working:
///
/// ```
/// let options = termantula_render::RenderOptions::default().columns(72);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderOptions {
    columns: usize,
}

impl RenderOptions {
    /// Sets the width to wrap text to, in columns (terminal cells). The
    /// default is 80.
    pub fn columns(mut self, columns: usize) -> RenderOptions {
        self.columns = columns;
        self
    }
}

impl Default for RenderOptions {
    fn default() -> RenderOptions {
        RenderOptions { columns: 80 }
    }
}

/// HTML rendered to text by [`render`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    title: Option<String>,
    lines: Vec<Vec<Span>>,
    links: Vec<RenderedLink>,
}

/// A stretch of [`Rendered`] text in one style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    /// The text. Wide characters (as in CJK) take two columns.
    pub text: String,
    /// How it looks.
    pub style: SpanStyle,
}

/// How a [`Span`] looks. The page's colours are not given: whether they are
/// readable depends on the screen they are shown on.
///
/// More may be added later. It is `#[non_exhaustive]`, so a program can
/// read it but not build one, and a new field won't break that program.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct SpanStyle {
    /// Bold (a font weight of 600 or more).
    pub bold: bool,
    /// Italic (or oblique).
    pub italic: bool,
    /// Underlined.
    pub underline: bool,
    /// Struck through.
    pub line_through: bool,
    /// The number of the link it is part of, its `[number]` included, as in
    /// [`Rendered::links`].
    pub link: Option<usize>,
}

/// A link in [`Rendered`] text, shown there as `[number]` before its text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedLink {
    /// Its number, counting from 1 in the order the links come.
    pub number: usize,
    /// Where it goes: an absolute URL if its `href` could be resolved
    /// against the base URL, otherwise the `href` as written.
    pub url: String,
}

impl Rendered {
    /// The document's title, from `<title>`, if it has one.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// The rendered text: one line per row, each ending in `\n`, without
    /// blank lines at the end. Links are numbered like `[3]example`.
    pub fn text(&self) -> String {
        let mut text = String::new();
        for line in &self.lines {
            for span in line {
                text.push_str(&span.text);
            }
            text.push('\n');
        }
        text
    }

    /// The same text as [`Rendered::text`], each line as spans of text in
    /// one style, for a program that shows styles (with terminal codes,
    /// HTML or its own widgets). A blank line has no spans.
    pub fn lines(&self) -> &[Vec<Span>] {
        &self.lines
    }

    /// The links in the text, in order of their numbers.
    pub fn links(&self) -> &[RenderedLink] {
        &self.links
    }
}

/// A document's title: the text of its first `<title>` element, with runs
/// of whitespace made single spaces and control characters taken out.
/// `None` if there is no title or it is blank.
/// See <https://html.spec.whatwg.org/multipage/dom.html#document.title>
pub fn title(document: &Document) -> Option<String> {
    let mut stack = vec![document.root()];
    while let Some(id) = stack.pop() {
        let node = document.node(id);
        if let Some(element) = node.as_element()
            && element.is_html()
            && element.name() == "title"
        {
            // Only the title's own text nodes count, as the spec says.
            let text: String = node
                .children()
                .iter()
                .filter_map(|&child| document.node(child).as_text())
                .collect();
            let mut title = text.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
            // A terminal showing the title would act on these.
            title.retain(|c| !c.is_control());
            return if title.is_empty() { None } else { Some(title) };
        }
        stack.extend(node.children().iter().rev());
    }
    None
}

/// Renders `html` to text, as `termantula --dump` shows a page.
///
/// It is safe for HTML from anywhere: nothing is fetched (no stylesheets,
/// images or frames from other files; relative links are only resolved
/// against `base`), scripts don't run, and control characters are left out
/// of the text, so it can't send escape sequences to a terminal. Only the
/// HTML's own `<style>` elements and `style` attributes are used.
pub fn render(html: &str, base: &Url, options: &RenderOptions) -> Rendered {
    let columns = options.columns.max(1);
    let width = columns as f32 * layout::CELL_WIDTH;
    let viewport = Viewport {
        width,
        // The height only matters to `vh` lengths and media queries.
        height: 24.0 * layout::LINE_HEIGHT,
        scripting: false,
        print: false,
    };
    // As a browser with scripts off parses it: `<noscript>` is shown.
    let document = Document::parse_with_scripting(html, false);
    // Only the HTML's own `<style>` elements; `@import`s in them, which
    // would need fetching, are skipped.
    let sheets: Vec<Stylesheet> = style::style_sources(&document)
        .into_iter()
        .filter_map(|source| match source {
            StyleSource::Inline { css, media } => {
                Some(Stylesheet::parse_for_media(&css, &media).with_imports(&media, |_| None))
            }
            StyleSource::Link { .. } => None,
        })
        .collect();
    let styles = style::compute_styles(&document, &sheets, &viewport);
    let page_layout = layout::layout_page(&document, &styles, width);
    let list = paint::paint(&page_layout, &document, base);
    let grid = paint::Grid::new(&list);
    // The number of each link in `list.links`, by its index there.
    let numbers: Vec<Option<usize>> = list
        .links
        .iter()
        .map(|link| match &link.target {
            paint::Target::Url { number, .. } => Some(*number),
            paint::Target::Control(_) => None,
        })
        .collect();
    let mut lines: Vec<Vec<Span>> = (0..grid.len())
        .map(|row| spans(grid.row(row), &numbers))
        .collect();
    while lines.last().is_some_and(Vec::is_empty) {
        lines.pop();
    }
    let mut links: Vec<RenderedLink> = Vec::new();
    for link in &list.links {
        if let paint::Target::Url { url, number, .. } = &link.target
            && !links.iter().any(|seen| seen.number == *number)
        {
            links.push(RenderedLink {
                number: *number,
                url: url.clone(),
            });
        }
    }
    links.sort_by_key(|link| link.number);
    Rendered {
        title: title(&document),
        lines,
        links,
    }
}

/// A row of cells as spans, one for each run of cells in the same style,
/// without spaces at the end. `numbers` gives each link's number.
fn spans(cells: &[paint::Cell], numbers: &[Option<usize>]) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    for cell in cells {
        let style = SpanStyle {
            bold: cell.style.bold,
            italic: cell.style.italic,
            underline: cell.style.underline,
            line_through: cell.style.line_through,
            link: cell
                .link
                .and_then(|index| numbers.get(index).copied().flatten()),
        };
        match spans.last_mut() {
            Some(last) if last.style == style => last.text.push_str(&cell.symbol),
            _ => spans.push(Span {
                text: cell.symbol.clone(),
                style,
            }),
        }
    }
    // Spaces at the end go, and spans left empty with them.
    while let Some(last) = spans.last_mut() {
        let kept = last.text.trim_end().len();
        last.text.truncate(kept);
        if !last.text.is_empty() {
            break;
        }
        spans.pop();
    }
    spans
}
