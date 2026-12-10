# Termantula: Project Plan & Agent Brief

Dec 7, 2026 · @Joshua Smith

## How to use this brief

This brief is the standing instructions for an AI coding agent building Termantula with me.

**About the developer.** I am new to Rust. I can program, but ownership, borrowing, lifetimes, traits and Cargo workspaces are still unfamiliar. The project is as much about learning as about the result.

**How to work with me:**

- Work in small steps. One focused change per session, ending in code that builds, passes tests and runs.
- Explain the Rust as you go. When you use a concept for the first time (e.g. `Result` and `?`, traits, lifetimes, arenas with indices), add a short plain-English explanation in your reply.
- Prefer simple, readable code over clever code. No macros, unsafe or advanced generics unless there is a clear need and you explain why.
- Before a big design decision, propose two options with trade-offs and let me choose.
- Tell me what to run to see the change working (`cargo run -- <url>`, `cargo test`).

## Vision and scope

Termantula is a terminal web browser with its own engine, written in Rust. It parses HTML and CSS, runs layout and renders to the terminal itself. It does not wrap Chromium, Firefox or WebKit (unlike Browsh or Carbonyl).

**Identity:** an engine of our own for document-style pages (articles, technical docs, Wikipedia, blogs, forums, READMEs, RFCs, search results), with three uses:

1. **A terminal reader:** cleaner than classic text browsers, far lighter than Chromium-based ones.
2. **A text extractor:** clean text and Markdown for people, scripts and LLM agents, without headless Chromium.
3. **A library:** the engine crates render HTML for other programs (mail clients, doc viewers, feed readers).

It is not a lighter, incomplete Chromium. **Judge work by one question: does it make a target page read better?** Add a web-platform API or CSS feature when a page in the target set needs it, not for completeness. The target sites, success tests and open decisions are in [`docs/GOALS.md`](docs/GOALS.md); keep it up to date.

**Goals:**

- Render the document web well: articles, docs, Wikipedia, forums, blogs, search results.
- Extract a page's main content as clean text, Markdown or JSON (a mode separate from `--dump`, which stays a faithful rendering).
- A keyboard-first TUI: Vim-style navigation, link hints, tabs, history, a URL bar.
- A hybrid renderer: text as terminal cells, plus real images via the Kitty graphics protocol or Sixel, with a half-block fallback.
- An engine that knows nothing about terminals: it outputs a display list, and the terminal is just one frontend.

**Non-goals (for now):**

- Full web compatibility. Heavy web apps (Google Docs, Figma) are out of scope.
- Video, audio, WebGL, WebAssembly, extensions, sync.
- Writing our own HTTP, TLS, HTML tokenizer or JS interpreter. Use well-tested crates for these.

## Technology choices

Rust (stable, 2024 edition) throughout. Use existing crates for solved problems and write the parts that make the browser ours: style resolution, layout and rendering. Check each crate's current version on crates.io before adding it.

| Area | Choice | Notes |
| --- | --- | --- |
| HTTP + TLS | `reqwest` (with `rustls`) | Start with the blocking client; move to async later if needed |
| Cookies | `cookie_store` | Sent and stored by `net` itself, for `SameSite`; persisted as JSON in the user data folder |
| URLs | `url` | Resolving relative links |
| HTML parsing | `html5ever` | Spec-compliant, handles broken markup |
| CSS parsing | `cssparser` | Low-level tokenizer from Servo; we write the cascade |
| Flex/grid layout | `taffy` | Block and inline flow are written by us |
| Text width | `unicode-width`, `unicode-segmentation` | Wide CJK and emoji cells, grapheme clusters |
| TUI | `ratatui` + `crossterm` | Rendering, input, mouse |
| Images | `image` + `ratatui-image` | Kitty / Sixel / iTerm2 / half-block auto-detection |
| SVG | `resvg` | Without its `text` and `raster-images` features; images inside SVGs may only come from `data:` URLs, never local files |
| JavaScript | `rquickjs` | QuickJS; DOM shims in `crates/script/src/*.js` |
| CLI args | `clap` |  |
| Errors | `anyhow` (binaries), `thiserror` (libraries) |  |
| Logging | `tracing` | Logs to a file, never to the terminal UI |
| Testing | `insta` | Snapshot tests |

## Architecture

The engine is a one-way pipeline. Each stage is its own crate and depends only on the stages before it:

```
URL → net → dom → style → layout → paint (display list) → tui
                                     ↑
                                     script mutates dom, triggers re-style/re-layout
```

Cargo workspace layout:

```
termantula/
  Cargo.toml          workspace root
  crates/
    net/              fetching, redirects, cookies, URL resolution
    dom/              DOM tree (arena), html5ever glue
    style/            CSS parsing, selector matching, cascade, computed styles
    layout/           box tree; block, inline and flex/grid → positioned fragments
    paint/            fragments → display list (text runs, boxes, borders, images)
    engine/           a Page: load, restyle, relayout, hit-testing, events
    tui/              ratatui frontend: grid painter, input, tabs, link hints, images
    script/           JS engine (QuickJS) + DOM bindings
  src/main.rs         the termantula binary (CLI, --dump modes)
  tests/pages/        HTML fixtures and snapshots
```

**Key design rules:**

- **Arenas, not pointers.** The DOM and box tree are `Vec<Node>` addressed by `NodeId(usize)`. Avoid `Rc<RefCell<…>>`. This keeps the borrow checker simple and makes trees easy to dump and snapshot.
- **Lay out in pixels, snap to cells.** Layout works in CSS pixels using a cell size (default 8×16 px, or the real size queried from the terminal). The painter converts to cell coordinates at the end.
- **The engine never touches the terminal.** Only `tui` depends on `ratatui`/`crossterm`. A headless `--dump` mode must always work.
- **Unknown is ignored, not fatal.** Unsupported CSS properties and HTML elements are skipped gracefully, and parse errors never crash the browser.

## Milestones

Each milestone ends with something usable.

Milestones 1–5 are done: 1 pager (fetch, parse, text, `--dump`), 2 style (cascade, block and inline layout), 3 browser (URL bar, history, tabs, link hints, forms, tables), 4 pretty (flex, grid, floats, position, images, truecolor), 5 alive (JavaScript via QuickJS, per-site toggle).

6. **"It's polished"**: rough edges, once the core works.
   - Form fields edited in place, with a cursor, instead of in a prompt on the bottom row; a `textarea` shows and edits its lines.
   - Debug tools in the viewer: a key to toggle box outlines, and a panel showing the computed style of the element under the cursor. (Until then, `--dump-styles` and `--dump-layout` cover this.)

## Testing and development process

Because the output is a grid of characters, our "screenshots" are plain text we can diff. Use that everywhere.

- **Snapshot tests:** each fixture in `tests/pages/` renders headlessly at a fixed width (80 columns) to a text grid, compared with `insta`.
- **Layout dumps:** `--dump-layout` output is snapshot-tested too, so layout regressions show up as readable diffs.
- **Unit tests** inside each crate for parsing, selector matching, cascade order and line breaking.
- **Real-site corpus:** save a few real pages locally (a Wikipedia article, Hacker News, a blog, docs.rs, a news site) and snapshot them. Never hit the network in tests.
- **Fuzzing (later):** `cargo-fuzz` targets for the HTML-to-layout pipeline. Nothing the web sends may cause a panic.
- **Debug tooling early:** `--dump-styles` and `--dump-layout` now; in-viewer box outlines and a computed-style panel in milestone 6.
- **Feature matrix:** keep `docs/SUPPORT.md` listing CSS properties, HTML elements and JS APIs as supported, partial or ignored, each with a note of at most 200 characters. Fuller notes (edge cases, approximations) go in `docs/support/<area>.md`, wrapped at 80 columns, under a heading named like the row. Update both in the same change as the code.
- **CI from day one:** a GitHub Actions workflow running `cargo fmt --check`, `cargo clippy -- -D warnings` and `cargo test` on every push.
- **Drive work from real pages:** pick a target site from `docs/GOALS.md`, see what breaks, fix it, add a fixture.

## Working efficiently

Large files and long docs cost tokens on every change. Keep reads and output small:

- **Search, then read a range.** Find the symbol with a search, then read only the lines around it. Don't read a whole file over ~300 lines unless the change really spans it.
- **Edit with short, unique anchors.** Don't re-read a file after editing it. In `docs/SUPPORT.md`, find the row with a search and change only the sentence that changed.
- **Run checks quietly.** `cargo test -q --workspace 2>&1 | grep -E "^test .*FAILED|panicked|^error|test result: FAILED"` prints nothing when all pass; look closer only when it does. Same for clippy: `-q`, and read only the errors.
- **Look at diffs, not files.** `git diff --stat`, then the diff of the files that matter. For snapshot changes, check the changed lines, not the whole snapshot.
- **Don't paste big output into replies.** Summarise, and give the command to see it.
- **Write facts once.** `docs/SUPPORT.md` gets a short line, `docs/support/<area>.md` the detail; README links rather than repeats. Search the detail file for the heading rather than reading it whole.

## Rules for the agent

- Every change must leave the CI checks passing: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`. (Plain `cargo test` at the root skips most crates.)
- Add or update a test with every behaviour change. A bug fix starts with a failing fixture.
- No `unwrap()` or `expect()` on anything that comes from the network or a web page. Handle the error or skip the content.
- No `unsafe`.
- Keep dependencies few. Ask before adding a crate not listed in this brief.
- Write doc comments (`///`) on public types and functions, saying what they do, not how.
- Follow the specs (WHATWG HTML, CSS 2.1, CSS Flexbox) where practical, and link the spec section in comments for non-obvious behaviour.
- Match what other browsers do where practical. When a simpler approximation is the only way forward for now, say what it differs in, and record it in `docs/support/<area>.md`.
- Commit in small, logical steps with clear messages. Keep `main` always runnable.
- **Until the first stable release, push finished work straight to `main`.** When a step is done and `cargo build`, `cargo test`, `cargo clippy` and `cargo fmt --check` all pass, push it to `main` without asking and without a pull request. Do the work on the session's branch first if one is assigned, then push the same commits to `main`. If `main` has commits you don't have, merge them in and re-run the checks before pushing. Never force-push `main`. I will remove this rule when the first stable release is out.
- Licence: dual `MIT OR Apache-2.0`, with `LICENSE-MIT` and `LICENSE-APACHE` files.
- Don't publish a release to crates.io until I ask.
- If something in this brief seems wrong or blocks progress, say so and propose a change rather than silently working around it.
