"""Trafilatura on a saved page, as Markdown: one of the tools scripts/qa.py
compares Termantula's --extract with.

    target/qa-venv/bin/python scripts/trafilatura_md.py page.html https://example.com/page

Needs `pip install trafilatura` in that venv. It reads only the file.
Links, formatting, images and tables are kept, as --extract keeps them.
"""

import sys
import warnings

warnings.simplefilter("ignore")  # urllib3's note about SOCKS, unused here

import trafilatura


def main(argv):
    if not argv:
        sys.exit("usage: trafilatura_md.py <file.html> [<url>]")
    with open(argv[0], encoding="utf-8") as file:
        html = file.read()
    markdown = trafilatura.extract(
        html,
        url=argv[1] if len(argv) > 1 else None,
        output_format="markdown",
        include_links=True,
        include_formatting=True,
        include_images=True,
        include_tables=True,
    )
    if not markdown:
        sys.exit("trafilatura found no content")
    sys.stdout.write(markdown + "\n")


if __name__ == "__main__":
    main(sys.argv[1:])
