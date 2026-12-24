//! Tests for the cascade: which declarations win, and inheritance.

use dom::{Document, NodeId};
use termantula_style::{
    ComputedStyle, Display, FontStyle, LengthPercentageAuto, Rgba, StyleSource, Styles, Stylesheet,
    TextAlign, Viewport, WhiteSpace, compute_styles, style_sources,
};

/// A parsed page and its computed styles, using its `<style>` elements.
struct Page {
    document: Document,
    styles: Styles,
}

impl Page {
    fn new(html: &str) -> Page {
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
        Page { document, styles }
    }

    /// The first element with this `id` attribute, or else this tag name.
    fn find(&self, wanted: &str) -> NodeId {
        let mut stack = vec![self.document.root()];
        while let Some(id) = stack.pop() {
            let node = self.document.node(id);
            if let Some(element) = node.as_element()
                && (element.attribute("id") == Some(wanted) || element.name() == wanted)
            {
                return id;
            }
            stack.extend(node.children().iter().rev());
        }
        panic!("no element {wanted:?}");
    }

    fn style(&self, wanted: &str) -> ComputedStyle {
        self.styles
            .get(self.find(wanted))
            .unwrap_or_else(|| panic!("{wanted:?} has no style"))
            .clone()
    }
}

fn rgb(red: u8, green: u8, blue: u8) -> Option<Rgba> {
    Some(Rgba {
        red,
        green,
        blue,
        alpha: 255,
    })
}

const RED: Option<Rgba> = Some(Rgba {
    red: 255,
    green: 0,
    blue: 0,
    alpha: 255,
});

#[test]
fn user_agent_styles() {
    let page = Page::new(
        "<h1 id=h>T<b id=hb>b</b></h1><p id=p><span id=s>x</span><em id=e>e</em>\
         <a id=link href=x>l</a><a id=anchor>a</a></p>\
         <ul><li id=li>i</li></ul><pre id=pre><span id=in-pre>p</span></pre>\
         <div id=hid hidden>h</div><table><tr><td id=td>c</td></tr></table>\
         <strong id=strong>s</strong>",
    );
    assert_eq!(page.style("html").display, Display::Block);
    assert_eq!(page.style("head").display, Display::None);
    assert_eq!(page.style("body").display, Display::Block);
    assert_eq!(page.style("p").display, Display::Block);
    assert_eq!(page.style("s").display, Display::Inline);
    assert_eq!(page.style("li").display, Display::ListItem);
    assert_eq!(page.style("td").display, Display::TableCell);
    assert_eq!(page.style("hid").display, Display::None);
    assert_eq!(page.style("h").font_weight, 700);
    assert_eq!(page.style("hb").font_weight, 900, "bolder than bold");
    assert_eq!(page.style("strong").font_weight, 700);
    assert_eq!(page.style("e").font_style, FontStyle::Italic);
    assert!(page.style("link").text_decoration_line.underline);
    assert!(!page.style("anchor").text_decoration_line.underline);
    assert_eq!(page.style("pre").white_space, WhiteSpace::Pre);
    assert_eq!(
        page.style("in-pre").white_space,
        WhiteSpace::Pre,
        "inherited"
    );
    assert_eq!(page.style("p").color, None, "the terminal's own colour");
}

#[test]
fn author_rules_beat_user_agent_rules() {
    let page = Page::new(
        "<style>p { display: inline } em { font-style: normal }</style><p><em>x</em></p>",
    );
    assert_eq!(page.style("p").display, Display::Inline);
    assert_eq!(page.style("em").font_style, FontStyle::Normal);
}

#[test]
fn more_specific_selectors_win() {
    let page = Page::new(
        "<style>#x { color: red } p.c { color: blue } p { color: lime }</style>\
         <p id=x class=c>a</p><p id=y class=c>b</p><p id=z>c</p>",
    );
    assert_eq!(page.style("x").color, RED);
    assert_eq!(page.style("y").color, rgb(0, 0, 255));
    assert_eq!(page.style("z").color, rgb(0, 255, 0));
}

#[test]
fn later_rules_win_at_equal_specificity() {
    let page = Page::new(
        "<style>p { color: red }</style><style>p { color: blue } p { color: lime; color: navy }</style><p>x</p>",
    );
    assert_eq!(page.style("p").color, rgb(0, 0, 128));
}

#[test]
fn the_most_specific_matching_selector_in_a_list_counts() {
    // `#x` (1,0,0) is in the list, so the rule beats `p.c` (0,1,1).
    let page =
        Page::new("<style>#x, div { color: red } p.c { color: blue }</style><p id=x class=c>a</p>");
    assert_eq!(page.style("x").color, RED);
}

#[test]
fn important_and_style_attributes() {
    let page = Page::new(
        "<style>\
           #a { color: blue } p { color: red !important }\
           #c { color: blue !important }\
         </style>\
         <p id=a>a</p>\
         <p id=b style='color: blue'>b</p>\
         <div id=c style='color: red'>c</div>\
         <div id=d style='color: red !important'>d</div>\
         <style>#d { color: blue !important }</style>",
    );
    assert_eq!(page.style("a").color, RED, "!important beats specificity");
    assert_eq!(
        page.style("b").color,
        RED,
        "!important beats the style attribute"
    );
    assert_eq!(
        page.style("c").color,
        rgb(0, 0, 255),
        "!important beats the style attribute"
    );
    assert_eq!(
        page.style("d").color,
        RED,
        "an important style attribute beats everything"
    );

    let page =
        Page::new("<style>#e.f { color: red }</style><p id=e class=f style='color: navy'>e</p>");
    assert_eq!(
        page.style("e").color,
        rgb(0, 0, 128),
        "the style attribute beats ids"
    );
}

#[test]
fn inherited_and_non_inherited_properties() {
    let page = Page::new(
        "<style>div { color: red; background-color: blue; white-space: nowrap; font-style: italic; text-decoration: underline }</style>\
         <div><span id=s>x</span></div>",
    );
    let span = page.style("s");
    assert_eq!(span.color, RED);
    assert_eq!(span.white_space, WhiteSpace::Nowrap);
    assert_eq!(span.font_style, FontStyle::Italic);
    assert_eq!(
        span.background_color.alpha, 0,
        "background is not inherited"
    );
    assert!(
        !span.text_decoration_line.underline,
        "text-decoration is not inherited"
    );
    assert_eq!(span.display, Display::Inline);
}

#[test]
fn css_wide_keywords() {
    let page = Page::new(
        "<style>div { color: red; background-color: blue; display: inline }\
           #i { background-color: inherit } #n { color: initial } #u { display: unset; color: unset }</style>\
         <div><p id=i>i</p><p id=n>n</p><p id=u>u</p></div>",
    );
    assert_eq!(page.style("i").background_color.blue, 255);
    assert_eq!(page.style("n").color, None);
    assert_eq!(
        page.style("u").display,
        Display::Inline,
        "unset: display is not inherited"
    );
    assert_eq!(page.style("u").color, RED, "unset: color is inherited");
}

#[test]
fn current_color() {
    let page = Page::new(
        "<style>div { color: red } p { background-color: currentcolor; color: blue }\
           span { color: currentColor }</style>\
         <div><p>p</p><span>s</span></div>",
    );
    assert_eq!(
        page.style("p").background_color.blue,
        255,
        "uses the element's own colour"
    );
    assert_eq!(
        page.style("span").color,
        RED,
        "color: currentcolor inherits"
    );
}

#[test]
fn relative_font_weights() {
    let page = Page::new(
        "<style>p { font-weight: 300 } b { font-weight: lighter }</style><p><b>x</b></p>",
    );
    assert_eq!(page.style("b").font_weight, 100);
}

#[test]
fn the_root_element_is_always_a_block() {
    let page = Page::new("<style>html { display: inline }</style>");
    assert_eq!(page.style("html").display, Display::Block);
}

#[test]
fn style_elements_for_other_media_do_not_apply() {
    let page = Page::new(
        "<style media=print>p { color: red }</style>\
         <style media='screen'>p { font-style: italic }</style>\
         <style media='(min-width: 10000px)'>p { display: none }</style><p>x</p>",
    );
    assert_eq!(page.style("p").color, None);
    assert_eq!(page.style("p").font_style, FontStyle::Italic);
    assert_eq!(page.style("p").display, Display::Block);
}

#[test]
fn lists_style_sources_in_document_order() {
    let document = Document::parse(
        "<head><link rel=stylesheet href=a.css><style>p{}</style>\
         <link rel='alternate stylesheet' href=alt.css><link rel=icon href=i.png>\
         <link rel=StyleSheet href=' b.css '><link rel=stylesheet media=print href=print.css>\
         <link rel=stylesheet></head><body><style>q{}</style><svg><style>svg{}</style></svg>",
    );
    let link = |href: &str, media: &str| StyleSource::Link {
        href: href.into(),
        media: media.into(),
    };
    let inline = |css: &str| StyleSource::Inline {
        css: css.into(),
        media: String::new(),
    };
    assert_eq!(
        style_sources(&document),
        vec![
            link("a.css", ""),
            inline("p{}"),
            link("b.css", ""),
            link("print.css", "print"),
            inline("q{}"),
        ]
    );
}

#[test]
fn only_elements_in_the_tree_have_styles() {
    let page = Page::new("<p id=p>text</p><template><div id=t></div></template>");
    let paragraph = page.find("p");
    let text = page.document.node(paragraph).children()[0];
    assert!(page.styles.get(text).is_none());
    // The template's contents are not in the tree, so `find` cannot see
    // them; the template itself is in the tree, hidden.
    assert_eq!(page.style("template").display, Display::None);
}

#[test]
fn broken_css_does_not_stop_styling() {
    let page = Page::new("<style>p { color: red; } }}} {{ ;; @media { </style><p>x</p>");
    assert_eq!(page.style("p").color, RED);
}

#[test]
fn visibility_is_inherited() {
    use termantula_style::Visibility;
    let page = Page::new(
        "<style>#h { visibility: hidden } #c { visibility: collapse } #v { visibility: visible }\
         #bad { visibility: none }</style>\
         <div id=h><p id=child>x</p><p id=v>y</p></div><p id=c>z</p><p id=bad>w</p>",
    );
    assert_eq!(page.style("h").visibility, Visibility::Hidden);
    assert_eq!(page.style("child").visibility, Visibility::Hidden);
    assert_eq!(page.style("v").visibility, Visibility::Visible);
    assert_eq!(page.style("c").visibility, Visibility::Collapse);
    assert_eq!(page.style("bad").visibility, Visibility::Visible);
}

#[test]
fn user_select_is_parsed_and_not_inherited() {
    use termantula_style::UserSelect;
    // Sphinx's code listings: their line numbers can't be selected.
    let page = Page::new(
        "<style>.linenos { -webkit-user-select: none; user-select: none }\
         #all { user-select: ALL } #bad { user-select: sideways }</style>\
         <pre><span class=linenos id=n><b id=inner>1</b></span>code</pre>\
         <p id=all>a</p><p id=bad>b</p>",
    );
    assert_eq!(page.style("n").user_select, UserSelect::None);
    assert_eq!(page.style("inner").user_select, UserSelect::Auto);
    assert_eq!(page.style("all").user_select, UserSelect::All);
    assert_eq!(page.style("bad").user_select, UserSelect::Auto);
}

#[test]
fn background_images_are_noted_and_not_inherited() {
    // As Wikipedia's external links: an icon, taken away by `plainlinks`.
    let page = Page::new(
        "<style>a.external { background-image: url(icon.svg); padding-right: 1em }\
         .plainlinks a.external { background: none !important }\
         #c { background: url(x.png); background-color: red }</style>\
         <a class=external id=e href=x><b id=inner>e</b></a>\
         <p class=plainlinks><a class=external id=plain href=x>p</a></p><p id=c>c</p>",
    );
    assert!(page.style("e").background_image);
    assert!(!page.style("inner").background_image);
    assert!(!page.style("plain").background_image);
    let c = page.style("c");
    assert!(c.background_image);
    assert_eq!(c.background_color.red, 255);
}

#[test]
fn position_and_offsets() {
    use termantula_style::{LengthPercentageAuto as Lpa, Position};
    let page = Page::new(
        "<style>#a { position: absolute; top: 0; right: 10% } #r { position: relative }\
         #f { position: fixed; inset: 1px 2px } #s { position: -webkit-sticky }\
         #bad { position: floating; top: auto }</style>\
         <div id=r><span id=a>a</span></div><span id=f>f</span><p id=s>s</p>\
         <p id=bad>b</p>",
    );
    let a = page.style("a");
    assert_eq!(a.position, Position::Absolute);
    assert_eq!(
        a.inset,
        [Lpa::Px(0.0), Lpa::Percent(10.0), Lpa::Auto, Lpa::Auto]
    );
    // Absolutely positioned and fixed boxes are block-level.
    assert_eq!(a.display, Display::Block);
    assert_eq!(page.style("f").display, Display::Block);
    assert_eq!(
        page.style("f").inset,
        [Lpa::Px(1.0), Lpa::Px(2.0), Lpa::Px(1.0), Lpa::Px(2.0)]
    );
    assert_eq!(page.style("r").position, Position::Relative);
    assert_eq!(page.style("s").position, Position::Sticky);
    assert_eq!(page.style("bad").position, Position::Static);
    // Not inherited.
    assert_eq!(page.style("r").inset, [Lpa::Auto; 4]);
}

#[test]
fn float_clear_and_overflow() {
    use termantula_style::{Clear, Float, Overflow, Position};
    let page = Page::new(
        "<style>#l { float: left } #r { float: inline-end; clear: both }\
         #abs { float: right; position: absolute } #o { overflow: hidden auto }\
         #ox { overflow-x: scroll } #bad { float: middle; clear: up; overflow: wavy }\
         .cf::after { content: ''; display: table; clear: both }\
         .gone::after { clear: left; display: none }</style>\
         <span id=l>l</span><p id=r>r</p><span id=abs>a</span><div id=o>o</div>\
         <div id=ox>x</div><p id=bad>b</p><div id=cf class=cf>c</div>\
         <div id=gone class=gone>g</div>",
    );
    let left = page.style("l");
    assert_eq!(left.float, Float::Left);
    // A float is block-level.
    assert_eq!(left.display, Display::Block);
    assert_eq!(page.style("r").float, Float::Right);
    assert_eq!(page.style("r").clear, Clear::Both);
    // An absolutely positioned box doesn't float.
    let absolute = page.style("abs");
    assert_eq!(absolute.position, Position::Absolute);
    assert_eq!(absolute.float, Float::None);
    assert_eq!(page.style("o").overflow, [Overflow::Hidden, Overflow::Auto]);
    assert_eq!(
        page.style("ox").overflow,
        [Overflow::Scroll, Overflow::Visible]
    );
    let bad = page.style("bad");
    assert_eq!(
        (bad.float, bad.clear, bad.overflow),
        (Float::None, Clear::None, [Overflow::Visible; 2])
    );
    // The `clear` of an element's `::after` box, which a "clearfix" adds.
    assert_eq!(page.style("cf").clear_after, Clear::Both);
    assert_eq!(page.style("cf").clear, Clear::None);
    // None, if it has no box.
    assert_eq!(page.style("gone").clear_after, Clear::None);
    // Not inherited.
    assert_eq!(page.style("o").float, Float::None);
}

#[test]
fn tables_in_quirks_mode_dont_inherit_text_alignment() {
    // Hacker News has no doctype, and centres its tables with `<center>`.
    let body =
        "<center><b><table><tr><td id=cell>x</td></tr></table></b></center><form id=f></form>";
    let quirks = Page::new(body);
    assert!(quirks.document.is_quirks_mode());
    assert_eq!(quirks.style("cell").text_align, TextAlign::Start);
    assert_eq!(quirks.style("cell").font_weight, 400);
    assert_eq!(quirks.style("f").margin[2], LengthPercentageAuto::Px(16.0));

    let standards = Page::new(&format!("<!DOCTYPE html>{body}"));
    assert!(!standards.document.is_quirks_mode());
    assert_eq!(standards.style("cell").text_align, TextAlign::Center);
    assert_eq!(standards.style("cell").font_weight, 700);
    assert_eq!(
        standards.style("f").margin[2],
        LengthPercentageAuto::Px(0.0)
    );
}

#[test]
fn indexed_selectors_match_as_they_did() {
    // Rules are filed by what their last compound needs, and skipped when
    // an element's ancestors lack what the others need: these must still
    // match exactly as before.
    let page = Page::new(
        "<style>\
         .a + .b .c { font-weight: 700 }\
         .a ~ div > p#d.e { font-style: italic }\
         .twice { color: #010101 }\
         foreignObject { color: #020202 }\
         svg foreignObject p { font-weight: 700 }\
         p, .low, #high { color: #030303 }\
         .low { color: #040404 }\
         </style>\
         <div class=a></div><div class=b><span class=c id=c>x</span></div>\
         <div><p id=d class=e>y</p></div>\
         <p id=twice class='twice twice'>z</p>\
         <svg><foreignObject id=fo><p id=inside>w</p></foreignObject></svg>\
         <span id=high class=low>v</span>",
    );
    // The sibling's class isn't one of the ancestors'.
    assert_eq!(page.style("c").font_weight, 700);
    assert_eq!(page.style("d").font_style, FontStyle::Italic);
    assert_eq!(page.style("twice").color, rgb(1, 1, 1));
    assert_eq!(page.style("fo").color, rgb(2, 2, 2));
    assert_eq!(page.style("inside").font_weight, 700);
    // In a list, the most specific selector that matches counts: `#high`
    // beats the later `.low`.
    assert_eq!(page.style("high").color, rgb(3, 3, 3));
}

#[test]
fn supports_blocks_apply_only_if_we_understand_their_condition() {
    let page = Page::new(
        "<style>\
           p { color: #010101 }\
           @supports (display: grid) { #a { color: #020202 } }\
           @supports (display: no-such-display) { #b { color: #030303 } }\
           @supports not (no-such-property: 1) {\
             #c { color: #040404 }\
             @media (min-width: 1px) { #d { color: #050505 } }\
           }\
           @supports selector(:no-such-pseudo-class) { #e { color: #060606 } }\
           @supports this is not a condition { #f { color: #070707 } }\
           #g { color: #080808 }\
         </style>\
         <p id=a><p id=b><p id=c><p id=d><p id=e><p id=f><p id=g>",
    );
    assert_eq!(page.style("a").color, rgb(2, 2, 2));
    assert_eq!(page.style("b").color, rgb(1, 1, 1));
    assert_eq!(page.style("c").color, rgb(4, 4, 4));
    assert_eq!(page.style("d").color, rgb(5, 5, 5));
    assert_eq!(page.style("e").color, rgb(1, 1, 1));
    assert_eq!(page.style("f").color, rgb(1, 1, 1));
    // The rules after them are still read.
    assert_eq!(page.style("g").color, rgb(8, 8, 8));
}

#[test]
fn later_layers_win_and_unlayered_rules_beat_them_all() {
    let page = Page::new(
        "<style>\
           @layer base, theme;\
           @layer theme { #a, #b, #c { color: #020202 } }\
           @layer base { #a, #b, #c { color: #010101 } }\
           #b { color: #030303 }\
           @layer theme { p#c { color: #040404 } }\
           @layer { #c { color: #050505 } }\
         </style>\
         <p id=a><p id=b><p id=c>",
    );
    // `theme` was named after `base`, so it wins whatever the order of
    // their blocks.
    assert_eq!(page.style("a").color, rgb(2, 2, 2));
    // A rule in no layer beats any layer.
    assert_eq!(page.style("b").color, rgb(3, 3, 3));
    // An anonymous layer comes after `theme`, and beats its more specific
    // selector: layers are decided before specificity.
    assert_eq!(page.style("c").color, rgb(5, 5, 5));
}

#[test]
fn important_declarations_reverse_the_layer_order() {
    let page = Page::new(
        "<style>\
           @layer base, theme;\
           @layer base { #a { color: #010101 !important } }\
           @layer theme { #a { color: #020202 !important } }\
           #a { color: #030303 !important }\
         </style>\
         <p id=a>",
    );
    assert_eq!(page.style("a").color, rgb(1, 1, 1));
}

#[test]
fn nested_layers_come_before_their_parents_own_rules() {
    let page = Page::new(
        "<style>\
           @layer outer {\
             #a, #b { color: #010101 }\
             @layer inner { #a, #b { color: #020202 } }\
           }\
           @layer outer.inner { #b { color: #030303 } }\
           @media (min-width: 1px) { @layer outer.later { #b { color: #040404 } } }\
         </style>\
         <style>@layer outer.inner { #a { color: #050505 } }</style>\
         <p id=a><p id=b>",
    );
    // `outer`'s own rule beats its sublayer, even before it.
    assert_eq!(page.style("a").color, rgb(1, 1, 1));
    assert_eq!(page.style("b").color, rgb(1, 1, 1));
}

#[test]
fn layer_order_is_shared_by_all_of_a_pages_stylesheets() {
    let page = Page::new(
        "<style>@layer one, two;</style>\
         <style>\
           @layer two { #a { color: #020202 } }\
           @layer one { #a { color: #010101 } }\
           @layer one.deeper { #b { color: #030303 } }\
           @layer two { #b { color: #040404 } }\
         </style>\
         <p id=a><p id=b>",
    );
    assert_eq!(page.style("a").color, rgb(2, 2, 2));
    assert_eq!(page.style("b").color, rgb(4, 4, 4));
}

#[test]
fn imports_are_read_only_before_other_rules() {
    let sheet = Stylesheet::parse(
        "@charset 'utf-8';\
         @layer first;\
         @import url(a.css);\
         @import 'b.css' layer(theme) supports(display: grid) screen;\
         @import 'c.css' supports(display: no-such-display);\
         @import url('d.css') layer;\
         p { color: red }\
         @import 'e.css';",
    );
    let hrefs: Vec<&str> = sheet
        .imports
        .iter()
        .map(|import| import.href.as_str())
        .collect();
    assert_eq!(hrefs, ["a.css", "b.css", "d.css"]);
}

#[test]
fn imported_rules_go_in_their_import_media_and_layer() {
    let imported =
        Stylesheet::parse("@layer inner { #a { color: #010101 } } #b { color: #020202 }");
    let page = Page::new("<p id=a><p id=b><p id=c>");
    let main = Stylesheet::parse(
        "@layer theme;\
         @import 'x.css' layer(base);\
         @import 'x.css' print;\
         @layer base { #c { color: #030303 } }\
         @layer theme { #a, #b, #c { color: #040404 } }",
    )
    .with_imports("", |href| (href == "x.css").then_some(&imported));
    assert_eq!(
        main.layers
            .iter()
            .map(|path| path.join("."))
            .collect::<Vec<_>>(),
        ["theme", "base", "base.inner", "inner", "base", "theme"]
    );
    let styles = compute_styles(&page.document, &[main], &Viewport::default());
    let color = |id| styles.get(page.find(id)).and_then(|style| style.color);
    // `theme` was named before `base`, so the imported layer wins; the
    // print import doesn't apply on screen.
    assert_eq!(color("a"), rgb(1, 1, 1));
    assert_eq!(color("b"), rgb(2, 2, 2));
    assert_eq!(color("c"), rgb(3, 3, 3));
}

#[test]
fn nested_rules_apply_relative_to_their_parent() {
    let page = Page::new(
        "<style>\
           .card {\
             color: #010101;\
             .title { color: #020202 }\
             > p { color: #030303 }\
             & + p { color: #040404 }\
             &.wide { color: #050505 }\
             section & { color: #060606 }\
           }\
           .m {\
             @media (min-width: 1px) { color: #070707; i { color: #080808 } }\
             @media print { color: #090909 }\
           }\
         </style>\
         <div class=card id=a><h1 class=title id=b>t</h1><p id=c>x</p><div><p id=d>y</p></div></div>\
         <p id=e>after</p>\
         <div class='card wide' id=f></div>\
         <section><div class=card id=g></div></section>\
         <div class=m id=h><i id=i>i</i></div>",
    );
    assert_eq!(page.style("a").color, rgb(1, 1, 1));
    assert_eq!(page.style("b").color, rgb(2, 2, 2));
    assert_eq!(page.style("c").color, rgb(3, 3, 3));
    // Not a child, so it inherits.
    assert_eq!(page.style("d").color, rgb(1, 1, 1));
    assert_eq!(page.style("e").color, rgb(4, 4, 4));
    assert_eq!(page.style("f").color, rgb(5, 5, 5));
    assert_eq!(page.style("g").color, rgb(6, 6, 6));
    assert_eq!(page.style("h").color, rgb(7, 7, 7));
    assert_eq!(page.style("i").color, rgb(8, 8, 8));
}

#[test]
fn declarations_after_nested_rules_come_after_them() {
    let page = Page::new(
        "<style>\
           #a { color: #010101; & { color: #020202 } color: #030303 }\
           #b { color: #010101; & { color: #020202 } }\
           #c { color: #010101; unknown: 1; &:no-such-class { color: #020202 } }\
         </style>\
         <p id=a><p id=b><p id=c>",
    );
    assert_eq!(page.style("a").color, rgb(3, 3, 3));
    assert_eq!(page.style("b").color, rgb(2, 2, 2));
    assert_eq!(page.style("c").color, rgb(1, 1, 1));
}

#[test]
fn the_parent_selector_counts_as_its_most_specific_selector() {
    // `.c` here is `:is(#i, div) .c`, which is as specific as `#i .c`.
    let page = Page::new(
        "<style>\
           #i, div { .c { color: #010101 } }\
           .c.c { color: #020202 }\
           @layer l { .n { .o { color: #030303 } } }\
         </style>\
         <div><span class=c id=s>s</span></div>\
         <p class=n><span class=o id=o>o</span></p>",
    );
    assert_eq!(page.style("s").color, rgb(1, 1, 1));
    assert_eq!(page.style("o").color, rgb(3, 3, 3));
}
