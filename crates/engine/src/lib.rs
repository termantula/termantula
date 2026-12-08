//! The engine: everything needed to turn an address into a page ready to
//! show. It fetches the page, parses it, loads its stylesheets and works out
//! every element's style.
//!
//! Frontends (the terminal viewer, `--dump`) use this crate rather than
//! putting the stages together themselves. It never touches the terminal.

use dom::Document;
use layout::TextPage;
use net::FetchError;
use style::{StyleSource, Styles, Stylesheet};
use url::Url;

/// A loaded page: its document and the computed styles of its elements.
#[derive(Debug, Clone)]
pub struct Page {
    /// Where the page came from, after any redirects.
    pub url: Url,
    /// The parsed document.
    pub document: Document,
    /// The computed style of every element in `document`.
    pub styles: Styles,
    /// Problems that did not stop the page loading, such as a stylesheet
    /// that could not be fetched.
    pub warnings: Vec<String>,
}

/// Loads the page at `address` (a URL or a local file path), with its
/// linked stylesheets.
///
/// Fails only if the page itself cannot be fetched. A stylesheet that cannot
/// be loaded is skipped, as browsers do, and noted in [`Page::warnings`].
pub fn load(address: &str) -> Result<Page, FetchError> {
    let fetched = net::fetch(address)?;
    Ok(Page::new(&fetched.body, fetched.url, fetch_stylesheet))
}

impl Page {
    /// Makes a page from HTML that is already at hand, such as a test page.
    /// Only its `<style>` elements and `style` attributes are used:
    /// `<link rel=stylesheet>` files are not fetched.
    pub fn from_html(html: &str, url: Url) -> Page {
        Page::new(html, url, |_| {
            Err("linked stylesheets are not loaded here".to_string())
        })
    }

    /// Parses `html` and styles it, using `fetch` to get the text of each
    /// linked stylesheet from its URL.
    fn new(html: &str, url: Url, fetch: impl Fn(&Url) -> Result<String, String>) -> Page {
        let document = Document::parse(html);
        // Relative stylesheet links resolve like other links: against the
        // page's <base href>, if it has one.
        let base = layout::document_base_url(&document, &url);
        let mut warnings = Vec::new();

        let mut sheets = Vec::new();
        for source in style::style_sources(&document) {
            let css = match source {
                StyleSource::Inline(css) => css,
                StyleSource::Link(href) => {
                    let result = match base.join(&href) {
                        Err(_) => Err("not a valid URL".to_string()),
                        Ok(link) if !may_load(&url, &link) => Err(format!(
                            "{} stylesheets are not allowed on this page",
                            link.scheme()
                        )),
                        Ok(link) => fetch(&link),
                    };
                    match result {
                        Ok(css) => css,
                        Err(error) => {
                            warnings.push(format!("skipped stylesheet {href}: {error}"));
                            continue;
                        }
                    }
                }
            };
            sheets.push(Stylesheet::parse(&css));
        }

        let styles = style::compute_styles(&document, &sheets);
        Page {
            url,
            document,
            styles,
            warnings,
        }
    }

    /// Renders the page as text wrapped to `width` columns.
    pub fn render_text(&self, width: usize) -> TextPage {
        layout::render_text(&self.document, &self.styles, &self.url, width)
    }
}

/// Fetches a linked stylesheet's text.
fn fetch_stylesheet(url: &Url) -> Result<String, String> {
    match net::fetch(url.as_str()) {
        Ok(fetched) => Ok(fetched.body),
        Err(error) => Err(error_chain(&error)),
    }
}

/// An error and its causes, as one line.
fn error_chain(error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        message.push_str(": ");
        message.push_str(&error.to_string());
        cause = error.source();
    }
    message
}

/// Whether a page at `page_url` may load a resource from `url`. A page from
/// the web must not read files on this computer: only a local page may load
/// local files.
fn may_load(page_url: &Url, url: &Url) -> bool {
    match url.scheme() {
        "http" | "https" => true,
        "file" => page_url.scheme() == "file",
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(address: &str) -> Url {
        Url::parse(address).expect("valid test URL")
    }

    fn allowed(page: &str, resource: &str) -> bool {
        may_load(&url(page), &url(resource))
    }

    #[test]
    fn web_pages_cannot_load_local_files() {
        assert!(allowed(
            "https://example.com/",
            "https://cdn.example.com/a.css"
        ));
        assert!(allowed("https://example.com/", "http://example.com/a.css"));
        assert!(!allowed("https://example.com/", "file:///etc/passwd"));
        assert!(!allowed("http://example.com/", "file:///home/me/a.css"));
        assert!(allowed(
            "file:///home/me/page.html",
            "file:///home/me/a.css"
        ));
        assert!(allowed(
            "file:///home/me/page.html",
            "https://example.com/a.css"
        ));
        assert!(!allowed("https://example.com/", "ftp://example.com/a.css"));
        assert!(!allowed("https://example.com/", "data:text/css,p{}"));
    }

    /// A page whose linked stylesheets are "fetched" from a list, recording
    /// which URLs were asked for.
    fn page_with_sheets(
        html: &str,
        page_url: &str,
        sheets: &[(&str, &str)],
    ) -> (Page, Vec<String>) {
        let requested = std::cell::RefCell::new(Vec::new());
        let page = Page::new(html, url(page_url), |link| {
            requested.borrow_mut().push(link.to_string());
            sheets
                .iter()
                .find(|(address, _)| *address == link.as_str())
                .map(|(_, css)| css.to_string())
                .ok_or_else(|| "not found".to_string())
        });
        (page, requested.into_inner())
    }

    #[test]
    fn linked_stylesheets_apply_in_document_order() {
        let (page, requested) = page_with_sheets(
            "<link rel=stylesheet href=a.css><style>p { display: inline }</style>\
             <link rel=stylesheet href=/b.css><p>x</p>",
            "https://example.com/dir/page.html",
            &[
                ("https://example.com/dir/a.css", "p { display: none }"),
                ("https://example.com/b.css", "p { display: list-item }"),
            ],
        );
        assert_eq!(
            requested,
            ["https://example.com/dir/a.css", "https://example.com/b.css"]
        );
        assert_eq!(
            page.render_text(80).lines,
            ["* x"],
            "b.css comes last, so it wins"
        );
        assert!(page.warnings.is_empty());
    }

    #[test]
    fn stylesheet_links_resolve_against_base_href() {
        let (_, requested) = page_with_sheets(
            "<base href=https://cdn.example.org/assets/><link rel=stylesheet href=site.css>",
            "https://example.com/page.html",
            &[],
        );
        assert_eq!(requested, ["https://cdn.example.org/assets/site.css"]);
    }

    #[test]
    fn missing_and_forbidden_stylesheets_are_skipped_with_a_warning() {
        let (page, requested) = page_with_sheets(
            "<link rel=stylesheet href=missing.css>\
             <link rel=stylesheet href=file:///etc/passwd><p>still shown</p>",
            "https://example.com/",
            &[],
        );
        assert_eq!(
            requested,
            ["https://example.com/missing.css"],
            "file: is never fetched"
        );
        assert_eq!(page.render_text(80).lines, ["still shown"]);
        assert_eq!(
            page.warnings,
            [
                "skipped stylesheet missing.css: not found",
                "skipped stylesheet file:///etc/passwd: file stylesheets are not allowed on this page",
            ]
        );
    }
}
