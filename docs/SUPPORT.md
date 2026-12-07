# Feature support

What Termantula supports today. **Supported** means it works as a browser
would show it in a terminal; **partial** means it is shown, but simplified;
**ignored** means it is skipped on purpose.

CSS is parsed (see below) but not applied yet: elements are still handled by
a fixed set of rules in `crates/layout/src/text.rs`.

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

Milestone 2 is in progress. The `style` crate parses stylesheets and
`style` attributes, and matches selectors against elements, but nothing is
applied to the page yet. **Parsed** means the CSS is read; **matched** means
selectors are also tested against elements, with specificity.

### Stylesheets

| Feature | Status | Notes |
| --- | --- | --- |
| Style rules | parsed | A rule with an invalid selector is skipped whole, as the spec says. |
| `!important` | parsed | |
| `inherit`, `initial`, `unset` | parsed | `revert` and `revert-layer` are treated as `unset`. |
| At-rules (`@media`, `@import`, `@font-face`, `@supports`...) | ignored | Skipped with their contents. |
| Nested rules | ignored | |
| Custom properties (`--x`), `var()` | ignored | |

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
| `display` | parsed | All single keywords: `none`, `block`, `inline`, `list-item`, `flex`, `grid`, table values... Two-keyword syntax is not parsed. |
| `white-space` | parsed | `normal`, `pre`, `nowrap`, `pre-wrap`, `pre-line`, `break-spaces`. |
| `color`, `background-color` | parsed | Hex, named colours, `transparent`, `currentColor`, `rgb()`/`rgba()`. Not yet `hsl()` and newer colour functions. |
| `background` | partial | Only its colour is kept. |
| `font-weight` | parsed | `normal`, `bold`, `bolder`, `lighter`, 1–1000. |
| `font-style` | parsed | `oblique` is treated as `italic`. |
| `text-decoration-line`, `text-decoration` | partial | Only the line (`underline`, `overline`, `line-through`) is kept. |
| Everything else | ignored | |
