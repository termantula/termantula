# Changelog

What changed in each release. All crates share one version.

## 0.4.0 (2026-12-27)

Milestones 6 (extraction), 7 (library) and 8 (AI validation).

### Extraction

- `--extract` prints a page's main content as Markdown: the element its
  landmarks mark as main, without navigation, sidebars, footers, heading
  permalinks, code listings' line numbers or what the page hides in print.
  `--extract=text` gives plain text, and `--extract=json` the URL, title,
  Markdown and links.
- `--base-url` gives a saved page its real address, so its links resolve.
- Two-column tables without headings become lists of facts; emoji images
  become their emoji.
- The README says how agents can use it ("Using Termantula from an agent").

### Library

- New crate `termantula-render`: HTML you already have to text, offline,
  without the network or a JavaScript engine (about 90 crates to build),
  as plain text or styled spans. A feed reader example uses it.
- New crate `termantula-extract`, used by `--extract`.

### Rendering

- Vertical gaps are whole lines, so equal gaps look equal; bottom margins
  pass through an empty last child.
- Floats: a float that comes mid-line goes on its line when there is room,
  a wide float fits beside others, and a float in an inline-block stays
  beside its text.
- Viewport units resolve in the cascade; empty pseudo-elements keep their
  room as flex and grid items; inline elements' side padding shows as a
  space.
- Links that show nothing get no number, a link's number goes on the first
  line of the block it holds, and icon-only buttons are named in the viewer
  and left out of dumps.
- Pages with many custom properties style faster: extracting MDN's page
  went from 207 to 78 ms.
- Two panics found by fuzzing are fixed: a huge length such as
  `gap: 1e20px`, and a table border over a column 0 wide.

### Scripts

- Scripts no longer run in `--dump` and `--extract` unless `--js on` is
  given; a dump's script tasks run for at most 2 seconds each, 10 in all.
- New DOM APIs: `TreeWalker`, `createComment`, `hasAttributes`,
  `HTMLDialogElement`, `insertAdjacentElement`, `compareDocumentPosition`,
  template contents, element siblings, attributes, links' address parts and
  `scrollingElement`; error stacks; modules that modules import load.
- Control characters are kept out of console messages and titles.

### Testing

- The corpus of saved real pages covers every kind of target site: MDN,
  Python and Read the Docs documentation, an RFC, a Discourse thread, a
  GitHub README and This Week in Rust, beside Wikipedia, docs.rs and the
  Rust blog and book.
- Every test page's text is checked for contrast on dark and light
  terminals.
- `scripts/qa.py` measures how well an LLM answers questions from the
  extraction, against Readability and trafilatura; `scripts/bench.py`
  measures time and memory (`docs/BENCHMARKS.md`).
- Fuzz targets for rendering and extraction in `fuzz/`.
- `scripts/test-packages.sh` runs every crate's tests from its package.

## 0.3.0 and earlier

See the [GitHub releases](https://github.com/termantula/termantula/releases).
