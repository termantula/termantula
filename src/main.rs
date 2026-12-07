//! The `termantula` command-line program.

use std::io::{IsTerminal, Write};

use anyhow::Context;
use clap::Parser;

/// The command-line arguments. `clap` reads them into this struct, and
/// generates `--help` from the doc comments.
#[derive(Parser)]
#[command(version, about = "A terminal web browser with its own engine")]
struct Args {
    /// The page to open: a URL, or a path to a local HTML file.
    address: String,

    /// Print the page as plain text instead of opening the viewer.
    #[arg(long)]
    dump: bool,

    /// Print the parsed document tree and exit (for debugging).
    #[arg(long, conflicts_with = "dump")]
    dump_dom: bool,

    /// Print every element with its computed style and exit (for
    /// debugging). Loads the page's linked stylesheets too.
    #[arg(long, conflicts_with_all = ["dump", "dump_dom"])]
    dump_styles: bool,

    /// The width to wrap text to with --dump, in columns. (The viewer uses
    /// the terminal's width.)
    #[arg(long, default_value_t = 80)]
    width: usize,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();

    let fetched =
        net::fetch(&args.address).with_context(|| format!("could not load {}", args.address))?;
    let document = dom::Document::parse(&fetched.body);

    if args.dump_dom {
        return print_output(&document.dump());
    }
    if args.dump_styles {
        let sheets = load_stylesheets(&document, &fetched.url);
        let styles = style::compute_styles(&document, &sheets);
        return print_output(&styles.dump(&document));
    }

    // Open the full-screen viewer, unless the output is going to a file or
    // another program (`termantula <url> | less`): then print the text.
    if !args.dump && std::io::stdout().is_terminal() {
        return tui::run(document, fetched.url).context("terminal error");
    }

    let page = layout::render_text(&document, &fetched.url, args.width);
    print_output(&page.dump())
}

/// Reads the page's stylesheets: its `<style>` elements, and the files its
/// `<link rel=stylesheet>` elements point to. A stylesheet that cannot be
/// loaded is skipped with a warning, as browsers do.
fn load_stylesheets(document: &dom::Document, page_url: &url::Url) -> Vec<style::Stylesheet> {
    let mut sheets = Vec::new();
    for source in style::style_sources(document) {
        let css = match source {
            style::StyleSource::Inline(css) => css,
            style::StyleSource::Link(href) => match fetch_linked(page_url, &href) {
                Ok(css) => css,
                Err(error) => {
                    eprintln!("warning: skipped stylesheet {href}: {error:#}");
                    continue;
                }
            },
        };
        sheets.push(style::Stylesheet::parse(&css));
    }
    sheets
}

/// Fetches a linked stylesheet.
fn fetch_linked(page_url: &url::Url, href: &str) -> anyhow::Result<String> {
    // TODO: resolve against the page's <base href>, as links do.
    let url = page_url.join(href).context("invalid URL")?;
    if !may_load(page_url, &url) {
        anyhow::bail!("{} stylesheets are not allowed on this page", url.scheme());
    }
    Ok(net::fetch(url.as_str())?.body)
}

/// Whether a page at `page_url` may load a resource from `url`. A page from
/// the web must not read files on this computer: only a local page may load
/// local files.
fn may_load(page_url: &url::Url, url: &url::Url) -> bool {
    match url.scheme() {
        "http" | "https" => true,
        "file" => page_url.scheme() == "file",
        _ => false,
    }
}

/// Writes `text` to standard output.
///
/// If the reader goes away early, as in `termantula --dump ... | head`,
/// writing fails with a "broken pipe" error. That is not a problem, so stop
/// quietly. (`print!` would panic instead.)
fn print_output(text: &str) -> anyhow::Result<()> {
    match std::io::stdout().lock().write_all(text.as_bytes()) {
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        result => result.context("could not write to standard output"),
    }
}

#[cfg(test)]
mod tests {
    use super::may_load;
    use url::Url;

    fn allowed(page: &str, resource: &str) -> bool {
        let page = Url::parse(page).expect("valid test URL");
        let resource = Url::parse(resource).expect("valid test URL");
        may_load(&page, &resource)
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
}
