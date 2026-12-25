//! Shadow trees: a tree of nodes an element (its host) keeps of its own,
//! shown in place of its children, which `<slot>` elements in the shadow
//! tree show where they are.
//! See <https://dom.spec.whatwg.org/#shadow-trees>
//!
//! A shadow root is a node with no parent, like a `<template>`'s contents:
//! walks of the document tree don't enter shadow trees, which is right for
//! most of them (`querySelector`, `textContent`...). The host points to
//! its shadow root, and the shadow root to its host.

use std::borrow::Cow;

use crate::{Document, NodeData, NodeId};

/// What a shadow root says of itself: its host and how it was attached.
#[derive(Debug, Clone)]
pub struct ShadowRoot {
    /// The element whose shadow root it is.
    pub(crate) host: NodeId,
    /// Whether scripts may reach it through `host.shadowRoot`.
    pub mode: ShadowRootMode,
    /// `delegatesFocus`.
    pub delegates_focus: bool,
    /// Whether copying the host copies the shadow tree.
    pub clonable: bool,
    /// Whether `getHTML({ serializableShadowRoots: true })` writes it out.
    pub serializable: bool,
    /// Whether it came from a `<template shadowrootmode>` in the page,
    /// which a script's `attachShadow` may take over.
    pub declarative: bool,
}

impl ShadowRoot {
    /// The element whose shadow root this is.
    pub fn host(&self) -> NodeId {
        self.host
    }
}

/// Whether a shadow root is open to scripts or closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadowRootMode {
    /// `host.shadowRoot` gives it.
    Open,
    /// `host.shadowRoot` is null; only the script that attached it keeps it.
    Closed,
}

/// How to attach a shadow root: what `attachShadow`'s options say.
#[derive(Debug, Clone, Copy)]
pub struct ShadowRootInit {
    /// Open or closed.
    pub mode: ShadowRootMode,
    /// `delegatesFocus`.
    pub delegates_focus: bool,
    /// `clonable`.
    pub clonable: bool,
    /// `serializable`.
    pub serializable: bool,
}

/// Why an element can't have a shadow root.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShadowError {
    /// It isn't an element that may have one (an `<img>`, say), or it has
    /// one already.
    NotSupported,
}

/// The HTML elements that may have a shadow root, besides custom elements.
/// See <https://dom.spec.whatwg.org/#dom-element-attachshadow>
const SHADOW_HOSTS: [&str; 18] = [
    "article",
    "aside",
    "blockquote",
    "body",
    "div",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "main",
    "nav",
    "p",
    "section",
    "span",
];

impl Document {
    /// Gives element `host` a shadow root, as `attachShadow` does, and
    /// returns it. A shadow root from the page's own markup is taken over:
    /// emptied and given back.
    /// See <https://dom.spec.whatwg.org/#concept-attach-a-shadow-root>
    pub fn attach_shadow(
        &mut self,
        host: NodeId,
        init: ShadowRootInit,
    ) -> Result<NodeId, ShadowError> {
        let Some(element) = self.node(host).as_element() else {
            return Err(ShadowError::NotSupported);
        };
        let allowed = element.is_html()
            && (SHADOW_HOSTS.contains(&element.name())
                || crate::is_custom_element_name(element.name()));
        if !allowed {
            return Err(ShadowError::NotSupported);
        }
        if let Some(existing) = element.shadow_root {
            let Some(shadow) = self.shadow(existing) else {
                return Err(ShadowError::NotSupported);
            };
            if !shadow.declarative || shadow.mode != init.mode {
                return Err(ShadowError::NotSupported);
            }
            for child in std::mem::take(&mut self.nodes[existing.0].children) {
                self.nodes[child.0].parent = None;
            }
            if let NodeData::ShadowRoot(shadow) = &mut self.nodes[existing.0].data {
                shadow.declarative = false;
            }
            return Ok(existing);
        }
        Ok(self.add_shadow_root(host, init, false))
    }

    /// Makes a shadow root for `host`, which has none, and attaches it.
    pub(crate) fn add_shadow_root(
        &mut self,
        host: NodeId,
        init: ShadowRootInit,
        declarative: bool,
    ) -> NodeId {
        let root = self.add(NodeData::ShadowRoot(ShadowRoot {
            host,
            mode: init.mode,
            delegates_focus: init.delegates_focus,
            clonable: init.clonable,
            serializable: init.serializable,
            declarative,
        }));
        if let NodeData::Element(element) = &mut self.nodes[host.0].data {
            element.shadow_root = Some(root);
        }
        root
    }

    /// The shadow root of element `host`, if it has one, open or closed.
    pub fn shadow_root(&self, host: NodeId) -> Option<NodeId> {
        self.node(host).as_element()?.shadow_root
    }

    /// What shadow root `id` says of itself, if it is one.
    pub fn shadow(&self, id: NodeId) -> Option<&ShadowRoot> {
        match &self.node(id).data {
            NodeData::ShadowRoot(shadow) => Some(shadow),
            _ => None,
        }
    }

    /// The root of `id`'s tree: the document, a shadow root, or the top of
    /// a tree outside the document. With `composed`, a shadow root is
    /// passed through to its host's tree.
    /// See <https://dom.spec.whatwg.org/#dom-node-getrootnode>
    pub fn root_of(&self, id: NodeId, composed: bool) -> NodeId {
        let mut node = id;
        loop {
            if let Some(parent) = self.node(node).parent {
                node = parent;
            } else if let (true, Some(shadow)) = (composed, self.shadow(node)) {
                node = shadow.host;
            } else {
                return node;
            }
        }
    }

    /// Whether `id` is in the document, perhaps inside shadow trees of
    /// elements that are.
    /// See <https://dom.spec.whatwg.org/#connected>
    pub fn is_connected(&self, id: NodeId) -> bool {
        self.root_of(id, true) == NodeId(0)
    }

    /// Whether `ancestor` is `node` or contains it, going from shadow
    /// roots to their hosts on the way up.
    /// See <https://dom.spec.whatwg.org/#concept-tree-host-including-inclusive-ancestor>
    pub fn is_host_including_ancestor(&self, ancestor: NodeId, node: NodeId) -> bool {
        let mut current = Some(node);
        while let Some(id) = current {
            if id == ancestor {
                return true;
            }
            current = self
                .node(id)
                .parent
                .or_else(|| self.shadow(id).map(|shadow| shadow.host));
        }
        false
    }

    /// The name a node is slotted by: an element's `slot` attribute, or
    /// "" for an element without one and for text.
    fn slot_name_of(&self, id: NodeId) -> Option<&str> {
        match &self.node(id).data {
            NodeData::Element(element) => Some(element.attribute("slot").unwrap_or("")),
            NodeData::Text(_) => Some(""),
            _ => None,
        }
    }

    /// The `<slot>` that shows `id`, a child of a shadow host: the first
    /// slot in the host's shadow tree with the name `id` is slotted by.
    /// See <https://dom.spec.whatwg.org/#find-a-slot>
    pub fn assigned_slot(&self, id: NodeId) -> Option<NodeId> {
        let host = self.node(id).parent?;
        let root = self.shadow_root(host)?;
        let name = self.slot_name_of(id)?;
        self.slots_in(root)
            .into_iter()
            .find(|&slot| self.slot_name(slot) == name)
    }

    /// The nodes slot `slot` shows: those of its shadow host's children
    /// it is the first slot for. Empty for a slot outside a shadow tree.
    /// See <https://dom.spec.whatwg.org/#find-slotables>
    pub fn assigned_nodes(&self, slot: NodeId) -> Vec<NodeId> {
        let root = self.root_of(slot, false);
        let Some(shadow) = self.shadow(root) else {
            return Vec::new();
        };
        let name = self.slot_name(slot);
        let first = self
            .slots_in(root)
            .into_iter()
            .find(|&other| self.slot_name(other) == name);
        if first != Some(slot) {
            return Vec::new();
        }
        self.node(shadow.host)
            .children
            .iter()
            .copied()
            .filter(|&child| self.slot_name_of(child) == Some(name))
            .collect()
    }

    /// The children of `id` in the flat tree, the tree that is drawn: a
    /// shadow host's are its shadow root's children; a `<slot>` in a
    /// shadow tree's are the nodes assigned to it, or its own children
    /// (its fallback content) if none are; anyone else's are its own.
    ///
    /// A [`Cow`] is either borrowed or owned: here, a borrowed slice
    /// when the node's own list will do, which is nearly always, so
    /// walking the tree copies nothing.
    /// See <https://drafts.csswg.org/css-scoping-1/#flat-tree>
    pub fn flat_children(&self, id: NodeId) -> Cow<'_, [NodeId]> {
        let node = self.node(id);
        let Some(element) = node.as_element() else {
            return Cow::Borrowed(&node.children);
        };
        if let Some(root) = element.shadow_root {
            return Cow::Borrowed(&self.node(root).children);
        }
        if element.is_html()
            && element.name() == "slot"
            && self.shadow(self.root_of(id, false)).is_some()
        {
            let assigned = self.assigned_nodes(id);
            if !assigned.is_empty() {
                return Cow::Owned(assigned);
            }
        }
        Cow::Borrowed(&node.children)
    }

    /// The parent of `id` in the flat tree: a shadow root's children have
    /// the host, and a shadow host's children have the slot they are
    /// assigned to, or none if no slot shows them (they aren't drawn).
    pub fn flat_parent(&self, id: NodeId) -> Option<NodeId> {
        let parent = self.node(id).parent?;
        if let Some(shadow) = self.shadow(parent) {
            return Some(shadow.host);
        }
        if self.shadow_root(parent).is_some() {
            return self.assigned_slot(id);
        }
        Some(parent)
    }

    /// A `<slot>`'s name: its `name` attribute, or "".
    fn slot_name(&self, slot: NodeId) -> &str {
        self.node(slot)
            .as_element()
            .and_then(|element| element.attribute("name"))
            .unwrap_or("")
    }

    /// The `<slot>` elements in a tree, in tree order.
    fn slots_in(&self, root: NodeId) -> Vec<NodeId> {
        let mut found = Vec::new();
        let mut stack: Vec<NodeId> = self.node(root).children.iter().rev().copied().collect();
        while let Some(id) = stack.pop() {
            let node = self.node(id);
            if node
                .as_element()
                .is_some_and(|element| element.is_html() && element.name() == "slot")
            {
                found.push(id);
            }
            stack.extend(node.children.iter().rev());
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPEN: ShadowRootInit = ShadowRootInit {
        mode: ShadowRootMode::Open,
        delegates_focus: false,
        clonable: false,
        serializable: false,
    };

    fn id(document: &Document, wanted: &str) -> NodeId {
        document.element_by_id(wanted).expect("element")
    }

    #[test]
    fn templates_with_shadowrootmode_become_shadow_roots() {
        let document = Document::parse(
            "<div id=host><template shadowrootmode=open shadowrootclonable><b>inside</b><slot></slot></template>light</div>\
             <p id=plain><template shadowrootmode=sideways>kept</template></p>",
        );
        let host = id(&document, "host");
        let root = document.shadow_root(host).expect("shadow root");
        let shadow = document.shadow(root).expect("shadow data");
        assert_eq!(shadow.host(), host);
        assert_eq!(shadow.mode, ShadowRootMode::Open);
        assert!(shadow.clonable && shadow.declarative);
        // The template is gone; its contents are the shadow tree.
        assert_eq!(document.text_content(host), "light");
        assert_eq!(document.text_content(root), "inside");
        assert!(document.is_connected(document.node(root).children()[0]));
        // An unknown mode leaves an ordinary template.
        let plain = id(&document, "plain");
        assert!(document.shadow_root(plain).is_none());
        assert_eq!(document.node(plain).children().len(), 1);
        assert!(document.dump().contains("#shadow-root (open)"));
    }

    #[test]
    fn attach_shadow_takes_over_a_declarative_root_only() {
        let mut document = Document::parse(
            "<div id=d><template shadowrootmode=open>old</template></div><img id=i><my-thing id=c></my-thing>",
        );
        let host = id(&document, "d");
        let declared = document.shadow_root(host).expect("declared");
        assert_eq!(document.attach_shadow(host, OPEN), Ok(declared));
        assert_eq!(document.text_content(declared), "");
        assert_eq!(
            document.attach_shadow(host, OPEN),
            Err(ShadowError::NotSupported)
        );
        let image = id(&document, "i");
        assert_eq!(
            document.attach_shadow(image, OPEN),
            Err(ShadowError::NotSupported)
        );
        assert!(document.attach_shadow(id(&document, "c"), OPEN).is_ok());
    }

    #[test]
    fn slots_show_the_hosts_children_by_name() {
        let mut document = Document::parse(
            "<div id=host><span slot=title id=t>T</span>text<i id=x slot=none>X</i><b id=b>B</b></div>",
        );
        let host = id(&document, "host");
        let root = document.attach_shadow(host, OPEN).expect("root");
        let html = "<slot name=title id=s1></slot><slot id=s2></slot><slot id=s3></slot>";
        let fragment = document.parse_fragment(host, html);
        document
            .insert_before(root, fragment, None)
            .expect("inserted");
        // `element_by_id` looks only in the document's own tree.
        let slot = |wanted: &str| {
            document
                .node(root)
                .children()
                .iter()
                .copied()
                .find(|&child| {
                    document
                        .node(child)
                        .as_element()
                        .and_then(|e| e.attribute("id"))
                        == Some(wanted)
                })
                .expect("slot")
        };
        let (title, default, second) = (slot("s1"), slot("s2"), slot("s3"));
        assert_eq!(document.assigned_nodes(title), [id(&document, "t")]);
        let text = document.node(host).children()[1];
        assert_eq!(document.assigned_nodes(default), [text, id(&document, "b")]);
        // Only the first slot with a name gets the nodes.
        assert!(document.assigned_nodes(second).is_empty());
        assert_eq!(document.assigned_slot(id(&document, "t")), Some(title));
        assert_eq!(document.assigned_slot(id(&document, "x")), None);
        // A host can't go into its own shadow tree.
        assert!(document.insert_before(title, host, None).is_err());
    }

    #[test]
    fn the_flat_tree_shows_shadow_content_and_slotted_children() {
        let document = Document::parse(concat!(
            "<div id=host><template shadowrootmode=open>",
            "<p id=top><slot id=named name=n></slot></p><slot id=empty name=none>F</slot>",
            "</template><b id=b slot=n>B</b><i id=i>I</i></div>",
        ));
        let host = id(&document, "host");
        let root = document.shadow_root(host).expect("root");
        let top = document.node(root).children()[0];
        let empty = document.node(root).children()[1];
        let named = document.node(top).children()[0];
        let b = id(&document, "b");
        assert_eq!(&*document.flat_children(host), [top, empty]);
        assert_eq!(&*document.flat_children(named), [b]);
        // A slot nothing is assigned to shows its own children.
        assert_eq!(
            &*document.flat_children(empty),
            document.node(empty).children()
        );
        assert_eq!(document.flat_parent(top), Some(host));
        assert_eq!(document.flat_parent(b), Some(named));
        // `<i>` has no slot to go in: no default slot.
        assert_eq!(document.flat_parent(id(&document, "i")), None);
        assert_eq!(document.flat_parent(named), Some(top));
    }

    #[test]
    fn copies_keep_clonable_shadow_roots() {
        let mut document = Document::parse(
            "<div id=a><template shadowrootmode=open shadowrootclonable>shadow</template></div>\
             <div id=b><template shadowrootmode=open>shadow</template></div>",
        );
        let copy = document.clone_node(id(&document, "a"), false);
        let root = document.shadow_root(copy).expect("copied root");
        assert_eq!(document.text_content(root), "shadow");
        let other = document.clone_node(id(&document, "b"), true);
        assert!(document.shadow_root(other).is_none());
    }
}
