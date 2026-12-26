//! The document tree for Termantula.
//!
//! HTML is parsed with `html5ever` into our own arena-based tree: every node
//! lives in one `Vec` inside a [`Document`], and nodes refer to each other by
//! index ([`NodeId`]) rather than by pointer.
//!
//! It depends on no other Termantula crate.

mod edit;
mod emoji;
mod form;
mod html;
mod parser;
mod shadow;
mod sink;
mod xml;

pub use edit::InsertError;
pub use emoji::emoji_image;
pub use form::{ButtonKind, Control, FormEntry, SelectOption};
pub use parser::Parser;
pub use shadow::{ShadowError, ShadowRoot, ShadowRootInit, ShadowRootMode};

use std::fmt::Write;

use html5ever::QualName;

/// Identifies one node in a [`Document`].
///
/// It is an index into the document's list of nodes, so it is cheap to copy
/// and compare. A `NodeId` only makes sense for the document it came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(usize);

impl NodeId {
    /// The node's position in its document's list of nodes, from 0 up to
    /// [`Document::len`]. Lets other crates keep their own data about each
    /// node in a `Vec` (an arena) that parallels the document.
    pub fn index(self) -> usize {
        self.0
    }
}

/// A parsed HTML document: a tree of [`Node`]s.
#[derive(Debug, Clone)]
pub struct Document {
    /// Every node in the document. The root `#document` node is at index 0.
    /// Nodes that were removed from the tree while parsing stay in the list
    /// but are no longer reachable from the root.
    nodes: Vec<Node>,
    /// Whether the page is in quirks mode, for old pages without a
    /// doctype, which changes some style rules.
    quirks_mode: bool,
}

/// One node in a [`Document`]: an element, some text, a comment and so on.
#[derive(Debug, Clone)]
pub struct Node {
    parent: Option<NodeId>,
    children: Vec<NodeId>,
    data: NodeData,
}

/// What kind of node a [`Node`] is, with the data for that kind.
#[derive(Debug, Clone)]
pub enum NodeData {
    /// The root of the tree.
    Document,
    /// A document fragment. In HTML, this holds the contents of a
    /// `<template>`, which are not part of the page itself.
    Fragment,
    /// The root of an element's shadow tree (see [`ShadowRoot`]).
    ShadowRoot(ShadowRoot),
    /// A `<!DOCTYPE ...>` declaration, with its name (usually `html`).
    Doctype {
        /// The doctype's name, such as `html`.
        name: String,
    },
    /// An element such as `<p>` or `<a href="...">`.
    Element(Element),
    /// A run of text. Adjacent text is always merged into one node.
    Text(String),
    /// A `<!-- comment -->`.
    Comment(String),
}

/// An HTML element: its tag name and attributes.
#[derive(Debug, Clone)]
pub struct Element {
    /// The full name from the parser, including its namespace (HTML, SVG or
    /// MathML). Kept private so html5ever's types stay out of our API.
    qual_name: QualName,
    attributes: Vec<Attribute>,
    /// For `<template>`: the fragment node that holds its contents. For
    /// a `<template shadowrootmode>` in the page, the shadow root it made.
    template_contents: Option<NodeId>,
    /// The element's shadow root, if it has one.
    shadow_root: Option<NodeId>,
    /// Needed by the parser for `<annotation-xml>` inside MathML.
    mathml_annotation_xml_integration_point: bool,
    /// For a form control: what the user has done to it, which overrides
    /// what its attributes say.
    state: ControlState,
    /// For a `<script>`: how far it has got towards running.
    script: ScriptFlags,
    /// For an element with a custom element's name (`<my-widget>`):
    /// whether a script has defined it and made it one, so it matches
    /// `:defined`.
    /// See <https://dom.spec.whatwg.org/#concept-element-custom-element-state>
    custom_defined: bool,
}

/// Where a `<script>` element stands.
/// See <https://html.spec.whatwg.org/multipage/scripting.html#script-processing-model>
#[derive(Debug, Clone, Copy, Default)]
struct ScriptFlags {
    /// Made by the parser, which runs it when it reaches its end; not when
    /// it is put into the document.
    parser_inserted: bool,
    /// Taken up to run (or to fail) already, so never again.
    already_started: bool,
}

/// What the user has changed in a form control. `None` means unchanged:
/// the control still has the value or checkedness its markup gives it.
/// See <https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#concept-fe-dirty>
#[derive(Debug, Clone, Default)]
struct ControlState {
    /// A text field's or textarea's value.
    value: Option<String>,
    /// A checkbox's or radio button's checkedness, or an `<option>`'s
    /// selectedness.
    checked: Option<bool>,
}

/// One attribute of an element, such as `href="/about"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute {
    /// The attribute's name, in lower case for HTML elements.
    pub name: String,
    /// The attribute's value.
    pub value: String,
}

impl Document {
    /// Parses an HTML document.
    ///
    /// This never fails: like a browser, the parser repairs broken markup
    /// (unclosed tags, misnested tags, stray text) following the
    /// [WHATWG parsing rules](https://html.spec.whatwg.org/multipage/parsing.html).
    ///
    /// It is parsed as for a browser with scripts turned off: see
    /// [`Document::parse_with_scripting`].
    pub fn parse(html: &str) -> Document {
        Document::parse_with_scripting(html, false)
    }

    /// Parses an HTML document, as [`Document::parse`] does, for a page
    /// whose scripts run (`scripting`) or not. The difference is
    /// `<noscript>`: with scripts, its content is one piece of text, never
    /// shown; without, it is parsed as HTML, to be shown. See
    /// <https://html.spec.whatwg.org/multipage/parsing.html#scripting-flag>
    ///
    /// To run scripts as they are parsed, as browsers do, use [`Parser`].
    pub fn parse_with_scripting(html: &str, scripting: bool) -> Document {
        Parser::new(html, scripting).finish()
    }

    /// The first element, in document order, whose `id` is `wanted`.
    /// See <https://dom.spec.whatwg.org/#dom-nonelementparentnode-getelementbyid>
    pub fn element_by_id(&self, wanted: &str) -> Option<NodeId> {
        let mut stack = vec![self.root()];
        while let Some(id) = stack.pop() {
            let node = self.node(id);
            if node
                .as_element()
                .is_some_and(|element| element.attribute("id") == Some(wanted))
            {
                return Some(id);
            }
            stack.extend(node.children().iter().rev());
        }
        None
    }

    /// Whether the page is in quirks mode: it has no doctype, or an old
    /// one, so browsers render it as they did before the standards (a
    /// few style rules change). "Limited quirks" pages are not counted.
    /// See <https://dom.spec.whatwg.org/#concept-document-quirks>
    pub fn is_quirks_mode(&self) -> bool {
        self.quirks_mode
    }

    /// The root `#document` node.
    pub fn root(&self) -> NodeId {
        NodeId(0)
    }

    /// The number of nodes in the document, including any that were removed
    /// from the tree while parsing. Every [`NodeId::index`] is below this.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the document has no nodes. Never true: there is always the
    /// root node. (Clippy expects `is_empty` next to `len`.)
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The node with the given id.
    ///
    /// # Panics
    ///
    /// If `id` came from a different document and is out of range.
    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.0]
    }

    /// The element `id`, to change, if it is one.
    fn element_mut(&mut self, id: NodeId) -> Option<&mut Element> {
        match &mut self.nodes.get_mut(id.0)?.data {
            NodeData::Element(element) => Some(element),
            _ => None,
        }
    }

    /// Returns a readable, indented dump of the tree, one node per line.
    /// Used for debugging and tests.
    pub fn dump(&self) -> String {
        let mut out = String::new();
        self.dump_node(self.root(), 0, &mut out);
        out
    }

    /// Writes one node and, below it, its children, indented by `depth`.
    fn dump_node(&self, id: NodeId, depth: usize, out: &mut String) {
        let node = self.node(id);
        let indent = "  ".repeat(depth);
        // Writing to a String cannot fail, so the result is ignored.
        let _ = match &node.data {
            NodeData::Document => writeln!(out, "{indent}#document"),
            NodeData::Fragment => writeln!(out, "{indent}#fragment"),
            NodeData::ShadowRoot(shadow) => writeln!(
                out,
                "{indent}#shadow-root ({})",
                match shadow.mode {
                    ShadowRootMode::Open => "open",
                    ShadowRootMode::Closed => "closed",
                }
            ),
            NodeData::Doctype { name } => writeln!(out, "{indent}<!DOCTYPE {name}>"),
            NodeData::Element(element) => {
                let _ = write!(out, "{indent}<{}", element.name());
                for attribute in &element.attributes {
                    let _ = write!(out, " {}={:?}", attribute.name, attribute.value);
                }
                writeln!(out, ">")
            }
            // `{:?}` puts the text in quotes and shows newlines as `\n`.
            NodeData::Text(text) => writeln!(out, "{indent}{text:?}"),
            NodeData::Comment(text) => writeln!(out, "{indent}<!--{text}-->"),
        };

        // A shadow root comes first, as in browsers' developer tools.
        if let NodeData::Element(Element {
            shadow_root: Some(root),
            ..
        }) = &node.data
        {
            self.dump_node(*root, depth + 1, out);
        }
        for &child in &node.children {
            self.dump_node(child, depth + 1, out);
        }
        // Show a template's contents under it, marked as a fragment.
        if let NodeData::Element(Element {
            template_contents: Some(contents),
            ..
        }) = &node.data
        {
            self.dump_node(*contents, depth + 1, out);
        }
    }
}

impl Node {
    /// The node's parent, or `None` for the root and for detached nodes.
    pub fn parent(&self) -> Option<NodeId> {
        self.parent
    }

    /// The node's children, in document order.
    pub fn children(&self) -> &[NodeId] {
        &self.children
    }

    /// What kind of node this is, with its data.
    pub fn data(&self) -> &NodeData {
        &self.data
    }

    /// The element's data, if this node is an element.
    pub fn as_element(&self) -> Option<&Element> {
        match &self.data {
            NodeData::Element(element) => Some(element),
            _ => None,
        }
    }

    /// The text, if this node is a text node.
    pub fn as_text(&self) -> Option<&str> {
        match &self.data {
            NodeData::Text(text) => Some(text),
            _ => None,
        }
    }
}

impl Element {
    /// The tag name, such as `p` or `a`. Lower case for HTML elements.
    pub fn name(&self) -> &str {
        &self.qual_name.local
    }

    /// Whether this is an HTML element, as opposed to one inside an `<svg>`
    /// or `<math>` element. An SVG `<a>` or `<title>` is not the HTML one.
    pub fn is_html(&self) -> bool {
        self.qual_name.ns == html5ever::ns!(html)
    }

    /// Whether the element is in the SVG namespace, as `<svg>` and the
    /// elements inside it are.
    pub fn is_svg(&self) -> bool {
        self.qual_name.ns == html5ever::ns!(svg)
    }

    /// Whether the element matches `:defined`: every element does except
    /// one with a custom element's name that no script has defined yet.
    /// See <https://html.spec.whatwg.org/multipage/semantics-other.html#selector-defined>
    pub fn is_defined(&self) -> bool {
        self.custom_defined || !self.is_html() || !is_custom_element_name(self.name())
    }

    /// For a `<template>`, the fragment that holds its contents, which are
    /// not part of the page.
    /// See <https://html.spec.whatwg.org/multipage/scripting.html#template-contents>
    pub fn template_contents(&self) -> Option<NodeId> {
        self.template_contents
    }

    /// All of the element's attributes, in source order.
    pub fn attributes(&self) -> &[Attribute] {
        &self.attributes
    }

    /// The value of the attribute called `name`, if the element has it.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|attribute| attribute.name == name)
            .map(|attribute| attribute.value.as_str())
    }
}

/// Whether `name` can name a custom element: it starts with a lowercase
/// ASCII letter, has a hyphen, has no uppercase ASCII letters, and isn't
/// one of the hyphenated names SVG and MathML already use.
/// See <https://html.spec.whatwg.org/multipage/custom-elements.html#valid-custom-element-name>
pub fn is_custom_element_name(name: &str) -> bool {
    const RESERVED: [&str; 8] = [
        "annotation-xml",
        "color-profile",
        "font-face",
        "font-face-src",
        "font-face-uri",
        "font-face-format",
        "font-face-name",
        "missing-glyph",
    ];
    let allowed = |character: char| {
        matches!(character, '-' | '.' | '_' | '0'..='9' | 'a'..='z' | '\u{b7}')
            || (character >= '\u{c0}' && !matches!(character, '\u{d7}' | '\u{f7}' | '\u{37e}'))
    };
    name.starts_with(|character: char| character.is_ascii_lowercase())
        && name.contains('-')
        && name.chars().all(allowed)
        && !RESERVED.contains(&name)
}
