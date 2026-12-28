# Extraction: details

The full notes for rows of [SUPPORT.md](../SUPPORT.md) with more to say
than fits there. Change a note here and its summary there together.

## Extraction

`termantula --extract <page>` prints the page's main content as Markdown
(`--extract=text` and `--extract=json` for the other forms).
It works from the DOM and the computed styles, not from the painted page,
so what CSS hides is left out but the text is not wrapped or cut to a
width. Scripts run only with `--js on`, as for `--dump`.

### Main content

*supported.*

The first shown `<main>` element or element with `role="main"`; if there
is none, the page's only `<article>` (with two or more, none is chosen);
otherwise the `<body>`. A page with no landmarks (an RFC, the Rust blog)
gives its whole body, without the parts left out below.

### Left out

*supported.*

Elements with `display: none`, on the screen or when the page is printed
(the page is styled a second time, with `@media print` matching instead of
`@media screen`), text in elements with `visibility: hidden` and elements
with `aria-hidden="true"`; `<nav>`, `<aside>` and the roles
`navigation`, `banner`, `contentinfo`, `complementary` and `search`;
`<header>` and `<footer>` unless they are in an `<article>`, `<section>`,
`<aside>`, `<nav>` or the main content (then they belong to it, as the
HTML accessibility mappings say); form controls; scripts, styles,
templates, frames, canvases, media; and SVG and MathML, whose text is not
prose.

Print styles are how sites say what is not content: Wikipedia hides its
edit links, "citation needed" tags, hatnotes, category list and protection
icon (`.noprint`), MDN its "Baseline" badge and feedback footer, the RFC
editor its "back to top" arrows. Sites without print styles (the Rust blog,
the Rust Book, GitHub) gain nothing. The second styling costs about a fifth
more time (about 13 ms on the Wikipedia page, in a release build). Cookie
banners and other clutter that is not marked as such are not yet
recognised.

### Markdown

*partial.*

Headings (`#` to `######`), paragraphs, bold, italics, inline code, links
(resolved against the page's base URL; `javascript:` links, links with no text
and links in a heading to the page itself, which are permalinks, give just their
text), images with `alt` text (an emoji image, as Discourse and GitHub mark
them, as its emoji: `🙂`, not `![:slight_smile:](…)`), `<br>` (a backslash at
the end of the line), lists (nested, numbered from `start`), code blocks (fenced, with the language
from a `language-*` or `lang-*` class; line numbers that can't be selected left
out), block quotes, rules, definition lists (the term in bold) and tables.
Headings, paragraphs, lists, code blocks, tables, quotes and rules are blocks
whatever their `display` (the Rust blog's headings are `inline-block`); other
elements are blocks if their `display` is block-level, or if they hold one of
those (GitHub's tables and the Rust blog's title are in inline elements). A
table with headings, paragraphs, lists, code or tables in its cells is taken to
be for layout, and gives the content of its cells in turn. Cells spanning
columns are padded with empty ones; rows spanning rows are not. A table of at
most two columns with no row of column headings is a list of facts (Wikipedia's
species box, MDN's technical summary): a row of one cell becomes a line of its
own (bold for a `<th>`), and a row of a label and a value a list item, `-
Kingdom: Animalia`, as Markdown tables must have a heading row. A label that is
a number (`1.`) numbers its item instead, and a row with no label goes on with
the item before it, on a line of its own, so search results laid out as
DuckDuckGo Lite's are (a row of a number and a link, then rows of a snippet and
an address) are a numbered list of results. Text that
Markdown would read as markup is escaped, and control characters are removed.

### Text and JSON

*supported.*

`--extract=text` gives the same blocks as Markdown, without its markup:
headings without `#`, links and emphasis as their text, images as their
`alt` text, code without fences and nothing escaped. Lists keep their
markers and tables their `|` columns. `--extract=json` gives an object with
the page's `url`, its `title` (from `<title>`, or `null`), its `content` as
Markdown, and its `links`: each link in the main content with its `text`
(as plain text) and `url`, in order, once each, leaving out links with no
text and links to the page itself.

### Saved pages

*supported.*

A page saved to a file has lost its address, so its relative links would
resolve to other files beside it. `--base-url <url>` gives it back: with
`--extract` or `--dump`, links (and the JSON's `url`) resolve against that
address, or against the page's `<base href>` if that is relative. Nothing is
fetched from it, and the page's stylesheets and images are still loaded from
the file's place. `scripts/qa.py` passes each corpus page's recorded address.
