//! Changing a document after it is parsed, as scripts do: making nodes,
//! moving them about, and setting attributes and text.
//!
//! Nodes are never deleted from the arena: a node taken out of the tree is
//! only detached (it has no parent), so a [`NodeId`] a script holds stays
//! valid, and the node can be put back.
//! See <https://dom.spec.whatwg.org/#mutation-algorithms>

use html5ever::{LocalName, Namespace, Prefix, QualName, ns};

use crate::{ControlState, Document, Element, Node, NodeData, NodeId, is_custom_element_name};

impl Default for Document {
    /// An empty document: only the root node.
    fn default() -> Document {
        Document {
            nodes: vec![Node {
                parent: None,
                children: Vec::new(),
                data: NodeData::Document,
            }],
            quirks_mode: false,
        }
    }
}

/// Why a node could not be put where it was asked to go.
/// See <https://dom.spec.whatwg.org/#concept-node-ensure-pre-insertion-validity>
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertError {
    /// The new parent can't have children (it is text, say), or the node
    /// can't be a child (it is the document), or it would end up inside
    /// itself.
    Hierarchy,
    /// The node to insert before is not a child of the parent.
    NotFound,
}

impl Document {
    /// The node at `index` (see [`NodeId::index`]), if there is one.
    pub fn node_id(&self, index: usize) -> Option<NodeId> {
        (index < self.nodes.len()).then_some(NodeId(index))
    }

    /// Adds a new node, not yet in the tree.
    pub(crate) fn add(&mut self, data: NodeData) -> NodeId {
        self.nodes.push(Node {
            parent: None,
            children: Vec::new(),
            data,
        });
        NodeId(self.nodes.len() - 1)
    }

    /// Makes a new HTML element called `name` (in lower case, as HTML names
    /// are), not yet in the tree. A `<template>` gets an empty fragment for
    /// its contents, as the parser gives it.
    pub fn create_element(&mut self, name: &str) -> NodeId {
        let name = name.to_ascii_lowercase();
        let template_contents = (name == "template").then(|| self.add(NodeData::Fragment));
        self.add(NodeData::Element(Element {
            qual_name: QualName::new(None, ns!(html), LocalName::from(name)),
            attributes: Vec::new(),
            template_contents,
            shadow_root: None,
            mathml_annotation_xml_integration_point: false,
            state: ControlState::default(),
            script: crate::ScriptFlags::default(),
            custom_defined: false,
        }))
    }

    /// Makes a new element in `namespace` (such as SVG's,
    /// `http://www.w3.org/2000/svg`), not yet in the tree, as
    /// `createElementNS` does: its name is kept as given, and a prefix
    /// (`svg:rect`) is kept apart from it.
    /// See <https://dom.spec.whatwg.org/#dom-document-createelementns>
    pub fn create_element_ns(&mut self, namespace: &str, qualified_name: &str) -> NodeId {
        let (prefix, local) = match qualified_name.split_once(':') {
            Some((prefix, local)) => (Some(Prefix::from(prefix)), local),
            None => (None, qualified_name),
        };
        self.add(NodeData::Element(Element {
            qual_name: QualName::new(prefix, Namespace::from(namespace), LocalName::from(local)),
            attributes: Vec::new(),
            template_contents: None,
            shadow_root: None,
            mathml_annotation_xml_integration_point: false,
            state: ControlState::default(),
            script: crate::ScriptFlags::default(),
            custom_defined: false,
        }))
    }

    /// Whether `id` is a `<script>` the parser made, which it runs itself,
    /// so it isn't run when it is put into the document.
    pub fn is_parser_inserted(&self, id: NodeId) -> bool {
        self.node(id)
            .as_element()
            .is_some_and(|element| element.script.parser_inserted)
    }

    /// Whether `id` is a `<script>` already taken up to run, which never
    /// runs again.
    /// See <https://html.spec.whatwg.org/multipage/scripting.html#already-started>
    pub fn is_script_started(&self, id: NodeId) -> bool {
        self.node(id)
            .as_element()
            .is_some_and(|element| element.script.already_started)
    }

    /// Notes that `id`, a `<script>`, has been taken up to run.
    pub fn mark_script_started(&mut self, id: NodeId) {
        if let NodeData::Element(element) = &mut self.nodes[id.0].data {
            element.script.already_started = true;
        }
    }

    /// Makes a new HTML document, as `document.implementation
    /// .createHTMLDocument(title)` does: a doctype, and `<html>` with a
    /// `<head>` (holding a `<title>` if `title` is given) and an empty
    /// `<body>`. Returns its document node.
    ///
    /// It is kept in this document's arena, outside the tree: nothing in
    /// it is shown, and scripts in it don't run, as with a document of its
    /// own, and its nodes can be moved into the page.
    /// See <https://dom.spec.whatwg.org/#dom-domimplementation-createhtmldocument>
    pub fn create_html_document(&mut self, title: Option<&str>) -> NodeId {
        let document = self.add(NodeData::Document);
        let doctype = self.add(NodeData::Doctype {
            name: "html".to_string(),
        });
        let html = self.create_element("html");
        let head = self.create_element("head");
        let body = self.create_element("body");
        for (parent, child) in [(document, doctype), (document, html), (html, head)] {
            self.place(parent, child, None);
        }
        if let Some(title) = title {
            let element = self.create_element("title");
            let text = self.create_text(title);
            self.place(head, element, None);
            self.place(element, text, None);
        }
        self.place(html, body, None);
        document
    }

    /// Makes a new, empty document fragment: a node outside the tree to
    /// gather nodes in, which [`Document::insert_before`] then inserts all
    /// at once.
    pub fn create_fragment(&mut self) -> NodeId {
        self.add(NodeData::Fragment)
    }

    /// Makes a copy of node `id`, outside the tree, and, if `deep`, of
    /// everything in it: its `cloneNode`. An element's copy has its
    /// attributes and form state (what was typed, what is checked); a
    /// script's copy runs only if the original hasn't. A `<template>`'s
    /// copy gets its contents copied too, if `deep`.
    /// See <https://dom.spec.whatwg.org/#concept-node-clone>
    pub fn clone_node(&mut self, id: NodeId, deep: bool) -> NodeId {
        let copy = self.clone_one(id, deep);
        if deep {
            // Pairs of a node whose children are to be copied, and its copy.
            let mut stack = vec![(id, copy)];
            while let Some((original, copy)) = stack.pop() {
                for child in self.nodes[original.0].children.clone() {
                    let child_copy = self.clone_one(child, true);
                    self.nodes[child_copy.0].parent = Some(copy);
                    self.nodes[copy.0].children.push(child_copy);
                    stack.push((child, child_copy));
                }
            }
        }
        copy
    }

    /// A copy of node `id` alone, without its children: a template's
    /// contents are copied with it if `deep`.
    fn clone_one(&mut self, id: NodeId, deep: bool) -> NodeId {
        let mut data = self.nodes[id.0].data.clone();
        let mut contents = None;
        let mut shadow = None;
        if let NodeData::Element(element) = &mut data {
            shadow = element.shadow_root.take();
            element.script.parser_inserted = false;
            // A copy is a new element, which scripts make a custom one
            // themselves.
            element.custom_defined = false;
            contents = element.template_contents;
            element.template_contents = None;
        }
        let copy = self.add(data);
        // A clonable shadow root is copied with its host, contents and all.
        // See https://dom.spec.whatwg.org/#concept-node-clone
        if let Some(shadow) =
            shadow.and_then(|root| self.shadow(root).map(|data| (root, data.clone())))
            && shadow.1.clonable
        {
            let (root, data) = shadow;
            let init = crate::ShadowRootInit {
                mode: data.mode,
                delegates_focus: data.delegates_focus,
                clonable: true,
                serializable: data.serializable,
            };
            let new_root = self.add_shadow_root(copy, init, data.declarative);
            for child in self.nodes[root.0].children.clone() {
                let child_copy = self.clone_node(child, true);
                self.place(new_root, child_copy, None);
            }
        }
        if let Some(contents) = contents {
            let new_contents = if deep {
                self.clone_node(contents, true)
            } else {
                self.add(NodeData::Fragment)
            };
            if let NodeData::Element(element) = &mut self.nodes[copy.0].data {
                element.template_contents = Some(new_contents);
            }
        }
        copy
    }

    /// Marks element `id` as a custom element a script has defined, so it
    /// matches `:defined`.
    pub fn set_custom_defined(&mut self, id: NodeId) {
        if let NodeData::Element(element) = &mut self.nodes[id.0].data {
            element.custom_defined = true;
        }
    }

    /// The elements in `id`'s subtree (`id` itself included), and in the
    /// shadow trees in it, in shadow-including tree order, whose names are
    /// custom element names.
    /// See <https://dom.spec.whatwg.org/#concept-shadow-including-tree-order>
    pub fn custom_elements_within(&self, id: NodeId) -> Vec<NodeId> {
        let mut found = Vec::new();
        let mut stack = vec![id];
        while let Some(next) = stack.pop() {
            let node = &self.nodes[next.0];
            if node
                .as_element()
                .is_some_and(|element| element.is_html() && is_custom_element_name(element.name()))
            {
                found.push(next);
            }
            stack.extend(node.children.iter().rev());
            // A shadow tree comes before the host's children.
            if let Some(root) = node.as_element().and_then(|element| element.shadow_root) {
                stack.push(root);
            }
        }
        found
    }

    /// The elements made since the document had `start` nodes, in the
    /// order they were made, whose names are custom element names: those
    /// the parser has added since scripts last looked.
    pub fn custom_elements_from(&self, start: usize) -> Vec<NodeId> {
        (start..self.nodes.len())
            .filter(|&index| {
                self.nodes[index].as_element().is_some_and(|element| {
                    element.is_html() && is_custom_element_name(element.name())
                })
            })
            .map(NodeId)
            .collect()
    }

    /// Makes a new comment, not yet in the tree.
    pub fn create_comment(&mut self, text: &str) -> NodeId {
        self.add(NodeData::Comment(text.to_string()))
    }

    /// Makes a new text node, not yet in the tree.
    pub fn create_text(&mut self, text: &str) -> NodeId {
        self.add(NodeData::Text(text.to_string()))
    }

    /// Puts `child` into `parent`'s children, before `before` (or last, if
    /// `before` is `None`), first taking it from where it was.
    pub fn insert_before(
        &mut self,
        parent: NodeId,
        child: NodeId,
        before: Option<NodeId>,
    ) -> Result<(), InsertError> {
        let can_have_children = matches!(
            self.node(parent).data,
            NodeData::Document
                | NodeData::Fragment
                | NodeData::ShadowRoot(_)
                | NodeData::Element(_)
        );
        let can_be_a_child = !matches!(
            self.node(child).data,
            NodeData::Document | NodeData::ShadowRoot(_)
        );
        // A host can't go into its own shadow tree either.
        if !can_have_children || !can_be_a_child || self.is_host_including_ancestor(child, parent) {
            return Err(InsertError::Hierarchy);
        }
        if before.is_some_and(|before| self.node(before).parent != Some(parent)) {
            return Err(InsertError::NotFound);
        }
        // Inserting a fragment inserts what is in it, which leaves it empty.
        // See https://dom.spec.whatwg.org/#concept-node-insert
        if matches!(self.node(child).data, NodeData::Fragment) {
            for moving in std::mem::take(&mut self.nodes[child.0].children) {
                self.nodes[moving.0].parent = None;
                self.place(parent, moving, before);
            }
            return Ok(());
        }
        // Inserting a node before itself leaves it where it is.
        if before == Some(child) {
            return Ok(());
        }
        self.detach(child);
        self.place(parent, child, before);
        Ok(())
    }

    /// Puts `child`, which has no parent, into `parent`'s children before
    /// `before` (or last).
    fn place(&mut self, parent: NodeId, child: NodeId, before: Option<NodeId>) {
        let children = &mut self.nodes[parent.0].children;
        let at = before
            .and_then(|before| children.iter().position(|&id| id == before))
            .unwrap_or(children.len());
        children.insert(at, child);
        self.nodes[child.0].parent = Some(parent);
    }

    /// Takes a node out of the tree, with everything in it. It can be put
    /// back with [`Document::insert_before`].
    pub fn detach(&mut self, id: NodeId) {
        if let Some(parent) = self.nodes[id.0].parent.take() {
            self.nodes[parent.0].children.retain(|&child| child != id);
        }
    }

    /// Whether `ancestor` is `node` or contains it.
    pub fn is_inclusive_ancestor(&self, ancestor: NodeId, node: NodeId) -> bool {
        let mut current = Some(node);
        while let Some(id) = current {
            if id == ancestor {
                return true;
            }
            current = self.node(id).parent;
        }
        false
    }

    /// Sets an attribute of element `id` (nothing, if it isn't one). An
    /// HTML element's attribute names are made lower case.
    pub fn set_attribute(&mut self, id: NodeId, name: &str, value: &str) {
        let Some(element) = self.element_mut(id) else {
            return;
        };
        let name = if element.is_html() {
            name.to_ascii_lowercase()
        } else {
            name.to_string()
        };
        match element
            .attributes
            .iter_mut()
            .find(|attribute| attribute.name == name)
        {
            Some(attribute) => attribute.value = value.to_string(),
            None => element.attributes.push(crate::Attribute {
                name,
                value: value.to_string(),
            }),
        }
    }

    /// Removes an attribute of element `id`, if it has it.
    pub fn remove_attribute(&mut self, id: NodeId, name: &str) {
        let Some(element) = self.element_mut(id) else {
            return;
        };
        let name = if element.is_html() {
            name.to_ascii_lowercase()
        } else {
            name.to_string()
        };
        element
            .attributes
            .retain(|attribute| attribute.name != name);
    }

    /// The text of node `id` and everything in it, in order: its
    /// `textContent`. Empty for the document itself and doctypes.
    /// See <https://dom.spec.whatwg.org/#dom-node-textcontent>
    pub fn text_content(&self, id: NodeId) -> String {
        match &self.node(id).data {
            NodeData::Text(text) | NodeData::Comment(text) => text.clone(),
            NodeData::Document | NodeData::Doctype { .. } => String::new(),
            NodeData::Element(_) | NodeData::Fragment | NodeData::ShadowRoot(_) => {
                let mut text = String::new();
                let mut stack: Vec<NodeId> = self.node(id).children.iter().rev().copied().collect();
                while let Some(node) = stack.pop() {
                    let node = self.node(node);
                    if let NodeData::Text(more) = &node.data {
                        text.push_str(more);
                    }
                    stack.extend(node.children.iter().rev());
                }
                text
            }
        }
    }

    /// Sets node `id`'s `textContent`: a text node's or comment's text, or,
    /// for an element, replaces everything in it with the text (or nothing,
    /// if the text is empty).
    pub fn set_text_content(&mut self, id: NodeId, text: &str) {
        match &mut self.nodes[id.0].data {
            NodeData::Text(old) | NodeData::Comment(old) => *old = text.to_string(),
            NodeData::Document | NodeData::Doctype { .. } => {}
            NodeData::Element(_) | NodeData::Fragment | NodeData::ShadowRoot(_) => {
                for child in std::mem::take(&mut self.nodes[id.0].children) {
                    self.nodes[child.0].parent = None;
                }
                if !text.is_empty() {
                    let text = self.create_text(text);
                    self.nodes[text.0].parent = Some(id);
                    self.nodes[id.0].children.push(text);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The document's `<body>`.
    fn body(document: &Document) -> NodeId {
        let mut stack = vec![document.root()];
        while let Some(id) = stack.pop() {
            if document
                .node(id)
                .as_element()
                .is_some_and(|element| element.name() == "body")
            {
                return id;
            }
            stack.extend(document.node(id).children());
        }
        panic!("no body");
    }

    /// The body's contents, as HTML-ish text.
    fn contents(document: &Document) -> String {
        let body = body(document);
        document
            .node(body)
            .children()
            .iter()
            .map(|&id| outline(document, id))
            .collect()
    }

    fn outline(document: &Document, id: NodeId) -> String {
        let node = document.node(id);
        match node.data() {
            NodeData::Text(text) => text.clone(),
            NodeData::Element(element) => {
                let attributes: String = element
                    .attributes()
                    .iter()
                    .map(|attribute| format!(" {}={}", attribute.name, attribute.value))
                    .collect();
                let inner: String = node
                    .children()
                    .iter()
                    .map(|&child| outline(document, child))
                    .collect();
                format!(
                    "<{}{attributes}>{inner}</{}>",
                    element.name(),
                    element.name()
                )
            }
            _ => String::new(),
        }
    }

    #[test]
    fn new_nodes_go_where_they_are_put() {
        let mut document = Document::parse("<p>one</p>");
        let body = body(&document);
        let first = document.node(body).children()[0];
        let item = document.create_element("LI");
        let text = document.create_text("two");
        assert_eq!(document.insert_before(item, text, None), Ok(()));
        assert_eq!(document.insert_before(body, item, None), Ok(()));
        assert_eq!(contents(&document), "<p>one</p><li>two</li>");
        // Moved, not copied.
        assert_eq!(document.insert_before(body, item, Some(first)), Ok(()));
        assert_eq!(contents(&document), "<li>two</li><p>one</p>");
        document.detach(item);
        assert_eq!(contents(&document), "<p>one</p>");
        assert_eq!(document.node(item).parent(), None);
        assert_eq!(document.text_content(item), "two");
    }

    #[test]
    fn inserting_a_fragment_inserts_what_is_in_it() {
        let mut document = Document::parse("<p>last</p>");
        let body = body(&document);
        let last = document.node(body).children()[0];
        let fragment = document.create_fragment();
        for name in ["h1", "h2"] {
            let element = document.create_element(name);
            document
                .insert_before(fragment, element, None)
                .expect("into the fragment");
        }
        document
            .insert_before(body, fragment, Some(last))
            .expect("into the body");
        assert_eq!(contents(&document), "<h1></h1><h2></h2><p>last</p>");
        assert!(document.node(fragment).children().is_empty());
        assert_eq!(document.node(fragment).parent(), None);
        // A fragment can't go inside what is in it.
        let inner = document.create_element("div");
        document
            .insert_before(fragment, inner, None)
            .expect("into the fragment");
        assert_eq!(
            document.insert_before(inner, fragment, None),
            Err(InsertError::Hierarchy)
        );
    }

    #[test]
    fn nodes_are_cloned_with_or_without_what_is_in_them() {
        let mut document = Document::parse(
            "<div class=a><p>one</p><input type=checkbox></div><template><b>t</b></template>",
        );
        let body = body(&document);
        let div = document.node(body).children()[0];
        let input = document.node(div).children()[1];
        document.set_checked(input, true);

        let shallow = document.clone_node(div, false);
        assert_eq!(document.node(shallow).parent(), None);
        assert_eq!(outline(&document, shallow), "<div class=a></div>");

        let deep = document.clone_node(div, true);
        assert_eq!(
            outline(&document, deep),
            "<div class=a><p>one</p><input type=checkbox></input></div>"
        );
        // A copy, not the same nodes: and what was checked stays checked.
        let input_copy = document.node(deep).children()[1];
        assert_ne!(input_copy, input);
        assert!(document.checked(input_copy));

        let template = document.node(body).children()[1];
        let template_copy = document.clone_node(template, true);
        assert_eq!(
            document.inner_html(template_copy),
            document.inner_html(template)
        );
    }

    #[test]
    fn a_new_document_is_made_outside_the_tree() {
        let mut document = Document::parse("<p>page</p>");
        let before = document.inner_html(document.root());
        let other = document.create_html_document(Some("T"));
        assert_eq!(
            document.inner_html(other),
            "<!DOCTYPE html><html><head><title>T</title></head><body></body></html>"
        );
        assert_eq!(document.node(other).parent(), None);
        assert_eq!(document.inner_html(document.root()), before);
        let untitled = document.create_html_document(None);
        assert_eq!(
            document.inner_html(untitled),
            "<!DOCTYPE html><html><head></head><body></body></html>"
        );
    }

    #[test]
    fn elements_can_be_made_in_other_namespaces() {
        let mut document = Document::default();
        let svg = document.create_element_ns("http://www.w3.org/2000/svg", "svg:linearGradient");
        let element = document.node(svg).as_element().expect("an element");
        assert_eq!(element.name(), "linearGradient");
        assert!(!element.is_html());
        let div = document.create_element_ns("http://www.w3.org/1999/xhtml", "div");
        let element = document.node(div).as_element().expect("an element");
        assert_eq!(element.name(), "div");
        assert!(element.is_html());
    }

    #[test]
    fn a_node_cannot_go_inside_itself_or_text() {
        let mut document = Document::parse("<div><p>text</p></div>");
        let body = body(&document);
        let div = document.node(body).children()[0];
        let p = document.node(div).children()[0];
        let text = document.node(p).children()[0];
        assert_eq!(
            document.insert_before(p, div, None),
            Err(InsertError::Hierarchy)
        );
        assert_eq!(
            document.insert_before(div, div, None),
            Err(InsertError::Hierarchy)
        );
        assert_eq!(
            document.insert_before(text, div, None),
            Err(InsertError::Hierarchy)
        );
        let root = document.root();
        assert_eq!(
            document.insert_before(div, root, None),
            Err(InsertError::Hierarchy)
        );
        // `before` must be a child of the parent.
        let other = document.create_element("span");
        assert_eq!(
            document.insert_before(body, other, Some(p)),
            Err(InsertError::NotFound)
        );
        assert_eq!(contents(&document), "<div><p>text</p></div>");
    }

    #[test]
    fn attributes_are_set_and_removed() {
        let mut document = Document::parse("<p class=a>x</p>");
        let p = document.node(body(&document)).children()[0];
        document.set_attribute(p, "CLASS", "b");
        document.set_attribute(p, "id", "main");
        assert_eq!(contents(&document), "<p class=b id=main>x</p>");
        document.remove_attribute(p, "class");
        document.remove_attribute(p, "missing");
        assert_eq!(contents(&document), "<p id=main>x</p>");
        // Text has no attributes.
        let text = document.node(p).children()[0];
        document.set_attribute(text, "id", "no");
        assert_eq!(contents(&document), "<p id=main>x</p>");
    }

    #[test]
    fn text_content_is_read_and_replaced() {
        let mut document = Document::parse("<div>a<b>b</b><!--c-->d</div>");
        let div = document.node(body(&document)).children()[0];
        assert_eq!(document.text_content(div), "abd");
        document.set_text_content(div, "new");
        assert_eq!(contents(&document), "<div>new</div>");
        document.set_text_content(div, "");
        assert_eq!(contents(&document), "<div></div>");
        let root = document.root();
        assert_eq!(document.text_content(root), "");
    }

    #[test]
    fn ids_are_known_by_index() {
        let document = Document::default();
        assert_eq!(document.node_id(0), Some(document.root()));
        assert_eq!(document.node_id(1), None);
    }
}
