//! Changing a document after it is parsed, as scripts do: making nodes,
//! moving them about, and setting attributes and text.
//!
//! Nodes are never deleted from the arena: a node taken out of the tree is
//! only detached (it has no parent), so a [`NodeId`] a script holds stays
//! valid, and the node can be put back.
//! See https://dom.spec.whatwg.org/#mutation-algorithms

use html5ever::{LocalName, QualName, ns};

use crate::{ControlState, Document, Element, Node, NodeData, NodeId};

impl Default for Document {
    /// An empty document: only the root node.
    fn default() -> Document {
        Document {
            nodes: vec![Node {
                parent: None,
                children: Vec::new(),
                data: NodeData::Document,
            }],
        }
    }
}

/// Why a node could not be put where it was asked to go.
/// See https://dom.spec.whatwg.org/#concept-node-ensure-pre-insertion-validity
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
    /// are), not yet in the tree.
    pub fn create_element(&mut self, name: &str) -> NodeId {
        self.add(NodeData::Element(Element {
            qual_name: QualName::new(None, ns!(html), LocalName::from(name.to_ascii_lowercase())),
            attributes: Vec::new(),
            template_contents: None,
            mathml_annotation_xml_integration_point: false,
            state: ControlState::default(),
            script: crate::ScriptFlags::default(),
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
    /// See https://html.spec.whatwg.org/multipage/scripting.html#already-started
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
            NodeData::Document | NodeData::Fragment | NodeData::Element(_)
        );
        let can_be_a_child = !matches!(self.node(child).data, NodeData::Document);
        if !can_have_children || !can_be_a_child || self.is_inclusive_ancestor(child, parent) {
            return Err(InsertError::Hierarchy);
        }
        if before.is_some_and(|before| self.node(before).parent != Some(parent)) {
            return Err(InsertError::NotFound);
        }
        // Inserting a node before itself leaves it where it is.
        if before == Some(child) {
            return Ok(());
        }
        self.detach(child);
        let children = &mut self.nodes[parent.0].children;
        let at = before
            .and_then(|before| children.iter().position(|&id| id == before))
            .unwrap_or(children.len());
        children.insert(at, child);
        self.nodes[child.0].parent = Some(parent);
        Ok(())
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
    /// See https://dom.spec.whatwg.org/#dom-node-textcontent
    pub fn text_content(&self, id: NodeId) -> String {
        match &self.node(id).data {
            NodeData::Text(text) | NodeData::Comment(text) => text.clone(),
            NodeData::Document | NodeData::Doctype { .. } => String::new(),
            NodeData::Element(_) | NodeData::Fragment => {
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
            NodeData::Element(_) | NodeData::Fragment => {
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
