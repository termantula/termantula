# Termantula

A terminal web browser with its own engine, written in Rust.

Termantula parses HTML and CSS, lays out the page and draws it in the terminal
itself. It does not embed Chromium, Firefox or WebKit. The aim is to render the
document web well: articles, docs, Wikipedia, forums, blogs and search results.

**Status:** early days. Milestone 1 ("it's a pager") is in progress: you can
open a page in a full-screen view, follow its links and go back, or print it
as plain text. There is no CSS yet. See [docs/SUPPORT.md](docs/SUPPORT.md) for
what is supported.

## Building

You need a stable Rust toolchain (1.85 or newer).

```sh
cargo build
cargo test
cargo run -- https://example.com                 # open a page in the viewer
cargo run -- --dump https://example.com          # print a page as text
cargo run -- --dump --width 60 page.html         # a local file, 60 columns wide
cargo run -- --dump-dom https://example.com      # print the parsed tree
```

In the viewer:

| Keys | Action |
| --- | --- |
| `j` / `k`, Down / Up | Scroll by a line |
| Space / `b`, Page Down / Page Up | Scroll by a screen |
| Home, End or `G` | Jump to the top or bottom |
| Tab / Shift-Tab | Select the next or previous link |
| Enter | Follow the selected link |
| Backspace | Go back |
| `q`, Esc or Ctrl-C | Quit |

## Tests

`cargo test` runs the unit tests and the snapshot tests. Each page in
`tests/pages/` is rendered as text at 80 columns and compared with its saved
snapshot in `tests/pages/snapshots/`. When you change the output on purpose,
update the snapshots and review the diff with
[`cargo insta review`](https://insta.rs/docs/cli/) (or run
`INSTA_UPDATE=always cargo test` and check `git diff`). Tests never use the
network.

## Layout of the repository

| Path            | What it is                                          |
| --------------- | --------------------------------------------------- |
| `src/main.rs`   | the `termantula` binary                             |
| `crates/net`    | fetching pages (HTTP(S) and local files)            |
| `crates/dom`    | the document tree, parsed with `html5ever`          |
| `crates/layout` | turning the tree into positioned boxes and text     |
| `crates/tui`    | the terminal user interface (`ratatui`)             |
| `tests/pages`   | HTML test pages and their snapshots                 |

## Licence

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.
