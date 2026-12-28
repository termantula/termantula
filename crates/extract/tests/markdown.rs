//! Tests for extracting a page's main content as Markdown, text and JSON.

use dom::Document;
use style::{StyleSource, Styles, Stylesheet, Viewport, compute_styles, style_sources};
use termantula_extract::Source;
use url::Url;

/// A page, parsed and styled for a screen and for print, as if it came
/// from <https://example.com/dir/page>.
struct Page {
    document: Document,
    styles: Styles,
    print_styles: Styles,
    url: Url,
}

impl Page {
    fn new(html: &str) -> Page {
        let url = Url::parse("https://example.com/dir/page").expect("valid URL");
        let document = Document::parse(html);
        let sheets: Vec<Stylesheet> = style_sources(&document)
            .into_iter()
            .filter_map(|source| match source {
                StyleSource::Inline { css, media } => {
                    Some(Stylesheet::parse_for_media(&css, &media))
                }
                StyleSource::Link { .. } => None,
            })
            .collect();
        let styles = compute_styles(&document, &sheets, &Viewport::default());
        let print = Viewport {
            print: true,
            ..Viewport::default()
        };
        let print_styles = compute_styles(&document, &sheets, &print);
        Page {
            document,
            styles,
            print_styles,
            url,
        }
    }

    fn source(&self) -> Source<'_> {
        Source {
            document: &self.document,
            styles: &self.styles,
            print_styles: Some(&self.print_styles),
            base: &self.url,
            url: &self.url,
        }
    }
}

/// The Markdown for `html`.
fn markdown(html: &str) -> String {
    termantula_extract::markdown(&Page::new(html).source())
}

/// The plain text for `html`.
fn text(html: &str) -> String {
    termantula_extract::text(&Page::new(html).source())
}

/// The JSON for `html`, with the title "Page".
fn json(html: &str) -> String {
    termantula_extract::json(&Page::new(html).source(), Some("Page"))
}

#[test]
fn the_main_element_is_the_content() {
    let html = "<header>Site</header><nav><a href=/>Home</a></nav>\
                <main><h1>Title</h1><p>Text.</p></main><footer>Footer</footer>";
    assert_eq!(markdown(html), "# Title\n\nText.\n");
    let html = "<div>Menu</div><div role=main><p>Text.</p></div>";
    assert_eq!(markdown(html), "Text.\n");
}

#[test]
fn the_only_article_is_the_content() {
    let html = "<p>Intro</p><article><p>Text.</p></article>";
    assert_eq!(markdown(html), "Text.\n");
    // With two, neither is chosen.
    let html = "<p>Intro</p><article><p>One</p></article><article><p>Two</p></article>";
    assert_eq!(markdown(html), "Intro\n\nOne\n\nTwo\n");
}

#[test]
fn without_landmarks_the_body_is_the_content_without_navigation() {
    let html = "<header><a href=/>Blog</a></header>\
                <div role=navigation>Menu</div>\
                <h1>Post</h1><p>Text.</p>\
                <aside>Related</aside><footer>Footer</footer>";
    assert_eq!(markdown(html), "# Post\n\nText.\n");
}

#[test]
fn an_articles_own_header_and_footer_are_kept() {
    let html = "<main><article><header><h1>Post</h1><p>By Ann</p></header>\
                <p>Text.</p><footer>Tags: rust</footer></article></main>";
    assert_eq!(markdown(html), "# Post\n\nBy Ann\n\nText.\n\nTags: rust\n");
}

#[test]
fn inline_markup_becomes_markdown() {
    let html = "<p>Some <b>bold</b>, <em>emphasis </em>and <code>code()</code>. \
                See <a href='other#part'>the other page</a>.<br>Next line</p>";
    assert_eq!(
        markdown(html),
        "Some **bold**, *emphasis* and `code()`. See \
         [the other page](https://example.com/dir/other#part).\\\nNext line\n"
    );
}

#[test]
fn links_without_text_or_somewhere_to_go_are_dropped() {
    let html = "<h2>Usage<a href='#usage'></a></h2>\
                <p><a href='javascript:void(0)'>Menu</a> text</p>";
    assert_eq!(markdown(html), "## Usage\n\nMenu text\n");
}

#[test]
fn images_keep_their_alt_text() {
    let html = "<p><img src=cat.png alt='A cat'> <img src=spacer.gif alt=''></p>";
    assert_eq!(
        markdown(html),
        "![A cat](https://example.com/dir/cat.png)\n"
    );
}

#[test]
fn emoji_images_are_their_emoji() {
    // As Discourse and GitHub mark them. A site's own emoji, with a code
    // of its own, stays an image; so does an unmarked image.
    let html = "<p>Thanks <img class=emoji src=s.png alt=':slight_smile:'> \
                <img class=emoji src=f.png alt=':ferris_happy:'> \
                <img src=t.png alt=':tada:'></p>";
    assert_eq!(
        markdown(html),
        "Thanks 🙂 ![:ferris_happy:](https://example.com/dir/f.png) \
         ![:tada:](https://example.com/dir/t.png)\n"
    );
    assert_eq!(text(html), "Thanks 🙂 :ferris_happy: :tada:\n");
}

#[test]
fn lists_nest_and_count_from_their_start() {
    let html = "<ul><li>One<ul><li>Inner</li></ul></li><li>Two</li></ul>\
                <ol start=3><li>Three</li><li><p>Four</p><p>More</p></li></ol>";
    assert_eq!(
        markdown(html),
        "- One\n  - Inner\n- Two\n\n3. Three\n4. Four\n\n   More\n"
    );
}

#[test]
fn code_blocks_keep_their_lines_and_language() {
    let html =
        "<pre><code class='language-rust'>fn main() {\n    let s = \"```\";\n}\n</code></pre>";
    assert_eq!(
        markdown(html),
        "````rust\nfn main() {\n    let s = \"```\";\n}\n````\n"
    );
}

#[test]
fn tables_become_markdown_tables() {
    let html = "<table><thead><tr><th>Name</th><th>Value</th></tr></thead>\
                <tbody><tr><td>a | b</td><td><code>1</code></td></tr>\
                <tr><td colspan=2>wide</td></tr></tbody></table>";
    assert_eq!(
        markdown(html),
        "| Name | Value |\n| --- | --- |\n| a \\| b | `1` |\n| wide |  |\n"
    );
}

#[test]
fn tables_for_layout_give_their_cells_content() {
    let html = "<table><tr><td><h1>Title</h1><p>Text.</p></td><td>Side</td></tr></table>";
    assert_eq!(markdown(html), "# Title\n\nText.\n\nSide\n");
}

#[test]
fn blockquotes_and_rules() {
    let html = "<blockquote><p>One</p><p>Two</p></blockquote><hr><p>After</p>";
    assert_eq!(markdown(html), "> One\n>\n> Two\n\n---\n\nAfter\n");
}

#[test]
fn hidden_content_and_form_controls_are_left_out() {
    let html = "<p>Shown<span style='display: none'> hidden</span>\
                <span style='visibility: hidden'> invisible</span>\
                <span aria-hidden=true> icon</span>\
                <button>Copy</button><input value=x></p>\
                <script>let x = 1;</script><svg><text>Drawing</text></svg>";
    assert_eq!(markdown(html), "Shown\n");
}

#[test]
fn text_that_looks_like_markdown_is_escaped() {
    let html = "<p>2 * 3 [note] &lt;tag&gt; _start snake_case</p><p># not a heading</p>\
                <p>1. not a list</p>";
    assert_eq!(
        markdown(html),
        "2 \\* 3 \\[note\\] \\<tag> \\_start snake_case\n\n\\# not a heading\n\n1\\. not a list\n"
    );
}

#[test]
fn control_characters_are_removed() {
    let html = "<p>bad\u{1b}[31m red\u{7}</p><pre>line\u{1b}]0;title\u{7}\n\tnext</pre>";
    assert_eq!(
        markdown(html),
        "bad\\[31m red\n\n```\nline]0;title\n\tnext\n```\n"
    );
}

#[test]
fn headings_and_paragraphs_are_blocks_whatever_their_display() {
    // The Rust blog's headings are `inline-block`.
    let html = "<style>h2, p { display: inline-block }</style>\
                <h2>Title</h2><p>One</p><p>Two</p>";
    assert_eq!(markdown(html), "## Title\n\nOne\n\nTwo\n");
}

#[test]
fn headings_that_link_to_the_page_itself_keep_just_their_text() {
    // mdBook and MDN: a permalink to the heading. Discourse: the topic's
    // title links to the topic.
    let html = "<main><h1><a href='page'>Topic</a></h1>\
                <h2><a href='#usage'>Usage</a></h2>\
                <h2><a href='/dir/page#more'>More</a> <a href='other'>Other</a></h2></main>";
    assert_eq!(
        markdown(html),
        "# Topic\n\n## Usage\n\n## More [Other](https://example.com/dir/other)\n"
    );
}

#[test]
fn plain_text_has_the_structure_without_the_markup() {
    let html = "<h1>Title</h1><p>Some <b>bold</b> and <a href=other>a link</a> * \
                <code>x</code><br>next</p><ul><li>One</li></ul>\
                <pre class=language-rust>fn main() {}</pre>\
                <table><tr><th>A</th><th>B</th></tr><tr><td>1|2</td><td>3</td></tr></table>";
    assert_eq!(
        text(html),
        "Title\n\nSome bold and a link * x\nnext\n\n- One\n\nfn main() {}\n\n\
         | A | B |\n| --- | --- |\n| 1|2 | 3 |\n"
    );
}

#[test]
fn json_has_the_title_content_and_links() {
    let html = "<nav><a href=/>Home</a></nav><main><h1><a href='#top'>Title</a></h1>\
                <p>See <a href=a>A</a>, <a href=b>B <i>too</i></a> and <a href=a>A again</a>.</p>\
                <p>\"Quoted\"</p></main>";
    assert_eq!(
        json(html),
        r##"{
  "url": "https://example.com/dir/page",
  "title": "Page",
  "content": "# Title\n\nSee [A](https://example.com/dir/a), [B *too*](https://example.com/dir/b) and [A again](https://example.com/dir/a).\n\n\"Quoted\"\n",
  "links": [
    {
      "text": "A",
      "url": "https://example.com/dir/a"
    },
    {
      "text": "B too",
      "url": "https://example.com/dir/b"
    }
  ]
}
"##
    );
}

#[test]
fn an_inline_element_holding_a_heading_is_a_block() {
    // The Rust blog's title: an `inline-block` header around a heading.
    let html = "<section><header style='display: inline-block'><h2>Title</h2></header>\
                <p>Text <span><b>bold</b></span></p></section>";
    assert_eq!(markdown(html), "## Title\n\nText **bold**\n");
}

#[test]
fn what_the_page_hides_in_print_is_left_out() {
    // Wikipedia's `.noprint`; MDN's article footer.
    let html = "<style>@media print { .noprint, footer { display: none } }\
                @media screen { .print-only { display: none } }</style>\
                <main><p>Text<span class=noprint> [edit]</span></p>\
                <p class=print-only>Printed from example.com</p>\
                <footer>Was this page helpful?</footer></main>";
    assert_eq!(markdown(html), "Text\n");
}

#[test]
fn numbered_rows_with_rows_that_go_on_from_them_are_a_numbered_list() {
    // Search results as DuckDuckGo Lite lays them out: a row of a number
    // and a link, then rows with no label that go on with that result,
    // and empty rows between results.
    let html = "<main><table>\
                <tr><td>1.&nbsp;<td><a href=/a>First result</a>\
                <tr><td>&nbsp;&nbsp;<td>What the first page says.\
                <tr><td>&nbsp;&nbsp;<td>a.example/first\
                <tr><td>&nbsp;<td>&nbsp;\
                <tr><td>10.&nbsp;<td><a href=/b>Tenth result</a>\
                <tr><td>&nbsp;&nbsp;<td>b.example/tenth\
                </table></main>";
    assert_eq!(
        markdown(html),
        "1. [First result](https://example.com/a)\n   \
         What the first page says.\n   \
         a.example/first\n\
         10. [Tenth result](https://example.com/b)\n    \
         b.example/tenth\n"
    );
}

#[test]
fn a_two_column_table_without_a_header_is_a_list_of_facts() {
    // Wikipedia's species box: rows spanning the box, and label-value pairs.
    let html = "<table><tr><th colspan=2>Tarantula</th></tr>\
                <tr><td colspan=2><i>Tliltocatl vagans</i></td></tr>\
                <tr><th colspan=2>Scientific classification</th></tr>\
                <tr><td>Kingdom:</td><td>Animalia</td></tr>\
                <tr><td>Order</td><td>Araneae</td></tr></table>\
                <table><tr><th>Name</th><th>Value</th></tr><tr><td>a</td><td>1</td></tr></table>";
    assert_eq!(
        markdown(html),
        "**Tarantula**\n\n*Tliltocatl vagans*\n\n**Scientific classification**\n\n\
         - Kingdom: Animalia\n- Order: Araneae\n\n\
         | Name | Value |\n| --- | --- |\n| a | 1 |\n"
    );
}

#[test]
fn code_leaves_out_line_numbers_that_cannot_be_selected() {
    // Sphinx's line numbers, which the page keeps out of a copy.
    let html = "<style>.linenos, .gp { user-select: none }</style>\
                <pre><span class=linenos> 1</span>version: 2\n\
                <span class=linenos> 2</span>build: {}</pre>";
    assert_eq!(markdown(html), "```\nversion: 2\nbuild: {}\n```\n");
    // Prompts are kept: in a doctest they tell input from output.
    let html = "<style>.gp { user-select: none }</style>\
                <pre><span class=gp>&gt;&gt;&gt; </span>1 + 1\n2</pre>";
    assert_eq!(markdown(html), "```\n>>> 1 + 1\n2\n```\n");
}
