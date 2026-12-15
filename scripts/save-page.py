#!/usr/bin/env python3
"""Saves a web page as a test fixture for tests/pages/real/.

    python3 -I scripts/save-page.py <url> <name> "<licence and attribution>"

writes tests/pages/real/<name>.html: the page's HTML with

- each <link rel=stylesheet> replaced by a <style> holding the stylesheet's
  text (with the link's `media`), so the test sees the page's CSS without
  the network; the sheets it brings in with `@import` are put in its place
  too (in an `@media` block if the import has a media list);
- the contents of each <script> removed (the tags stay, so the document
  tree keeps its shape), as Termantula does not run them;
- a first-line comment saying where and when it was saved, and under what
  licence, which the snapshot test reads the page's address from.

Only Python's standard library is used. Network access follows the usual
HTTPS_PROXY and SSL_CERT_FILE environment variables.
"""

import datetime
import html.parser
import pathlib
import re
import sys
import urllib.parse
import urllib.request

USER_AGENT = "termantula-fixture-saver (+https://github.com/termantula/termantula)"
OUT_DIR = pathlib.Path(__file__).resolve().parent.parent / "tests" / "pages" / "real"


def fetch(url):
    """The text at `url`, and the URL it ended up at after redirects."""
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    with urllib.request.urlopen(request, timeout=30) as response:
        charset = response.headers.get_content_charset() or "utf-8"
        return response.read().decode(charset, errors="replace"), response.geturl()


class TagAttributes(html.parser.HTMLParser):
    """Reads the attributes of a single start tag."""

    def __init__(self, tag):
        super().__init__()
        self.attributes = {}
        self.feed(tag)

    def handle_starttag(self, name, attributes):
        self.attributes = {key.lower(): value or "" for key, value in attributes}


IMPORT = re.compile(
    r"""@import\s+(?:url\(\s*)?["']?([^"')\s;]+)["']?\s*\)?\s*([^;]*);""",
    re.IGNORECASE,
)


def inline_imports(css, base, depth=0):
    """`css` from `base`, with each `@import` replaced by the sheet it names."""

    def replace(match):
        href, media = match.group(1), match.group(2).strip()
        url = urllib.parse.urljoin(base, href)
        if depth > 5:
            return match.group(0)
        try:
            imported, final_url = fetch(url)
        except Exception as error:  # Skipped, as browsers do.
            print(f"  skipped import {url}: {error}", file=sys.stderr)
            return f"/* import {href} could not be saved */"
        print(f"  inlined import {url} ({len(imported)} characters)", file=sys.stderr)
        imported = re.sub(r"@charset\s+[^;]*;", "", imported, flags=re.IGNORECASE)
        imported = inline_imports(imported, final_url, depth + 1)
        if media:
            return f"/* from {href} */\n@media {media} {{\n{imported}\n}}"
        return f"/* from {href} */\n{imported}"

    return IMPORT.sub(replace, css)


def inline_stylesheet(match, base):
    """A <link> tag, replaced by a <style> with its stylesheet if it is one."""
    tag = match.group(0)
    attributes = TagAttributes(tag).attributes
    rel = attributes.get("rel", "").lower().split()
    href = attributes.get("href", "").strip()
    if "stylesheet" not in rel or "alternate" in rel or not href:
        return tag
    url = urllib.parse.urljoin(base, href)
    try:
        css, css_url = fetch(url)
        css = inline_imports(css, css_url)
    except Exception as error:  # A missing stylesheet is skipped, as browsers do.
        print(f"  skipped {url}: {error}", file=sys.stderr)
        return f"<!-- stylesheet {href} could not be saved -->"
    print(f"  inlined {url} ({len(css)} characters)", file=sys.stderr)
    media = attributes.get("media")
    media_attribute = f' media="{html.escape(media)}"' if media else ""
    # `</style` inside the CSS would end the element early.
    css = re.sub(r"</style", r"<\\/style", css, flags=re.IGNORECASE)
    return f"<style{media_attribute}>/* from {href} */\n{css}\n</style>"


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    url, name, licence = sys.argv[1:]
    if not re.fullmatch(r"[a-z0-9-]+", name):
        sys.exit("the name must be lowercase letters, digits and dashes")

    page, final_url = fetch(url)
    page = re.sub(
        r"(<script\b[^>]*>).*?(</script\s*>)",
        r"\1\2",
        page,
        flags=re.IGNORECASE | re.DOTALL,
    )
    page = re.sub(
        r"<link\b[^>]*>",
        lambda match: inline_stylesheet(match, final_url),
        page,
        flags=re.IGNORECASE,
    )
    saved = datetime.date.today().isoformat()
    header = f"<!-- termantula-fixture url={final_url} saved={saved} licence: {licence} -->\n"
    out = OUT_DIR / f"{name}.html"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(header + page, encoding="utf-8")
    print(f"wrote {out} ({out.stat().st_size // 1024} KiB)", file=sys.stderr)


if __name__ == "__main__":
    main()
