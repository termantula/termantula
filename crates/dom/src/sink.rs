//! The glue between `html5ever` and our tree.
//!
//! `html5ever` does the hard part of parsing: it reads the HTML, repairs it
//! and decides where every node goes. It does not build a tree itself.
//! Instead it calls methods on a "tree sink" ("create an element", "append
//! this to that"), and [`Sink`] carries them out on our arena.

use std::borrow::Cow;
use std::cell::{Ref, RefCell, RefMut};

use html5ever::interface::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::tendril::StrTendril;
use html5ever::{QualName, local_name, ns};

use crate::{Attribute, Document, Element, Node, NodeData, NodeId, ShadowRootInit, ShadowRootMode};

/// Builds a [`Document`] from the parser's instructions.
pub(crate) struct Sink {
    /// The document built so far.
    ///
    /// `TreeSink` methods take `&self`, not `&mut self`, so we cannot change
    /// `document` directly. `RefCell` allows changes through a shared
    /// reference by checking the borrowing rules while the program runs
    /// instead of at compile time.
    pub(crate) document: RefCell<Document>,
    /// Returned by `elem_name` if it is ever asked about a node that is not
    /// an element, so that a parser bug cannot crash the browser. It is in a
    /// `RefCell` only so that it can be lent out the same way as a real name.
    fallback_name: RefCell<QualName>,
    /// Whether it builds a fragment (for `innerHTML`) rather than a page:
    /// then the scripts it makes never run.
    fragment: bool,
}

impl Sink {
    /// Creates a sink holding just the root `#document` node.
    pub(crate) fn new() -> Sink {
        Sink::with_document(Document::default(), false)
    }

    /// Creates a sink that adds to `document`, for a fragment (see
    /// [`Sink::fragment`]) or not.
    pub(crate) fn with_document(document: Document, fragment: bool) -> Sink {
        Sink {
            document: RefCell::new(document),
            fallback_name: RefCell::new(QualName::new(None, ns!(), local_name!(""))),
            fragment,
        }
    }

    /// The nodes built so far, to read.
    fn nodes(&self) -> Ref<'_, Vec<Node>> {
        Ref::map(self.document.borrow(), |document| &document.nodes)
    }

    /// The nodes built so far, to change.
    fn nodes_mut(&self) -> RefMut<'_, Vec<Node>> {
        RefMut::map(self.document.borrow_mut(), |document| &mut document.nodes)
    }

    /// Adds a new node, not yet attached to the tree, and returns its id.
    fn new_node(&self, data: NodeData) -> NodeId {
        let mut nodes = self.nodes_mut();
        nodes.push(Node {
            parent: None,
            children: Vec::new(),
            data,
        });
        NodeId(nodes.len() - 1)
    }

    /// Removes `child` from its parent's list of children, if it has a parent.
    fn detach(&self, child: NodeId) {
        let mut nodes = self.nodes_mut();
        if let Some(parent) = nodes[child.0].parent.take() {
            nodes[parent.0].children.retain(|&id| id != child);
        }
    }

    /// Makes `child` a child of `parent`, at position `index` among its
    /// children (or last, if `index` is `None`).
    fn attach(&self, parent: NodeId, child: NodeId, index: Option<usize>) {
        self.detach(child);
        let mut nodes = self.nodes_mut();
        nodes[child.0].parent = Some(parent);
        let children = &mut nodes[parent.0].children;
        match index {
            Some(index) => children.insert(index, child),
            None => children.push(child),
        }
    }

    /// If `id` is a text node, adds `text` to the end of it and returns
    /// `true`. Used to merge adjacent text into one node.
    fn append_to_text(&self, id: Option<NodeId>, text: &str) -> bool {
        let Some(id) = id else {
            return false;
        };
        match &mut self.nodes_mut()[id.0].data {
            NodeData::Text(existing) => {
                existing.push_str(text);
                true
            }
            _ => false,
        }
    }
}

impl TreeSink for Sink {
    // A handle is how the parser refers to a node. Ours is just the index.
    type Handle = NodeId;
    type Output = Document;
    type ElemName<'a> = Ref<'a, QualName>;

    fn finish(self) -> Document {
        self.document.into_inner()
    }

    fn parse_error(&self, _message: Cow<'static, str>) {
        // Broken HTML is normal on the web, and the parser has already
        // repaired it. Nothing to do. (Later we may log these.)
    }

    fn get_document(&self) -> NodeId {
        NodeId(0)
    }

    fn elem_name<'a>(&'a self, target: &'a NodeId) -> Ref<'a, QualName> {
        // `Ref::filter_map` borrows the node list and tries to narrow the
        // borrow down to the element's name. If the node is not an element,
        // it gives the borrow back and we lend out the fallback name instead.
        Ref::filter_map(self.nodes(), |nodes| match &nodes[target.0].data {
            NodeData::Element(element) => Some(&element.qual_name),
            _ => None,
        })
        .unwrap_or_else(|_| self.fallback_name.borrow())
    }

    fn create_element(
        &self,
        name: QualName,
        attrs: Vec<html5ever::Attribute>,
        flags: ElementFlags,
    ) -> NodeId {
        // A <template> gets a separate fragment that holds its contents.
        // See https://html.spec.whatwg.org/multipage/scripting.html#template-contents
        let template_contents = flags.template.then(|| self.new_node(NodeData::Fragment));
        // Worked out before `name` is moved into the element below.
        let is_script = name.local == local_name!("script");

        let attributes = attrs
            .into_iter()
            .map(|attribute| Attribute {
                name: attribute.name.local.to_string(),
                value: attribute.value.to_string(),
            })
            .collect();

        self.new_node(NodeData::Element(Element {
            qual_name: name,
            attributes,
            template_contents,
            shadow_root: None,
            mathml_annotation_xml_integration_point: flags.mathml_annotation_xml_integration_point,
            state: Default::default(),
            // A script in a fragment is marked as started, so it never
            // runs: scripts in `innerHTML` don't.
            // See https://html.spec.whatwg.org/multipage/parsing.html#create-an-element-for-the-token
            script: crate::ScriptFlags {
                parser_inserted: is_script,
                already_started: is_script && self.fragment,
            },
            custom_defined: false,
        }))
    }

    fn create_comment(&self, text: StrTendril) -> NodeId {
        self.new_node(NodeData::Comment(text.to_string()))
    }

    fn create_pi(&self, _target: StrTendril, data: StrTendril) -> NodeId {
        // Processing instructions (`<?xml ...?>`) only exist in XML. The
        // HTML parser never asks for one, but if it does, keep it as a comment.
        self.new_node(NodeData::Comment(data.to_string()))
    }

    fn append(&self, parent: &NodeId, child: NodeOrText<NodeId>) {
        match child {
            NodeOrText::AppendNode(node) => self.attach(*parent, node, None),
            NodeOrText::AppendText(text) => {
                let last_child = self.nodes()[parent.0].children.last().copied();
                if !self.append_to_text(last_child, &text) {
                    let node = self.new_node(NodeData::Text(text.to_string()));
                    self.attach(*parent, node, None);
                }
            }
        }
    }

    fn append_before_sibling(&self, sibling: &NodeId, new_node: NodeOrText<NodeId>) {
        let Some(parent) = self.nodes()[sibling.0].parent else {
            return;
        };

        let node = match new_node {
            NodeOrText::AppendNode(node) => node,
            NodeOrText::AppendText(text) => {
                // Merge with the text just before `sibling`, if there is any.
                let previous = {
                    let nodes = self.nodes();
                    let children = &nodes[parent.0].children;
                    let position = children.iter().position(|id| id == sibling);
                    position.and_then(|i| i.checked_sub(1)).map(|i| children[i])
                };
                if self.append_to_text(previous, &text) {
                    return;
                }
                self.new_node(NodeData::Text(text.to_string()))
            }
        };

        // Detach first: the node may be moving from elsewhere in the tree,
        // and removing it could shift `sibling`'s position.
        self.detach(node);
        let index = self.nodes()[parent.0]
            .children
            .iter()
            .position(|id| id == sibling);
        self.attach(parent, node, index);
    }

    fn append_based_on_parent_node(
        &self,
        element: &NodeId,
        prev_element: &NodeId,
        child: NodeOrText<NodeId>,
    ) {
        let has_parent = self.nodes()[element.0].parent.is_some();
        if has_parent {
            self.append_before_sibling(element, child);
        } else {
            self.append(prev_element, child);
        }
    }

    fn append_doctype_to_document(
        &self,
        name: StrTendril,
        _public_id: StrTendril,
        _system_id: StrTendril,
    ) {
        let doctype = self.new_node(NodeData::Doctype {
            name: name.to_string(),
        });
        self.attach(NodeId(0), doctype, None);
    }

    fn get_template_contents(&self, target: &NodeId) -> NodeId {
        match &self.nodes()[target.0].data {
            NodeData::Element(Element {
                template_contents: Some(contents),
                ..
            }) => *contents,
            // The parser promises only to ask about templates, which always
            // have contents. If that is ever broken, use the element itself
            // rather than crash.
            _ => *target,
        }
    }

    fn same_node(&self, x: &NodeId, y: &NodeId) -> bool {
        x == y
    }

    fn set_quirks_mode(&self, mode: QuirksMode) {
        // A fragment (for `innerHTML`) is parsed in the document's mode,
        // which it doesn't change.
        if !self.fragment {
            self.document.borrow_mut().quirks_mode = mode == QuirksMode::Quirks;
        }
    }

    fn add_attrs_if_missing(&self, target: &NodeId, attrs: Vec<html5ever::Attribute>) {
        let mut nodes = self.nodes_mut();
        if let NodeData::Element(element) = &mut nodes[target.0].data {
            for attribute in attrs {
                let name = attribute.name.local.to_string();
                if element.attribute(&name).is_none() {
                    element.attributes.push(Attribute {
                        name,
                        value: attribute.value.to_string(),
                    });
                }
            }
        }
    }

    fn remove_from_parent(&self, target: &NodeId) {
        self.detach(*target);
    }

    fn reparent_children(&self, node: &NodeId, new_parent: &NodeId) {
        let mut nodes = self.nodes_mut();
        let children = std::mem::take(&mut nodes[node.0].children);
        for &child in &children {
            nodes[child.0].parent = Some(*new_parent);
        }
        nodes[new_parent.0].children.extend(children);
    }

    // Shadow roots in the markup (`<template shadowrootmode=open>`), but
    // not in fragments: `innerHTML` doesn't make them.
    fn allow_declarative_shadow_roots(&self, _intended_parent: &NodeId) -> bool {
        !self.fragment
    }

    // The template becomes the shadow root of the element it is in: what
    // the parser puts in the template goes into the shadow root.
    // See https://html.spec.whatwg.org/multipage/parsing.html#parsing-main-inhead
    fn attach_declarative_shadow(
        &self,
        location: &NodeId,
        template: &NodeId,
        attrs: &[html5ever::Attribute],
    ) -> bool {
        let attribute = |name: &str| {
            attrs
                .iter()
                .find(|attribute| &*attribute.name.local == name)
                .map(|attribute| attribute.value.to_ascii_lowercase())
        };
        let mode = match attribute("shadowrootmode").as_deref() {
            Some("open") => ShadowRootMode::Open,
            Some("closed") => ShadowRootMode::Closed,
            _ => return false,
        };
        let init = ShadowRootInit {
            mode,
            delegates_focus: attribute("shadowrootdelegatesfocus").is_some(),
            clonable: attribute("shadowrootclonable").is_some(),
            serializable: attribute("shadowrootserializable").is_some(),
        };
        let mut document = self.document.borrow_mut();
        if document.shadow_root(*location).is_some() {
            return false;
        }
        // The checks `attachShadow` makes, on an element that has no
        // shadow root yet.
        let Ok(root) = document.attach_shadow(*location, init) else {
            return false;
        };
        if let NodeData::ShadowRoot(shadow) = &mut document.nodes[root.0].data {
            shadow.declarative = true;
        }
        if let NodeData::Element(element) = &mut document.nodes[template.0].data {
            element.template_contents = Some(root);
        }
        true
    }

    fn is_mathml_annotation_xml_integration_point(&self, handle: &NodeId) -> bool {
        match &self.nodes()[handle.0].data {
            NodeData::Element(element) => element.mathml_annotation_xml_integration_point,
            _ => false,
        }
    }
}
