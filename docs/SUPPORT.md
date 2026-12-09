# Feature support

What Termantula supports today. **Supported** means it works as a browser
would show it in a terminal; **partial** means it is shown, but simplified;
**ignored** means it is skipped on purpose.

Which elements are hidden, start a new line, are list items or table cells,
and how their spaces and line breaks are treated come from CSS: the
built-in stylesheet (`crates/style/src/ua.css`) and the page's own. So a
page's CSS can change the "Element" rows below. So do blank lines and
indents, which are margins and padding: the page is laid out in CSS pixels
(8 per column, 16 per line) and then snapped to character cells, leaving
out blank rows above the first text. `termantula --dump-styles <page>`
shows every element's computed style, and `--dump-layout` the CSS box tree
with each box's position and size in pixels. Elements nested more than 512
deep are flattened into text.

## HTML elements

| Element | Status | Notes |
| --- | --- | --- |
| `p`, `div`, `section`, `article`, `main`, `nav`, `header`, `footer`, `aside`, `address`, `center`, `form`, `fieldset`, `legend`, `figure`, `figcaption`, `hgroup`, `search`, `dl`, `dt` | partial | `display: block` in the built-in stylesheet: start on a new line. `p`, `dl` and `figure` have 1em margins above and below: a blank line. |
| `h1`–`h6` | partial | Bold, with a blank line (1em margin) around them. A terminal has one size of text, so `h1` and `h2` are underlined instead (`text-decoration: underline` in the built-in stylesheet). |
| `a` | supported | Links with `href` are numbered `[1]`, `[2]`..., shown in the page's link colour (`#0000ee` and underlined by default) in the viewer, and followed with Tab and Enter. `--dump` lists them under "References". `#id` links scroll within the page. A link holding blocks (a card with a heading and a summary, say) covers all the text in them. |
| `id` attribute, `<a name>` | supported | Targets for `#id` links, including percent-encoded ids. |
| `ul`, `ol`, `menu`, `dir`, `li` | partial | Any element with `display: list-item` gets a `*` bullet, or a `1.` number inside an `<ol>` (with `<ol start>`). Lists have 40px (5 columns) of left padding, and the marker hangs in it, just before the item's text; a marker with no room is cut off at the left edge of the page, as in browsers. `type`, `reversed`, `<li value>` and `list-style` are ignored. |
| `pre`, `listing`, `xmp`, `plaintext` | supported | `white-space: pre` in the built-in stylesheet. Tabs expand to 8 columns. |
| `br` | supported | |
| `hr` | supported | A line of `─` across the width. |
| `blockquote`, `dd` | partial | Indented by their 40px (5 column) left margin. |
| `details`, `summary` | partial | Closed: only the summary is shown. `open`: everything. Not toggleable yet, and no disclosure triangle. |
| `dialog` | partial | Shown only with `open` (`dialog:not([open]) { display: none }`). |
| `img` | partial | `--dump` shows its `alt` text. The viewer draws images with the terminal's graphics protocol (Kitty, Sixel or iTerm2, found by asking the terminal), or with coloured half blocks (`▀`) where there is none; `--images blocks` always uses half blocks and `--images off` shows `alt` text. The page appears at once: images are fetched (at most 16 MiB each) and decoded on four background threads, and each is drawn as it arrives. An image whose size is known (from `width`/`height` attributes or CSS, or from the image once it has loaded) is laid out as a box of that size: a block of its own, beside the text if floated, or in the line if it is inline and no taller than a line and a half. Its size is rounded to whole cells. Until its size is known an image shows its `alt` text, and the page is laid out again when it loads; if that is above the screen, what is on screen stays there. An image that can't be loaded or decoded shows its `alt` text. PNG, JPEG, GIF (its first frame), WebP, BMP and ICO are decoded; SVG and AVIF are not. A web page can't show local (`file:`) images, and `data:` URLs aren't supported yet. An image smaller than half a cell (a tracking pixel) is left out. `srcset`, `sizes`, `<picture>` and `loading=lazy` are ignored. |
| `table`, `thead`, `tbody`, `tfoot`, `tr`, `td`, `th`, `caption` | partial | Laid out as a grid (see `display` below), with `colspan` and `rowspan`. The header group comes first and the footer group last. A caption's unwrapped width counts toward the table's (browsers count only its longest word), as figures laid out as tables would otherwise squeeze their captions. Cells are separated by a line where the page's CSS gives them a border (see `border` below), otherwise by one blank column. `border` (non-zero) draws lines around the table and every cell; `border="0"` none. `align`, `valign`, `width` (pixels or a percentage), `bgcolor` and `cellpadding` work (see presentational attributes below), and `<table align=center>` centres the table. A column whose cells have a percentage width gets that share of the table, if its content fits, and no spare room. Cells are in the middle of their row by default (`vertical-align: middle` on rows, as in the HTML standard). Cell and row backgrounds are drawn. `col` and `colgroup` are ignored, as are the `height`, `frame`, `rules` and `cellspacing` attributes. |
| `noscript` | supported | Shown where scripts don't run; hidden where they do, its content then being text, as browsers parse it. |
| `script` | partial | Not shown. Run, on sites where JavaScript is on (see [JavaScript](#javascript) below), with QuickJS, as browsers do: the parser stops at the end of each `<script>` and runs it, so a script sees the page only as far as it has been parsed (`document.body` is `null` in a `<head>` script), and the parser goes on from whatever it changed. A script taken out of the document before the parser reaches its end doesn't run. `document.currentScript` is the running `<script>`. `--dump-console` prints what they write to the console (`console.log`, `info`, `debug`, `warn`, `error`) and the errors they don't catch, including rejected promises nothing handles. An error in one script doesn't stop the next. Each script may run for 2 seconds, use 256 MiB in all, and recurse so far; past that it is stopped. Scripts from other files (`src`) are fetched, with the page's cookies as stylesheets are, and run where the parser reaches them, the parser waiting for them; a `defer` script runs once the page is parsed, in order with the others, before `DOMContentLoaded`; an `async` one runs when it arrives, before `load`. Then `load` fires at the `<script>`, or `error` if it couldn't be fetched (it is also among the warnings). Unlike browsers, an `async` script that arrives while the parser is busy runs at the next `<script>` rather than at once, and those still to come when the page is parsed run in document order; scripts further on aren't fetched early while the parser waits; and the `integrity`, `crossorigin`, `nomodule`, `charset` and `referrerpolicy` attributes are ignored, as is the script's MIME type, so a script a browser would refuse for one of these runs. Modules (`type=module`) and data blocks (`type="application/ld+json"`) are not run. A `<script>` a script puts into the document runs too, as in browsers: one with its text runs at once, within the call that put it there (or, if it was empty, when it gets its text); one with a `src` is fetched (from any site, with the page's cookies) and runs when it arrives, or, if its `async` was turned off, in the order such scripts were added, then hears `load` (or `error`). Those added as the page loads run before its `load` event; later ones are fetched in the background, as `fetch` requests are. A script runs only once, however it is moved, and the parser's own are only the parser's to run. A script from another site runs as any other: unlike browsers, its errors aren't hidden from the page ("Script error."). Scripts see the page through the DOM, and the page is styled and laid out again after they change it. A `<style>` or `<link rel=stylesheet>` they add while the page is parsed is used, but not one added later (from a timer or listener). Unlike browsers, stylesheets are fetched once the page has been parsed, not as the parser finds them; as scripts can't read styles yet, only the speed differs. |
| `base` | supported | `<base href>` changes how relative links resolve. |
| `math` (MathML) | partial | Its text is shown. |
| `svg` | ignored | |
| `head`, `title`, `script`, `style`, `template`, `link`, `meta`, `area`, `param`, `datalist`, `noembed`, `noframes`, `rp` | ignored | `display: none` in the built-in stylesheet. As in other browsers, a page's CSS can show them. |
| `source`, `track` | ignored | Not part of the visible page. |
| `input`, `textarea`, `select`, `button` | partial | Text fields show `[value     ]` at their `size`/`cols` or CSS width (default 20), underlined; an empty field shows its placeholder in italics; passwords show `*`. Checkboxes show `[x]`/`[ ]`, radios `(*)`/`( )`, selects `[chosen option ▾]`, buttons `[label]`, file inputs `[Choose file]`. Hidden inputs show nothing. A textarea shows on one line. In the viewer, Tab and link hints select controls as well as links (disabled ones are skipped), and Enter uses them: a text field or textarea is edited in a prompt on the bottom row (a textarea's text as one line), a checkbox is checked or unchecked, a radio button chosen (unchecking the others with its `name` in its form), a select opens a menu of its options (in a `multiple` select, choosing an option adds or removes it), and a reset button puts its form back. `readonly` fields can't be edited. A submit button sends its form (its `formaction`, `formmethod`, `formenctype` and `formnovalidate` win over the form's own); so does Enter when editing the only text field of a form, such as a search box (as if its first submit button were pressed). Forms are sent with GET (the data replaces the action's query) or POST, encoded as `application/x-www-form-urlencoded`, `multipart/form-data` or `text/plain`, always in UTF-8 (`accept-charset` is ignored). What is sent follows HTML's rules: named, enabled controls; checked checkboxes and radios (`on` without a `value`); chosen options; only the button pressed; `_charset_`; image buttons send `x` and `y` as 0. A form with an empty `required` field (or unchecked required checkbox or radio group, or a required select with no option with a value) is not sent: the field is selected and named in the status bar; `novalidate` turns this off. Other checks (`pattern`, `min`, `type=email`...) are not made. Forms that send to `mailto:` or `javascript:`, or with `method=dialog`, are not sent. Pages that answer a POST are always kept in the tab's history, so Back and Forward never send a form again. `type=button` buttons do only what the page's scripts do on a click (see [JavaScript](#javascript)), and file inputs can't choose files yet (a file input sends no file). Pages that hide real checkboxes with `opacity: 0` (Wikipedia's menus) show their labels instead (see `label` below); selecting one checks the box and opens its menu, as `:checked` rules apply. |
| `form`, `label`, `fieldset`, `legend`, `optgroup`, `option` | partial | Laid out as blocks or inline text; `option` and `optgroup` only inside a `select`. A `label` whose control isn't shown (it is `display: none`, `visibility: hidden` or `opacity: 0`) can be selected in its place, as clicking a label uses its control: sites hide checkboxes and show their labels as buttons, to open menus without JavaScript. Labels of controls that are shown are not selectable, so as not to stop twice for one control. |
| `iframe` | ignored | |
| Any element with the `hidden` attribute | supported | `[hidden] { display: none }`. |
| Other elements (`span`, `b`, `em`, `code`, unknown tags...) | partial | Inline unless CSS says otherwise: their text flows with the text around them, in their colours and font styles (`b` and `strong` bold, `em` and `i` italic, `u` underlined, `s` and `del` struck through...). |

## Text

| Feature | Status | Notes |
| --- | --- | --- |
| Whitespace collapsing | supported | Outside `pre`. |
| Word wrapping | supported | At spaces, and between CJK characters (a simple form of [UAX #14](https://www.unicode.org/reports/tr14/) with basic kinsoku rules). |
| Wide characters (CJK, emoji) | supported | Counted as two columns. |
| `&nbsp;` | supported | Does not break; shown as a space. |
| Control characters | supported | Removed, so pages cannot send escape sequences to the terminal. |

## CSS

Milestone 2 is in progress. The `style` crate runs the cascade and gives
every element a computed style, which layout uses to build and place the
boxes.
**Supported** properties are used when drawing the page; **computed** means a property gets its final value per element (see
`--dump-styles`) but is not used yet; **matched** means a selector is tested against elements,
with specificity; **parsed** means it is read but has no effect yet.

### Stylesheets

| Feature | Status | Notes |
| --- | --- | --- |
| `<style>` | computed | A `media` attribute is a media query list, as for `@media`. |
| `<link rel=stylesheet>` | supported | Resolved against the page's `<base href>`. Alternate stylesheets are skipped. A `media` attribute works as for `<style>`. A web page cannot load `file://` stylesheets. One that fails to load is skipped (`--dump` prints a warning). |
| `style=""` attribute | computed | |
| User-agent stylesheet | computed | Built in (`crates/style/src/ua.css`), from the HTML standard's rendering section. Links are `#0000ee` (`#551a8b` once visited, when history is tracked). |
| Presentational attributes | computed | As CSS that any of the page's rules beat: `align` (`text-align`) on `p`, `div`, `caption`, `h1`–`h6` and table cells, rows and row groups; `valign` (`vertical-align`) on cells, rows and row groups; `width` on `table`, `td`, `th`, `img`; `height` on `img`; `bgcolor` on `body`, tables, rows and cells; `<body text>` and `<font color>`; `<table align=center>`; and `<table cellpadding>` for its cells. Colours are names or hex digits with or without `#`; other text that HTML would turn into a colour is ignored. Other attributes (`<font size>`, `link`/`vlink`...) are ignored. |
| Style rules | computed | A rule with an invalid selector is skipped whole, as the spec says. |
| Cascade order | computed | Origin (the built-in stylesheet, then presentational attributes, then the page) and `!important`, then the `style` attribute, then specificity, then order. |
| `!important` | computed | |
| Inheritance | computed | `color`, `white-space`, `font-weight`, `font-style`, `text-align` and `caption-side` inherit; the others do not. |
| `inherit`, `initial`, `unset` | computed | `revert` and `revert-layer` are treated as `unset`. |
| `@media` | computed | Nested `@media` works. Rules are re-checked when the terminal is resized. See *Media queries* below. |
| Other at-rules (`@import`, `@font-face`, `@supports`, `@layer`...) | ignored | Skipped with their contents. |
| Nested rules | ignored | |
| Custom properties (`--x`) | computed | Inherited, and follow the cascade like other properties. `initial` removes the value; `inherit`, `unset` and `revert` take the parent's. Cycles make every property in them invalid. `@property` (typed properties) is ignored. |
| `var()` | computed | With fallbacks, nested `var()`, and inside functions such as `rgb()`. A declaration that is invalid once the variables are in acts as `unset`. Values longer than 64 KiB after substitution are invalid. |

### Media queries

The viewport is the terminal size in CSS pixels: 8 per column and 16 per row, so 80 columns is 640px wide.

| Feature | Status | Notes |
| --- | --- | --- |
| Media types | computed | `all` and `screen` match; `print` and the rest do not. `not` and `only` work. |
| `and`, `or`, `not`, brackets | computed | A query that cannot be parsed matches nothing, but the rest of its list still counts. |
| `width`, `height` (and `min-`/`max-`) | computed | Range syntax works too: `(width >= 600px)`, `(400px < width < 900px)`. |
| Lengths | computed | `px`, `em`/`rem` (16px), `ex`/`ch` (8px), `in`, `cm`, `mm`, `q`, `pt`, `pc`, and `calc()` with `+ - * /`. |
| `aspect-ratio`, `orientation` | computed | |
| `color` | computed | Reported as 8 bits per channel. `monochrome`, `color-index` and `grid` are 0. |
| `resolution` | computed | 1dppx. |
| `hover`, `any-hover`, `pointer`, `any-pointer` | computed | `hover` and `fine`, since the terminal has a mouse. |
| `scripting` | computed | `enabled` where scripts run, else `none`. |
| `prefers-color-scheme` | computed | `light`. |
| `prefers-reduced-motion`, `prefers-contrast` and similar | computed | `no-preference`. |
| Other features | ignored | Unknown, so the query does not match. |

### Selectors

| Selector | Status | Notes |
| --- | --- | --- |
| Type, `*`, `.class`, `#id` | matched | Type names are case-insensitive; ids and classes are case-sensitive. Quirks mode (case-insensitive classes) is not supported. |
| Attribute: `[a]`, `[a=v]`, `~=`, `\|=`, `^=`, `$=`, `*=`, `i`/`s` flags | matched | Values are case-sensitive unless the `i` flag is given, including for attributes like `type` that HTML compares without case. |
| Combinators: descendant, `>`, `+`, `~` | matched | |
| Selector lists (`a, b`) | matched | |
| `:root`, `:empty`, `:first-child`, `:last-child`, `:only-child`, `:*-of-type`, `:nth-child()`, `:nth-last-child()`, `:nth-of-type()`, `:nth-last-of-type()` | matched | |
| `:link`, `:visited`, `:any-link`, `:hover`, `:active`, `:focus`, `:focus-visible`, `:focus-within`, `:target`, `:checked`, `:disabled`, `:enabled` | matched | `:visited`, `:hover`, `:active`, `:focus*` and `:target` never match yet. `:checked` follows checkboxes, radio buttons and options as they are now, after the user changes them. |
| `:not()`, `:is()`, `:where()` | matched | Specificity follows Selectors 4: the most specific argument, or zero for `:where()`. `:is()` and `:where()` are forgiving: invalid selectors inside them are dropped. |
| Pseudo-elements (`::before`, `::after`, `::marker`, `:before`...) | parsed | They count towards specificity, but generated content is not shown yet. An `::after` box's `clear` is used, though: an empty box that clears floats at the end of an element (a "clearfix") makes it as tall as the floats in it, as it would. |
| `:has()`, namespaces (`ns\|p`), other pseudo-classes | ignored | The rule is skipped. |

### Properties

| Property | Status | Notes |
| --- | --- | --- |
| `display` | partial | Used: `none` hides; `block`, `flow-root`, `list-item`, `flex`, `grid` start a new line; `flex` lays out its children as flex items (see *Flexbox* below), and `grid` as grid items (see *Grid* below); `list-item` gets a marker; `inline-block`, `inline-flex`, `inline-grid` and `contents` flow like `inline` (so an `inline-flex` element's children stay in its line of text). `table` (and `inline-table`, as a block) lays out its rows and cells in a grid, with CSS's automatic table layout, simplified: each column is as wide as its content when there is room, and otherwise gets at least its longest word, sharing the rest; a table is never narrower than that, even if it overflows. Rows are as tall as their tallest cell, and cell content is at the top. Rows and cells outside a table get an anonymous one. `table-column` and `table-column-group` make no boxes. Two-keyword syntax is not parsed. The root element is always a block. |
| `white-space` | supported | `normal`, `pre`, `nowrap`, `pre-wrap`, `pre-line`; `break-spaces` acts like `pre-wrap`. Within one block, line wrapping follows the block's own `white-space`. |
| `color` | supported | Hex, named colours, `transparent`, `currentColor`, `rgb()`/`rgba()`, `hsl()`/`hsla()` (comma and space syntax, hue as a number or an angle, `none`). Not yet `hwb()`, `lab()`, `oklch()`, `color()` or `color-mix()`. The default text colour is the terminal's own. In the viewer, a colour that would be hard to read on the terminal's background (WCAG contrast below 4.5) is lightened, or darkened on a light terminal, keeping its hue; a grey becomes the terminal's own text colour. The terminal is assumed dark unless `COLORFGBG` says otherwise or `--light-background` is given. Drawn in 24-bit colour if the terminal says it shows it (`COLORTERM` is `truecolor` or `24bit`), otherwise as the nearest of xterm's 256-colour palette (its colour cube and greys, never the 16 colours themes change); `--colors truecolor` or `--colors 256` chooses. Backgrounds and half-block images are reduced the same way. |
| `background-color` | partial | Drawn behind block boxes (their content and padding) and behind the text of inline elements (`<code>`, `<mark>`). The page's own background (on `<html>`, or on `<body>` if `<html>` has none; white if neither has one) is the terminal's, and other backgrounds are drawn by how much they stand out from it, toned down so none glares: a white panel on a white page is not drawn, a dark header bar is. A background that is only a little lighter or darker than the page's (contrast below 1.1) is not drawn; one of another colour, such as a yellow `<mark>`, always shows. Table cells' and rows' backgrounds are drawn, with a gap between cells. |
| `background` | partial | Only its colour is kept. |
| `font-weight` | supported | `normal`, `bold`, `bolder`, `lighter` (relative to the parent, per CSS Fonts 4), 1–1000. 600 and over is drawn bold; there are no lighter weights in a terminal. |
| `font-style` | supported | `oblique` is treated as `italic`. Drawn in italics, where the terminal can. |
| `text-decoration-line`, `text-decoration` | partial | `underline` and `line-through` are drawn, through the text of descendants too. `overline` is computed but cannot be drawn in a terminal. Line style, colour and thickness are ignored. |
| `margin`, `margin-top`/`-right`/`-bottom`/`-left` | supported | Lengths (`px`, `em` and `rem` as 16px, `ch` and `ex` as 8px, `in`, `cm`, `mm`, `pt`, `pc`), percentages and `auto` (which centres a box with a `width`). Vertical margins collapse. Positions are rounded to whole cells. Not yet `vw`/`vh`, `calc()`, or logical properties (`margin-inline`, `margin-block`). |
| `padding`, `padding-top`/`-right`/`-bottom`/`-left` | supported | As for `margin`, but not negative or `auto`. |
| `width`, `min-width`, `max-width` | supported | `auto`/`none`, lengths and percentages, for block boxes; `min-width` wins over `max-width`. With `box-sizing: border-box` they include the padding (borders are only drawn on table parts, and never count). A box can end up wider than the page; `--dump` then prints lines past the width. Text is never wrapped narrower than 10 columns, except in table cells. A table cell's top and bottom padding is rounded to whole lines, and so is each table row's height; a table starts on a whole line, and the first line of text in a cell is moved to a whole line from its top (halfway goes up), so that text lines up with the table's lines. |
| `height` | partial | `auto`, lengths and percentages are computed, but only images use it (a percentage is ignored there); other boxes are as tall as their content. `min-height` and `max-height` are ignored. |
| `border`, `border-top`/`-right`/`-bottom`/`-left`, `border-style`, `border-width`, `border-color` and their side longhands (`border-top-style`...) | partial | Parsed in full (`thin`/`medium`/`thick` and lengths; every style; any colour). Drawn only on tables, their cells and captions, as box-drawing lines (`─│┌┬┼`...) a cell thick, joined where they meet. Borders are always collapsed, as with `border-collapse: collapse`: a cell's border and its neighbour's are one line, and a line between columns takes the place of the blank gap. Any visible style (not `none` or `hidden`) and any width above 0 is drawn as a thin solid line; `hidden` doesn't hide its neighbours' borders. On other elements borders are ignored. `border-collapse`, `border-spacing`, `border-radius` and `border-image` are ignored. |
| `text-align` | partial | `left`/`start`, `right`/`end`, `center`, `justify` (extra columns go to the gaps on the left, since a gap can't widen by part of a cell). Ignores direction: `start` is always left. |
| `caption-side` | supported | `top` and `bottom` (and `block-start`, `block-end`). |
| `vertical-align` | partial | Used by table cells: `top`, `middle` and `bottom` place the content in its row, in whole lines (rounded towards the top). `baseline` (the initial value) is the top, since every line in a terminal is the same height. `sub`, `super`, `text-top`, `text-bottom` and lengths are accepted and act as `baseline`; inline content is never moved. |
| `visibility` | partial | `hidden` and `collapse` leave the element out, as if it were `display: none`: browsers keep its room, but sites hide menus and dropdowns with `visibility` along with `height: 0` and `overflow: hidden`, which aren't supported, so its room would be a big gap. Inherited, but a child made `visible` again stays hidden. A dropdown opened by a checkbox (`:checked ~ .menu { visibility: visible }`), as on Wikipedia, opens when the checkbox is checked. |
| `opacity` | partial | `0` leaves the element out, as `visibility: hidden` does; anything above 0 is drawn as usual. |
| `position` | partial | `relative` moves a block box (and what is in it) by `top`/`left` (or `bottom`/`right`); a percentage of the height is ignored, and on inline boxes it is ignored. `absolute` and `fixed` take the box out of the normal flow, make it block-level, and place it by its offsets in its containing block (the nearest positioned ancestor's padding box, or the whole page; `fixed` boxes always in the page, from its top, as a terminal page has no screen to stick to), as wide as its content if `width` is `auto` and only one of `left` and `right` is set. Without offsets it goes where it would have been (after the box before it). Its height is that of its content (`height` is not supported, so `top` and `bottom` together don't stretch it). Positioned boxes are drawn after the normal flow, each in document order (`z-index` is ignored), but a background or line of text in one that would cover letters already drawn is left out: letters mixed together can't be read, and a box over the text hides what the page is there to show. Text placed off the page (`left: -9999px`) isn't drawn, nor is anything more than 50,000 rows down (`top: 999999999px`). An absolutely positioned element 1px wide, the "visually hidden" text for screen readers, stays in the normal flow and is shown, as wide as its text, as it often says what an icon means. `sticky` is where the normal flow puts it, but moved down to its `top` if that is nearer the top of the page (where it would stick as the page scrolls). |
| `top`, `right`, `bottom`, `left`, `inset` | partial | Lengths, percentages and `auto`, for `position` above. |
| `float` | partial | `left` and `right` (and `inline-start`, `inline-end`) move a box to that side of its container, block-level, as wide as its content if `width` is `auto`, and the lines of text after it wrap around it; a word too wide for the room beside it, or room of under 10 columns, moves down below it. Floats go side by side while there is room, and otherwise below the ones before. A float wider than half its container is laid out as a block instead, in the normal flow, with the text below it: beside it, the text would be squeezed into a few columns (as browsers' text is on a phone's screen). A float in the middle of a line of text goes below that line, rather than on it. Tables, flex and grid containers and rules beside a float are narrowed to the room beside it, or moved below it if they don't fit. Table cells, flex and grid items, floats, absolutely positioned boxes, `display: flow-root` and boxes with `overflow` other than `visible` or `clip` hold the floats in them, and grow to hold them; other boxes don't. Floats are drawn after the normal flow, so their backgrounds cover those of the blocks they are in. Ignored on flex and grid items and absolutely positioned boxes. |
| `clear` | supported | `left`, `right`, `both` (and `inline-start`, `inline-end`) move a block below the floats before it on those sides, in the same box that holds floats. Its top margin is then lost if the floats reach further than it. |
| `overflow`, `overflow-x`, `overflow-y` | partial | Nothing is cut off or scrolled. `hidden`, `scroll` and `auto` only make a box hold the floats in it (see `float`). |
| Everything else | ignored | |

### Flexbox

Flex containers are laid out by the [`taffy`](https://crates.io/crates/taffy) crate, which asks Termantula's own layout how wide an item's text can be and how tall it is at a width. Each child element of a flex container becomes a flex item, laid out as a block; runs of text between them become anonymous items (spaces between items are dropped). A link's number (`[3]`) goes into the link's first item. Margins inside an item don't collapse with the item's own. Flex and grid containers nested more than 16 deep are laid out as blocks.

| Property | Status | Notes |
| --- | --- | --- |
| `flex-direction`, `flex-wrap`, `flex-flow` | supported | |
| `justify-content`, `align-content`, `place-content` | supported | `flex-start` and `start` are the same (as are `left`), and so are `flex-end`, `end` and `right`; `safe` and `unsafe` are accepted and ignored. |
| `align-items`, `align-self` | partial | `baseline` lines up items' tops, as every line of text is the same height. |
| `flex-grow`, `flex-shrink`, `flex-basis`, `flex` | supported | `flex-basis: content` is treated as `auto`. |
| `order` | supported | |
| `gap`, `row-gap`, `column-gap` (and `grid-gap`...) | supported | Positions are snapped to whole cells when drawn, so gaps under 8px may show as one column or none. |
| `min-width` on flex items | partial | `0` is treated as `auto`: an item never shrinks narrower than its longest word, as its text would otherwise run into the next item. |
| List items | partial | A list item that is a flex item has no marker: lists laid out as rows are menus, nearly always with `list-style: none`, which isn't read yet. |
| `height`, `min-height`, `max-height` | ignored | Items are as tall as their content, or stretched to their line. |

### Grid

Grid containers are laid out by `taffy` too, in the same way as flex containers: each child element becomes a grid item, laid out as a block, and runs of text between them become anonymous items. The gaps and `align-*` properties above work for grids as well. Rows may be any number of pixels tall (`grid-template-rows: 25px`), but text is drawn in whole rows of cells, so a row that isn't a whole number of lines can move what follows it up or down a line.

| Property | Status | Notes |
| --- | --- | --- |
| `grid-template-columns`, `grid-template-rows` | partial | Lengths, percentages, `fr`, `auto`, `min-content`, `max-content`, `minmax()`, `fit-content()` and `repeat()` (a number, `auto-fill` or `auto-fit`; at most 1000 times). Line names (`[sidebar-start]`) are skipped, so items can't be placed by them yet. Percentages of rows are of the grid's height, which is never set, so they act as `auto`. `subgrid` and `masonry` are not supported. |
| `grid-template-areas` | supported | An item placed with `grid-area: name` (or `grid-row: name`...) goes in that area. |
| `grid-template`, `grid` | ignored | The shorthands; the longhands above work. |
| `grid-auto-columns`, `grid-auto-rows`, `grid-auto-flow` | supported | |
| `grid-column`, `grid-row`, `grid-area`, `grid-column-start`... | supported | Line numbers (negative from the end), `span`, area names, and named lines from areas (`main-start`). |
| `justify-items`, `justify-self`, `place-items`, `place-self` | supported | `legacy` is taken as `normal`. |

## JavaScript

JavaScript is on, as in other browsers, unless turned off for a site: `J`
in the viewer turns it off or on for the page's site (its host; local files count as one site)
and loads the page again. Choices are kept in `javascript.txt` in the user
data folder, next to `cookies.json`. `--js off` makes it off for sites with
no choice. A dump uses neither the file nor the key: it runs scripts unless
`--js off`. Scripts run as the parser reaches
them; then, once the page and its stylesheets have loaded, it hears
`DOMContentLoaded` and `load`, its timers run,
and it hears the clicks you make (Enter or a link hint on a link or form control). A click a
listener cancels (`preventDefault`) isn't followed. Listeners for a click
may run for 100 ms, and are stopped past that. Where scripts run,
`<noscript>` is hidden, and the status bar says `JS`.

What scripts can use of the DOM:

| Feature | Status | Notes |
| --- | --- | --- |
| `window`, `console` | partial | `window` is the global object. `console.log`, `info`, `debug`, `warn` and `error` are kept. |
| `document` | partial | `documentElement`, `head`, `body`, `forms`, `URL`, `documentURI`, `location`, `referrer` (always empty), `title` (read and set), `readyState` (`loading` while the page is parsed, `interactive` at `DOMContentLoaded`, then `complete` at `load`, with a `readystatechange` event at each, and `onreadystatechange`), `currentScript`, `defaultView`, `getElementById`, `createElement`, `createTextNode`. |
| Finding nodes | supported | `querySelector`, `querySelectorAll` (the same selectors as stylesheets; an invalid one throws a `SyntaxError`), `getElementsByTagName`, `getElementsByClassName`, `matches`, `closest`. Lists are arrays, not live. |
| The tree | supported | `parentNode`, `parentElement`, `childNodes`, `children`, first/last child and element child, siblings, `childElementCount`, `isConnected`, `contains`, `hasChildNodes`, `nodeType`, `nodeName`, `nodeValue`, `ownerDocument`. Each node has one object, so `===` works and properties set on it stay. |
| Changing the tree | supported | `appendChild`, `insertBefore`, `removeChild`, `replaceChild`, `remove`, `append`, `prepend`, `before`, `after`, `replaceWith`. Moves that would put a node inside itself throw a `HierarchyRequestError`. |
| Text | supported | `textContent` (read and set), `innerText` (as `textContent`), `data` on text and comments. |
| Attributes | supported | `getAttribute`, `setAttribute`, `removeAttribute`, `hasAttribute`, `toggleAttribute`, `getAttributeNames`, `id`, `className`, `hidden`, `title`, `lang`, `dir`, `accessKey`, `classList` (`add`, `remove`, `toggle`, `replace`, `contains`, `item`, `length`, `value`). |
| Element classes | partial | `HTMLAnchorElement`, `HTMLAreaElement`, `HTMLLinkElement`, `HTMLScriptElement`, `HTMLImageElement`, `HTMLIFrameElement`, `HTMLMetaElement`, `HTMLBaseElement`, `HTMLStyleElement`, `HTMLTitleElement` (and the form controls' below), with their attributes as properties: `a.href`, `link.rel`, `script.async`, `img.alt`, `meta.httpEquiv`... Addresses (`href`, `src`) read as the full URL, resolved against the page's base URL. A link's URL parts (`a.hostname`, `a.pathname`...), `crossOrigin`, `relList`, `dataset`, and numbers such as `img.width` are not there yet; other elements are `HTMLElement`. |
| `element.style` | partial | Reads and writes declarations in the `style` attribute (`style.color`, `style.backgroundColor`, `style.setProperty`...), not the computed style. |
| Events | partial | `addEventListener` (with `capture`, `once`, `passive`, and objects with `handleEvent`), `removeEventListener`, `dispatchEvent`, on nodes and `window`: events capture down to their target and bubble back up (`document`, then `window`), and `stopPropagation`, `stopImmediatePropagation` and `preventDefault` work. `Event`, `CustomEvent`, `UIEvent` and `MouseEvent` can be made with `new`. A listener that throws is reported on the console, and the others still run. |
| Event handlers | partial | `onclick`, `onload`, `oninput` and the like, as properties and as attributes (`<button onclick="...">`, `<body onload="...">` for the window's); returning `false` cancels the event. |
| Events from the browser | partial | `DOMContentLoaded` and then `load` after the scripts run; `click` (a trusted `MouseEvent`) when you use a link or form control; `element.click()`; `input` (an `InputEvent`) and then `change` when you have edited a text field (once, when you press Enter) or chosen an option, if that changed it. Clicking a checkbox or radio button checks it before its click listeners run, puts it back if they cancel the click, and otherwise sends `input` and `change`, as browsers do. Clicking a submit button (or Enter in a form's only text field, which clicks its first submit button, or with none fires `submit` on the form) checks the form's `required` fields (an `invalid` event at the first that is empty, which is then selected in the viewer), then fires `submit` (a `SubmitEvent` with its `submitter`); if no listener cancels it, the form is sent, with what the listeners left in it. Clicking a reset button fires `reset`, and resets the form unless a listener cancels it. Not yet: keys, focus. `javascript:` links do nothing but their click. |
| Form controls | partial | `HTMLInputElement`, `HTMLTextAreaElement`, `HTMLSelectElement`, `HTMLOptionElement`, `HTMLButtonElement`, `HTMLFormElement`. `value` (what was typed, for text fields; the `value` attribute, or `on`, for checkboxes and radios), `defaultValue`, `checked`, `defaultChecked`, `type`, `form`; a select's `options`, `selectedIndex`, `selectedOptions`, `value`, `add` and `remove(i)`; an option's `selected`, `defaultSelected`, `text`, `value`, `index`; a form's `elements`, `method`, `submit()` (sends it at once, without `submit` or checks), `requestSubmit(button)` (as a click on the button), `reset()` and `checkValidity()` (`required` fields only; other checks always pass); `name`, `disabled`, `required`, `readOnly`, `placeholder` and other attributes as properties. What scripts set is what the page shows and sends. A form a script sends, as the page loads, from a timer or from a listener, is loaded in its tab (the last one, if it sends several). |
| Timers | supported | `setTimeout`, `setInterval` (with arguments, or code as a string), `clearTimeout`, `clearInterval`, `requestAnimationFrame` (60 frames a second), `cancelAnimationFrame`, `performance.now()`. As in browsers, timers set by timers nested more than 5 deep, and intervals, wait at least 4 ms, and a timer set by a timer waits for the next turn. In the viewer, timers run on time in the tab on screen, and at most once a second in other tabs; pages in the history are paused. A dump runs the page's timers due in its first second, at once, without waiting. Due timers may run for 100 ms in all; one that runs longer is stopped and cleared. |
| `fetch` | partial | `fetch(url, init)` with `method`, `headers`, `body` (a string, `ArrayBuffer` or typed array), `mode` (`cors`, `same-origin`, `no-cors`), `credentials` (`omit`, `same-origin`, `include`), `redirect` (`follow`, `error`, `manual`) and `signal`. `Request`, `Response` (`status`, `ok`, `statusText`, `url`, `type`, `redirected`, `headers`, `text()`, `json()`, `arrayBuffer()`, `bytes()`, `clone()`, `Response.json`, `Response.error`, `Response.redirect`) and `Headers` (case-insensitive, sorted, combined with `, `). The browser sends the requests in the background, with the same cookies as pages, up to six at once, and the page's other events go on meanwhile; a dump sends them as the page settles (at most 100), answering each before its clock moves on. Which other sites a page may read follows CORS (see Networking). A request that fails or is refused rejects with `TypeError: Failed to fetch`, and the reason is on the console, as in browsers. Bodies are not streamed (`body` is `null`); a `URLSearchParams` body is sent as a form's would be, but `Blob` and `FormData` bodies are not supported, nor `cache`, `keepalive` or `priority`. |
| `XMLHttpRequest` | partial | `open`, `setRequestHeader`, `send`, `abort`, `status`, `statusText`, `responseText`, `response` (`responseType` `""`, `text`, `json`, `arraybuffer`), `responseURL`, `getResponseHeader`, `getAllResponseHeaders`, `withCredentials`, `timeout`, and the events (`readystatechange`, `loadstart`, `progress`, `load`, `error`, `abort`, `timeout`, `loadend`, as `on...` properties too). Sent as `fetch` is, in CORS mode. Synchronous requests (`open(..., false)`) throw an `InvalidAccessError`; `responseXML` is always `null`; `upload` fires no events. |
| `AbortController`, `AbortSignal` | supported | `abort(reason)`, `aborted`, `reason`, `throwIfAborted`, `onabort`, `AbortSignal.abort`, `timeout` and `any`. Aborting a `fetch` rejects it, and its answer is ignored. |
| `URL`, `URLSearchParams` | supported | Parsed as the URL standard says (with the `url` crate): `new URL(url, base)`, `URL.canParse`, `URL.parse`, every part to read and set (`href`, `protocol`, `host`, `pathname`, `search`, `hash`...), `origin`, and `searchParams`, which stays in step with the URL. `URLSearchParams` from a query string, pairs or an object, with `get`, `getAll`, `set`, `append`, `delete`, `has`, `sort`, `size` and iteration. `URL.createObjectURL` throws, as there are no `Blob`s. |
| `location` | supported | `window.location` and `document.location`: every part of the page's address, as for `URL`. Setting `location`, `href` or another part, or calling `assign`, loads the new address once the script is done; `replace` does too, in the page's place in the tab's history, so Back skips it (as for pages that pass you on); `reload()` loads the page again. If only the `#fragment` changes, the page scrolls there instead, and its scripts hear `hashchange` (a `HashChangeEvent` with `oldURL` and `newURL`), as they do when you follow a `#` link or go Back or Forward within the page. `javascript:` addresses are ignored. |
| `document.cookie` | supported | Reads the page's cookies as `name=value; name=value`, without those marked `HttpOnly`; setting it sets one cookie as a `Set-Cookie` header from the page's address would, with the same rules (domain, path, expiry, `Secure`, `SameSite`), except that it can't set an `HttpOnly` cookie or replace one. They are the browser's cookies, shared with the page's requests and other tabs, and kept as other cookies are. Pages that aren't `http` or `https` (such as files) have none. |
| `matchMedia`, `innerWidth`, `innerHeight` | supported | `matchMedia(query)` answers as `@media` does in stylesheets (so `prefers-color-scheme` is `light`, and `scripting` is `enabled`), with `matches`, `media`, and `change` events (`addEventListener`, `onchange`, and the old `addListener`) when the terminal is resized and the answer changes; then the window hears `resize`. `innerWidth` and `innerHeight` (and `outerWidth`, `outerHeight`) are the viewport's size in CSS pixels. A list's `media` is the query as given, not tidied as browsers do. |
| `innerHTML`, `history.pushState`, `TextEncoder` | ignored | Not yet. |

## Networking

| Feature | Status | Notes |
| --- | --- | --- |
| `http:`, `https:`, `file:` | supported | Redirects are followed (up to 20; a POST becomes a GET, except after a 307 or 308); a redirect to another scheme, such as `file:`, is refused. A web page can't load local files. A page is decoded by the `charset` in its `Content-Type`, else as UTF-8. |
| Background loading | supported | Pages load in the background, so the viewer keeps scrolling, switching tabs and so on meanwhile; Esc stops the tab on screen loading. Each tab loads one page at a time (following another link replaces the load), but pages opening in new tabs all load at once. A page's linked stylesheets are fetched at the same time, up to six at once, and applied in document order. |
| Requests from scripts (CORS) | supported | `fetch` and `XMLHttpRequest` follow the Fetch standard: a request to the page's own origin (scheme, host and port) always works. One to another origin is sent with an `Origin` header, and its answer is given to the page only if the server allows that origin (`Access-Control-Allow-Origin`), on every redirect too; a request a plain form couldn't make (another method, or headers other than `Accept`, `Accept-Language`, `Content-Language` and a form's `Content-Type`) is first asked about with a preflight `OPTIONS` request, and sent only if the server allows its method and headers. Cookies go to another origin only with `credentials: "include"` (`withCredentials`), and the answer is then read only if the server also says `Access-Control-Allow-Credentials: true` (`*` is not enough). A page sees only the headers other origins expose, never `Set-Cookie`. Headers only the browser may set (`Cookie`, `Host`, `Origin`, `Referer`, `Sec-*`...) are dropped from scripts' requests. No `Referer` is sent. Preflight answers are not cached. Pages can't read local files (`file:`), even from a local page. |
| Cookies | supported | Set by `Set-Cookie` headers and sent back with each request (page, stylesheets, forms) as RFC 6265 says: by domain and path, `Secure` only over HTTPS, `Expires` and `Max-Age`. Cookies with an expiry date are kept between runs of the viewer in `cookies.json` in `$XDG_DATA_HOME/termantula` (or `~/.local/share/termantula`), readable only by you; a file that can't be read is moved aside to `cookies.json.broken`. Cookies for a whole top-level domain (`Domain=com`) are refused, but other public suffixes (`co.uk`, `github.io`) are not checked, as no public suffix list is used. `SameSite` is followed: a `Strict` cookie goes only with requests you make or that its own site's pages make; a `Lax` cookie also goes with links from other sites, but not with their forms that POST or their stylesheets; a `None` cookie goes with everything, and must be `Secure`. A cookie without `SameSite` is treated as `Lax`, as Chrome does (without Chrome's two-minute exception for new cookies). Which requests are from the same site is approximated without the public suffix list: a site is the scheme and the host's last two labels (three for hosts like `bbc.co.uk`), so `a.github.io` and `b.github.io` count as one site. `--dump` keeps cookies only while loading the page. Scripts' requests send and keep cookies too, and scripts can read and set them with `document.cookie` (see Scripting). |

## Roadmap

Planned changes to how something already listed above works.

- **Editing form fields in place** (milestone 6). Text fields are edited in
  a prompt at the bottom of the screen for now. Later, typing will happen in
  the field itself, with a cursor, and a `textarea` will show its lines.
