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

    /// The width to wrap text to with --dump, in columns. (The viewer uses
    /// the terminal's width.)
    #[arg(long, default_value_t = 80)]
    width: usize,
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();

    let fetched = termantula_net::fetch(&args.address)
        .with_context(|| format!("could not load {}", args.address))?;
    let document = termantula_dom::Document::parse(&fetched.body);

    if args.dump_dom {
        return print_output(&document.dump());
    }

    // Open the full-screen viewer, unless the output is going to a file or
    // another program (`termantula <url> | less`): then print the text.
    if !args.dump && std::io::stdout().is_terminal() {
        return termantula_tui::run(&document, &fetched.url).context("terminal error");
    }

    let page = termantula_layout::render_text(&document, &fetched.url, args.width);
    print_output(&page.dump())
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
