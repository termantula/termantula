//! Tests for styling shadow trees: stylesheets apply only in their own
//! tree, `:host` and `::slotted()` reach out of it, and elements inherit
//! along the flat tree. The expected values are Chromium's.

use dom::{Document, NodeId};
use termantula_style::{
    ComputedStyle, Display, FontStyle, Rgba, StyleSource, Styles, Stylesheet, Viewport,
    compute_styles, style_sources,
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

    /// The element with this `id` attribute, in the document or in a
    /// shadow tree.
    fn find(&self, wanted: &str) -> NodeId {
        let mut stack = vec![self.document.root()];
        while let Some(id) = stack.pop() {
            let node = self.document.node(id);
            if let Some(element) = node.as_element()
                && element.attribute("id") == Some(wanted)
            {
                return id;
            }
            stack.extend(node.children().iter().rev());
            stack.extend(self.document.shadow_root(id));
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

const PAGE: &str = "<!doctype html>
<style>
  p { color: red } my-card { color: blue }
  #host2 { color: green; font-style: normal !important } b.o { color: orange }
</style>
<p id=outer>outer</p>
<my-card id=host><template shadowrootmode=open>
  <style>p { font-weight: bold }</style><p id=inner>inner</p><slot id=slot></slot>
</template><span id=light>light</span></my-card>
<div id=host2 class=x><template shadowrootmode=open><style>
  :host { color: red; font-style: italic !important; text-decoration: underline }
  :host(.x) { font-weight: bold } :host(.y) { text-align: right }
  ::slotted(*) { color: purple; text-decoration: line-through }
  .in :host { display: none }
</style><slot></slot></template><b id=b class=o>b</b><i id=i>i</i></div>";

#[test]
fn stylesheets_apply_only_in_their_own_tree() {
    let page = Page::new(PAGE);
    // The shadow tree's `p` rule doesn't reach the page's `<p>`...
    assert_eq!(page.style("outer").color, rgb(255, 0, 0));
    assert_eq!(page.style("outer").font_weight, 400);
    // ...and the page's doesn't reach the shadow tree's, which inherits
    // its colour from the host.
    assert_eq!(page.style("inner").color, rgb(0, 0, 255));
    assert_eq!(page.style("inner").font_weight, 700);
    // The host's child inherits from the slot it is shown in, and so
    // from the host.
    assert_eq!(page.style("light").color, rgb(0, 0, 255));
    assert_eq!(page.style("light").font_weight, 400);
    assert_eq!(page.style("slot").display, Display::Contents);
}

#[test]
fn host_rules_lose_to_the_page_unless_important() {
    let page = Page::new(PAGE);
    let host = page.style("host2");
    assert_eq!(host.color, rgb(0, 128, 0));
    assert_eq!(host.font_weight, 700);
    assert_eq!(host.font_style, FontStyle::Italic);
    assert!(host.text_decoration_line.underline);
    assert_eq!(host.display, Display::Block);
}

#[test]
fn slotted_rules_style_the_hosts_children() {
    let page = Page::new(PAGE);
    let b = page.style("b");
    assert_eq!(b.color, rgb(255, 165, 0));
    assert_eq!(b.font_weight, 900);
    assert!(b.text_decoration_line.line_through);
    let i = page.style("i");
    assert_eq!(i.color, rgb(128, 0, 128));
    assert_eq!(i.font_style, FontStyle::Italic);
    assert!(i.text_decoration_line.line_through);
}
