//! Rendering HTML that is already at hand to text, offline: for programs
//! that show HTML from elsewhere, such as feed readers and mail clients.

use url::Url;

use crate::{Page, viewport_for_cells};

/// How [`render`] lays out the HTML.
///
/// Start from the defaults and change what you need. More settings may
/// be added later, each with a default that keeps today's behaviour, so
/// code written now keeps working:
///
/// ```
/// let options = termantula_engine::RenderOptions::default().columns(72);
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

/// Renders `html` to text, as `termantula --dump` shows a page.
///
/// It is safe for HTML from anywhere: nothing is fetched (no stylesheets,
/// images or frames from other files; relative links are only resolved
/// against `base`), scripts don't run, and control characters are left out
/// of the text, so it can't send escape sequences to a terminal. Only the
/// HTML's own `<style>` elements and `style` attributes are used.
pub fn render(html: &str, base: &Url, options: &RenderOptions) -> Rendered {
    let columns = options.columns.max(1);
    // The height only matters to `vh` lengths and media queries.
    let page = Page::from_html(html, base.clone(), viewport_for_cells(columns, 24));
    let list = page.paint(columns);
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
        title: page.title(),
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
