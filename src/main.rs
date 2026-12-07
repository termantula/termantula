//! The `termantula` command-line program.

use anyhow::{Context, bail};

fn main() -> anyhow::Result<()> {
    // For now: `termantula <url-or-file>` prints the page's parsed tree.
    // Proper argument parsing (with `clap`) comes with `--dump`.
    let Some(address) = std::env::args().nth(1) else {
        bail!("usage: termantula <url-or-file>");
    };

    let document =
        termantula_net::fetch(&address).with_context(|| format!("could not load {address}"))?;

    eprintln!("Fetched {}", document.url);
    let tree = termantula_dom::Document::parse(&document.body);
    print!("{}", tree.dump());
    Ok(())
}
