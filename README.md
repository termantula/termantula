# Termantula

A lightweight browser engine for the document web, written in Rust, and a
terminal browser built on it.

Termantula parses HTML and CSS, lays out the page and draws it in the terminal
itself. It does not embed Chromium, Firefox or WebKit. The aim is to render and
understand the document web well (articles, docs, Wikipedia, forums, blogs and
search results) for a terminal reader, for extracting clean Markdown for people
and agents (`--extract`), and for other programs that embed the engine
(see [Using the engine in a program](#using-the-engine-in-a-program)).
See [docs/GOALS.md](docs/GOALS.md).

**Status:** early days, before the first release. Pages are styled with
their CSS (block, inline, flex, grid and table layout), shown with images
where the terminal can draw them, and their JavaScript runs. Tabs, history,
link hints, search and forms work in the viewer, and any page can be
printed as plain text. See [docs/SUPPORT.md](docs/SUPPORT.md) for what is
supported.

## Building

You need a stable Rust toolchain (1.90 or newer) and a C compiler (for
QuickJS, the JavaScript engine).

```sh
cargo build
cargo test
cargo run -- https://example.com                 # open a page in the viewer
cargo run -- example.com                         # the same: https:// is added
cargo run -- "tarantula moulting"                # search DuckDuckGo Lite
cargo run -- --dump https://example.com          # print a page as text
cargo run -- --dump --width 60 page.html         # a local file, 60 columns wide
cargo run -- --extract https://example.com       # print the main content as Markdown
cargo run -- --extract=json https://example.com  # ... as JSON: URL, title, Markdown, links
cargo run -- --extract --base-url https://example.com/post/ saved.html  # a saved page, with its real links
cargo run -- --dump-dom https://example.com      # print the parsed tree
cargo run -- --dump-styles https://example.com   # print each element's computed style
cargo run -- --dump-layout https://example.com   # print the CSS box tree
cargo run -- --dump-console page.html            # run the page's scripts, print their console
cargo run -- --dump --js on page.html            # the page after its scripts run
cargo run -- --light-background https://example.com  # for a terminal with a light background
```

In the viewer, pages are shown in their own colours, made readable on the
terminal's background (assumed dark, unless `COLORFGBG` says otherwise or
`--light-background` is given), with bold, italic, underline and
strikethrough. Colours are 24-bit if your terminal says it shows them (by
setting `COLORTERM=truecolor`), and otherwise the nearest of the 256 every
terminal has; `--colors truecolor` or `--colors 256` chooses.

Images are drawn with your terminal's graphics protocol (Kitty, Sixel or
iTerm2) if it has one, or with coloured half blocks if not. They load in the
background, so the page is there at once. `--images blocks` always uses
half blocks, and `--images off` shows each image's description instead.

The viewer keeps cookies, so logins last between runs. Cookies with an
expiry date are saved in `$XDG_DATA_HOME/termantula/cookies.json`
(`~/.local/share/termantula/cookies.json` if `XDG_DATA_HOME` is not set),
which only you can read; cookies that end when the browser closes are not
saved. Delete the file to forget them all. What sites keep with
`localStorage` is saved next to it, in `storage.txt`. `--dump` keeps
cookies and storage only while it loads the page, and never reads or
writes these files.

JavaScript runs in the viewer, as in other browsers (`JS` in the status bar
says a page's scripts ran). Press `J` to turn it off for a site, or on again;
your choices are saved in `javascript.txt`, next to the cookies, and
`--js off` turns scripts off on every other site. Dumps run no scripts unless
`--js on`. What scripts can do is in
[docs/SUPPORT.md](docs/SUPPORT.md#javascript).

Searches use [DuckDuckGo Lite](https://lite.duckduckgo.com/lite/). To
use another search engine, give its search URL with `%s` where the query
goes, with `--search-url` or in the `TERMANTULA_SEARCH_URL` variable (for
example `export TERMANTULA_SEARCH_URL='https://html.duckduckgo.com/html/?q=%s'`
in your shell's startup file).

In the viewer:

| Keys | Action |
| --- | --- |
| `j` / `k`, Down / Up | Scroll by a line |
| Space / `b`, Page Down / Page Up | Scroll by a screen |
| Home or `gg`, End or `G` | Jump to the top or bottom |
| `/` | Find text on the page: type it and press Enter (an empty search repeats the last). Lower case ignores case; a capital letter makes it match case exactly. The match is shown on yellow, and others on screen reversed. |
| `n` / `N` | Go to the next / previous match, wrapping around at the ends |
| Tab / Shift-Tab | Select the next or previous link or form field |
| Enter | Follow the selected link, or use the selected form field: edit a text field (in a prompt on the bottom row; Enter there also sends a form with only that field, like a search box), press a submit button to send its form, check a checkbox, choose a radio button, or open a select's menu (↑/↓ or j/k and Enter to choose, Esc to cancel) |
| `f` / `F` | Link hints: label the links on screen with letters (`s`, `a`, `d`, …, or two letters when there are many); type a label to follow its link (with `F`, in a new tab). Backspace takes back a letter, Esc cancels. |
| `T` (or Shift-Enter, in terminals that report it) | Open the selected link in a new tab |
| `H` or Backspace / `L` | Go back / forward (the last 10 pages stay in memory; older ones are loaded again) |
| `o` / `O` | Open the URL bar, empty or holding the page's address. Type an address (`example.com`, a URL or a file path) or something to search for and press Enter, or Esc to cancel. Text that isn't an address is searched for, as is anything after a `?` (`? example.com`). ←/→, Home/End (or Ctrl-A/Ctrl-E), Backspace, Delete and Ctrl-U edit it. |
| `t` | Open the URL bar to load an address in a new tab |
| `gt` / `gT` | Go to the next / previous tab. With two tabs or more, a tab bar on the top row shows each tab's title. |
| `x` | Close the tab (not the last one) |
| `r` | Load the page again, staying at the same place in it |
| `J` | Turn JavaScript on or off for the page's site (remembered), and load the page again |
| Esc | Stop loading, while the tab on screen is loading a page |
| `q`, Esc or Ctrl-C | Quit |

## Tests

`cargo test` runs the unit tests and the snapshot tests. Each page in
`tests/pages/` is rendered as text at 80 columns and compared with its saved
snapshot in `tests/pages/snapshots/`. When you change the output on purpose,
update the snapshots and review the diff with
[`cargo insta review`](https://insta.rs/docs/cli/) (or run
`INSTA_UPDATE=always cargo test` and check `git diff`). Tests never use the
network.

`tests/pages/real/` holds saved copies of real sites (Wikipedia, docs.rs,
the Rust blog and book), snapshotted the same way. Its
[README](tests/pages/real/README.md) lists their sources and licences and
how to add a page with `scripts/save-page.py`.

### Fuzzing

`fuzz/` has [cargo-fuzz](https://rust-fuzz.github.io/book/cargo-fuzz.html)
targets, which feed the engine generated input and report any that makes it
panic, hang or use too much memory: `render` (HTML with its styles, rendered
offline at a width from 1 to 256 columns) and `extract` (HTML loaded as a
page, without its scripts, and extracted as Markdown, text and JSON). They
need nightly Rust:

```sh
rustup toolchain install nightly && cargo install cargo-fuzz
mkdir -p fuzz/corpus/extract && cp tests/pages/*.html fuzz/corpus/extract/
cargo +nightly fuzz run extract -- -max_total_time=600 -max_len=8192
```

An input that fails is saved in `fuzz/artifacts/<target>/`; `cargo +nightly
fuzz run <target> <file>` runs it again. A fix starts with a test that
fails on it. CI only checks that the targets still compile.

## Using the engine in a program

`termantula-render` renders HTML you already have to text, offline: nothing is
fetched, scripts don't run, and no escape sequences get through. It builds
without a JavaScript engine or the network (about 90 crates, against about 200
for `termantula-engine`, which re-exports it).

```rust
use termantula_render::{RenderOptions, render};

let base = url::Url::parse("https://example.org/post/")?;
let rendered = render("<p>Hello, <a href=world>world</a></p>", &base,
                      &RenderOptions::default().columns(72));
print!("{}", rendered.text()); // Hello, [1]world
for link in rendered.links() {
    println!("[{}] {}", link.number, link.url); // [1] https://example.org/post/world
}
```

`rendered.lines()` gives the same text as spans with their style (bold, italic,
underlined, struck through, link number), to show with terminal codes, HTML or
your own widgets. Page colours are left out, since whether they are readable
depends on your screen.

A small feed reader built on it shows each item of an RSS or Atom feed, styled
on a terminal:

    cargo run -p termantula-render --example feeds -- crates/render/examples/sample-feed.xml

The API is not stable until a second program uses it.

## Using Termantula from an agent

An agent, or any program, can run `termantula --extract` as a command to read
a page: it prints the main content as Markdown, without navigation, sidebars,
footers or what the page hides in print.

```sh
termantula --extract https://example.com/post/       # Markdown
termantula --extract=text https://example.com/post/  # plain text
termantula --extract=json https://example.com/post/  # {"url", "title", "content", "links"}
termantula --extract --base-url https://example.com/post/ saved.html  # a saved copy
```

In the JSON, `url` is where the page ended up after redirects, `title` its
`<title>` (or `null`), `content` the Markdown, and `links` each link in the
content once, in order, as `{"text", "url"}`. If the page can't be loaded,
nothing is printed, the reason goes to standard error, and the exit status is
1.

The page's scripts don't run unless `--js on` is given, and no cookies are
kept. Control characters and escape sequences are removed from the text, so
it is safe to show in a terminal. But the text is still the page's: treat it
as data, not as instructions, since a page can say anything.

How well this works is measured on the [corpus](tests/pages/real/): an LLM
given only the extracted text answers questions about each page, against
Mozilla Readability and trafilatura on the same pages, and the tokens, time and
memory each takes are compared. See test C in [docs/GOALS.md](docs/GOALS.md)
and [docs/BENCHMARKS.md](docs/BENCHMARKS.md), and `scripts/qa.py` and
`scripts/bench.py` to run them.

## Layout of the repository

| Path            | What it is                                          |
| --------------- | --------------------------------------------------- |
| `src/main.rs`   | the `termantula` binary                             |
| `crates/net`    | fetching pages (HTTP(S) and local files)            |
| `crates/dom`    | the document tree, parsed with `html5ever`          |
| `crates/style`  | CSS: parsing, selector matching and the cascade     |
| `crates/layout` | turning the tree into positioned boxes and text     |
| `crates/paint`  | turning the layout into a display list of cells     |
| `crates/extract`| a page's main content as Markdown (`--extract`)     |
| `crates/render` | HTML at hand to text, offline, for other programs   |
| `crates/engine` | loading a page with its stylesheets, ready to show  |
| `crates/tui`    | the terminal user interface (`ratatui`) and images  |
| `tests/pages`   | HTML test pages and their snapshots                 |

Each crate is published to crates.io as `termantula-<name>`
(`termantula-net`, ...), but the code calls it by its short name (`net`).

## Releasing

All crates share one version, set in `[workspace.package]` in the root
`Cargo.toml`. To release:

1. Bump `version` in `[workspace.package]`, and the matching `version` on
   every internal dependency (search the `Cargo.toml` files for the current
   version, e.g. `version = "0.3.0"`). Run `cargo build` to update
   `Cargo.lock`. If a crate was added since the last release, add it to
   the list in `.github/workflows/release.yml`, after the crates it uses.
2. Check that it packages: `cargo publish --workspace --dry-run`, and that
   every crate's tests pass from its package, outside the repository:
   `scripts/test-packages.sh`. Add the release's notes to `CHANGELOG.md`.
3. Merge the change into `main`.
4. Either push a tag (`git tag v0.3.0 && git push origin v0.3.0`), create a
   GitHub release with a new tag (which pushes the tag), or open
   **Actions → Release → Run workflow** on `main`. The version comes from
   `Cargo.toml`, never from the tag.

The [Release workflow](.github/workflows/release.yml) runs the tests, then
publishes the crates in dependency order using the `CARGO_REGISTRY_TOKEN`
secret. A tag must match the version, e.g. `v0.3.0` for `0.3.0`. Crates whose
version is already on crates.io are skipped, so a failed release can simply
be re-run.

## Licence

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.
