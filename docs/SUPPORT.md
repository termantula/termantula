# Feature support

What Termantula supports today. **Supported** means it works as a browser
would show it in a terminal; **partial** means it is shown, but simplified;
**ignored** means it is skipped on purpose.

CSS is computed (see below) but not used for display yet: elements are
still handled by a fixed set of rules in `crates/layout/src/text.rs`.
`termantula --dump-styles <page>` shows every element's computed style.

## HTML elements

| Element | Status | Notes |
| --- | --- | --- |
| `p`, `div`, `section`, `article`, `main`, `nav`, `header`, `footer`, `aside`, `address`, `center`, `form`, `fieldset`, `legend`, `figure`, `figcaption`, `hgroup`, `search`, `dl`, `dt` | partial | Start on a new line. `p`, `dl` and `figure` get a blank line around them. |
| `h1`–`h6` | partial | Blank line around them. `h1` is underlined with `=`, `h2` with `-`. No bold yet. |
| `a` | supported | Links with `href` are numbered `[1]`, `[2]`..., highlighted in the viewer and followed with Tab and Enter. `--dump` lists them under "References". `#id` links scroll within the page. |
| `id` attribute, `<a name>` | supported | Targets for `#id` links, including percent-encoded ids. |
| `ul`, `ol`, `menu`, `dir`, `li` | partial | `*` bullets or `1.` numbers, with `<ol start>`. Nested lists are indented. `type`, `reversed` and `<li value>` are ignored. |
| `pre`, `listing`, `xmp`, `plaintext` | supported | Whitespace kept, not wrapped, tabs expanded to 8 columns. |
| `br` | supported | |
| `hr` | supported | A line of `─` across the width. |
| `blockquote`, `dd` | partial | Indented by 4 columns. |
| `details`, `summary` | partial | Closed: only the summary is shown. `open`: everything. Not toggleable yet. |
| `dialog` | partial | Shown only with `open`. |
| `img` | partial | Its `alt` text is shown. No images yet. |
| `table`, `tr`, `td`, `th`, `caption` | partial | Each row on its own line, cells separated by spaces. Real tables come in milestone 3. |
| `noscript` | supported | Shown, as JavaScript is not supported. |
| `base` | supported | `<base href>` changes how relative links resolve. |
| `math` (MathML) | partial | Its text is shown. |
| `svg` | ignored | |
| `head`, `title`, `script`, `style`, `template`, `link`, `meta`, `area`, `param`, `source`, `track`, `datalist`, `noembed`, `noframes`, `rp` | ignored | Not part of the visible page. |
| `select`, `textarea`, `input`, `button` | partial | `select`, `textarea` and `input` are skipped; button text is shown. Forms come in milestone 3. |
| `iframe` | ignored | |
| Any element with the `hidden` attribute | supported | Not shown. |
| Other elements (`span`, `b`, `em`, `code`, unknown tags...) | partial | Treated as inline: their text flows with the text around them. |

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
every element a computed style, but the text renderer does not use it yet.
**Computed** means a property gets its final value per element (see
`--dump-styles`); **matched** means a selector is tested against elements,
with specificity; **parsed** means it is read but has no effect yet.

### Stylesheets

| Feature | Status | Notes |
| --- | --- | --- |
| `<style>` | computed | Skipped if its `media` attribute excludes screens (e.g. `media=print`). |
| `<link rel=stylesheet>` | partial | Loaded by `--dump-styles` only, so far. Resolved against the page's URL, not yet its `<base href>`. Alternate stylesheets and other media are skipped. A web page cannot load `file://` stylesheets. |
| `style=""` attribute | computed | |
| User-agent stylesheet | computed | Built in (`crates/style/src/ua.css`), from the HTML standard's rendering section. Link colours are left to the viewer. Presentational attributes (`<font color>`, `bgcolor`, `align`) are ignored. |
| Style rules | computed | A rule with an invalid selector is skipped whole, as the spec says. |
| Cascade order | computed | Origin and `!important`, then the `style` attribute, then specificity, then order. |
| `!important` | computed | |
| Inheritance | computed | `color`, `white-space`, `font-weight` and `font-style` inherit; the others do not. |
| `inherit`, `initial`, `unset` | computed | `revert` and `revert-layer` are treated as `unset`. |
| At-rules (`@media`, `@import`, `@font-face`, `@supports`...) | ignored | Skipped with their contents. Many sites (Wikipedia, for one) put most rules inside `@media screen`, so this is a priority. |
| Nested rules | ignored | |
| Custom properties (`--x`), `var()` | ignored | A declaration using `var()` is dropped, even with a fallback. Common on modern sites, so also a priority. |

### Selectors

| Selector | Status | Notes |
| --- | --- | --- |
| Type, `*`, `.class`, `#id` | matched | Type names are case-insensitive; ids and classes are case-sensitive. Quirks mode (case-insensitive classes) is not supported. |
| Attribute: `[a]`, `[a=v]`, `~=`, `\|=`, `^=`, `$=`, `*=`, `i`/`s` flags | matched | Values are case-sensitive unless the `i` flag is given, including for attributes like `type` that HTML compares without case. |
| Combinators: descendant, `>`, `+`, `~` | matched | |
| Selector lists (`a, b`) | matched | |
| `:root`, `:empty`, `:first-child`, `:last-child`, `:only-child`, `:*-of-type`, `:nth-child()`, `:nth-last-child()`, `:nth-of-type()`, `:nth-last-of-type()` | matched | |
| `:link`, `:visited`, `:any-link`, `:hover`, `:active`, `:focus`, `:focus-visible`, `:focus-within`, `:target`, `:checked`, `:disabled`, `:enabled` | matched | `:visited`, `:hover`, `:active`, `:focus*` and `:target` never match yet. `:checked` uses the `checked`/`selected` attributes. |
| `:not()`, `:is()`, `:where()` | matched | Specificity follows Selectors 4: the most specific argument, or zero for `:where()`. `:is()` and `:where()` are forgiving: invalid selectors inside them are dropped. |
| Pseudo-elements (`::before`, `::after`, `::marker`, `:before`...) | parsed | They count towards specificity, but generated content is not shown yet. |
| `:has()`, namespaces (`ns\|p`), other pseudo-classes | ignored | The rule is skipped. |

### Properties

| Property | Status | Notes |
| --- | --- | --- |
| `display` | computed | All single keywords: `none`, `block`, `inline`, `list-item`, `flex`, `grid`, table values... Two-keyword syntax is not parsed. The root element is always a block. |
| `white-space` | computed | `normal`, `pre`, `nowrap`, `pre-wrap`, `pre-line`, `break-spaces`. |
| `color`, `background-color` | computed | Hex, named colours, `transparent`, `currentColor`, `rgb()`/`rgba()`. Not yet `hsl()` and newer colour functions. The default text colour is the terminal's own. |
| `background` | partial | Only its colour is kept. |
| `font-weight` | computed | `normal`, `bold`, `bolder`, `lighter` (relative to the parent, per CSS Fonts 4), 1–1000. |
| `font-style` | computed | `oblique` is treated as `italic`. |
| `text-decoration-line`, `text-decoration` | partial | Only the line (`underline`, `overline`, `line-through`) is kept. Drawing the line through descendants' text is up to the renderer. |
| Everything else | ignored | |
