# Real-site test corpus

Saved copies of real web pages, rendered by `tests/pages.rs` at 80 columns
and compared with the snapshots in `snapshots/`. The tests never touch the
network.

Each page was saved with `scripts/save-page.py`, which inlines linked
stylesheets (and those they `@import`), empties `<script>` elements and writes
a first-line comment with the source URL, the date and the licence. To add or refresh a page:

    python3 -I scripts/save-page.py <url> <name> "<licence>"
    INSTA_UPDATE=always cargo test --test pages
    git diff   # review the new snapshots

Only save pages whose licence allows redistribution.

## Sources and licences

| File | Source | Licence |
| --- | --- | --- |
| `docs-rs-serde.html` | https://docs.rs/serde/latest/serde/ | MIT OR Apache-2.0 (serde's documentation, rendered by rustdoc on docs.rs) |
| `github-ripgrep-readme.html` | https://github.com/BurntSushi/ripgrep (README.md at commit 3e85c6c, 2026-11-24) | MIT OR Unlicense (ripgrep's README, by Andrew Gallant; [licence](sources/ripgrep-LICENSE-MIT)). Rendered by GitHub's API from [sources/ripgrep-README.md](sources/ripgrep-README.md), a copy with relative links made absolute, and styled with [github-markdown-css](https://github.com/sindresorhus/github-markdown-css) 5.9.0 (MIT, © Sindre Sorhus) in place of GitHub's own stylesheet, which isn't ours to copy. The page around the README is left out. |
| `mdn-details.html` | https://developer.mozilla.org/en-US/docs/Web/HTML/Reference/Elements/details | [CC BY-SA 2.5](https://creativecommons.org/licenses/by-sa/2.5/) or later (prose) and CC0 (code samples), by [Mozilla Contributors](https://developer.mozilla.org/en-US/docs/Web/HTML/Reference/Elements/details/contributors.txt); see [MDN's licensing](https://developer.mozilla.org/en-US/docs/MDN/Writing_guidelines/Attrib_copyright_license). |
| `python-json.html` | https://docs.python.org/3/library/json.html | [Python Software Foundation License Version 2](https://docs.python.org/3/license.html) (examples also Zero-Clause BSD); © 2001 Python Software Foundation. |
| `readthedocs-config.html` | https://docs.readthedocs.com/platform/stable/config-file/v2.html | MIT ([Read the Docs' licence](https://github.com/readthedocs/readthedocs.org/blob/main/LICENSE)); © Read the Docs, Inc. & contributors. |
| `rfc9309-robots.html` | https://www.rfc-editor.org/rfc/rfc9309.html | Reproduced in full under BCP 78 and the [IETF Trust's Legal Provisions](https://trustee.ietf.org/license-info); © 2022 IETF Trust and the persons identified as the document authors. |
| `rust-blog-release.html` | https://blog.rust-lang.org/2026/11/12/Rust-1.100.0/ | MIT OR Apache-2.0 ([Rust project licences](https://www.rust-lang.org/policies/licenses)) |
| `rust-book-ownership.html` | https://doc.rust-lang.org/book/ch04-01-what-is-ownership.html | MIT OR Apache-2.0 ([Rust project licences](https://www.rust-lang.org/policies/licenses)) |
| `twir-681.html` | https://this-week-in-rust.org/blog/2026/12/09/this-week-in-rust-681/ | Content [CC BY-SA](https://github.com/rust-lang/this-week-in-rust#readme), code MIT; by This Week in Rust's editors and contributors. |
| `urlo-release-ub.html` | https://users.rust-lang.org/t/help-undefined-behaviour-in-release-but-not-in-debug-builds/144137 | MIT OR Apache-2.0: posts made since 2020-07-17 are, by the forum's [terms of service](https://users.rust-lang.org/tos); this thread is from December 2026. By the thread's authors. The page is mostly Discourse's 1.3 MB stylesheet. |
| `wikipedia-tarantula.html` | https://en.wikipedia.org/wiki/Tarantula | [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/); authors are listed in the article's [history](https://en.wikipedia.org/w/index.php?title=Tarantula&action=history). Saved 2026-12-08, with scripts emptied and stylesheets inlined. |

### Feeds

Saved feeds, read by the feed reader example
(`crates/render/examples/feeds.rs`) in its tests, which compare its output with
`crates/render/examples/snapshots/`. Saved as fetched, with a first comment
after the XML declaration giving the source, the date and the licence.

| File | Source | Licence |
| --- | --- | --- |
| `feeds/twir.xml` | https://this-week-in-rust.org/rss.xml (issues 680 to 683) | Content [CC BY-SA](https://github.com/rust-lang/this-week-in-rust#readme), code MIT; by This Week in Rust's editors and contributors. |

### Questions

`questions.json` has six questions for each page, with answers the page
itself states: three on its main points, and three harder ones (set `hard`):
in tables, code or footnotes, near the end, or needing two facts. Six more
(set `blind`), with the passage that answers each, were written by Claude from
the page's plain text by `scripts/qa.py questions`, without seeing any tool's
extraction. `scripts/qa.py` asks them of an LLM given only the extracted text
(success test C in [docs/GOALS.md](../../../docs/GOALS.md)); see the top of the
script for how to run it, through the Claude API or, on a Claude plan, Claude
Code. A new page gets its questions in the same change.

These files keep their own licences; they are not covered by Termantula's
`MIT OR Apache-2.0` licence. The snapshots derived from them are under the
same licence as the page they come from.

## How the pages read

Checked by reading each text snapshot at 80 columns (success test A in
[docs/GOALS.md](../../../docs/GOALS.md)). Problems found are the work queue for
milestone 6; fix one, add or update its snapshot, and strike it here.

| Page | Main content | Problems |
| --- | --- | --- |
| `github-ripgrep-readme` | good: tables, lists, code | github-markdown-css is written for GitHub's older heading markup (the anchor inside the heading), so it doesn't hide the permalink icons as github.com does; in dumps they show nothing either way. ~~Permalink anchors numbered and cut off at the left edge~~ (fixed: links with nothing shown get no number). |
| `mdn-details` | good: headings, definition lists, code | "Try it", "Result" and the compatibility table are empty (MDN draws them with scripts). Code lines wrap, as MDN's `pre-wrap` asks. |
| `python-json` | good: signatures, parameter lists, doctests | Nothing noted yet. (`basic.css`, which its stylesheet imports, was missing from the saved page until December 2026.) |
| `readthedocs-config` | good: notes, option tables, YAML examples | ~~In code listings the line numbers run into the code (`1# Read`)~~ (fixed: inline padding makes a space). ~~Extraction copies them into the code~~ (fixed: unselectable line numbers are left out). Paragraph gaps are two blank lines (24px margins, rounded up). |
| `rfc9309-robots` | good: ABNF and examples exact | Nothing noted yet. |
| `twir-681` | good: sections, link lists, events | Nothing noted yet. |
| `urlo-release-ub` | good: every post, with author, date and code | ~~Each post's number comes before its author~~ (fixed: a float in an `inline-block` stays in its text). The forum's own emoji (`:ferris_happy:`) show their codes. |

Extraction (`--extract`, in each `<name>-extract.snap`): every page gives
its article without the site's navigation. ~~Headings that are links
to themselves keep the link~~ (fixed). To do: ~~Wikipedia's species
box is a table of mixed rows~~ (fixed: a two-column table without column
headings is a list). ~~MDN's "Baseline" badge and Wikipedia's
"semi-protected" icon come before the text~~ (fixed: what a page hides in
print is left out).

Older pages:

- `wikipedia-tarantula`: the species box's geological timeline is a row of
  absolutely positioned labels that overlap into one unreadable line
  (`PreꞒ O P K N`), and which of them shows changes with the box's width.

### With JavaScript, on the live sites

The saved pages have no scripts, so this was checked live, with
`--dump --js off`, `--dump --js on` and `--dump-console` (December 2026):

- **MDN, scripts on:** its components now load (modules), and the
  compatibility table is shown, but its browser names, which browsers
  write upwards (`writing-mode`), run into each other, and a six-character
  version (`[17.2]`) into the next cell. "Try it" is empty: its editor
  (CodeMirror) needs `getSelection` and ranges. An ad box sits beside the
  contents.
- Script errors: Wikipedia none, or one when its fundraising banner is
  fetched from another site that refuses it (as in browsers); the Rust
  Book, docs.rs, Python docs and Discourse none.
- APIs the target sites' scripts use (first-load scripts only): custom
  elements (docs.rs, the Rust Book, MDN), shadow DOM (docs.rs, MDN), `Intl`
  (since removed) and `IntersectionObserver` (MDN). None uses
  `ResizeObserver`.

GitHub's own page layout and scripts are GitHub's, so the corpus has the
README only; stripping GitHub's navigation in extraction is checked by
hand on the live site. GitHub issues are left out: their comments have no
licence that allows copying them.
