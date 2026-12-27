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

Termantula is a browser engine of its own, written in Rust: it parses HTML and CSS, runs layout and renders, without wrapping Chromium, Firefox or WebKit (unlike Browsh or Carbonyl). **Vision: the best lightweight engine for understanding the document web** (articles, technical docs, Wikipedia, blogs, forums, READMEs, RFCs, search results). It is a foundation for a terminal reader (the first consumer), an extractor of clean Markdown and JSON for people and agents, and other programs that embed it.

**Prove the engine first; expand its applications second.** Priorities, in order of the milestones: rendering reliability, document extraction, library usability, AI use-case validation. Principles: correctness over breadth; add a web-platform feature only when a target page needs it (and remove ones none needs); test against the corpus of real pages; treat pages, scripts and their text as untrusted all the way to the terminal; measure before claiming; build for actual consumers. The detail, target sites, success tests and decisions are in [`docs/GOALS.md`](docs/GOALS.md); keep it up to date. **Judge work by one question: does it make a target page render or extract better?**

**Goals:**

- Render the document web well, and extract its main content as Markdown, text or JSON (`--extract`, separate from `--dump`, which stays a faithful rendering). Extraction works from the DOM and computed styles, not the painted grid.
- A keyboard-first terminal reader: Vim-style navigation, link hints, tabs, history, a URL bar; images via Kitty, Sixel or iTerm2, with a half-block fallback.
- An engine that knows nothing about terminals: it outputs a display list, and the terminal is just one frontend.

**Non-goals (for now):**

- Chromium-level compatibility and web applications (Google Docs, Figma).
- General browser automation, an MCP server, Python or Node.js bindings, a plugin architecture. (Deferred, not ruled out; see `docs/GOALS.md`.)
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
| Emoji | `emojis` | Emoji images (`alt=":smile:"`) shown as characters |
| JavaScript | `rquickjs` | QuickJS; DOM shims in `crates/script/src/*.js` |
| CLI args | `clap` |  |
| JSON | `serde` + `serde_json` | `--extract=json` output |
| XML | `roxmltree` | RSS and Atom in the feed reader example only (a dev-dependency); already in the build through `resvg` |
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
    extract/          main content as Markdown (--extract), from dom + computed styles
    render/           HTML at hand to text, offline, for programs that embed it (no scripts or network)
    engine/           a Page: load, restyle, relayout, hit-testing, events
    tui/              ratatui frontend: grid painter, input, tabs, link hints, images
    script/           JS engine (QuickJS) + DOM bindings
  src/main.rs         the termantula binary (CLI, --dump modes)
  tests/pages/        HTML fixtures and snapshots
```

**Key design rules:**

- **Arenas, not pointers.** The DOM and box tree are `Vec<Node>` addressed by `NodeId(usize)`. Avoid `Rc<RefCell<…>>`. This keeps the borrow checker simple and makes trees easy to dump and snapshot.
- **Lay out in pixels, snap to cells.** Layout works in CSS pixels using a cell size (default 8×16 px, or the real size queried from the terminal). The painter converts to cell coordinates at the end; vertical gaps (margins, padding) are rounded to whole lines in layout, so equal gaps look equal.
- **The engine never touches the terminal.** Only `tui` depends on `ratatui`/`crossterm`. A headless `--dump` mode must always work.
- **Unknown is ignored, not fatal.** Unsupported CSS properties and HTML elements are skipped gracefully, and parse errors never crash the browser.

## Milestones

Each milestone ends with something usable, and releases follow milestones, not dates. Milestones 1–8 are done: 1 pager (fetch, parse, text, `--dump`), 2 style (cascade, block and inline layout), 3 browser (URL bar, history, tabs, link hints, forms, tables), 4 pretty (flex, grid, floats, position, images, truecolor), 5 alive (JavaScript via QuickJS, per-site toggle), 6 extraction, 7 library, 8 AI validation.

6. **Extraction** (done): `termantula --extract` gives the main content as Markdown, text or JSON. Rendering reliability is the work it pulls in: grow the corpus to every kind of target site and fix what renders badly. Test C's questions (`scripts/qa.py`; `--via claude-code` runs on a Claude plan) all pass.
7. **Library** (done): the engine used by one external program: `termantula-render`, used by the feed reader example.
8. **AI validation** (done): extraction quality, tokens, speed and memory measured against Readability and trafilatura (`scripts/qa.py`, `scripts/bench.py`). Decision: the command line is the integration for agents; an MCP server stays deferred.

Later: terminal-reader polish (form fields edited in place, box outlines, a computed-style panel). Until then, `--dump-styles` and `--dump-layout` are the debug tools. Exit criteria for each milestone are in `docs/GOALS.md`.

## Testing and development process

Because the output is a grid of characters, our "screenshots" are plain text we can diff. Use that everywhere.

- **Snapshot tests:** each fixture in `tests/pages/` renders headlessly at a fixed width (80 columns) to a text grid, compared with `insta`.
- **Layout dumps:** `--dump-layout` output is snapshot-tested too, so layout regressions show up as readable diffs.
- **Unit tests** inside each crate for parsing, selector matching, cascade order and line breaking.
- **Real-site corpus:** save a few real pages locally (a Wikipedia article, Hacker News, a blog, docs.rs, a news site) and snapshot them. Never hit the network in tests.
- **Fuzzing:** `cargo-fuzz` targets in `fuzz/` (`render`, `extract`), run by hand on nightly; CI checks they compile. Nothing the web sends may cause a panic.
- **Feature matrix:** keep `docs/SUPPORT.md` listing CSS properties, HTML elements and JS APIs as supported, partial or ignored, each with a note of at most 200 characters. Fuller notes (edge cases, approximations) go in `docs/support/<area>.md`, wrapped at 80 columns, under a heading named like the row. Update both in the same change as the code.
- **CI from day one:** a GitHub Actions workflow running `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` and `cargo doc` (warnings as errors) on every push.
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

- Every change must leave the CI checks passing: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps`. (Plain `cargo test` at the root skips most crates.)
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
