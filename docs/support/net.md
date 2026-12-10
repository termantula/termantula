# Networking: details

The full notes for rows of [SUPPORT.md](../SUPPORT.md) with more to say
than fits there. Change a note here and its summary there together.

## Networking

### `http:`, `https:`, `file:`

*supported.*

Redirects are followed (up to 20; a POST becomes a GET, except after a 307 or
308); a redirect to another scheme, such as `file:`, is refused. A web page
can't load local files. A page is decoded by the `charset` in its
`Content-Type`, else as UTF-8.

### Background loading

*supported.*

Pages load in the background, so the viewer keeps scrolling, switching tabs and
so on meanwhile; Esc stops the tab on screen loading. Each tab loads one page at
a time (following another link replaces the load), but pages opening in new tabs
all load at once. A page's linked stylesheets are fetched at the same time, up
to six at once, and applied in document order.

### Requests from scripts (CORS)

*supported.*

`fetch` and `XMLHttpRequest` follow the Fetch standard: a request to the page's
own origin (scheme, host and port) always works. One to another origin is sent
with an `Origin` header, and its answer is given to the page only if the server
allows that origin (`Access-Control-Allow-Origin`), on every redirect too; a
request a plain form couldn't make (another method, or headers other than
`Accept`, `Accept-Language`, `Content-Language` and a form's `Content-Type`) is
first asked about with a preflight `OPTIONS` request, and sent only if the
server allows its method and headers. Cookies go to another origin only with
`credentials: "include"` (`withCredentials`), and the answer is then read only
if the server also says `Access-Control-Allow-Credentials: true` (`*` is not
enough). A page sees only the headers other origins expose, never `Set-Cookie`.
Headers only the browser may set (`Cookie`, `Host`, `Origin`, `Referer`,
`Sec-*`...) are dropped from scripts' requests. No `Referer` is sent. Preflight
answers are not cached. Pages can't read local files (`file:`), even from a
local page.

### Cookies

*supported.*

Set by `Set-Cookie` headers and sent back with each request (page, stylesheets,
forms) as RFC 6265 says: by domain and path, `Secure` only over HTTPS, `Expires`
and `Max-Age`. Cookies with an expiry date are kept between runs of the viewer
in `cookies.json` in `$XDG_DATA_HOME/termantula` (or
`~/.local/share/termantula`), readable only by you; a file that can't be read is
moved aside to `cookies.json.broken`. Cookies for a whole top-level domain
(`Domain=com`) are refused, but other public suffixes (`co.uk`, `github.io`) are
not checked, as no public suffix list is used. `SameSite` is followed: a
`Strict` cookie goes only with requests you make or that its own site's pages
make; a `Lax` cookie also goes with links from other sites, but not with their
forms that POST or their stylesheets; a `None` cookie goes with everything, and
must be `Secure`. A cookie without `SameSite` is treated as `Lax`, as Chrome
does (without Chrome's two-minute exception for new cookies). Which requests are
from the same site is approximated without the public suffix list: a site is the
scheme and the host's last two labels (three for hosts like `bbc.co.uk`), so
`a.github.io` and `b.github.io` count as one site. `--dump` keeps cookies only
while loading the page. Scripts' requests send and keep cookies too, and scripts
can read and set them with `document.cookie` (see Scripting).
