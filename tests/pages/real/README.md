# Real-site test corpus

Saved copies of real web pages, rendered by `tests/pages.rs` at 80 columns
and compared with the snapshots in `snapshots/`. The tests never touch the
network.

Each page was saved with `scripts/save-page.py`, which inlines linked
stylesheets, empties `<script>` elements and writes a first-line comment
with the source URL, the date and the licence. To add or refresh a page:

    python3 -I scripts/save-page.py <url> <name> "<licence>"
    INSTA_UPDATE=always cargo test --test pages
    git diff   # review the new snapshots

Only save pages whose licence allows redistribution.

## Sources and licences

| File | Source | Licence |
| --- | --- | --- |
| `docs-rs-serde.html` | https://docs.rs/serde/latest/serde/ | MIT OR Apache-2.0 (serde's documentation, rendered by rustdoc on docs.rs) |
| `rust-blog-release.html` | https://blog.rust-lang.org/2026/11/12/Rust-1.100.0/ | MIT OR Apache-2.0 ([Rust project licences](https://www.rust-lang.org/policies/licenses)) |
| `rust-book-ownership.html` | https://doc.rust-lang.org/book/ch04-01-what-is-ownership.html | MIT OR Apache-2.0 ([Rust project licences](https://www.rust-lang.org/policies/licenses)) |
| `wikipedia-tarantula.html` | https://en.wikipedia.org/wiki/Tarantula | [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/); authors are listed in the article's [history](https://en.wikipedia.org/w/index.php?title=Tarantula&action=history). Saved 2026-12-08, with scripts emptied and stylesheets inlined. |

These files keep their own licences; they are not covered by Termantula's
`MIT OR Apache-2.0` licence. The snapshots derived from them are under the
same licence as the page they come from.
