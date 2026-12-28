# HTML elements and text: details

The full notes for rows of [SUPPORT.md](../SUPPORT.md) with more to say
than fits there. Change a note here and its summary there together.

## HTML elements

### `<!DOCTYPE>` (quirks mode)

*partial.*

A page with no doctype, or an old one, is in quirks mode (`document.compatMode`
is `BackCompat`), and gets the HTML standard's extra rules: tables don't inherit
font or `text-align` (so `<center>` centres a table but not its text), and forms
have a 1em bottom margin. Its other quirks (such as how `body` fills the window,
and unitless lengths in CSS) are not followed.

### `a`

*supported.*

Links with `href` are numbered `[1]`, `[2]`..., shown in the page's link colour
(`#0000ee` and underlined by default) in the viewer, and followed with Tab and
Enter. `--dump` lists them under "References". `#id` links scroll within the
page. A link holding blocks (a card with a heading and a summary, say) covers
all the text in them, and its number starts the first line of the first block
(Wikipedia's contents, `<a><div>Overview</div></a>`), unless that block is a
flex, grid or table box or holds no text. A link number is never split across
lines: where a word too wide for its line starts with one, the line breaks after
the number, and a number wider than its line runs past the end. In a flex or
grid link or button (`display: flex`), whose children are items side by side or
in a column, the number and a button's `[` go before the text of the first item
that holds text, past any icon before it, and the `]` after the text of the
last, down through the blocks in it that hold text, with the spaces at those
edges dropped: rustdoc's toolbar, an icon above each label, reads `[19]Search
[Summary]`, and MDN's compatibility table, a button holding an icon above a
version in each cell, `[12]`.

A link with content of which nothing is shown gets no number, and can't be
selected: browsers show nothing there. Examples are a heading's permalink
icon hidden until hovered, and an icon-only link in a dump, which draws no
images (the viewer draws the icon, so there the link keeps its number). A
link with no content at all keeps its number, as its stylesheet may draw it
with a background image, which Termantula doesn't.

### `ul`, `ol`, `menu`, `dir`, `li`

*partial.*

Any element with `display: list-item` gets the marker its `list-style-type` says
(see below): in the built-in stylesheet, `*` in a `<ul>`, then `o` and `+` in
lists inside lists, and `1.` in an `<ol>`. `<ol start>`, `<li value>` and `type`
(`<ol type=a>`, `<ul type=square>`) work. Lists have 40px (5 columns) of left
padding, and the marker hangs in it, just before the item's text; a marker with
no room is cut off at the left edge of the page, as in browsers. `reversed` is
ignored.

### `img`

*partial.*

`--dump` shows its `alt` text. The viewer draws images with the terminal's
graphics protocol (Kitty, Sixel or iTerm2, found by asking the terminal), or
with coloured half blocks (`▀`) where there is none; `--images blocks` always
uses half blocks and `--images off` shows `alt` text. The page appears at once:
images are fetched (at most 16 MiB each) and decoded on four background threads,
and each is drawn as it arrives. An image whose size is known (from
`width`/`height` attributes or CSS, or from the image once it has loaded) is
laid out as a box of that size: a block of its own, beside the text if floated,
or in the line if it is inline and no taller than a line and a half. Its size is
rounded to whole cells. Until its size is known an image shows its `alt` text,
and the page is laid out again when it loads; if that is above the screen, what
is on screen stays there. An image that can't be loaded or decoded shows its
`alt` text. PNG, JPEG, GIF (its first frame), WebP, BMP, ICO and SVG are
decoded; AVIF is not. SVG is drawn with `resvg`, at up to four times its size so
that it stays sharp, without its text (no fonts are loaded) and without the
images in it, except other SVGs in `data:` URLs (one can't read files on your
computer). A web page can't show local (`file:`) images; `data:` URLs (plain or
base64) are shown. An emoji image (marked `class="emoji"`, as Discourse and
GitHub mark theirs) whose `alt` is a shortcode, such as `:slight_smile:`, is
shown as the emoji, in dumps and in the viewer: GitHub's codes (`+1`), and
Unicode's names in lower case with `_` between words (`grinning_face`, `germany`
for its flag), as Discourse's newer codes are, with Discourse's `slight_smile`
and `slight_frown`. That covers about 93% of Discourse's codes; others, and
sites' own emoji (a forum's mascot), show their `alt` text. An image smaller
than half a cell (a tracking pixel) is left out. `srcset`, `sizes`, `<picture>`
and `loading=lazy` are ignored. Where images overlap, one whose top-left cell
another is drawn over isn't drawn until it is uncovered (in kitty, an image is
sent to the terminal with that cell, once). An image whose `width` or
`max-width` is a percentage (such as `width: 100%`) doesn't make the grid
column, flex item or table cell that holds it any wider: it is scaled down to
fit, as in browsers.

### `table`, `thead`, `tbody`, `tfoot`, `tr`, `td`, `th`, `caption`

*partial.*

Laid out as a grid (see `display` below), with `colspan` and `rowspan`. The
header group comes first and the footer group last. A caption's unwrapped width
counts toward the table's (browsers count only its longest word), as figures
laid out as tables would otherwise squeeze their captions. Cells are separated
by a line where the page's CSS gives them a border (see `border` below),
otherwise by one blank column. `border` (non-zero) draws lines around the table
and every cell; `border="0"` none. `align`, `valign`, `width` (pixels or a
percentage), `bgcolor` and `cellpadding` work (see presentational attributes
below), and `<table align=center>` centres the table. A column whose cells have
a percentage width gets that share of the table, if its content fits, and no
spare room. Cells are in the middle of their row by default (`vertical-align:
middle` on rows, as in the HTML standard). Cell and row backgrounds are drawn.
`col` and `colgroup` are ignored, as are the `height`, `frame`, `rules` and
`cellspacing` attributes.

Approximation: a table is never wider than the room it has. Where its
columns' narrowest widths (their longest words) don't fit, the widest columns
are cut down to fit, and words too long for them are cut at the cell's edge,
as a word too long for a paragraph's line is. Browsers let the table overflow
the page, but the viewer can't scroll sideways, so what is past the edge
would not be seen: on search results, one long address would widen every
snippet past the screen. Deeply nested tables, such as Wikipedia's
cladograms, can then cut names mid-word.

### `script`

*partial.*

Not shown. Run, on sites where JavaScript is on (see [JavaScript](#javascript)
below), with QuickJS, as browsers do: the parser stops at the end of each
`<script>` and runs it, so a script sees the page only as far as it has been
parsed (`document.body` is `null` in a `<head>` script), and the parser goes on
from whatever it changed. A script taken out of the document before the parser
reaches its end doesn't run. `document.currentScript` is the running `<script>`.
`--dump-console` prints what they write to the console (`console.log`, `info`,
`debug`, `warn`, `error`) and the errors they don't catch, including rejected
promises nothing handles. An error in one script doesn't stop the next. Each
script may run for 2 seconds, use 256 MiB in all, and recurse so far; past that
it is stopped. Scripts from other files (`src`) are fetched, with the page's
cookies as stylesheets are, and run where the parser reaches them, the parser
waiting for them; a `defer` script runs once the page is parsed, in order with
the others, before `DOMContentLoaded`; an `async` one runs when it arrives,
before `load`. Then `load` fires at the `<script>`, or `error` if it couldn't be
fetched (it is also among the warnings). Unlike browsers, an `async` script that
arrives while the parser is busy runs at the next `<script>` rather than at
once, and those still to come when the page is parsed run in document order;
scripts further on aren't fetched early while the parser waits; and the
`integrity`, `crossorigin`, `charset` and `referrerpolicy` attributes are
ignored, as is the script's MIME type, so a script a browser would refuse for
one of these runs. Modules (`type=module`) run as browsers run them: strict,
with top-level declarations of their own, and `document.currentScript` `null`.
They are deferred, in the page or from a file, unless they are `async`, and a
module a script adds runs soon after, not at once. Classic scripts marked
`nomodule` are skipped, as browsers that run modules skip them. A module imports
others (`import` and `import()`, from any script): each is fetched when it is
first imported, from another site only if its server allows it (CORS), and the
script waits while it arrives, a wait that doesn't count against its time limit.
`import.meta.url` is where a module is from. A bare name (`import 'lit'`) fails,
as there are no import maps, and a page may load 500 modules. Unlike browsers, a
`<script type=module src>` from another site is fetched without CORS, as a
classic script is, and a module's MIME type isn't checked. Data blocks
(`type="application/ld+json"`) are not run. A `<script>` a script puts into the
document runs too, as in browsers: one with its text runs at once, within the
call that put it there (or, if it was empty, when it gets its text); one with a
`src` is fetched (from any site, with the page's cookies) and runs when it
arrives, or, if its `async` was turned off, in the order such scripts were
added, then hears `load` (or `error`). Those added as the page loads run before
its `load` event; later ones are fetched in the background, as `fetch` requests
are. A script runs only once, however it is moved, and the parser's own are only
the parser's to run. A script from another site runs as any other: unlike
browsers, its errors aren't hidden from the page ("Script error."). Scripts see
the page through the DOM, and the page is styled and laid out again after they
change it. A `<style>` they add is used, whenever they add it, and so are
changes to its text; a `<link rel=stylesheet>` they add is used only if they add
it while the page is parsed, not later (from a timer or listener), as it isn't
fetched then. Unlike browsers, stylesheets are fetched once the page has been
parsed, not as the parser finds them, so until then scripts see only the
`<style>` elements.

### `svg`

*partial.*

An inline `<svg>` is drawn as an image of its markup, as an `<img>` is (see
above), in the viewer; `--dump` leaves it out. Its size comes from CSS, then its
`width` and `height` attributes, then its `viewBox` (a browser makes one with
only a `viewBox` as wide as its container: here it is the `viewBox`'s size, as
most are icons), else 300 by 150. Its `currentColor` is the element's text
colour; where that is the terminal's own, the viewer takes it to be light grey
on a dark terminal and black on a light one. In the viewer, the colours the
page's CSS gives it (`color`, `fill` and `stroke`) are made readable on the
background behind it as text colours are (see `color`), so a black logo on a
white bar is light grey on a dark terminal. Colours written in the SVG's own
markup (`fill="#000"`) are drawn as they are, so a logo in a dark colour of its
own can still be hard to see on a dark terminal. Symbols that its `<use>`
elements show from elsewhere in the page (icon sprites) are copied in. Of the
page's CSS, `fill`, `stroke` and `color` are applied inside it (as attributes,
where a rule sets them); other properties are not, only its own attributes and
its own `<style>`. Its text isn't drawn.

### `input`, `textarea`, `select`, `button`

*partial.*

Text fields show `[value     ]` at their `size`/`cols` or CSS width (default
20), underlined; an empty field shows its placeholder in italics; passwords show
`*`. Checkboxes show `[x]`/`[ ]`, radios `(*)`/`( )`, selects `[chosen option
▾]`, buttons `[label]`, file inputs `[Choose file]`. Hidden inputs show nothing.
A `<button>` in which nothing is shown (an icon drawn with CSS, or an SVG when
images aren't shown) shows its name for screen readers in the viewer
(`aria-labelledby`, even hidden or in a shadow tree, then `aria-label`, then
`title`), as `[Toggle sidebar]`, or `[]` if it has none. A dump leaves it out,
as there is nothing to show and its scripts don't run there.
A textarea shows on one line. In the viewer, Tab and link hints select controls
as well as links (disabled ones are skipped), and Enter uses them: a text field
or textarea is edited in a prompt on the bottom row (a textarea's text as one
line), a checkbox is checked or unchecked, a radio button chosen (unchecking the
others with its `name` in its form), a select opens a menu of its options (in a
`multiple` select, choosing an option adds or removes it), and a reset button
puts its form back. `readonly` fields can't be edited. A submit button sends its
form (its `formaction`, `formmethod`, `formenctype` and `formnovalidate` win
over the form's own); so does Enter when editing the only text field of a form,
such as a search box (as if its first submit button were pressed). Forms are
sent with GET (the data replaces the action's query) or POST, encoded as
`application/x-www-form-urlencoded`, `multipart/form-data` or `text/plain`,
always in UTF-8 (`accept-charset` is ignored). What is sent follows HTML's
rules: named, enabled controls; checked checkboxes and radios (`on` without a
`value`); chosen options; only the button pressed; `_charset_`; image buttons
send `x` and `y` as 0. A form with an empty `required` field (or unchecked
required checkbox or radio group, or a required select with no option with a
value) is not sent: the field is selected and named in the status bar;
`novalidate` turns this off. Other checks (`pattern`, `min`, `type=email`...)
are not made. Forms that send to `mailto:` or `javascript:`, or with
`method=dialog`, are not sent. Pages that answer a POST are always kept in the
tab's history, so Back and Forward never send a form again. `type=button`
buttons do only what the page's scripts do on a click (see
[JavaScript](#javascript)), and file inputs can't choose files yet (a file input
sends no file). Pages that hide real checkboxes with `opacity: 0` (Wikipedia's
menus) show their labels instead (see `label` below); selecting one checks the
box and opens its menu, as `:checked` rules apply.

### `form`, `label`, `fieldset`, `legend`, `optgroup`, `option`

*partial.*

Laid out as blocks or inline text; `option` and `optgroup` only inside a
`select`. A `label` whose control isn't shown (it is `display: none`,
`visibility: hidden` or `opacity: 0`) can be selected in its place, as clicking
a label uses its control: sites hide checkboxes and show their labels as
buttons, to open menus without JavaScript. Labels of controls that are shown are
not selectable, so as not to stop twice for one control.

### Other elements (`span`, `b`, `em`, `code`, unknown tags...)

*partial.*

Inline unless CSS says otherwise: their text flows with the text around them, in
their colours and font styles (`b` and `strong` bold, `em` and `i` italic, `u`
underlined, `s` and `del` struck through...).
