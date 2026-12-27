# CSS: details

The full notes for rows of [SUPPORT.md](../SUPPORT.md) with more to say
than fits there. Change a note here and its summary there together.

## Stylesheets

### `<link rel=stylesheet>`

*supported.*

Resolved against the page's `<base href>`. Alternate stylesheets are skipped. A
`media` attribute works as for `<style>`. A web page cannot load `file://`
stylesheets. One that fails to load is skipped (`--dump` prints a warning).

### Presentational attributes

*computed.*

As CSS that any of the page's rules beat: `align` (`text-align`) on `p`, `div`,
`caption`, `h1`–`h6` and table cells, rows and row groups; `valign`
(`vertical-align`) on cells, rows and row groups; `width` on `table`, `td`,
`th`, `img`; `height` on `img`; `bgcolor` on `body`, tables, rows and cells;
`<body text>` and `<font color>`; `<table align=center>`; and `<table
cellpadding>` for its cells. Colours are names or hex digits with or without
`#`; other text that HTML would turn into a colour is ignored. Other attributes
(`<font size>`, `link`/`vlink`...) are ignored.

### `@supports`

*computed.*

Its rules apply if its condition holds: `(property: value)` holds if Termantula
understands that property and value (so the page's fallback is used for what it
doesn't), with `not`, `and`, `or` and brackets, and `selector(...)`. Other
functions, such as `font-tech()`, never hold. A condition that can't be parsed
drops the block, as in browsers. Decided once, as the stylesheet is read.

### `@layer`

*computed.*

Cascade layers, named (`@layer a.b { }`), listed (`@layer a, b;`) or anonymous
(`@layer { }`), nested or dotted. Layers are ordered by where each is first
named, across all of the page's stylesheets; a layer's own rules beat the layers
inside it; rules in no layer beat every layer; `!important` reverses the order.
Approximation: a layer first named inside an `@media` block that doesn't match
still takes its place in the order (browsers skip it until the media query
matches).

### `@import`

*computed.*

Fetched relative to the stylesheet importing it, with its own imports, and its
rules put where the `@import` is: before the rules importing it.
`layer`/`layer(name)`, `supports(...)` and media queries work. An `@import`
after other rules is ignored, as in browsers. Imports go at most 8 deep, and one
that would import a stylesheet importing it is skipped. Approximations: a
`<style>` or stylesheet a script adds or changes later doesn't load new imports.

### Custom properties (`--x`)

*computed.*

Inherited, and follow the cascade like other properties. `initial` removes the
value; `inherit`, `unset` and `revert` take the parent's. Cycles make every
property in them invalid. `@property` (typed properties) is ignored.

## Media queries

### Lengths

*computed.*

`px`, `em`/`rem` (16px), `ex`/`ch` (8px), `in`, `cm`, `mm`, `q`, `pt`, `pc`, and
`calc()` with `+ - * /`, which may mix lengths and percentages (`calc(100% -
2em)`), worked out when layout knows what the percentage is of. In flex and grid
items, a mix is worked out against the container's width when it is known; where
it isn't, its percentage is left out (`taffy` can't take a mix itself). A
padding that comes out below 0 is 0. `min()`, `max()` and `clamp()` work too,
inside `calc()` and around it, mixing lengths and percentages (`min(100%,
60rem)`, `clamp(1rem, 50%, 40rem)`). Approximation: a mix that can't be written
as one length kept between two bounds, such as `min(10%, 20px, 30% - 1px)` or
the sum of two `min()`s, makes the declaration invalid, so the page's fallback
applies.

Approximation: where layout turns a length into a number of cells (a column
count, a gap, a field's width), it takes at most 100,000, far wider than any
screen, so a length such as `gap: 1e20px` can't overflow the sums. Browsers
clamp such lengths too, at limits of their own.

Viewport units are shares of the terminal's size in CSS pixels: `vw` and `vi` a
hundredth of its width, `vh` and `vb` of its height, `vmin` and `vmax` of the
smaller and larger. The small, large and dynamic ones (`svh`, `lvh`, `dvh`) are
the same, as a terminal's size doesn't change with a toolbar. A value that uses
them, like one that uses `var()`, is kept as text and worked out in the cascade,
which knows the viewport, so parsing a stylesheet doesn't depend on the screen.
Not yet in media queries (`(width > 50vh)`).

## Selectors

### `:link`, `:visited`, `:any-link`, `:hover`, `:active`, `:focus`, `:focus-visible`, `:focus-within`, `:target`, `:checked`, `:disabled`, `:enabled`, `:defined`

*matched.*

`:visited`, `:hover`, `:active`, `:focus*` and `:target` never match yet.
`:checked` follows checkboxes, radio buttons and options as they are now, after
the user changes them. `:defined` matches every element but a custom element
(`<my-widget>`) no script has defined; with scripts off, custom elements are
never defined, as in browsers. `:host`, `:host()` and `::slotted()`: see *Shadow
DOM*.

### Nesting (`.card { .title { } &:hover { } > p { } }`)

*matched.*

Style rules nested in style rules, with `&` (the parent's selectors, as `:is()`
of them, so as specific as the most specific of them; `:root` at the top level)
or without it (relative to the parent: `.title` is `& .title`, `> p` is `& >
p`). `@media`, `@supports` and `@layer` may be nested in style rules too, with
declarations straight inside them. Declarations after a nested rule come after
it in the cascade, as in current browsers.

### `::before`, `::after` (and `:before`, `:after`)

*partial.*

Shown, with their `content` as text in their own style, before and after the
element's content: inline, or as a block if their `display` is block-level. One
that is absolutely positioned is left out (it is nearly always a decoration,
such as an underline or an arrow drawn with borders), as are characters from
fonts' private areas (icon fonts draw their pictures there). Images, form fields
and other replaced elements have none, as in browsers. An `::after` box's
`clear` is used: an empty box that clears floats at the end of an element (a
"clearfix") makes it as tall as the floats in it, as it would. Other empty ones
(`content: ""`, often an icon drawn with a background or mask image) have no
box, except as flex or grid items, where they take the room their size asks for:
MDN's breadcrumb chevrons, between the items. Inline, they would push text
aside for an icon that isn't drawn.

## Properties

### `display`

*partial.*

Used: `none` hides; `block`, `flow-root`, `list-item`, `flex`, `grid` start a
new line; `flex` lays out its children as flex items (see *Flexbox* below), and
`grid` as grid items (see *Grid* below); `list-item` gets a marker;
`inline-block`, `inline-flex`, `inline-grid` and `contents` flow like `inline`
(so an `inline-flex` element's children stay in its line of text). `table` (and
`inline-table`, as a block) lays out its rows and cells in a grid, with CSS's
automatic table layout, simplified: each column is as wide as its content when
there is room, and otherwise gets at least its longest word, sharing the rest; a
table is never narrower than that, even if it overflows. Rows are as tall as
their tallest cell, and cell content is at the top. Rows and cells outside a
table get an anonymous one. `table-column` and `table-column-group` make no
boxes. Two-keyword syntax is not parsed. The root element is always a block.

### `color`

*supported.*

Hex, named colours, `transparent`, `currentColor`, `rgb()`/`rgba()`,
`hsl()`/`hsla()` (comma and space syntax, hue as a number or an angle, `none`).
Also `hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()`, `color()` (in `srgb`,
`srgb-linear`, `display-p3`, `a98-rgb`, `prophoto-rgb`, `rec2020`, `xyz`,
`xyz-d50` and `xyz-d65`) and `color-mix()` (in any of those spaces or `hsl`,
`hwb`, `lab`, `lch`, `oklab` or `oklch`, with a hue method), checked against
what Chromium draws. Approximations: colours outside sRGB have each channel
clipped, instead of CSS's gamut mapping, which keeps the hue; `color-mix()` of
`currentcolor`, and relative colours (`rgb(from ...)`), make the value invalid.
The default text colour is the terminal's own. In the viewer, a colour that
would be hard to read on the terminal's background (WCAG contrast below 4.5) is
lightened, or darkened on a light terminal, keeping its hue; a grey becomes the
terminal's own text colour. The terminal is assumed dark unless `COLORFGBG` says
otherwise or `--light-background` is given. A test checks every text cell of
every test page this way, on both kinds of terminal. Drawn in 24-bit colour if
the terminal says it shows it (`COLORTERM` is `truecolor` or `24bit`), otherwise
as the nearest of xterm's 256-colour palette (its colour cube and greys, never
the 16 colours themes change); `--colors truecolor` or `--colors 256` chooses.
Backgrounds and half-block images are reduced the same way.

### `background-color`

*partial.*

Drawn behind block boxes (their content and padding) and behind the text of
inline elements (`<code>`, `<mark>`). The page's own background (on `<html>`, or
on `<body>` if `<html>` has none; white if neither has one) is the terminal's,
and other backgrounds are drawn by how much they stand out from it, toned down
so none glares: a white panel on a white page is not drawn, a dark header bar
is. A background that is only a little lighter or darker than the page's
(contrast below 1.1) is not drawn; one of another colour, such as a yellow
`<mark>`, always shows. Table cells' and rows' backgrounds are drawn, with a gap
between cells.

### `margin`, `margin-top`/`-right`/`-bottom`/`-left`

*supported.*

Lengths (`px`, `em` and `rem` as 16px, `ch` and `ex` as 8px, `in`, `cm`, `mm`,
`pt`, `pc`), percentages and `auto` (which centres a box with a `width`).
Vertical margins collapse, through empty boxes too (one holding only a float, as
after GitHub's headings). Positions are rounded to whole cells. Vertical margins
and padding are rounded to whole lines (16px) in layout, so the same gap looks
the same wherever it falls: half a line or more makes a blank line. A box's top
and bottom padding are rounded together, so half a line above and below its text
makes one line (below it). Flex and grid items are placed in whole lines below
their container's top, half a line rounded down, so an item centred beside a
taller one shares its first row. `calc()` works here and wherever lengths and
percentages do, mixing them too (`calc(100% - 2em)`), and so do viewport units
(`vw`). Not yet logical properties (`margin-inline`, `margin-block`).

An inline element's margin, border and padding on its left or right side make
one space between its text and its neighbour's when together they come to half a
cell (4px) or more, so Read the Docs' line numbers stand apart from their code.
Browsers add the exact width; we make at most one space, which merges with a
space already there (so words stay one cell apart), and the line does not break
at it unless there was whitespace there too. Percentages count as nothing. An
element with a background colour gets no space, since its colour sets it apart
(inline code chips beside punctuation would read `rustup ,`), and neither does
one with a background image, whose padding holds the image we do not draw
(Wikipedia's external link icons).

### `width`, `min-width`, `max-width`

*supported.*

`auto`/`none`, lengths and percentages, for block boxes; `min-width` wins over
`max-width`. With `box-sizing: border-box` they include the padding (borders are
only drawn on table parts, and never count). A box can end up wider than the
page; `--dump` then prints lines past the width. Text is never wrapped narrower
than 10 columns, except in table cells. A table cell's top and bottom padding is
rounded to whole lines, and so is each table row's height; a table starts on a
whole line, and the first line of text in a cell is moved to a whole line from
its top (halfway goes up), so that text lines up with the table's lines.

### `border`, `border-top`/`-right`/`-bottom`/`-left`, `border-style`, `border-width`, `border-color` and their side longhands (`border-top-style`...)

*partial.*

Parsed in full (`thin`/`medium`/`thick` and lengths; every style; any colour).
Drawn only on tables, their cells and captions, as box-drawing lines
(`─│┌┬┼`...) a cell thick, joined where they meet. Borders are always collapsed,
as with `border-collapse: collapse`: a cell's border and its neighbour's are one
line, and a line between columns takes the place of the blank gap. Any visible
style (not `none` or `hidden`) and any width above 0 is drawn as a thin solid
line; `hidden` doesn't hide its neighbours' borders. On other elements borders
are ignored. `border-collapse`, `border-spacing`, `border-radius` and
`border-image` are ignored.

### `vertical-align`

*partial.*

Used by table cells: `top`, `middle` and `bottom` place the content in its row,
in whole lines (rounded towards the top). `baseline` (the initial value) is the
top, since every line in a terminal is the same height. `sub`, `super`,
`text-top`, `text-bottom` and lengths are accepted and act as `baseline`; inline
content is never moved.

### `visibility`

*partial.*

`hidden` and `collapse` leave the element out, as if it were `display: none`:
browsers keep its room, but sites hide menus and dropdowns with `visibility`
along with `height: 0` and `overflow: hidden`, which aren't supported, so its
room would be a big gap. Inherited, but a child made `visible` again stays
hidden. A dropdown opened by a checkbox (`:checked ~ .menu { visibility: visible
}`), as on Wikipedia, opens when the checkbox is checked.


### `user-select`, `-webkit-user-select`

*partial.*

Computed (not inherited), but nothing can be selected in the viewer yet.
`--extract` uses it: in code, text of digits and spaces with `user-select:
none` is a line number (Sphinx's `.linenos`), and is left out, as a copy in a
browser leaves it out. Other unselectable text in code, such as a doctest's
`>>>` prompts, is kept, as it tells input from output.

### `clip`, `clip-path` (and `-webkit-clip-path`)

*partial.*

Read only to see whether they hide the element entirely: `clip: rect()` with no
height or width left (`rect(0 0 0 0)`, `rect(1px, 1px, 1px, 1px)`) on an
absolutely positioned element, or a `clip-path` of `inset()` from both sides
adding up to 100% or more, `circle()` or `ellipse()` of radius 0, or a
`polygon()` of one point. Such an element is "visually hidden", as one cut down
to a pixel is (see `position`): left out if it is or holds a link or form
control (skip links), otherwise its text is shown in the flow. Any other clip is
not applied: the whole element is drawn.

### `transform` (and `-webkit-transform`)

*partial.*

Not applied, with one exception: an absolutely positioned or fixed element moved
by its whole width or height or more (`translateX(100%)`, `translate(-100%, 0)`,
`translate3d(0, -100%, 0)`), or by as many pixels as its set width or height
(`width: 300px; transform: translateX(-306px)`), is left out. Sites hide menus
that slide in this way. Browsers would draw it elsewhere, which only hides it if
it starts at the edge of the screen.

### `position`

*partial.*

`relative` moves a block box (and what is in it) by `top`/`left` (or
`bottom`/`right`); a percentage of the height is ignored, and on inline boxes it
is ignored. `absolute` and `fixed` take the box out of the normal flow, make it
block-level, and place it by its offsets in its containing block (the nearest
positioned ancestor's padding box, or the whole page; `fixed` boxes always in
the page, from its top, as a terminal page has no screen to stick to), as wide
as its content if `width` is `auto` and only one of `left` and `right` is set.
Without offsets it goes where it would have been (after the box before it). Its
height is that of its content (`height` is not supported, so `top` and `bottom`
together don't stretch it). Positioned boxes are drawn after the normal flow,
each in document order (`z-index` is ignored), but a background or line of text
in one that would cover letters already drawn is left out: letters mixed
together can't be read, and a box over the text hides what the page is there to
show. Text placed off the page (`left: -9999px`) isn't drawn, nor is anything
more than 50,000 rows down (`top: 999999999px`). An absolutely positioned
element 1px wide (or 1px high, with `overflow` hidden), "visually hidden" for
screen readers, is left out if it is or holds a link or form control (skip
links, and menus for screen readers), as browsers show nothing of it. Otherwise
it stays in the normal flow and is shown, as wide as its text: it often says
what an icon means, or stands for formatting we can't show (the `+` in
Wikipedia's fractions). Where hidden text we show runs into a word beside it
with no space between (BBC's "By" before a byline's name, which a screen reader
reads as a word of its own), a space is put between them. A box with a `width`
whose only text is visually hidden is as wide as that text needs: it is sized
for an icon (often a background image, which isn't drawn), and the text names it
(Lobsters' logo). `clip` and `clip-path` that cut an element down to nothing
make it visually hidden too (see below). `sticky` is where the normal flow puts
it, but moved down to its `top` if that is nearer the top of the page (where it
would stick as the page scrolls).

### `float`

*partial.*

`left` and `right` (and `inline-start`, `inline-end`) move a box to that side of
its container, block-level, as wide as its content if `width` is `auto`, and the
lines of text after it wrap around it; a word too wide for the room beside it,
or room of under 10 columns, moves down below it. Floats go side by side while
there is room, and otherwise below the ones before. A float wider than half its
container is laid out as a block instead, in the normal flow, with the text
below it: beside it, the text would be squeezed into a few columns (as browsers'
text is on a phone's screen). It still floats where it fits beside floats
already on its line, as a value beside its label does in an RFC's header. A
float in the middle of a line of text goes on that line if there is room beside
its text, which moves along (a left float is placed at the left edge, before the
text), and otherwise below it. As `inline-block` flows like `inline`, a float
inside one that holds no blocks goes into its text instead, at the start (left)
or end (right), set apart by a space, rather than to the edge of the whole line:
Discourse's post number comes just before the date, not before the author. This
matches browsers when the inline-block's text fits on one line. Tables, flex and
grid containers and rules beside a float are narrowed to the room beside it, or
moved below it if they don't fit. Table cells, flex and grid items, floats,
absolutely positioned boxes, `display: flow-root` and boxes with `overflow`
other than `visible` or `clip` hold the floats in them, and grow to hold them;
other boxes don't. Floats are drawn after the normal flow, so their backgrounds
cover those of the blocks they are in. Ignored on flex and grid items and
absolutely positioned boxes.

### `clear`

*supported.*

`left`, `right`, `both` (and `inline-start`, `inline-end`) move a block below
the floats before it on those sides, in the same box that holds floats. Its top
margin is then lost if the floats reach further than it.

## Flexbox

### `list-style-type`, `list-style`

*partial.*

`none`, `disc` (`*`), `circle` (`o`), `square` (`+`), `decimal`,
`decimal-leading-zero`, `lower-`/`upper-alpha` (and `-latin`),
`lower-`/`upper-roman`. Other counter styles count in digits, as the spec says
for a name it doesn't know; a string marker (`list-style-type: "-"`) and
`list-style-image` show a `*`. `list-style-position` is ignored: markers always
hang before the text. Every list counts its items, whatever its markers.

## Grid

### `grid-template-columns`, `grid-template-rows`

*partial.*

Lengths, percentages, `fr`, `auto`, `min-content`, `max-content`, `minmax()`,
`fit-content()` and `repeat()` (a number, `auto-fill` or `auto-fit`; at most
1000 times). Line names (`[sidebar-start]`) are skipped, so items can't be
placed by them yet. Percentages of rows are of the grid's height, which is never
set, so they act as `auto`. `subgrid` and `masonry` are not supported.
