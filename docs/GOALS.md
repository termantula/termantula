# Goals and success tests

What Termantula is for, and how we will know it works. `CLAUDE.md` gives
the short version. This file has the detail and the tests. When a goal or
test changes, change it here.

## Identity

Termantula is **an engine of its own for document-style web pages**:
articles, technical documentation, Wikipedia, blogs, forums, READMEs, RFCs,
changelogs and search results. The engine has three uses:

1. **A terminal reader.** A keyboard-first browser for reading documents in
   the terminal: cleaner than classic text browsers, and far lighter than
   browsers that embed Chromium.
2. **A text extractor.** Clean, well-structured text and Markdown from
   document pages, for people, scripts and LLM agents. One binary, with a
   real CSS cascade, layout and light JavaScript, so pages that defeat plain
   HTML-to-text converters still come out right, without headless Chromium.
3. **A library.** The engine crates turn HTML into a styled grid or
   Markdown for other programs, such as mail clients, documentation viewers
   and feed readers, which today shell out to w3m or lynx.

All three share one core: rendering a document's structure well. Work that
improves that core helps all three.

**What Termantula is not:** a lighter, incomplete Chromium. Web-app
compatibility is out of scope. A web-platform API (a DOM interface, a CSS
feature) is worth adding when a page in the target set needs it, not for
completeness.

## Target sites

The pages we judge ourselves by, each with a saved copy in
`tests/pages/real/`:

| Kind | Sites | In the corpus |
| --- | --- | --- |
| Encyclopedia | Wikipedia | yes |
| API docs | docs.rs | yes |
| Books and guides | the Rust Book (mdBook) | yes |
| Blogs | the Rust blog | yes |
| Reference docs | MDN | not yet |
| Code hosting | a GitHub README, a GitHub issue | not yet |
| Forums | a Discourse thread | not yet |
| Standards | an IETF RFC | not yet |
| Other doc generators | Sphinx / Read the Docs, a static-site blog | not yet |

## Success tests

Each test says how it is checked: **CI** (in `cargo test`), **script** (a
script in `scripts/`, run by hand or now and then, never on the network in
CI) or **manual**.

### A. Rendering and readability

- Every corpus page has a snapshot of its dump, and of its styled grid
  (with colours) from milestone 2 on. **CI**
- On each corpus page, the main content is readable at 80 columns. Headings,
  lists and paragraphs keep their structure, code blocks keep their line
  breaks and indentation, and tables stay tables (or degrade to something
  readable when too wide). **Manual**, recorded per page in
  `tests/pages/real/README.md`.
- Text stays readable on both dark and light terminals: no foreground
  colour too close to the background. **CI** (a contrast check on the
  styled snapshots)

### B. Interaction

- Link hints label every visible link on the densest corpus page, and open
  links in the same tab, a new tab or a background tab. **CI** (tui tests)
- Find-in-page highlights every match and jumps between them. **CI**
- Search boxes and simple filter forms on the target sites can be used and
  submitted. **Manual**
- Tabs, history and scroll positions come back after a restart. **CI**

### C. Text extraction

- `--dump` stays a faithful rendering of the whole page. It is the basis
  of the snapshot tests and is not changed to drop content.
- A separate mode extracts the main content: no nav, sidebars, footers or
  cookie banners. It outputs plain text, Markdown, or JSON (title, main
  content, key links). Snapshotted on every corpus page. **CI**
- Each corpus page has a small checked-in set of questions and answers.
  An LLM given only the extracted text answers them correctly. **Script**,
  run when extraction changes, never in CI.

### D. JavaScript policy

- The documentation patterns the target sites use work with JS on:
  expanding and collapsing sections, tables of contents, light search UIs.
  **Manual**, plus fixtures for each pattern. **CI**
- Per-site JS choices persist and are easy to change (already true: the `J`
  key and `javascript.txt`).
- Every corpus page is readable with JS off. **CI** (snapshots with `--js off`)

### E. Performance

- A benchmark script records, for each corpus page, the time to the first
  text and the peak memory (RSS), for `--dump` and the viewer.
  **Script**, with the numbers kept in `docs/BENCHMARKS.md`; a change
  that makes any number more than 20% worse needs a reason.
- Images and late resources never delay the first text (already true for
  images).
- The longest corpus page scrolls without visible lag. **Manual**

### F. Reliability

- Nothing on a corpus page, or anything the fuzzer finds, causes a panic or
  a hang. **CI** (corpus), and fuzzing once it exists.
- Cookies keep logins between runs (already true).
- When something is unsupported or fails, the status bar or dump says so
  in plain words.

## Definition of success

- A technical user can read Wikipedia, project documentation and technical
  articles in Termantula as their default way, without often switching to a
  graphical browser for readability or basic interaction.
- People and agents prefer its extracted text to a headless browser for
  document tasks.
- At least one other program uses the engine as a library to show HTML.

## Decisions

- **JavaScript default** (Dec 2026): on in the viewer, as in other
  browsers, with per-site choices; off in dumps and extraction, unless
  `--js on`, so their output is fast and repeatable. (`--dump-console`
  runs scripts, as it is about them.)
