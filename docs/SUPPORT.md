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

Longer notes: [support/html.md](support/html.md#html-elements).

| Element | Status | Notes |
| --- | --- | --- |
| `p`, `div`, `section`, `article`, `main`, `nav`, `header`, `footer`, `aside`, `address`, `center`, `form`, `fieldset`, `legend`, `figure`, `figcaption`, `hgroup`, `search`, `dl`, `dt` | partial | `display: block` in the built-in stylesheet: start on a new line. `p`, `dl` and `figure` have 1em margins above and below: a blank line. |
| `h1`–`h6` | partial | Bold, with a blank line (1em margin) around them. A terminal has one size of text, so `h1` and `h2` are underlined instead (`text-decoration: underline` in the built-in stylesheet). |
| `<!DOCTYPE>` (quirks mode) | partial | Pages with no or an old doctype get the HTML standard's table and form quirks; its other quirks are not followed. |
| `a` | supported | Numbered `[1]`, `[2]`…, in the link colour, followed with Tab and Enter; `--dump` lists them under References; `#id` links scroll within the page. |
| `id` attribute, `<a name>` | supported | Targets for `#id` links, including percent-encoded ids. |
| `ul`, `ol`, `menu`, `dir`, `li` | partial | Markers from `list-style-type` (`*`, `o`, `+`, `1.`…) hang in 5 columns of padding; `start`, `value` and `type` work; `reversed` is ignored. |
| `pre`, `listing`, `xmp`, `plaintext` | supported | `white-space: pre` in the built-in stylesheet. Tabs expand to 8 columns. |
| `br` | supported | |
| `hr` | supported | A line of `─` across the width. |
| `blockquote`, `dd` | partial | Indented by their 40px (5 column) left margin. |
| `q` | supported | In quotation marks (`“` and `”`), from `::before` and `::after` in the built-in stylesheet. |
| `details`, `summary` | partial | Closed: only the summary is shown. `open`: everything. Not toggleable yet, and no disclosure triangle. |
| `dialog` | partial | Shown only with `open` (`dialog:not([open]) { display: none }`); `showModal()` shows it in place, not over the page. |
| `img` | partial | Kitty, Sixel or iTerm2, else half blocks; `alt` text in dumps and until loaded; emoji images as emoji. PNG, JPEG, GIF, WebP, BMP, ICO, SVG; not AVIF, `srcset` or `<picture>`. |
| `table`, `thead`, `tbody`, `tfoot`, `tr`, `td`, `th`, `caption` | partial | A grid with `colspan`/`rowspan`, lines where CSS gives borders, and cell backgrounds; most table attributes work; never wider than the page; `col` and `colgroup` are ignored. |
| `noscript` | supported | Shown where scripts don't run; hidden where they do, its content then being text, as browsers parse it. |
| `script` | partial | Run with QuickJS as the parser reaches them, with `src`, `defer`, `async` and modules, which may import others; each may run 2 s and use 256 MiB. See JavaScript. |
| `base` | supported | `<base href>` changes how relative links resolve. |
| `math` (MathML) | partial | Its text is shown. |
| `svg` | partial | Drawn as an image in the viewer, as an SVG `<img>` is; `--dump` leaves it out. |
| `head`, `title`, `script`, `style`, `template`, `link`, `meta`, `area`, `param`, `datalist`, `noembed`, `noframes`, `rp` | ignored | `display: none` in the built-in stylesheet. As in other browsers, a page's CSS can show them. |
| `source`, `track` | ignored | Not part of the visible page. |
| `input`, `textarea`, `select`, `button` | partial | Shown as `[text   ]`, `[x]`, `(*)`, `[option ▾]`, `[button]` (icon-only: named in the viewer, not in dumps); used with Tab and link hints; text edited in a bottom-row prompt; forms send GET and POST. |
| `form`, `label`, `fieldset`, `legend`, `optgroup`, `option` | partial | Laid out as blocks or inline text; `option`/`optgroup` only in a `select`. A label whose control is hidden can be selected in its place. |
| `iframe` | ignored | |
| Any element with the `hidden` attribute | supported | `[hidden] { display: none }`. |
| Other elements (`span`, `b`, `em`, `code`, unknown tags...) | partial | Inline unless CSS says otherwise, in their colours and font styles (`b` bold, `em` italic, `u` underlined, `del` struck through…). |

## Text

| Feature | Status | Notes |
| --- | --- | --- |
| Whitespace collapsing | supported | Outside `pre`. |
| Word wrapping | supported | At spaces, and between CJK characters (a simple form of [UAX #14](https://www.unicode.org/reports/tr14/) with basic kinsoku rules). |
| Wide characters (CJK, emoji) | supported | Counted as two columns. |
| `&nbsp;` | supported | Does not break; shown as a space. |
| Control characters | supported | Removed, so pages cannot send escape sequences to the terminal. |

## CSS

The `style` crate runs the cascade and gives
every element a computed style, which layout uses to build and place the
boxes.
**Supported** properties are used when drawing the page; **computed** means a
property gets its final value per element (see
`--dump-styles`) but is not used yet; **matched** means a selector is tested against elements,
with specificity; **parsed** means it is read but has no effect yet.

### Stylesheets

Longer notes: [support/css.md](support/css.md#stylesheets).

| Feature | Status | Notes |
| --- | --- | --- |
| `<style>` | computed | A `media` attribute is a media query list, as for `@media`. |
| `<link rel=stylesheet>` | supported | Resolved against `<base href>`, with `media`; alternate and `file://` stylesheets are skipped, as is one that fails to load. |
| `style=""` attribute | computed | |
| User-agent stylesheet | computed | Built in (`crates/style/src/ua.css`), from the HTML standard's rendering section. Links are `#0000ee` (`#551a8b` once visited, when history is tracked). |
| Presentational attributes | computed | `align`, `valign`, `width`, `height`, `bgcolor`, `text`, `<font color>` and `cellpadding`, as CSS any of the page's rules beat; `<font size>` and `link` are ignored. |
| Style rules | computed | A rule with an invalid selector is skipped whole, as the spec says. |
| Cascade order | computed | Origin (the built-in stylesheet, then presentational attributes, then the page) and `!important`, then the `style` attribute, then specificity, then order. |
| `!important` | computed | |
| Inheritance | computed | `color`, `white-space`, `font-weight`, `font-style`, `text-align` and `caption-side` inherit; the others do not. |
| `inherit`, `initial`, `unset` | computed | `revert` and `revert-layer` are treated as `unset`. |
| `@media` | computed | Nested `@media` works. Rules are re-checked when the terminal is resized. See *Media queries* below. |
| `@supports` | computed | Rules apply if the condition holds, i.e. if Termantula understands that property and value; `not`, `and`, `or` and `selector()` work. |
| `@layer` | computed | Named, listed, anonymous and nested layers, ordered as the standard says; `!important` reverses the order. |
| `@import` | computed | Fetched relative to the importing stylesheet, with `layer`, `supports()` and media queries; at most 8 deep. Imports added later by scripts don't load. |
| Other at-rules (`@font-face`...) | ignored | Skipped with their contents. |
| Nested rules | ignored | |
| Custom properties (`--x`) | computed | Inherited and cascaded like other properties; cycles make them invalid; `@property` is ignored. |
| `var()` | computed | With fallbacks, nested `var()`, and inside functions such as `rgb()`. A declaration that is invalid once the variables are in acts as `unset`. Values longer than 64 KiB after substitution are invalid. |

### Media queries

Longer notes: [support/css.md](support/css.md#media-queries).

The viewport is the terminal size in CSS pixels: 8 per column and 16 per row, so
80 columns is 640px wide.

| Feature | Status | Notes |
| --- | --- | --- |
| Media types | computed | `all` and `screen` match; `print` matches instead of `screen` only when extracting (see Extraction). `not` and `only` work. |
| `and`, `or`, `not`, brackets | computed | A query that cannot be parsed matches nothing, but the rest of its list still counts. |
| `width`, `height` (and `min-`/`max-`) | computed | Range syntax works too: `(width >= 600px)`, `(400px < width < 900px)`. |
| Lengths | computed | `px`, `em`/`rem` (16px), `ex`/`ch` (8px), absolute units, `vw`/`vh`/`vmin`/`vmax` (not in queries), `calc()`, `min()`, `max()`, `clamp()`, mixing lengths and percentages. |
| `aspect-ratio`, `orientation` | computed | |
| `color` | computed | Reported as 8 bits per channel. `monochrome`, `color-index` and `grid` are 0. |
| `resolution` | computed | 1dppx. |
| `hover`, `any-hover`, `pointer`, `any-pointer` | computed | `hover` and `fine`, since the terminal has a mouse. |
| `scripting` | computed | `enabled` where scripts run, else `none`. |
| `prefers-color-scheme` | computed | `light`. |
| `prefers-reduced-motion`, `prefers-contrast` and similar | computed | `no-preference`. |
| Other features | ignored | Unknown, so the query does not match. |

### Selectors

Longer notes: [support/css.md](support/css.md#selectors).

| Selector | Status | Notes |
| --- | --- | --- |
| Type, `*`, `.class`, `#id` | matched | Type names are case-insensitive; ids and classes are case-sensitive. Quirks mode (case-insensitive classes) is not supported. |
| Attribute: `[a]`, `[a=v]`, `~=`, `\|=`, `^=`, `$=`, `*=`, `i`/`s` flags | matched | Values are case-sensitive unless the `i` flag is given, including for attributes like `type` that HTML compares without case. |
| Combinators: descendant, `>`, `+`, `~` | matched | |
| Selector lists (`a, b`) | matched | |
| `:root`, `:empty`, `:first-child`, `:last-child`, `:only-child`, `:*-of-type`, `:nth-child()`, `:nth-last-child()`, `:nth-of-type()`, `:nth-last-of-type()` | matched | |
| `:link`, `:visited`, `:any-link`, `:hover`, `:active`, `:focus`, `:focus-visible`, `:focus-within`, `:target`, `:checked`, `:disabled`, `:enabled`, `:defined` | matched | `:checked` and `:defined` work; `:visited`, `:hover`, `:active`, `:focus*` and `:target` never match yet. |
| `:not()`, `:is()`, `:where()` | matched | Specificity follows Selectors 4: the most specific argument, or zero for `:where()`. `:is()` and `:where()` are forgiving: invalid selectors inside them are dropped. |
| Nesting (`.card { .title { } &:hover { } > p { } }`) | matched | Nested style rules, with or without `&`, and nested `@media`, `@supports` and `@layer`, as in current browsers. |
| `::before`, `::after` (and `:before`, `:after`) | partial | Their `content` shown as text, inline or as a block; absolutely positioned ones and icon-font characters are left out; empty ones take room only as flex or grid items; clearfixes work. |
| Other pseudo-elements (`::marker`, `::first-line`, `::selection`...) | parsed | They count towards specificity; their rules are not used. |
| `content` | partial | Strings, `attr()`, `open-quote` and `close-quote` (`“` and `”`; `quotes` is ignored), `none` and `normal`. Counters (`counter()`) and images give nothing; alternative text after `/` is skipped. |
| `:has()`, namespaces (`ns\|p`), other pseudo-classes | ignored | The rule is skipped. |

### Properties

Longer notes: [support/css.md](support/css.md#properties).

| Property | Status | Notes |
| --- | --- | --- |
| `display` | partial | `none`, block-level, `list-item`, `flex`, `grid` and `table` are laid out; `inline-block`, `inline-flex`, `inline-grid` and `contents` flow like `inline`. |
| `white-space` | supported | `normal`, `pre`, `nowrap`, `pre-wrap`, `pre-line`; `break-spaces` acts like `pre-wrap`. Within one block, line wrapping follows the block's own `white-space`. |
| `color` | supported | Every CSS colour syntax, made readable on the terminal's background; 24-bit or the nearest of 256 colours. |
| `background-color` | partial | Drawn behind block boxes and behind the text of inline elements. |
| `background` | partial | Only its colour and whether it has an image are kept. |
| `background-image` | partial | Not drawn; noted only so the room an inline element keeps for one (an icon) is left out too. |
| `font-weight` | supported | `normal`, `bold`, `bolder`, `lighter` (relative to the parent, per CSS Fonts 4), 1–1000. 600 and over is drawn bold; there are no lighter weights in a terminal. |
| `font-style` | supported | `oblique` is treated as `italic`. Drawn in italics, where the terminal can. |
| `text-decoration-line`, `text-decoration` | partial | `underline` and `line-through` are drawn, through the text of descendants too. `overline` is computed but cannot be drawn in a terminal. Line style, colour and thickness are ignored. |
| `margin`, `margin-top`/`-right`/`-bottom`/`-left` | supported | Lengths, percentages and `auto` (centring); vertical margins collapse; vertical ones rounded to whole lines, horizontal to cells; an inline element's sides make at most one space. |
| `padding`, `padding-top`/`-right`/`-bottom`/`-left` | supported | As for `margin`, but not negative or `auto`. |
| `width`, `min-width`, `max-width` | supported | `auto`, lengths and percentages for block boxes; `min-width` wins over `max-width`. |
| `height` | partial | `auto`, lengths and percentages are computed, but only images use it (a percentage is ignored there); other boxes are as tall as their content. `min-height` and `max-height` are ignored. |
| `border`, `border-top`/`-right`/`-bottom`/`-left`, `border-style`, `border-width`, `border-color` and their side longhands (`border-top-style`...) | partial | Parsed in full; drawn as box-drawing lines around blocks and table cells. |
| `text-align` | partial | `left`/`start`, `right`/`end`, `center`, `justify` (extra columns go to the gaps on the left, since a gap can't widen by part of a cell). Ignores direction: `start` is always left. |
| `caption-side` | supported | `top` and `bottom` (and `block-start`, `block-end`). |
| `vertical-align` | partial | `top`, `middle`, `bottom` place table-cell content in whole lines; inline content is never moved. |
| `visibility` | partial | `hidden` and `collapse` leave the element out, unlike browsers, which keep its room (sites hide menus with it). |
| `user-select`, `-webkit-user-select` | partial | Computed; used only by `--extract`, which leaves code listings' unselectable line numbers out of code. |
| `opacity` | partial | `0` leaves the element out, as `visibility: hidden` does; anything above 0 is drawn as usual. |
| `clip`, `clip-path` (and `-webkit-clip-path`) | partial | Only used to leave out "visually hidden" elements (clipped to nothing); any other clip is not applied. |
| `transform` (and `-webkit-transform`) | partial | Not applied, except that a positioned element moved off by its whole size (as a percentage, or in pixels) is left out (slide-in menus). |
| `fill`, `stroke` | partial | Inherited, and used only in inline SVGs (see `svg`): `none`, colours and `currentColor`. Gradients and patterns (`url(#…)`) and `context-fill` are not supported, so make the declaration invalid. |
| `position` | partial | `relative`, `absolute` and `fixed` approximated (`fixed` as `absolute` in the page); `sticky` as `relative`; `z-index` ignored; visually hidden elements left out. |
| `top`, `right`, `bottom`, `left`, `inset` | partial | Lengths, percentages and `auto`, for `position` above. |
| `float` | partial | `left` and `right` float a box to that side and text wraps around it. |
| `clear` | supported | `left`, `right`, `both` move a block below earlier floats on those sides. |
| `overflow`, `overflow-x`, `overflow-y` | partial | Nothing is cut off or scrolled. `hidden`, `scroll` and `auto` only make a box hold the floats in it (see `float`). |
| Everything else | ignored | |

### Flexbox

Longer notes: [support/css.md](support/css.md#flexbox).

Flex containers are laid out by the [`taffy`](https://crates.io/crates/taffy)
crate, which asks Termantula's own layout how wide an item's text can be and how
tall it is at a width. Each child element of a flex container becomes a flex
item, laid out as a block; runs of text between them become anonymous items
(spaces between items are dropped). A link's number (`[3]`) goes into the link's
first item. Margins inside an item don't collapse with the item's own. Flex and
grid containers nested more than 16 deep are laid out as blocks.

| Property | Status | Notes |
| --- | --- | --- |
| `flex-direction`, `flex-wrap`, `flex-flow` | supported | |
| `justify-content`, `align-content`, `place-content` | supported | `flex-start` and `start` are the same (as are `left`), and so are `flex-end`, `end` and `right`; `safe` and `unsafe` are accepted and ignored. |
| `align-items`, `align-self` | partial | `baseline` lines up items' tops, as every line of text is the same height. |
| `flex-grow`, `flex-shrink`, `flex-basis`, `flex` | supported | `flex-basis: content` is treated as `auto`. |
| `order` | supported | |
| `gap`, `row-gap`, `column-gap` (and `grid-gap`...) | supported | Positions are snapped to whole cells when drawn, so gaps under 8px may show as one column or none. |
| `min-width` on flex items | partial | `0` is treated as `auto`: an item never shrinks narrower than its longest word, as its text would otherwise run into the next item. |
| `list-style-type`, `list-style` | partial | `none`, `disc`, `circle`, `square`, `decimal(-leading-zero)`, alpha and roman; the `list-style` shorthand sets the type. |
| List items | partial | A list item that is a flex item has no marker: its marker would hang over the item before it. |
| `height`, `min-height`, `max-height` | ignored | Items are as tall as their content, or stretched to their line. |

### Grid

Longer notes: [support/css.md](support/css.md#grid).

Grid containers are laid out by `taffy` too, in the same way as flex containers:
each child element becomes a grid item, laid out as a block, and runs of text
between them become anonymous items. The gaps and `align-*` properties above
work for grids as well. Rows may be any number of pixels tall
(`grid-template-rows: 25px`), but text is drawn in whole rows of cells, so a row
that isn't a whole number of lines can move what follows it up or down a line.

| Property | Status | Notes |
| --- | --- | --- |
| `grid-template-columns`, `grid-template-rows` | partial | Lengths, percentages, `fr`, `auto`, `min-`/`max-content`, `minmax()`, `fit-content()`, `repeat()` (with `auto-fill`/`auto-fit`), and line names. |
| `grid-template-areas` | supported | An item placed with `grid-area: name` (or `grid-row: name`...) goes in that area. |
| `grid-template`, `grid` | ignored | The shorthands; the longhands above work. |
| `grid-auto-columns`, `grid-auto-rows`, `grid-auto-flow` | supported | |
| `grid-column`, `grid-row`, `grid-area`, `grid-column-start`... | supported | Line numbers (negative from the end), `span`, area names, and named lines from areas (`main-start`). |
| `justify-items`, `justify-self`, `place-items`, `place-self` | supported | `legacy` is taken as `normal`. |

## JavaScript

Longer notes: [support/js.md](support/js.md#javascript).

Scripts run in the viewer unless turned off for a site with `J` (kept in
`javascript.txt`); `--js off` turns them off for other sites. Dumps run no
scripts unless `--js on`. How scripts run, with their limits:
[support/js.md](support/js.md#how-scripts-run).

What scripts can use of the DOM:

| Feature | Status | Notes |
| --- | --- | --- |
| `window`, `console` | partial | `window` is the global object. `console.log`, `info`, `debug`, `warn` and `error` are kept, without control characters; an error shows the stack of where it was thrown. |
| `document` | partial | Its tree, `title`, `URL`, `readyState`, `create*` methods and more. |
| Finding nodes | supported | `querySelector(All)`, `getElementsBy*`, `matches`, `closest`, `createTreeWalker`; the same selectors as stylesheets. |
| The tree | supported | Parents, children, siblings, `contains`, `compareDocumentPosition`, `nodeType` (and `Node.ELEMENT_NODE`…), `nodeName`, `nodeValue` and so on. |
| Changing the tree | supported | `appendChild`, `insertBefore`, `remove`, `append`, `insertAdjacentElement`, `cloneNode`… The page is restyled and laid out again after changes. |
| Other documents | partial | `document.implementation.createHTMLDocument`, as jQuery uses to parse HTML away from the page. |
| `DOMParser` | partial | `parseFromString(markup, 'text/html')` without running scripts; `adoptNode` and `importNode`. |
| Text | supported | `textContent` (read and set), `innerText` (as `textContent`), `data` on text and comments. |
| HTML as text | supported | `innerHTML`, `outerHTML` and `insertAdjacentHTML`, parsed as HTML; scripts in them don't run, as in browsers. |
| Attributes | supported | `getAttribute` and its kin, `attributes`, `dataset`, `classList` and the common reflected properties (`id`, `className`, `hidden`…). |
| Element classes | partial | The common `HTML…Element` classes and their properties, and the parts of a link's address (`a.hostname`…). |
| `element.style` | partial | Reads and writes declarations in the `style` attribute (`style.color`, `style.backgroundColor`, `style.setProperty`...), not the computed style. |
| Events | partial | `addEventListener` with `capture`, `once`, `passive`; capture and bubble phases; `Event`, `CustomEvent` and the usual subclasses. |
| Event handlers | partial | `onclick`, `onload`, `oninput`, `oninvalid` and the like, as properties and as attributes (`<button onclick="...">`, `<body onload="...">` for the window's); returning `false` cancels the event. |
| Events from the browser | partial | `DOMContentLoaded`, `load`, `click`, `input`, `change`, `submit` and more, as the page loads and you use it. |
| Form controls | partial | Values, checked state, a select's options, a form's `elements`, `submit()`, `requestSubmit()`, `reset()` and `required` checks. |
| Timers | supported | `setTimeout`, `setInterval`, `requestAnimationFrame`, `requestIdleCallback`; run on the page's thread; a dump runs those due in the first second. |
| `fetch` | partial | `fetch` with most of `init`, `Request`, `Response` and `Headers`; CORS as the Fetch standard says; runs in the background. |
| `XMLHttpRequest` | partial | The usual API and events, asynchronous only, with the same CORS rules as `fetch`. |
| `structuredClone` | partial | Copies plain objects, arrays, `Map`, `Set`, `Date`, `RegExp`, buffers and errors; functions and nodes throw. |
| `AbortController`, `AbortSignal` | supported | `abort(reason)`, `aborted`, `reason`, `throwIfAborted`, `onabort`, `AbortSignal.abort`, `timeout` and `any`. Aborting a `fetch` rejects it, and its answer is ignored. |
| `URL`, `URLSearchParams` | supported | Parsed as the URL standard says (with the `url` crate); `searchParams` and `URLSearchParams` in full. |
| `location` | supported | Its parts, read and set; `assign`, `replace`, `reload`; setting the `hash` scrolls without loading. |
| `history` | supported | `pushState`, `replaceState`, `back`, `forward`, `go`, `state`; `popstate` and `hashchange` fire. |
| `document.cookie` | supported | Reads and sets the page's cookies as a `Set-Cookie` header would, without `HttpOnly` ones. |
| `document.write` | partial | `write` and `writeln` while the page is parsed; afterwards, they replace the page, as in browsers. |
| `MutationObserver` | partial | `observe` with every option, `disconnect`, `takeRecords`; records arrive after the script that made the changes. |
| `IntersectionObserver` | partial | Every element observed is reported once as wholly in view. |
| `ResizeObserver` | partial | Each element is reported once after `observe`, and again when its laid-out size changes. |
| `navigator` | partial | `userAgent` (as sent in headers), `language(s)`, `onLine`, `cookieEnabled`, `platform` and similar properties. |
| `TextEncoder`, `TextDecoder` | partial | UTF-8 only, which nearly every page uses: `encode`, `encodeInto`, and `decode` with `fatal`, `ignoreBOM` and `stream`. Other encodings throw `RangeError`. |
| `Blob`, `File` | partial | Made from strings, buffers and other Blobs; `size`, `type`, `slice`, `text()`, `arrayBuffer()`; a File's `name` and `lastModified`. |
| `FormData` | supported | Empty, or a form's fields as it would send them; file inputs give empty files. |
| `Intl` | ignored | Not provided (QuickJS has none), so scripts that check for it fall back. `toLocaleString` and `localeCompare` ignore the locale. |
| `crypto` | partial | `getRandomValues` and `randomUUID`, from the operating system's random source. |
| `localStorage`, `sessionStorage` | partial | The full API, kept apart for each origin; `localStorage` saved in `storage.txt` in the viewer, `sessionStorage` per tab. |
| `matchMedia`, `innerWidth`, `innerHeight` | supported | `matchMedia` answers as `@media` does; `innerWidth`/`innerHeight` and the like are the terminal's size in CSS pixels. |
| `top`, `parent`, `frames`, `screen` | partial | A page is never in a frame: `top`, `parent` and `frames` are the window itself, and `frameElement` is `null`. `screen` is the size of the viewport, in 24-bit colour. |
| `window.name` | partial | A string the page can set (whatever it is set to becomes a string), `""` to start with. Unlike browsers, which keep it across a site's pages in the same tab, each page starts with `""`. |
| Libraries | partial | jQuery 3.7 and 4 load, and their common features work (tested). |
| CSS object model | partial | `document.styleSheets` and `sheet`, with rules read, inserted and deleted; changes restyle the page. |
| `CSS.supports`, `CSS.escape` | supported | Answer as `@supports` and the CSS standard do. |
| `getComputedStyle` | partial | The page's computed styles as it is drawn, for the properties we compute. |
| Element sizes and positions | partial | `getBoundingClientRect`, `offset*`, `client*`, `scroll*` from the page as laid out at the terminal's size. |
| Custom elements | partial | `customElements.define` and its methods, with upgrades and lifecycle callbacks. |
| Shadow DOM | partial | `attachShadow`, slots, `:host`, `::slotted` and scoped styles; shadow trees are drawn. |

## Extraction

`termantula --extract <page>` prints the page's main content as Markdown,
from the DOM and computed styles. Longer notes:
[support/extract.md](support/extract.md#extraction).

| Feature | Status | Notes |
| --- | --- | --- |
| Main content | supported | `<main>` or `role="main"`, else the only `<article>`, else `<body>`. |
| Left out | supported | Navigation, sidebars, page headers and footers, form controls, scripts, SVG, and what CSS hides on screen or in print, or `aria-hidden` hides. |
| Markdown | partial | Headings, paragraphs, emphasis, code, links, images (emoji images as emoji), lists, code blocks, quotes, rules and tables. |
| Text and JSON | supported | `--extract=text`: the same blocks without markup. `--extract=json`: URL, title, the Markdown, and the links in it. |
| Saved pages | supported | `--base-url <url>` (with `--extract` or `--dump`) resolves links against the page's real address instead of its file. |

## Networking

Longer notes: [support/net.md](support/net.md#networking).

| Feature | Status | Notes |
| --- | --- | --- |
| `http:`, `https:`, `file:` | supported | Redirects followed (up to 20); a redirect to another scheme is refused. |
| Background loading | supported | Pages load in the background, so the viewer stays usable; Esc stops loading. |
| Requests from scripts (CORS) | supported | `fetch` and `XMLHttpRequest` follow the Fetch standard's CORS rules, with preflights. |
| Cookies | supported | Sent and stored as RFC 6265 says, with `SameSite`; the viewer keeps them in `cookies.json`. |

## Roadmap

Planned changes to how something already listed above works.

- **Editing form fields in place** (later: terminal-reader polish). Text fields are edited in
  a prompt at the bottom of the screen for now. Later, typing will happen in
  the field itself, with a cursor, and a `textarea` will show its lines.
