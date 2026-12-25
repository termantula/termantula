//! Writing part of a document as XML, so that an inline `<svg>` can be
//! drawn as an SVG image.

use crate::{Attribute, Document, NodeData, NodeId};

impl Document {
    /// Element `id` and what is inside it, written as an XML document: for
    /// drawing an inline `<svg>` as an image.
    ///
    /// `attributes` gives attributes to add to each element (taking the
    /// place of its own of the same name), and `extra` elements are
    /// written inside element `id`,
    /// in a `<defs>`: those its `<use>` elements refer to elsewhere in the
    /// page. Comments, attributes whose names XML can't hold, and elements
    /// with such names are left out.
    pub fn outer_xml(
        &self,
        id: NodeId,
        attributes: &dyn Fn(NodeId) -> Vec<Attribute>,
        extra: &[NodeId],
    ) -> String {
        /// What is left to write.
        enum Step<'a> {
            Node(NodeId, &'a str),
            End(&'a str),
            Text(&'static str),
        }
        let mut xml = String::new();
        // Each node with the namespace its parent is in, so that an
        // element in a new one (HTML in an SVG `<foreignObject>`) says so.
        let mut steps = vec![Step::Node(id, "")];
        while let Some(step) = steps.pop() {
            let (node_id, parent_namespace) = match step {
                Step::End(name) => {
                    xml.push_str("</");
                    xml.push_str(name);
                    xml.push('>');
                    continue;
                }
                Step::Text(text) => {
                    xml.push_str(text);
                    continue;
                }
                Step::Node(node_id, namespace) => (node_id, namespace),
            };
            match &self.node(node_id).data {
                NodeData::Element(element) => {
                    let name = element.name();
                    if !is_xml_name(name) {
                        continue;
                    }
                    let namespace: &str = &element.qual_name.ns;
                    xml.push('<');
                    xml.push_str(name);
                    if namespace != parent_namespace {
                        xml.push_str(" xmlns=\"");
                        escape(namespace, &mut xml);
                        xml.push('"');
                    }
                    let added = attributes(node_id);
                    let mut written: Vec<&str> = vec!["xmlns"];
                    for attribute in added.iter().chain(element.attributes()) {
                        let name = attribute.name.as_str();
                        // `xlink:href` and `href` are both `href` here.
                        if !is_xml_name(name) || name.contains(':') || written.contains(&name) {
                            continue;
                        }
                        written.push(name);
                        xml.push(' ');
                        xml.push_str(name);
                        xml.push_str("=\"");
                        escape(&attribute.value, &mut xml);
                        xml.push('"');
                    }
                    let children = self.node(node_id).children();
                    let extra = if node_id == id { extra } else { &[] };
                    if children.is_empty() && extra.is_empty() {
                        xml.push_str("/>");
                        continue;
                    }
                    xml.push('>');
                    steps.push(Step::End(name));
                    if !extra.is_empty() {
                        steps.push(Step::Text("</defs>"));
                        steps.extend(extra.iter().rev().map(|&id| Step::Node(id, namespace)));
                        steps.push(Step::Text("<defs>"));
                    }
                    steps.extend(children.iter().rev().map(|&id| Step::Node(id, namespace)));
                }
                NodeData::Text(text) => escape(text, &mut xml),
                _ => {}
            }
        }
        xml
    }
}

/// Whether `name` can be an XML element or attribute name. (A simpler
/// test than XML's: letters, digits and `-_.:`, not starting with a
/// digit, `-` or `.`.)
/// See <https://www.w3.org/TR/xml/#NT-Name>
fn is_xml_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|first| first.is_alphabetic() || first == '_' || first == ':')
        && chars.all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

/// Writes `text` to `xml` with the characters XML gives meaning to
/// escaped, and those it can't hold (most control characters) left out.
fn escape(text: &str, xml: &mut String) {
    for c in text.chars() {
        match c {
            '&' => xml.push_str("&amp;"),
            '<' => xml.push_str("&lt;"),
            '>' => xml.push_str("&gt;"),
            '"' => xml.push_str("&quot;"),
            '\t' | '\n' | '\r' => xml.push(c),
            c if c.is_control() => {}
            c => xml.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `<svg>` elements in `document`, in order.
    fn svgs(document: &Document) -> Vec<NodeId> {
        let mut found = Vec::new();
        let mut stack = vec![document.root()];
        while let Some(id) = stack.pop() {
            let node = document.node(id);
            if node.as_element().is_some_and(|e| e.name() == "svg") {
                found.push(id);
            }
            stack.extend(node.children().iter().rev());
        }
        found
    }

    fn svg_of(html: &str) -> (Document, NodeId) {
        let document = Document::parse(html);
        let svg = svgs(&document)[0];
        (document, svg)
    }

    #[test]
    fn an_inline_svg_is_written_as_xml() {
        let (document, svg) = svg_of(
            "<p><svg viewBox='0 0 24 24' class=icon><title>A &amp; B</title>\
             <path d='M0 0h24' fill=currentColor></path><circle r=1 /></svg>",
        );
        assert_eq!(
            document.outer_xml(svg, &|_| Vec::new(), &[]),
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" class=\"icon\">\
             <title>A &amp; B</title><path d=\"M0 0h24\" fill=\"currentColor\"/>\
             <circle r=\"1\"/></svg>"
        );
    }

    #[test]
    fn attributes_xml_cannot_hold_are_left_out() {
        let (document, svg) = svg_of(
            "<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' \
             @click=go x\"y=1 data-a=\"&quot;\"><use xlink:href='#a' href='#b'/></svg>",
        );
        assert_eq!(
            document.outer_xml(svg, &|_| Vec::new(), &[]),
            "<svg xmlns=\"http://www.w3.org/2000/svg\" xlink=\"http://www.w3.org/1999/xlink\" \
             data-a=\"&quot;\"><use href=\"#a\"/></svg>"
        );
    }

    #[test]
    fn attributes_and_definitions_can_be_added() {
        let document = Document::parse(
            "<svg hidden><symbol id=s><rect/></symbol></svg>\
             <svg color=red><use href=#s /></svg>",
        );
        let svgs = svgs(&document);
        let symbol = document.element_by_id("s").expect("symbol");
        // A colour for the `<svg>`, and a fill for each `<rect>`.
        let attributes = |id: NodeId| {
            let attribute = |name: &str, value: &str| Attribute {
                name: name.to_string(),
                value: value.to_string(),
            };
            match document.node(id).as_element().map(|e| e.name()) {
                Some("svg") => vec![attribute("color", "#0f0")],
                Some("rect") => vec![attribute("fill", "none")],
                _ => Vec::new(),
            }
        };
        assert_eq!(
            document.outer_xml(svgs[1], &attributes, &[symbol]),
            "<svg xmlns=\"http://www.w3.org/2000/svg\" color=\"#0f0\">\
             <use href=\"#s\"/><defs><symbol id=\"s\"><rect fill=\"none\"/></symbol></defs></svg>"
        );
    }
}
