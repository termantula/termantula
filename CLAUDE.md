# Termantula: Project Plan & Agent Brief

Dec 7, 2026 · @Joshua Smith

## How to use this brief

This brief is the standing instructions for an AI coding agent building Termantula with me. Give it to the agent at the start of every session, or commit it to the repo as `CLAUDE.md` / `AGENTS.md`.

**About the developer.** I am new to Rust. I can program, but ownership, borrowing, lifetimes, traits and Cargo workspaces are still unfamiliar. The project is as much about learning as about the result.

**How to work with me:**

- Work in small steps. One focused change per session, ending in code that builds, passes tests and runs.
- Explain the Rust as you go. When you use a concept for the first time (e.g. `Result` and `?`, traits, lifetimes, arenas with indices), add a short plain-English explanation in your reply.
- Prefer simple, readable code over clever code. No macros, unsafe or advanced generics unless there is a clear need and you explain why.
- Before a big design decision, propose two options with trade-offs and let me choose.
- Tell me what to run to see the change working (`cargo run -- <url>`, `cargo test`).

## Vision and scope

Termantula is a terminal web browser with its own engine, written in Rust. It parses HTML and CSS, runs layout and renders to the terminal itself. It does not wrap Chromium, Firefox or WebKit (unlike Browsh or Carbonyl).

**Goals:**

- Render the document web well: articles, docs, Wikipedia, forums, blogs, search results.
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
| URLs | `url` | Resolving relative links |
| HTML parsing | `html5ever` | Spec-compliant, handles broken markup |
| CSS parsing | `cssparser` | Low-level tokenizer from Servo; we write the cascade |
| Flex/grid layout | `taffy` | Block and inline flow are written by us |
| Text width | `unicode-width`, `unicode-segmentation` | Wide CJK and emoji cells, grapheme clusters |
| TUI | `ratatui` + `crossterm` | Rendering, input, mouse |
| Images | `image` + `ratatui-image` | Kitty / Sixel / iTerm2 / half-block auto-detection |
| JavaScript (milestone 5) | `rquickjs` or `boa_engine` | Decide when we get there |
| CLI args | `clap` |  |
| Errors | `anyhow` (binaries), `thiserror` (libraries) |  |
| Logging | `tracing` | Logs to a file, never to the terminal UI |
| Testing | `insta` | Snapshot tests |

## Architecture

The engine is a one-way pipeline. Each stage is its own crate and depends only on the stages before it:

```
URL → net → dom → style → layout → paint (display list) → tui
                                     ↑
                                                             script (later) mutates dom, triggers re-style/re-layout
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
                                                                                                 script/           JS engine + DOM bindings (milestone 5; don't create yet)
                                                                                                   src/main.rs         the termantula binary (CLI, --dump modes)
                                                                                                     tests/pages/        HTML fixtures and snapshots
                                                                                                     ```

                                                                                                     **Key design rules:**

                                                                                                     - **Arenas, not pointers.** The DOM and box tree are `Vec<Node>` addressed by `NodeId(usize)`. Avoid `Rc<RefCell<…>>`. This keeps the borrow checker simple and makes trees easy to dump and snapshot.
                                                                                                     - **Lay out in pixels, snap to cells.** Layout works in CSS pixels using a cell size (default 8×16 px, or the real size queried from the terminal). The painter converts to cell coordinates at the end.
                                                                                                     - **The engine never touches the terminal.** Only `tui` depends on `ratatui`/`crossterm`. A headless `--dump` mode must always work.
                                                                                                     - **Unknown is ignored, not fatal.** Unsupported CSS properties and HTML elements are skipped gracefully, and parse errors never crash the browser.

                                                                                                     ## Milestones

                                                                                                     Build vertically: get the whole pipeline working end to end on a tiny subset first, then widen each stage. Don't perfect one stage before the next one exists. Each milestone ends with something usable.

                                                                                                     1. **"It's a pager"**: fetch, parse and show readable text.
                                                                                                        - `termantula <url>` fetches a page and shows its text in a scrollable TUI, with headings, paragraphs and lists laid out sensibly.
                                                                                                           - Links are highlighted; Tab cycles through them, Enter follows, Backspace goes back.
                                                                                                              - `termantula --dump <url|file>` prints the rendered text to stdout with no TUI.
                                                                                                                 - `<script>`, `<style>` and `<head>` content is not shown.
                                                                                                                 2. **"It has style"**: the CSS cascade and normal flow layout.
                                                                                                                    - Author stylesheets (`<style>`, `<link rel=stylesheet>`, `style=""`) plus a built-in user-agent stylesheet.
                                                                                                                       - Selector matching (type, class, id, descendant, child, attribute, common pseudo-classes) with specificity.
                                                                                                                          - `display` (block, inline, none, list-item), `color`, `background-color`, `font-weight`, `font-style`, `text-decoration`, margin, padding, width, `text-align`, `white-space`.
                                                                                                                             - Block and inline layout with word wrapping and correct widths for wide characters.
                                                                                                                                - `--dump-layout` prints the box tree with positions.
                                                                                                                                3. **"It's a browser"**: a real UI.
                                                                                                                                   - URL bar, back/forward history, multiple tabs.
                                                                                                                                      - Vim-style keys (j/k, gg/G, / search) and link hints (press f, type letters to follow).
                                                                                                                                         - Forms: text inputs, buttons, checkboxes, selects; GET and POST submission; cookies persisted.
                                                                                                                                            - Tables rendered with box-drawing characters.
                                                                                                                                            4. **"It's pretty"**: modern layout and images.
                                                                                                                                               - Flexbox and grid via `taffy`; `position` and `float` at least approximated.
                                                                                                                                                  - Images via `ratatui-image`, with protocol auto-detection and a half-block fallback.
                                                                                                                                                     - Truecolor with a 256-colour fallback.
                                                                                                                                                     5. **"It's alive"**: JavaScript.
                                                                                                                                                        - An embedded JS engine and a minimal DOM API (`document.querySelector`, element properties, `addEventListener`, `setTimeout`, `fetch`).
                                                                                                                                                           - DOM changes trigger re-style and re-layout.
                                                                                                                                                              - A per-site toggle to switch JS off.

                                                                                                                                                              ## Testing and development process

                                                                                                                                                              Because the output is a grid of characters, our "screenshots" are plain text we can diff. Use that everywhere.

                                                                                                                                                              - **Snapshot tests:** each fixture in `tests/pages/` renders headlessly at a fixed width (80 columns) to a text grid, compared with `insta`. Add a colour/style layer to snapshots from milestone 2.
                                                                                                                                                              - **Layout dumps:** `--dump-layout` output is snapshot-tested too, so layout regressions show up as readable diffs.
                                                                                                                                                              - **Unit tests** inside each crate for parsing, selector matching, cascade order and line breaking.
                                                                                                                                                              - **Real-site corpus:** save a few real pages locally (a Wikipedia article, Hacker News, a blog, docs.rs, a news site) and snapshot them. Never hit the network in tests.
                                                                                                                                                              - **Fuzzing (later):** `cargo-fuzz` targets for the HTML-to-layout pipeline. Nothing the web sends may cause a panic.
                                                                                                                                                              - **Debug tooling early:** a key to toggle box outlines, and a panel showing the computed style of the element under the cursor.
                                                                                                                                                              - **Feature matrix:** keep `docs/SUPPORT.md` listing CSS properties and HTML elements as supported, partial or ignored. Update it in the same change as the code.
                                                                                                                                                              - **CI from day one:** a GitHub Actions workflow running `cargo fmt --check`, `cargo clippy -- -D warnings` and `cargo test` on every push.
                                                                                                                                                              - **Drive work from real pages:** pick a target site, see what breaks, fix it, add a fixture.

                                                                                                                                                              ## Rules for the agent

                                                                                                                                                              - Every change must leave `cargo build`, `cargo test`, `cargo clippy` and `cargo fmt --check` passing.
                                                                                                                                                              - Add or update a test with every behaviour change. A bug fix starts with a failing fixture.
                                                                                                                                                              - No `unwrap()` or `expect()` on anything that comes from the network or a web page. Handle the error or skip the content.
                                                                                                                                                              - No `unsafe`.
                                                                                                                                                              - Keep dependencies few. Ask before adding a crate not listed in this brief.
                                                                                                                                                              - Write doc comments (`///`) on public types and functions, saying what they do, not how.
                                                                                                                                                              - Follow the specs (WHATWG HTML, CSS 2.1, CSS Flexbox) where practical, and link the spec section in comments for non-obvious behaviour.
                                                                                                                                                              - Commit in small, logical steps with clear messages. Keep `main` always runnable.
                                                                                                                                                              - Licence: dual `MIT OR Apache-2.0`, with `LICENSE-MIT` and `LICENSE-APACHE` files.
                                                                                                                                                              - Don't publish to crates.io until I ask; the name will be claimed once milestone 1 works.
                                                                                                                                                              - If something in this brief seems wrong or blocks progress, say so and propose a change rather than silently working around it.

                                                                                                                                                              ## First task

                                                                                                                                                              The repo `github.com/termantula/termantula` exists. Start milestone 1 with the smallest end-to-end slice, in this order, checking in with me after each step:

                                                                                                                                                              - [ ] **Set up the workspace.** Convert the repo to a Cargo workspace with the `net`, `dom`, `layout` and `tui` crates (the others come later). Add a `.gitignore`, the licence files, a short `README.md` and the CI workflow. Explain what a workspace is and how the crates depend on each other.
                                                                                                                                                              - [ ] **Fetch.** In `net`, a function that fetches a URL and returns the body as a string, following redirects. Also accept a local file path, for tests.
                                                                                                                                                              - [ ] **Parse.** In `dom`, parse the HTML with `html5ever` into our own arena-based tree (`Vec<Node>` plus `NodeId`). Explain the arena pattern and why we use it.
                                                                                                                                                              - [ ] **Dump text.** Walk the tree and produce wrapped plain text at a given width, treating block elements as line breaks, skipping `script`/`style`/`head` and numbering links like `[1]`. Wire it to `termantula --dump <url>`.
                                                                                                                                                              - [ ] **First snapshot test.** Add `tests/pages/basic.html` and an `insta` snapshot of its dump.
                                                                                                                                                              - [ ] **Minimal TUI.** In `tui`, show the dumped text in a scrollable ratatui view (j/k, arrows, q to quit). Following links comes next.

                                                                                                                                                              When this is done, `termantula --dump https://example.com` and `termantula https://example.com` both work, and CI is green.
                                                                                                                                                              