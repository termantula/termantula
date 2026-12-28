# Goals and success tests

What Termantula is for, how we get there, and how we will know it works.
`CLAUDE.md` gives the short version. When a goal, milestone or test
changes, change it here.

## Vision

**The best lightweight engine for understanding the document web.**

Termantula is a browser engine of its own, in Rust, for document-style
pages: articles, technical documentation, Wikipedia, blogs, forums,
READMEs, RFCs, changelogs and search results. It renders them, understands
their structure and extracts their content, without the weight of a
graphical browser. It is a foundation for three kinds of program:

1. **A terminal reader**, the first consumer: a keyboard-first browser,
   cleaner than classic text browsers and far lighter than ones built on
   Chromium.
2. **An extractor**: clean Markdown, text or JSON from document pages, for
   people, scripts and LLM agents, without headless Chromium.
3. **Embedded rendering**: the engine crates used by other programs (mail
   clients, documentation viewers, feed readers) that today shell out to
   w3m or lynx.

**Prove the engine first; expand its applications second.** Termantula is
not a lighter, incomplete Chromium, and not a browser automation platform.

## Priorities

1. **Rendering reliability.** Make what exists dependable before adding
   more: correctness over breadth, a growing corpus of real pages,
   benchmarks, diagnostics and regression tests.
2. **Document extraction.** Useful without the terminal: main content as
   Markdown and JSON, keeping headings, links, tables and code. Extraction
   works from the document's structure (the DOM and computed styles, with
   layout to tell main content from sidebars), not from the painted grid.
3. **Library usability.** A clear API, configuration and lifecycle, good
   errors and docs, designed around one real external program. No promise
   of stability until a second consumer uses it.
4. **AI use-case validation.** Find out, with numbers, whether Termantula
   is better for agents than the alternatives: extraction quality, tokens,
   speed. Build integrations only when the numbers justify them.

## Principles

1. **Correctness over breadth.** Improve what exists before widening
   browser compatibility.
2. **Selective implementation.** Add a web-platform feature (a DOM API, a
   CSS property) when a page in the target set needs it, and remove ones
   none needs.
3. **Reuse sensibly.** Use established crates where they make engineering
   sense (see the technology table in `CLAUDE.md`).
4. **Test against reality.** Judge every change by the corpus of real pages.
5. **Security throughout.** Web pages, their scripts and their text are
   untrusted, all the way to the terminal (see tests G).
6. **Measure before claiming.** Compare with other browsers and extraction
   tools before saying Termantula is lighter, faster or better.
7. **Build for actual consumers.** No speculative APIs or integrations.

**Deferred** (not ruled out for ever, but not now): Chromium-level
compatibility; general browser automation; an MCP server; Python and
Node.js bindings; a plugin architecture; web-application support.

## Milestones

Milestones 1–5 (pager, style, browser, pretty, alive) are done. From here,
releases follow milestones, not dates.

6. **Extraction** (done, Dec 2026). `termantula --extract <url|file>`
   gives the main content as Markdown, text or JSON (title, content, key
   links). Rendering reliability is the work this pulls in: the corpus
   grows to every kind of target site, and what renders badly is fixed.
   Done when every corpus page passes tests A, C and G, with extraction
   snapshots in CI. Test C's questions were first run on Dec 26, 2026:
   all 33 answered right (see test C).
7. **Library** (done, Dec 2026). The engine used by one external
   program, with the API, configuration and docs that program needs. The
   program is the feed reader example (see Decisions), on
   `termantula-render`: it renders items to text with their styles, and is
   tested on a saved real feed. Its docs build without warnings, checked
   in CI.
8. **AI validation** (done, Dec 2026). Measured extraction quality and
   token use against other tools on real research and documentation tasks
   (tests C and E); integrations only if those numbers justify them.
   Quality and tokens against trafilatura and Readability are measured
   (test C), and so are speed and memory, in `docs/BENCHMARKS.md` (test
   E). The command line is the integration for now (see Decisions).

**Later:** polishing the terminal reader (form fields edited in place, a
`textarea` that shows its lines, box outlines and a computed-style panel).

## Target sites

The pages we judge ourselves by, each with a saved copy in
`tests/pages/real/`:

| Kind | Sites | In the corpus |
| --- | --- | --- |
| Encyclopedia | Wikipedia | yes |
| API docs | docs.rs | yes |
| Books and guides | the Rust Book (mdBook) | yes |
| Blogs | the Rust blog | yes |
| Reference docs | MDN | yes |
| Code hosting | a GitHub README (content only) | yes |
| | a GitHub issue | no: comments can't be copied (see the corpus README) |
| Forums | a Discourse thread (users.rust-lang.org) | yes |
| Standards | an IETF RFC | yes |
| Other doc generators | Sphinx (Python docs) | yes |
| | Read the Docs (Sphinx, its own theme) | yes |
| | a static-site blog (This Week in Rust, Pelican) | yes |
| Search results | DuckDuckGo Lite (the viewer's search) | as a fixture of our own, `tests/pages/search-results.html`: results are other sites' text |

## Success tests

Three questions sum them up: **is it lighter and faster** (E), **does it
render and extract accurately** (A, C, D), and **is it useful to other
programs** (milestone 7)?

Each test says how it is checked: **CI** (in `cargo test`), **script** (a
script in `scripts/`, run by hand or now and then, never on the network in
CI) or **manual**.

### A. Rendering and readability

- Every corpus page has a snapshot of its dump, and of its styled grid
  (with colours). **CI**
- On each corpus page, the main content is readable at 80 columns. Headings,
  lists and paragraphs keep their structure, code blocks keep their line
  breaks and indentation, and tables stay tables (or degrade to something
  readable when too wide). **Manual**, recorded per page in
  `tests/pages/real/README.md`.
- Text stays readable on both dark and light terminals: no foreground
  colour too close to the background. **CI** (every text cell of every
  test page, as the viewer draws it, has WCAG contrast of at least 4.5)

### B. Interaction (the terminal reader)

- Link hints label every visible link on the densest corpus page, and open
  links in the same tab, a new tab or a background tab. **CI** (tui tests)
- Find-in-page highlights every match and jumps between them. **CI**
- Search boxes and simple filter forms on the target sites can be used and
  submitted. **Manual**
- Tabs, history and scroll positions come back after a restart. **CI**

### C. Extraction

- `--dump` stays a faithful rendering of the whole page. It is the basis
  of the snapshot tests and is not changed to drop content.
- `--extract` gives the main content: no nav, sidebars, footers or cookie
  banners; headings, links, lists, tables and code kept. Markdown, text or
  JSON (title, content, key links). Snapshotted on every corpus page. **CI**
- Each corpus page has a small checked-in set of questions and answers
  (`tests/pages/real/questions.json`). An LLM given only the extracted
  text answers them correctly. **Script** (`scripts/qa.py ask`), run when
  extraction changes, never in CI.
- Tokens: the extracted Markdown of each corpus page is counted and
  compared with the output of other extraction tools, for the same
  answers. **Script** (`scripts/qa.py tokens`; for now against the raw
  HTML and `--dump`, whose answers `ask --form` gives too)

Last run, Dec 26, 2026, Claude Opus 5.6 through Claude Code
(`scripts/qa.py --via claude-code`), on the 11 corpus pages, in three sets
of 33: on each page's main points (main) and harder ones (in tables, code
or footnotes, near the end, or needing two facts), both picked by hand, and
blind ones that Claude wrote from each page's plain text (`qa.py
questions`: the HTML without markup, scripts or styles, no tool's
extraction), each with its passage checked in the page. Tokens are
estimates, from what each request used; raw HTML is not yet counted.

| Given | Main | Hard | Blind | Tokens | Misses |
| --- | --- | --- | --- | --- | --- |
| `--extract` | 33/33 | 33/33 | 66/66 | 128,000 | |
| Readability 0.6 + turndown | 32/33 | 30/33 | 63/66 | 138,000 | the forum's replies |
| trafilatura 2.4 (Markdown) | 29/33 | 26/33 | 59/66 | 120,000 | forum replies, a newsletter's lists, parts of the RFC, a list in a README |
| `--dump` | not asked | | | 172,000 | |

Termantula's extraction keeps a thread's replies and a newsletter's link
lists, which the others drop; on the forum page that costs 43% more tokens
than Readability, and answers the questions the others can't.

The main and hard questions were picked while reading Termantula's
extraction, so they favour it: content it drops could not become a
question. The blind ones remove that bias, and give the same order. They
are still written, answered and graded by one model, Claude Opus 5.6.

### D. JavaScript

- The documentation patterns the target sites use work with JS on:
  expanding and collapsing sections, tables of contents, light search UIs.
  **Manual**, plus fixtures for each pattern. **CI**
- Per-site JS choices persist and are easy to change (already true: the `J`
  key and `javascript.txt`).
- Every corpus page is readable with JS off. **CI** (snapshots with `--js off`)
- A web-platform API that no corpus page needs, with JS on, is a candidate
  for removal.

### E. Performance

- A benchmark script records, for each corpus page, the time to the first
  text and the peak memory (RSS), for `--dump`, `--extract` and the viewer,
  and the same for other browsers and extraction tools.
  **Script** (`scripts/bench.py`), with the numbers kept in
  `docs/BENCHMARKS.md`; a change that makes any number more than 20%
  worse needs a reason. The viewer is timed in a pseudo-terminal, until a
  word of the page's text is on screen.
- Images and late resources never delay the first text (already true for
  images).
- The longest corpus page scrolls without visible lag. **Manual**

### F. Reliability

- Nothing on a corpus page, or anything the fuzzer finds, causes a panic or
  a hang. **CI** (corpus), and fuzzing by hand (`fuzz/`, see the README).
- Cookies keep logins between runs (already true).
- When something is unsupported or fails, the status bar or dump says so
  in plain words.

### G. Security

- No text from a page (content, title, `alt`, URLs, form values, console
  messages) reaches the terminal or a dump as control characters or escape
  sequences. **CI** (`tests/pages/control-characters.html`: every page's
  dump and extraction is checked for them)
- A web page can't read local files, and its scripts can't reach other
  sites except as the Fetch standard's CORS rules allow. **CI**
- Every limit on untrusted input is tested: script time and memory, sizes
  of fetched resources, nesting depth, numbers of requests. **CI**
- An audit of these, recorded in `docs/SECURITY.md`, before the first
  stable release. **Manual**

## Decisions

- **JavaScript default** (Dec 2026): on in the viewer, as in other
  browsers, with per-site choices; off in dumps and extraction, unless
  `--js on`, so their output is fast and repeatable. (`--dump-console`
  runs scripts, as it is about them.)
- **Strategy** (Dec 2026): an engine first, with extraction as the next
  deliverable and the terminal reader as its first consumer; the
  priorities, principles and milestones above.
- **Removing JS features** (Dec 2026): decided by the corpus, not by
  category. Custom elements and shadow DOM stay (docs.rs, the Rust Book and
  MDN use them). `Intl` was removed: only MDN's scripts use it, and they
  can't run yet; pages with scripts start about 6 ms faster without it.
- **Vertical gaps in whole lines** (Dec 2026): layout rounds margins,
  padding and the offsets of flex and grid items to whole lines, rather than
  leaving the painter to round each line's position. The same CSS then
  makes the same gap anywhere on a page (an RFC's headings had a blank line
  under some and none under others). Layout dumps no longer match browsers'
  pixels exactly above and below boxes.
- **Main content by landmarks** (Dec 2026): `--extract` takes the element
  the page marks as its main content (`<main>`, `role="main"`, or its only
  `<article>`), or else the `<body>`, and leaves out navigation, sidebars,
  page headers and footers inside it. Seven of the nine corpus pages mark
  their content. Scoring blocks by their text and links, as Firefox's
  Reader View does, was not chosen: it needs many tuned numbers, and is
  hard to explain when it picks wrongly.
- **Extraction formats** (Dec 2026): one flag with an optional value,
  `--extract[=markdown|text|json]`, rather than a separate `--format` that
  does nothing alone. JSON is written with `serde_json` (already built for
  the cookie store), so its escaping is not ours to get wrong.
- **Clutter by print styles** (Dec 2026): extraction also leaves out
  what the page hides when printed, which is how sites mark edit links,
  badges and feedback forms (six of the nine corpus pages have print
  styles). A list of known class names was not chosen: it guesses per
  site. Extraction takes about 20% longer for the second styling.
- **Script time in dumps** (Dec 2026): with `--js on`, each timer or
  request callback may run for 2 seconds, as a script in the page may, and
  all of them for 10 seconds together. At 100 ms each, Wikipedia's module
  loading was cut off and its navboxes stayed open; with 2 seconds the dump
  takes no longer, as the work simply finishes. A page that keeps working
  can make a dump up to 10 seconds slower.
- **First library consumer** (Dec 2026): milestone 7 is built around a
  small feed reader, `crates/render/examples/feeds.rs`, which renders each
  RSS or Atom item's HTML to text, as mail clients and feed readers shell
  out to w3m or lynx for. It drives an offline API, `render(html, base,
  options)`: nothing fetched, no scripts, nothing that touches a terminal.
  A research fetcher (networked, with fetch settings and errors) was the
  other choice, left for milestone 8. The reader is a Cargo example rather
  than a separate repository, so CI builds and tests it on every push;
  it may use only the engine's public API. Settings are builder methods
  on `RenderOptions` (`.columns(72)`), so new ones never break callers.
- **A crate for offline rendering** (Dec 2026): `render` lives in its own
  crate, `termantula-render` (dom, style, layout, paint), so a program that
  only shows HTML it has builds 91 crates rather than the engine's 197:
  no QuickJS (compiled from C) and no TLS stack. The engine re-exports it.
  Keeping it a module of the engine, with the viewer's names moved aside,
  was the other choice. The two paths from HTML to text (`render` and the
  engine's `Page`) are checked to agree on every test page.
- **No integration for agents yet** (Dec 2026): milestone 8 measured
  `--extract` against Readability and trafilatura (test C, test E): it
  answers the most questions, in fewer tokens than Readability, and is
  the fastest. Agents can already run it as a command, so the command line
  is the integration, documented in the README ("Using Termantula from an
  agent"). An MCP server was the other choice; it stays deferred until an
  agent's user asks for one.
