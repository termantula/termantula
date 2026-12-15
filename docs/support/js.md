# JavaScript: details

The full notes for rows of [SUPPORT.md](../SUPPORT.md) with more to say
than fits there. Change a note here and its summary there together.

## How scripts run

JavaScript is on, as in other browsers, unless turned off for a site: `J` in the
viewer turns it off or on for the page's site (its host; local files count as
one site) and loads the page again. Choices are kept in `javascript.txt` in the
user data folder, next to `cookies.json`. `--js off` makes it off for sites with
no choice. A dump uses neither the file nor the key, and runs no scripts unless
`--js on` (`--dump-console` runs them unless `--js off`): document pages read as
well without them, and the dump is faster and the same every time. Unlike
browsers, then, a dump shows `<noscript>` content. Scripts run as the parser
reaches them; then, once the page and its stylesheets have loaded, it hears
`DOMContentLoaded` and `load`, its timers run, and it hears the clicks you make
(Enter or a link hint on a link or form control). A click a listener cancels
(`preventDefault`) isn't followed. Listeners for a click may run for 10 seconds
(2 seconds in a dump), and are stopped past that. Where scripts run,
`<noscript>` is hidden, and the status bar says `JS`. In the viewer, each page
runs on a thread of its own, so its scripts never stop you scrolling or
switching tabs: what a click or a form does follows once its scripts have heard
it, and a page busy for more than half a second says `Busy` in the status bar,
with the seconds. Closing a tab, or a page leaving the history, stops its
scripts at once.

## JavaScript

### `document`

*partial.*

`documentElement`, `head`, `body`, `forms`, `URL`, `documentURI`, `location`,
`referrer` (always empty), `title` (read and set), `compatMode`,
`scrollingElement` (the root, or `<body>` in quirks mode), `readyState`
(`loading` while the page is parsed, `interactive` once it is, before deferred
scripts run, then `complete` at `load`, with a `readystatechange` event at each,
and `onreadystatechange`), `currentScript`, `defaultView`, `getElementById`,
`createElement`, `createComment`, `createElementNS` (elements in other
namespaces, such as SVG's, are `HTMLElement`s too), `createTextNode`,
`createDocumentFragment`, `implementation`.

### Finding nodes

*supported.*

`querySelector`, `querySelectorAll` (the same selectors as stylesheets; an
invalid one throws a `SyntaxError`), `getElementsByTagName`,
`getElementsByClassName`, `matches`, `closest`. Lists are arrays, not live.
`document.createTreeWalker` (with `whatToShow`, a filter function or object, and
every way to move), as Lit walks its templates; `NodeFilter`'s constants. Not
yet `createNodeIterator`.

### The tree

*supported.*

`parentNode`, `parentElement`, `childNodes`, `children`, first/last child and
element child, siblings and element siblings (`nextElementSibling`),
`childElementCount`, `isConnected`, `contains`, `hasChildNodes`,
`compareDocumentPosition`, `nodeType`, `nodeName`, `nodeValue`, `ownerDocument`,
and the constants on `Node` and every node (`ELEMENT_NODE`,
`DOCUMENT_POSITION_FOLLOWING`…). Each node has one object, so `===` works and
properties set on it stay.

### Changing the tree

*supported.*

`appendChild`, `insertBefore`, `removeChild`, `replaceChild`, `remove`,
`append`, `prepend`, `before`, `after`, `replaceWith`, `insertAdjacentElement`,
`insertAdjacentText`, `cloneNode` (a copy keeps what was typed or checked in a
form control). Moves that would put a node inside itself throw a
`HierarchyRequestError`. `DocumentFragment` (`document.createDocumentFragment()`
or `new DocumentFragment()`): inserting one inserts what is in it. `isEqualNode`
and `isSameNode`; unlike browsers, `isEqualNode` doesn't compare namespaces or a
doctype's ids.

### Other documents

*partial.*

`document.implementation.createHTMLDocument(title)`, which libraries such as
jQuery use to parse HTML away from the page. Nothing in it is shown and its
scripts don't run, as in browsers, and its nodes can be moved into the page. It
shares the page's nodes rather than having its own: `ownerDocument` of a node
made with its `createElement` is the page's document until the node is put into
it, and it has no `location`, cookies or `readyState` of its own.

### `DOMParser`

*partial.*

`parseFromString(markup, 'text/html')` makes a document of its own, with a head
and a body, without running its scripts; `document.adoptNode` and
`document.importNode` bring its nodes into the page. Approximation: the markup
is parsed as the inside of `<html>`, so attributes on its own `<html>` tag are
lost. XML types (`application/xml`, `image/svg+xml`...) give a document whose
root is a `<parsererror>`, as XML isn't parsed.

### HTML as text

*supported.*

`innerHTML`, `outerHTML` (read and set) and `insertAdjacentHTML`: HTML is parsed
as the parser would parse it in that place (a row in a table gets its `<tbody>`,
tags in a `<textarea>` are text), and written out as browsers write it. Scripts
in it don't run, as in browsers. Nodes it replaces stay in memory while the page
is open, as all removed nodes do here.

### Attributes

*supported.*

`getAttribute`, `setAttribute`, `removeAttribute`, `hasAttribute`,
`toggleAttribute`, `getAttributeNames`, `hasAttributes`, `dataset` (`data-*`
attributes in camel case), `id`, `className`, `hidden`, `title`, `lang`, `dir`,
`accessKey`, `classList` (`add`, `remove`, `toggle`, `replace`, `contains`,
`item`, `length`, `value`), and `attributes` (each an `Attr`, with `name` and
`value`, by index or name, with `getNamedItem` and `removeNamedItem`). Unlike
browsers, `attributes` is a new list each time it is read, and doesn't follow
later changes.

### Element classes

*partial.*

`HTMLAnchorElement`, `HTMLAreaElement`, `HTMLLinkElement`, `HTMLScriptElement`,
`HTMLImageElement`, `HTMLIFrameElement`, `HTMLMetaElement`, `HTMLBaseElement`,
`HTMLStyleElement`, `HTMLTitleElement`, `HTMLDialogElement` (`open`, `show`,
`showModal`, which shows it in place, `close` with a `returnValue` and a `close`
event), `HTMLTemplateElement` (whose `content` is the fragment that holds what
is in it, kept apart from the page) (and the form controls' below), with their
attributes as properties: `a.href`, `link.rel`, `script.async`, `img.alt`,
`meta.httpEquiv`... Addresses (`href`, `src`) read as the full URL, resolved
against the page's base URL. An image has `complete`, `naturalWidth` and
`naturalHeight`, and `width` and `height` (its attributes, or else its natural
size; browsers give the size it is drawn at), and hears `load` or `error` once
the viewer has fetched it (pages wait for this to take a placeholder away).
Images aren't fetched in a dump or with `--images off`, so there they never
load; nor are images that aren't in the page, so one made only to preload (`new
Image()` with a `src`) never loads either. `new Image(width, height)` and `new
Option(text, value, defaultSelected, selected)` make elements, as in browsers.
Elements in SVG are `SVGElement`, and the doctype is `DocumentType`
(`document.doctype`, with its `name`; `publicId` and `systemId` are always
empty). A link (`<a>`, `<area>`) has the parts of its address, read and set
(`a.protocol`, `a.hostname`, `a.pathname`, `a.search`...). `crossOrigin`,
`relList`, and most numbers (`iframe.width`...) are not there yet. Common
elements have their classes, with nothing of their own beyond `HTMLElement`'s,
for `instanceof`: `HTMLPreElement`, `HTMLDivElement`, `HTMLHeadingElement`, the
lists' and tables' (`HTMLTableCellElement`...), `HTMLBodyElement` and others;
`HTMLDetailsElement` has `open`. Other elements are `HTMLElement`.

### Events

*partial.*

`addEventListener` (with `capture`, `once`, `passive`, and objects with
`handleEvent`), `removeEventListener`, `dispatchEvent`, on nodes and `window`:
events capture down to their target and bubble back up (`document`, then
`window`), and `stopPropagation`, `stopImmediatePropagation` and
`preventDefault` work. `Event`, `CustomEvent`, `UIEvent` and `MouseEvent` can be
made with `new`. A listener that throws is reported on the console, and the
others still run.

### Events from the browser

*partial.*

`DOMContentLoaded` and then `load` after the scripts run; `click` (a trusted
`MouseEvent`) when you use a link or form control; `element.click()`; `input`
(an `InputEvent`) and then `change` when you have edited a text field (once,
when you press Enter) or chosen an option, if that changed it. Clicking a
checkbox or radio button checks it before its click listeners run, puts it back
if they cancel the click, and otherwise sends `input` and `change`, as browsers
do. Clicking a submit button (or Enter in a form's only text field, which clicks
its first submit button, or with none fires `submit` on the form) checks the
form's `required` fields (a cancelable `invalid` event at each that is empty;
the first whose event no listener cancels is selected in the viewer), then fires
`submit` (a `SubmitEvent` with its `submitter`); if no listener cancels it, the
form is sent, with what the listeners left in it. Clicking a reset button fires
`reset`, and resets the form unless a listener cancels it. Not yet: keys, focus.
`javascript:` links do nothing but their click.

### Form controls

*partial.*

`HTMLInputElement`, `HTMLTextAreaElement`, `HTMLSelectElement`,
`HTMLOptionElement`, `HTMLButtonElement`, `HTMLFormElement`. `value` (what was
typed, for text fields; the `value` attribute, or `on`, for checkboxes and
radios), `defaultValue`, `checked`, `defaultChecked`, `type`, `form`; a select's
`options`, `selectedIndex`, `selectedOptions`, `value`, `add` and `remove(i)`;
an option's `selected`, `defaultSelected`, `text`, `value`, `index`; a form's
`elements`, `method`, `submit()` (sends it at once, without `submit` or checks),
`requestSubmit(button)` (as a click on the button), `reset()`, `checkValidity()`
and `reportValidity()` (`required` fields only, which get `invalid` events;
other checks always pass, and a control's own `checkValidity()` always passes);
`name`, `disabled`, `required`, `readOnly`, `placeholder` and other attributes
as properties. What scripts set is what the page shows and sends. A form a
script sends, as the page loads, from a timer or from a listener, is loaded in
its tab (the last one, if it sends several).

### Timers

*supported.*

`setTimeout`, `setInterval` (with arguments, or code as a string),
`clearTimeout`, `clearInterval`, `requestAnimationFrame` (60 frames a second),
`cancelAnimationFrame`, `requestIdleCallback` (run as soon as a timer with no
delay would be, with 50 ms to spare), `cancelIdleCallback`, `performance.now()`.
As in browsers, timers set by timers nested more than 5 deep, and intervals,
wait at least 4 ms, and a timer set by a timer waits for the next turn. In the
viewer, each page runs on a thread of its own, which runs its timers, so they
don't hold up drawing or scrolling: on time in the tab on screen, and at most
once a second in other tabs; pages in the history are paused. A dump runs the
page's timers due in its first second, at once, without waiting. Due timers may
run for 10 seconds in all in the viewer, and 2 seconds in a dump; one that runs
longer is stopped and cleared. A dump stops waiting once the timers and the
callbacks for the page's requests have run for 10 seconds together (the time
the requests take isn't counted), and shows the page as it is.

### `fetch`

*partial.*

`fetch(url, init)` with `method`, `headers`, `body` (a string, `ArrayBuffer`,
typed array, `Blob` or `FormData`, sent as `multipart/form-data`), `mode`
(`cors`, `same-origin`, `no-cors`), `credentials` (`omit`, `same-origin`,
`include`), `redirect` (`follow`, `error`, `manual`) and `signal`. `Request`,
`Response` (`status`, `ok`, `statusText`, `url`, `type`, `redirected`,
`headers`, `text()`, `json()`, `arrayBuffer()`, `bytes()`, `blob()`, `clone()`,
`Response.json`, `Response.error`, `Response.redirect`) and `Headers`
(case-insensitive, sorted, combined with `, `). The browser sends the requests
in the background, with the same cookies as pages, up to six at once, and the
page's other events go on meanwhile; a dump sends them as the page settles (at
most 100), answering each before its clock moves on. Which other sites a page
may read follows CORS (see Networking). A request that fails or is refused
rejects with `TypeError: Failed to fetch`, and the reason is on the console, as
in browsers. Bodies are not streamed (`body` is `null`); a `URLSearchParams`
body is sent as a form's would be. Not supported: `cache`, `keepalive` or
`priority`.

### `XMLHttpRequest`

*partial.*

`open`, `setRequestHeader`, `send`, `abort`, `status`, `statusText`,
`responseText`, `response` (`responseType` `""`, `text`, `json`, `arraybuffer`),
`responseURL`, `getResponseHeader`, `getAllResponseHeaders`, `withCredentials`,
`timeout`, and the events (`readystatechange`, `loadstart`, `progress`, `load`,
`error`, `abort`, `timeout`, `loadend`, as `on...` properties too). Sent as
`fetch` is, in CORS mode. Synchronous requests (`open(..., false)`) throw an
`InvalidAccessError`; `responseXML` is always `null`; `upload` fires no events.

### `structuredClone`

*partial.*

Copies plain objects, arrays, `Map`, `Set`, `Date`, `RegExp`, `ArrayBuffer`,
typed arrays, wrapped primitives and errors, keeping objects reached twice as
one; functions, nodes and symbols throw a `DataCloneError`. The `transfer`
option is ignored, and class instances come back as plain objects.

### `URL`, `URLSearchParams`

*supported.*

Parsed as the URL standard says (with the `url` crate): `new URL(url, base)`,
`URL.canParse`, `URL.parse`, every part to read and set (`href`, `protocol`,
`host`, `pathname`, `search`, `hash`...), `origin`, and `searchParams`, which
stays in step with the URL. `URLSearchParams` from a query string, pairs or an
object, with `get`, `getAll`, `set`, `append`, `delete`, `has`, `sort`, `size`
and iteration. `URL.createObjectURL` throws, as there are no `Blob`s.

### `location`

*supported.*

`window.location` and `document.location`: every part of the page's address, as
for `URL`. Setting `location`, `href` or another part, or calling `assign`,
loads the new address once the script is done; `replace` does too, in the page's
place in the tab's history, so Back skips it (as for pages that pass you on);
`reload()` loads the page again. If only the `#fragment` changes, the page
scrolls there instead, and its scripts hear `hashchange` (a `HashChangeEvent`
with `oldURL` and `newURL`), as they do when you follow a `#` link or go Back or
Forward within the page. `javascript:` addresses are ignored.

### `history`

*supported.*

`pushState` and `replaceState` add a place to the tab's history on the page, or
change the one on screen, without loading anything: the address changes (to one
of the same origin, or they throw a `SecurityError`), and the page's links go
from it. `back`, `forward` and `go(n)` move through the history as Back and
Forward do (`go(0)` loads the page again; going further than it goes does
nothing). Going Back or Forward to another place on the page, or following a `#`
link, fires `popstate` (a `PopStateEvent` with the place's `state`), then
`hashchange` if the `#fragment` changed, as in browsers; a move a `popstate`
listener asks for waits for the browser's next turn, as browsers queue it.
`state` (a copy, made as `structuredClone` makes it), `length` (1 while the page
loads, as the tab tells it only once it is shown) and `scrollRestoration` (kept,
but the viewer always goes back to where you were). States are kept with the
page: going back to a place on a page the tab no longer keeps in memory (it
keeps the last 10) loads it again without them.

### `document.cookie`

*supported.*

Reads the page's cookies as `name=value; name=value`, without those marked
`HttpOnly`; setting it sets one cookie as a `Set-Cookie` header from the page's
address would, with the same rules (domain, path, expiry, `Secure`, `SameSite`),
except that it can't set an `HttpOnly` cookie or replace one. They are the
browser's cookies, shared with the page's requests and other tabs, and kept as
other cookies are. Pages that aren't `http` or `https` (such as files) have
none.

### `document.write`

*partial.*

`write` and `writeln`, as browsers do while the page is parsed: from a script
the parser is running (one in the page, a `<script src>` it waits for, or one
those add), the HTML is parsed at once where the parser waits, so the script
sees it, and a `<script>` written runs once the script writing has finished.
From an `async` or `defer` script, or one a script added from a file, it is
ignored with a warning on the console, as in Chrome. After the page has been
parsed (from a timer, a listener or `DOMContentLoaded`) it is ignored too, with
a warning: browsers would replace the page with what is written (an implicit
`document.open`), which isn't supported yet. `open` and `close` do nothing.

### `MutationObserver`

*partial.*

`observe` (with `childList`, `attributes`, `characterData`, `subtree`,
`attributeOldValue`, `characterDataOldValue` and `attributeFilter`),
`disconnect` and `takeRecords`; records reach the callback once the script that
made the changes has finished, as in browsers. It hears changes scripts make,
not what you type into a form, and not (unlike browsers) the nodes the parser
adds while the page loads. Unlike browsers, `replaceChild` gives two records
(one for the new node, one for the old) rather than one; inserting a fragment
gives no record for the fragment it empties; and a node taken out of an observed
subtree is no longer watched at once, where browsers keep watching it until the
records are delivered.

### `IntersectionObserver`

*partial.*

Each element observed is reported once, just after the script that asked, as
wholly in view (`isIntersecting` true, `intersectionRatio` 1, empty rectangles),
whatever `root`, `rootMargin` and `threshold` say. Pages then load images and
content they hold back until it would be seen. Scripts can now measure elements,
but they don't hear of scrolling, so real intersections would leave everything
below the first screen unloaded. Browsers report where the element really is,
and again whenever it crosses a threshold; here a page never hears of an element
leaving the view.

### `ResizeObserver`

*partial.*

Each element is reported once soon after `observe`, with its sizes as laid out
(`contentRect`, `borderBoxSize`, `contentBoxSize`, `devicePixelContentBoxSize`;
`box: 'border-box'` too). Sizes are looked at again after the document changes,
when the window is resized and when something loads, and only changes are
reported; browsers look every frame, so a size that changes for another reason
(a stylesheet arriving) is heard of late. Borders take no room, as on screen. A
page whose callbacks keep changing sizes is stopped after 16 rounds, with the
error browsers give.

### `navigator`

*partial.*

`userAgent` (the same as the `User-Agent` header: `termantula/` and the version,
which names no other browser, so pages that look for one may treat it as
unknown), `platform` (`Linux x86_64`, `MacIntel` or `Win32`, as browsers give),
`language` and `languages` (always `en-US` and `en`, not your system's),
`onLine`, `cookieEnabled`, `webdriver` (false), `hardwareConcurrency`,
`maxTouchPoints` (0), `doNotTrack` (null), `pdfViewerEnabled` (false),
`javaEnabled()`, the old fixed values (`appName`, `product`...), and
`sendBeacon` (a POST with cookies, sent as `fetch` sends). Not there, so pages
that check for them don't use them: `serviceWorker`, `clipboard`, `geolocation`,
`userAgentData`, `mediaDevices`.

### `Blob`, `File`

*partial.*

Made from strings, buffers, typed arrays and other Blobs; `size`, `type`,
`slice`, `text()`, `arrayBuffer()`, `bytes()`, and a File's `name` and
`lastModified`. Sent and read by `fetch` and `XMLHttpRequest` (`responseType =
'blob'`). Not yet `stream()`, `URL.createObjectURL` or `FileReader`.

### `FormData`

*supported.*

Empty, or a form's fields as it would send them (with a submitter, if given); a
file input gives an empty `File`, as files can't be chosen. `append`, `set`,
`get`, `getAll`, `has`, `delete`, iteration and `forEach`; Blobs become Files.
Sent by `fetch` and `XMLHttpRequest` as `multipart/form-data`. The `formdata`
event is not fired.

### `Intl`

*ignored.*

Not provided: QuickJS has none, and none of the target sites needs one to be
read (MDN's scripts use it for dates and numbers only). Our own small `Intl` was
removed in December 2026: a partial `Intl` misleads scripts that check `typeof
Intl` into using it, and loading it cost every page with scripts about 6 ms and
0.7 MB. Without it, the locale methods are QuickJS's own, which ignore the
locale: `toLocaleString` on a number gives `1234.5` (no group separators), dates
are `12/15/2026` and `09:05:00 AM`, and `localeCompare` compares by code unit,
so capitals sort first.

### `crypto`

*partial.*

`getRandomValues` (typed arrays of integers, at most 65536 bytes, as in
browsers) and `randomUUID`, from the operating system's source of random
numbers. Unlike browsers, `randomUUID` is there on every page, not only on
secure ones (`https:`). `crypto.subtle` (keys, hashing, signing) isn't there.

### `localStorage`, `sessionStorage`

*partial.*

`getItem`, `setItem`, `removeItem`, `clear`, `key`, `length`, and items as
properties (`localStorage.theme = "dark"`, `Object.keys(localStorage)`), kept
apart for each origin. `localStorage` is shared by every tab and kept between
runs of the viewer in `storage.txt` in the user data folder, next to
`cookies.json`, readable only by you; `sessionStorage` lasts as long as its tab,
and a new tab starts with an empty one. Each origin may keep 5 MiB, counted in
UTF-16 code units as in Chrome and Firefox; more throws `QuotaExceededError`.
Local files share one origin, as in Chrome; pages without an origin (`data:`
URLs) get a `SecurityError`, as in browsers. Unlike browsers, other pages of the
origin don't hear `storage` events when one changes an item. `key(n)` gives keys
in sorted order; the standard leaves the order to each browser. Lone surrogates
(text that isn't valid Unicode) are kept as U+FFFD. `--dump` keeps both only
while the page loads.

### `matchMedia`, `innerWidth`, `innerHeight`

*supported.*

`matchMedia(query)` answers as `@media` does in stylesheets (so
`prefers-color-scheme` is `light`, and `scripting` is `enabled`), with
`matches`, `media`, and `change` events (`addEventListener`, `onchange`, and the
old `addListener`) when the terminal is resized and the answer changes; then the
window hears `resize`. `innerWidth` and `innerHeight` (and `outerWidth`,
`outerHeight`) are the viewport's size in CSS pixels. A list's `media` is the
query as given, not tidied as browsers do.

### Libraries

*partial.*

jQuery 3.7 and 4 load, and finding, changing and moving elements, classes,
attributes, `html()`, events, `val()`, `data()`, ajax, `css()`, `hide()`,
`show()`, `toggle()`, `width()`, `offset()` and `:visible` work (tested with a
copy of jQuery). Animations haven't been tried.

### CSS object model

*partial.*

`document.styleSheets`, and `sheet` on `<style>` and `<link rel=stylesheet>`
elements: a `CSSStyleSheet` for each `<style>` in the page and each linked
stylesheet that loaded (`null` for others), with `ownerNode`, `href`, `media`,
`title` and `type`. Its `cssRules` (or `rules`) lists its top-level rules as
`CSSStyleRule` (with `selectorText`), `CSSMediaRule` (with `conditionText` and
`media`), `CSSImportRule`, `CSSFontFaceRule`, `CSSKeyframesRule` and the like,
each with `cssText` and `type`. `insertRule`, `deleteRule`, and the old
`addRule` and `removeRule` change the sheet, and the page is styled with it, as
in browsers, until the element's text changes, which makes the sheet again from
it; they throw `SyntaxError` for text that isn't one rule and `IndexSizeError`
for an index past the end. The rules of a stylesheet from another site can't be
read or changed (`SecurityError`), as in browsers. Unlike browsers, a rule's
`cssText` is its text as written, not written out again in a standard form;
style rules have no `style` (so their declarations can't be read or changed one
by one), media rules no `cssRules`; `cssRules` is a copy that doesn't follow
later changes; `disabled` can't be set; and a sheet can't be made with `new
CSSStyleSheet()` or added with `adoptedStyleSheets`.

### `CSS.supports`, `CSS.escape`

*supported.*

`CSS.supports(property, value)` and `CSS.supports(condition)` answer as
`@supports` does (a condition may be a bare declaration, `display: grid`).
`CSS.escape(text)` makes any text an identifier a selector can hold.

### `getComputedStyle`

*partial.*

The page's styles as it is drawn: worked out when a script asks, with the
stylesheets the browser loaded (while the page is parsed, only its `<style>`
elements, as linked stylesheets are fetched after), and kept until the page
changes. Values are written as browsers write them: colours as `rgb()`/`rgba()`,
lengths in pixels; `width`, `height`, margins and paddings come from layout, in
pixels, for elements that have a box. Read with property names
(`style.backgroundColor`, `style['background-color']`) or `getPropertyValue`,
with `length` and `item()`; it can't be changed (`NoModificationAllowedError`).
The properties Termantula supports have values (see the CSS tables); others,
such as `font-size`, give an empty string, where browsers give their value.
Pseudo-elements (`::before`) have no values.

### Element sizes and positions

*partial.*

`getBoundingClientRect`, `getClientRects`,
`offsetWidth`/`Height`/`Top`/`Left`/`Parent`,
`clientWidth`/`Height`/`Top`/`Left`, `scrollWidth`/`Height`, `DOMRect` and
`DOMRectReadOnly`, from the page as laid out at the terminal's width (an
80-column terminal is 640 pixels wide). Unlike browsers: borders take no room
(the terminal doesn't draw them), so they count for nothing in these sizes; an
inline element's box is a zero-width rectangle on its first line; and scripts
don't hear of scrolling, so `scrollX`, `scrollY` and `scrollTop` are always 0,
positions on screen are positions on the page, and `scrollTo()`, `scrollBy()`
and `scrollIntoView()` do nothing.

### Custom elements

*partial.*

`customElements.define`, `get`, `getName`, `whenDefined` and `upgrade`; elements
already in the page are upgraded when their name is defined, and new ones when
made (`createElement`, `new`, `innerHTML`, `cloneNode`). `connectedCallback`,
`disconnectedCallback` (also when an element moves, as in browsers) and
`attributeChangedCallback` for `observedAttributes`; errors in constructors and
callbacks go to the console and leave the element plain. Elements the parser
makes are upgraded before the next script or event runs, rather than at once: no
script can see the difference. `attachInternals` gives `setFormValue`,
`setValidity`, `validity`, `checkValidity` and `states`, but forms don't send
custom elements' values yet. Customized built-in elements (`{ extends: 'button'
}`, `is=`) are accepted but never upgraded, as in Safari; `adoptedCallback` is
never called, since all documents share the page's nodes.

### Shadow DOM

*partial.*

`attachShadow` (open or closed; on custom elements and the elements the standard
allows), `shadowRoot`, `ShadowRoot` (`host`, `mode`, `innerHTML`,
`getElementById`, `querySelector`...), `getRootNode` (with `composed`), and
`isConnected` through shadow trees. Shadow roots declared in the markup
(`<template shadowrootmode=open>`) are made by the parser, but not by
`innerHTML`, as in browsers; a script's `attachShadow` takes one over. `<slot>`
with `assignedNodes` (also `flatten`), `assignedElements` and `assignedSlot`, by
slot name; `slotAssignment: 'manual'` isn't supported. Clonable shadow roots are
copied with their host. Custom elements in shadow trees are upgraded and
connected. Shadow trees are drawn in place of their host's children, with each
`<slot>` (`display: contents`) showing the host's children assigned to it, or
its own (fallback) children if none are; children no slot takes aren't drawn.
Elements inherit along this flat tree. A shadow tree's `<style>` elements apply
only in it, and the page's stylesheets don't reach into it; `:host`,
`:host(selector)` and `::slotted(compound)` style the host and its slotted
children from inside, losing to the page's own rules unless `!important`, as the
standard says. Not yet: `<link rel=stylesheet>` and `adoptedStyleSheets` in
shadow trees (libraries such as Lit fall back to `<style>` without the latter),
`::part`, `:host-context()`, `getComputedStyle` of an element in a shadow tree,
load events for images in shadow trees; events aren't retargeted at the host,
and `slotchange` never fires.
