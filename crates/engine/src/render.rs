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
    lines: Vec<String>,
    links: Vec<RenderedLink>,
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
            text.push_str(line);
            text.push('\n');
        }
        text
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
    let mut lines = paint::Grid::new(&list).lines();
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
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
