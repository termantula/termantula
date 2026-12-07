# Feature support

What Termantula supports today. **Supported** means it works as a browser
would show it in a terminal; **partial** means it is shown, but simplified;
**ignored** means it is skipped on purpose.

Milestone 1 has no CSS: elements are handled by a fixed set of rules in
`crates/layout/src/text.rs`.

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

Not supported yet (milestone 2).
