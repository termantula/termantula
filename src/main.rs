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
    /// debugging).
    #[arg(long, conflicts_with_all = ["dump", "dump_dom"])]
    dump_styles: bool,

    /// Print the page's boxes with their positions in CSS pixels (8 per
    /// column, 16 per line), and its lines of text, and exit (for
    /// debugging).
    #[arg(long, conflicts_with_all = ["dump", "dump_dom", "dump_styles"])]
    dump_layout: bool,

    /// Run the page's scripts and print what they write to the console,
    /// and the errors they don't catch, and exit (for debugging).
    #[arg(long, conflicts_with_all = ["dump", "dump_dom", "dump_styles", "dump_layout"])]
    dump_console: bool,

    /// Print the page's main content, without its navigation, sidebars and
    /// other clutter, instead of opening the viewer: as Markdown, or with
    /// `--extract=text` as plain text, or with `--extract=json` as JSON
    /// (its URL, title, Markdown and links).
    #[arg(
        long,
        value_name = "FORMAT",
        num_args = 0..=1,
        require_equals = true,
        default_missing_value = "markdown",
        value_parser = ["markdown", "text", "json"],
        conflicts_with_all = ["dump", "dump_dom", "dump_styles", "dump_layout", "dump_console"]
    )]
    extract: Option<String>,

    /// With --dump and --extract, resolve the page's links against this
    /// address instead of where the page was loaded from, as for a saved
    /// copy of a web page. Nothing is fetched from it.
    #[arg(long, value_name = "URL")]
    base_url: Option<url::Url>,

    /// The width to wrap text to with --dump, in columns. (The viewer uses
    /// the terminal's width.)
    #[arg(long, default_value_t = 80)]
    width: usize,

    /// The search engine for text that isn't an address, here or in the
    /// URL bar: a URL with `%s` where the query goes. Also read from the
    /// TERMANTULA_SEARCH_URL variable. [default:
    /// <https://lite.duckduckgo.com/lite/?q=%s>]
    #[arg(long, value_name = "URL")]
    search_url: Option<String>,

    /// Adjust page colours for a terminal with a light background. (By
    /// default it is assumed dark, unless the COLORFGBG variable says
    /// otherwise.)
    #[arg(long)]
    light_background: bool,

    /// How the viewer draws images: with the terminal's graphics protocol
    /// (Kitty, Sixel or iTerm2) if it has one, else half blocks (auto);
    /// always with half blocks (blocks); or not at all, showing their alt
    /// text (off).
    #[arg(long, value_name = "HOW", default_value = "auto", value_parser = ["auto", "blocks", "off"])]
    images: String,

    /// How many colours the terminal shows: any 24-bit colour (truecolor),
    /// or the 256 of xterm's palette (256). By default, truecolor if the
    /// COLORTERM variable says so, else 256.
    #[arg(long, value_name = "HOW", default_value = "auto", value_parser = ["auto", "truecolor", "256"])]
    colors: String,

    /// Whether pages' scripts run. In the viewer, this is for sites you
    /// haven't chosen for with the J key; your choices are kept in
    /// javascript.txt in the user data folder. A dump uses this alone.
    /// [default: on in the viewer and with --dump-console, off in other
    /// dumps]
    #[arg(long, value_name = "HOW", value_parser = ["on", "off"])]
    js: Option<String>,
}

/// How long a dump lets the page's timers run for (on the page's clock).
const DUMP_SETTLE_TIME: std::time::Duration = std::time::Duration::from_secs(1);

fn main() -> anyhow::Result<()> {
    let args = Args::parse();

    // Style the page for a standard 80x24 terminal, or as wide as --width
    // asks. (The viewer restyles it for the real terminal size.)
    let viewport = engine::viewport_for_cells(args.width, 24);
    // Search with --search-url, else $TERMANTULA_SEARCH_URL, else
    // DuckDuckGo.
    let search_url = match args
        .search_url
        .or_else(|| std::env::var("TERMANTULA_SEARCH_URL").ok())
    {
        Some(url) if !url.contains("%s") => {
            anyhow::bail!("the search URL must have %s where the query goes: {url}")
        }
        Some(url) => url,
        None => engine::DEFAULT_SEARCH_URL.to_string(),
    };
    // Like a browser's address bar, accept `example.com` for
    // `https://example.com`, and search for anything that isn't an address.
    let address = engine::address_from_input(&args.address, &search_url);

    // Open the full-screen viewer, unless asked for a dump, or the output is
    // going to a file or another program (`termantula <url> | less`): then
    // print the text.
    let dumping = args.dump
        || args.dump_dom
        || args.dump_styles
        || args.dump_layout
        || args.dump_console
        || args.extract.is_some();
    if !dumping && std::io::stdout().is_terminal() {
        if args.base_url.is_some() {
            anyhow::bail!("--base-url works with --dump and --extract, not in the viewer");
        }
        // The viewer keeps cookies between runs, so you stay logged in.
        let (client, cookie_warning) = match engine::default_cookie_file() {
            Some(file) => engine::Client::with_cookie_file(file)?,
            None => (
                engine::Client::new()?,
                Some("cookies will not be kept: no folder for them (set HOME)".to_string()),
            ),
        };
        // And what sites keep with localStorage, as browsers do.
        let (client, storage_warning) = match engine::default_storage_file() {
            Some(file) => client.with_storage_file(file),
            None => (client, None),
        };
        // And which sites' scripts you chose to run. The others run their
        // scripts, as in other browsers, unless --js off.
        let js_default = scripts_run(args.js.as_deref(), true);
        let (js, js_warning) = match engine::JsSettings::default_file() {
            Some(file) => engine::JsSettings::from_file(file, js_default),
            None => (engine::JsSettings::new(js_default), None),
        };
        let warnings: Vec<String> = [cookie_warning, storage_warning, js_warning]
            .into_iter()
            .flatten()
            .collect();
        let warning = (!warnings.is_empty()).then(|| warnings.join("; "));
        // The first tab's sessionStorage.
        let session = engine::Storage::in_memory();
        let page = engine::load(
            &client,
            &address,
            &engine::Initiator::User,
            viewport,
            &js,
            &session,
        )
        .with_context(|| format!("could not load {address}"))?;
        let background = if args.light_background {
            tui::Background::Light
        } else {
            tui::Background::from_environment()
        };
        let images = match args.images.as_str() {
            "blocks" => tui::ImageMode::HalfBlocks,
            "off" => tui::ImageMode::Off,
            _ => tui::ImageMode::Auto,
        };
        let colors = match args.colors.as_str() {
            "truecolor" => tui::ColorDepth::TrueColor,
            "256" => tui::ColorDepth::Palette256,
            _ => tui::ColorDepth::from_environment(),
        };
        let settings = tui::Settings {
            background,
            search_url,
            images,
            colors,
            js,
        };
        return tui::run(page, client, warning, settings).context("terminal error");
    }

    // A dump keeps cookies and storage only while the page loads, and
    // doesn't use the viewer's choices of sites to run scripts on, so it is
    // the same wherever it runs. Scripts are off unless --js on: document
    // pages read as well or better without them, and the dump is faster and
    // the same every time. (--dump-console is about scripts, so they run.)
    let client = engine::Client::new()?;
    let js = engine::JsSettings::new(scripts_run(args.js.as_deref(), args.dump_console));
    let session = engine::Storage::in_memory();
    let mut page = engine::load(
        &client,
        &address,
        &engine::Initiator::User,
        viewport,
        &js,
        &session,
    )
    .with_context(|| format!("could not load {address}"))?;
    // Show the page as it is a second after it loads, once its timers have
    // done their work, but without waiting that second.
    page.settle(DUMP_SETTLE_TIME, &client);
    if let Some(base) = args.base_url {
        page.set_address(base);
    }

    for warning in &page.warnings {
        eprintln!("warning: {warning}");
    }
    if args.dump_dom {
        return print_output(&page.document.dump());
    }
    if args.dump_styles {
        return print_output(&page.styles.dump(&page.document));
    }
    if args.dump_console {
        let lines: String = page
            .console
            .iter()
            .map(|message| {
                let level = match message.level {
                    engine::Level::Log => "log",
                    engine::Level::Warn => "warn",
                    engine::Level::Error => "error",
                };
                format!("{level}: {}\n", message.text)
            })
            .collect();
        return print_output(&lines);
    }
    if let Some(format) = &args.extract {
        let format = match format.as_str() {
            "text" => engine::ExtractFormat::Text,
            "json" => engine::ExtractFormat::Json,
            _ => engine::ExtractFormat::Markdown,
        };
        return print_output(&page.extract(format));
    }
    if args.dump_layout {
        return print_output(&page.layout(args.width).dump(&page.document));
    }
    print_output(&page.paint(args.width).dump())
}

/// Whether pages' scripts run on sites with no choice of their own, given
/// `--js` (`on`, `off`, or not given, which means `default`).
fn scripts_run(js: Option<&str>, default: bool) -> bool {
    match js {
        Some("on") => true,
        Some("off") => false,
        _ => default,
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
    use super::*;

    #[test]
    fn js_option_overrides_the_default() {
        assert!(scripts_run(None, true));
        assert!(!scripts_run(None, false));
        assert!(scripts_run(Some("on"), false));
        assert!(!scripts_run(Some("off"), true));
    }

    #[test]
    fn base_url_must_be_an_absolute_url() {
        let args = Args::try_parse_from([
            "termantula",
            "--extract",
            "--base-url",
            "https://example.org/post/",
            "saved.html",
        ]);
        let base = args.ok().and_then(|args| args.base_url);
        assert_eq!(
            base.as_ref().map(url::Url::as_str),
            Some("https://example.org/post/")
        );
        let relative = Args::try_parse_from(["termantula", "--base-url", "post/", "saved.html"]);
        assert!(relative.is_err());
    }
}
