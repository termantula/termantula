//! HTML in and out of a document, as `innerHTML` and `outerHTML` move it:
//! parsing a piece of HTML into nodes, and writing nodes back out as HTML.

use html5ever::ParseOpts;
use html5ever::driver::parse_fragment_for_element;
use html5ever::tendril::TendrilSink;
use html5ever::tree_builder::TreeBuilderOpts;

use crate::sink::Sink;
use crate::{Document, NodeData, NodeId};

impl Document {
    /// Parses `html` as it would be parsed inside element `context` (as
    /// the contents of a `<textarea>` are text, say), into a new fragment
    /// node, outside the tree, that holds what it made. Scripts in it never
    /// run. A shadow root's context is its host; any other `context` that
    /// isn't an element is taken to be a `<body>`.
    ///
    /// It is parsed as for a page whose scripts run, since only scripts
    /// parse fragments.
    /// See <https://html.spec.whatwg.org/multipage/parsing.html#parsing-html-fragments>
    pub fn parse_fragment(&mut self, context: NodeId, html: &str) -> NodeId {
        // A shadow root's HTML is parsed as if inside its host.
        let context = self
            .shadow(context)
            .map_or(context, crate::ShadowRoot::host);
        let context = if self.node(context).as_element().is_some() {
            context
        } else {
            self.create_element("body")
        };
        // A form control in the fragment belongs to the form the context
        // is in.
        let form = self.form_around(context);

        // The parser adds a new `<html>` to the document as the fragment's
        // root, which is taken out again below.
        let before = self.node(self.root()).children().to_vec();
        let sink = Sink::with_document(std::mem::take(self), true);
        let options = ParseOpts {
            tree_builder: TreeBuilderOpts {
                scripting_enabled: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let parser = parse_fragment_for_element(sink, options, context, true, form);
        *self = parser.one(html);

        let fragment = self.add(NodeData::Fragment);
        let root = self.root();
        let added = self
            .node(root)
            .children()
            .iter()
            .copied()
            .find(|child| !before.contains(child));
        if let Some(html) = added {
            for child in std::mem::take(&mut self.nodes[html.0].children) {
                self.nodes[child.0].parent = Some(fragment);
                self.nodes[fragment.0].children.push(child);
            }
            self.detach(html);
        }
        fragment
    }

    /// Replaces what is inside element `id` with `html`, parsed inside it
    /// as [`Document::parse_fragment`] parses: its `innerHTML` setter.
    /// For a `<template>`, its contents are replaced.
    /// See <https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#dom-element-innerhtml>
    pub fn set_inner_html(&mut self, id: NodeId, html: &str) {
        let fragment = self.parse_fragment(id, html);
        let target = match self.node(id).as_element() {
            Some(element) if element.is_html() && element.name() == "template" => {
                element.template_contents.unwrap_or(id)
            }
            _ => id,
        };
        for child in std::mem::take(&mut self.nodes[target.0].children) {
            self.nodes[child.0].parent = None;
        }
        for child in std::mem::take(&mut self.nodes[fragment.0].children) {
            self.nodes[child.0].parent = Some(target);
            self.nodes[target.0].children.push(child);
        }
    }

    /// The `<form>` that is `id` or the nearest one around it.
    fn form_around(&self, id: NodeId) -> Option<NodeId> {
        let mut current = Some(id);
        while let Some(node) = current {
            if let Some(element) = self.node(node).as_element()
                && element.is_html()
                && element.name() == "form"
            {
                return Some(node);
            }
            current = self.node(node).parent();
        }
        None
    }

    /// What is inside node `id`, written as HTML: its `innerHTML`. For a
    /// `<template>`, that is its contents.
    /// See <https://html.spec.whatwg.org/multipage/parsing.html#serialising-html-fragments>
    pub fn inner_html(&self, id: NodeId) -> String {
        let mut html = String::new();
        for &child in self.serialized_children(id).iter().rev() {
            self.serialize(child, &mut html);
        }
        html
    }

    /// Node `id` and what is inside it, written as HTML: its `outerHTML`.
    /// See <https://html.spec.whatwg.org/multipage/dynamic-markup-insertion.html#dom-element-outerhtml>
    pub fn outer_html(&self, id: NodeId) -> String {
        let mut html = String::new();
        self.serialize(id, &mut html);
        html
    }

    /// The children of `id` that its HTML holds, last first: for a
    /// `<template>`, those of its contents.
    fn serialized_children(&self, id: NodeId) -> Vec<NodeId> {
        let node = self.node(id);
        let id = match node.as_element() {
            Some(element) if element.is_html() && element.name() == "template" => {
                element.template_contents.unwrap_or(id)
            }
            _ => id,
        };
        self.node(id).children().iter().rev().copied().collect()
    }

    /// Writes node `id` and what is inside it to `html`.
    fn serialize(&self, id: NodeId, html: &mut String) {
        /// What is left to write: a node, or an element's end tag.
        enum Step {
            Node(NodeId),
            End(NodeId),
        }
        // A stack rather than recursion, so that a deeply nested page
        // can't use up the thread's stack.
        let mut steps = vec![Step::Node(id)];
        while let Some(step) = steps.pop() {
            let id = match step {
                Step::End(id) => {
                    html.push_str("</");
                    html.push_str(self.node(id).as_element().map_or("", |e| e.name()));
                    html.push('>');
                    continue;
                }
                Step::Node(id) => id,
            };
            match &self.node(id).data {
                NodeData::Element(element) => {
                    html.push('<');
                    html.push_str(element.name());
                    for attribute in element.attributes() {
                        html.push(' ');
                        html.push_str(&attribute.name);
                        html.push_str("=\"");
                        escape(&attribute.value, true, html);
                        html.push('"');
                    }
                    html.push('>');
                    if element.is_html() && is_void(element.name()) {
                        continue;
                    }
                    steps.push(Step::End(id));
                    steps.extend(self.serialized_children(id).into_iter().map(Step::Node));
                }
                NodeData::Text(text) => {
                    let raw = self
                        .node(id)
                        .parent()
                        .and_then(|parent| self.node(parent).as_element())
                        .is_some_and(|parent| parent.is_html() && is_raw_text(parent.name()));
                    if raw {
                        html.push_str(text);
                    } else {
                        escape(text, false, html);
                    }
                }
                NodeData::Comment(text) => {
                    html.push_str("<!--");
                    html.push_str(text);
                    html.push_str("-->");
                }
                NodeData::Doctype { name } => {
                    html.push_str("<!DOCTYPE ");
                    html.push_str(name);
                    html.push('>');
                }
                NodeData::Document | NodeData::Fragment | NodeData::ShadowRoot(_) => {
                    steps.extend(self.serialized_children(id).into_iter().map(Step::Node));
                }
            }
        }
    }
}

/// Whether HTML element `name` never has contents, so has no end tag.
/// See <https://html.spec.whatwg.org/multipage/syntax.html#void-elements>
fn is_void(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "basefont"
            | "bgsound"
            | "br"
            | "col"
            | "embed"
            | "frame"
            | "hr"
            | "img"
            | "input"
            | "keygen"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

/// Whether the text in HTML element `name` is written as it is, not
/// escaped. `noscript` is among them, as for a page whose scripts run.
fn is_raw_text(name: &str) -> bool {
    matches!(
        name,
        "style" | "script" | "xmp" | "iframe" | "noembed" | "noframes" | "plaintext" | "noscript"
    )
}

/// Writes `text` to `html` with the characters HTML gives meaning to
/// escaped, and in an attribute value (`attribute`), quotes too.
/// See <https://html.spec.whatwg.org/multipage/parsing.html#escapingString>
fn escape(text: &str, attribute: bool, html: &mut String) {
    for c in text.chars() {
        match c {
            '&' => html.push_str("&amp;"),
            '\u{a0}' => html.push_str("&nbsp;"),
            '<' => html.push_str("&lt;"),
            '>' => html.push_str("&gt;"),
            '"' if attribute => html.push_str("&quot;"),
            c => html.push(c),
        }
    }
}
