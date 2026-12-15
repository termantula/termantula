//! The document as scripts see it: native functions over node ids, which
//! `dom.js` builds the DOM's classes (`Node`, `Element`, `document`...) on.
//!
//! Keeping the classes in JavaScript keeps the part tied to the engine
//! small: only these functions would change with another engine.
//!
//! While scripts run, the page's [`Document`] is lent to them, in a
//! [`Shared`] that these functions reach it through.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use dom::{ButtonKind, Control, Document, InsertError, NodeData, NodeId};
use rquickjs::{Ctx, Function, Object};
use style::Selector;

use crate::lock;

/// What the DOM functions share: the document while it is lent to scripts,
/// and whether they have changed it.
#[derive(Default)]
pub(crate) struct Shared {
    /// The page's document, while scripts run; an empty one otherwise.
    pub(crate) document: Mutex<Document>,
    /// Whether a script changed the document since this was last cleared.
    pub(crate) changed: AtomicBool,
    /// What scripts have asked the browser to do, oldest first.
    pub(crate) requests: Mutex<Vec<PageRequest>>,
    /// The page's address and base URL, once the browser has given them.
    pub(crate) urls: Mutex<Option<PageUrls>>,
    /// The requests scripts have made, for the browser to send.
    pub(crate) fetches: Mutex<Vec<crate::FetchRequest>>,
    /// The number the next request gets.
    pub(crate) next_fetch: AtomicU64,
    /// The browser's cookies, for `document.cookie`, if it has given them.
    pub(crate) cookies: Mutex<Option<net::Cookies>>,
    /// `localStorage` and `sessionStorage`: kept only while the scripts
    /// run, unless the browser gives its own stores.
    pub(crate) storage: Mutex<[net::Storage; 2]>,
    /// The page's styles and layout, as scripts see them.
    pub(crate) rendering: Mutex<crate::rendering::Rendering>,
    /// The `<script>` element running, for `document.currentScript`.
    pub(crate) current_script: Mutex<Option<NodeId>>,
    /// The viewport, for `matchMedia` and `innerWidth`.
    pub(crate) viewport: Mutex<style::Viewport>,
    /// The requests for scripts (see running.rs), by number, until their
    /// answers come.
    pub(crate) script_loads: Mutex<std::collections::HashSet<u64>>,
    /// How many places the tab's history has, for `history.length`, and
    /// how many come before the one on screen; (0, 0) until the browser
    /// says.
    pub(crate) history: Mutex<(usize, usize)>,
    /// How many scripts from files of their own (`src`) are running,
    /// which `document.write` ignores unless the parser waits for them.
    pub(crate) external_scripts: std::sync::atomic::AtomicUsize,
    /// What fetches the code of modules the page's modules import, once
    /// the browser gives it (see `Scripts::set_module_sender`).
    pub(crate) module_sender: Mutex<Option<crate::ModuleSender>>,
}

impl Shared {
    /// Notes that a script changed the document: the browser must style
    /// it again, and so must scripts that ask how it looks.
    pub(crate) fn touched(&self) {
        self.changed.store(true, Ordering::Relaxed);
        lock(&self.rendering).forget();
    }
}

/// Where the page is: what its scripts' requests come from, and what
/// their URLs are resolved against.
pub(crate) struct PageUrls {
    /// The page's address, whose origin its requests have.
    pub(crate) page: url::Url,
    /// Its base URL (`<base href>`, or else its address).
    pub(crate) base: url::Url,
}

/// What a page's scripts ask the browser to do, which only the browser
/// can: send a form (or say why it can't be sent), or go to another page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageRequest {
    /// Send form `form`, by button `submitter` if one sends it. Its
    /// `submit` event has been fired already, and its controls checked if
    /// they were to be.
    Submit {
        /// The `<form>`.
        form: NodeId,
        /// The submit button that sends it, if one does.
        submitter: Option<NodeId>,
    },
    /// The form could not be sent, because this control is `required` but
    /// empty or unchecked.
    Invalid(NodeId),
    /// Go to `url`, as setting `location.href` does. If only its
    /// `#fragment` differs from the page's address, that is a move within
    /// the page.
    Go {
        /// Where to.
        url: url::Url,
        /// Whether it takes the place of the page in the history
        /// (`location.replace`), rather than going after it.
        replace: bool,
    },
    /// Load the page again (`location.reload()`).
    Reload,
    /// A new place in the history on this page, at `url` (`pushState`),
    /// or with `replace`, a change to the place on screen
    /// (`replaceState`). The page's address is `url` already; `state`
    /// numbers its state, for [`crate::Scripts::moved_within`] to give
    /// back.
    History {
        /// The new address, of the same origin as the page's.
        url: url::Url,
        /// The number of the place's state.
        state: u64,
        /// Whether it changes the place on screen rather than adding one.
        replace: bool,
    },
    /// Go this many places back (if negative) or forward in the history
    /// (`history.go`). 0 loads the page again.
    Traverse(i64),
}

/// The JavaScript that builds the DOM's classes and `document` on the
/// functions [`install`] provides.
pub(crate) const DOM_JS: &str = include_str!("dom.js");

/// Makes the DOM functions, as the global object `__termantula_dom`, which
/// `dom.js` takes and removes.
pub(crate) fn install<'js>(ctx: &Ctx<'js>, shared: &Arc<Shared>) -> rquickjs::Result<()> {
    let functions = Object::new(ctx.clone())?;

    // Each function gets its own handle on what is shared. Ids from
    // scripts that name no node are ignored, as if the node were empty.
    let reader = |shared: &Arc<Shared>| Arc::clone(shared);

    let s = reader(shared);
    functions.set(
        "root",
        Function::new(ctx.clone(), move || -> u32 {
            index(lock(&s.document).root())
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "nodeType",
        Function::new(ctx.clone(), move |id: u32| -> i32 {
            let document = lock(&s.document);
            let Some(id) = node(&document, id) else {
                return 0;
            };
            // See https://dom.spec.whatwg.org/#dom-node-nodetype
            match document.node(id).data() {
                NodeData::Element(_) => 1,
                NodeData::Text(_) => 3,
                NodeData::Comment(_) => 8,
                NodeData::Document => 9,
                NodeData::Doctype { .. } => 10,
                NodeData::Fragment | NodeData::ShadowRoot(_) => 11,
            }
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "parent",
        Function::new(ctx.clone(), move |id: u32| -> Option<u32> {
            let document = lock(&s.document);
            node(&document, id)
                .and_then(|id| document.node(id).parent())
                .map(index)
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "children",
        Function::new(ctx.clone(), move |id: u32| -> Vec<u32> {
            let document = lock(&s.document);
            node(&document, id)
                .map(|id| {
                    document
                        .node(id)
                        .children()
                        .iter()
                        .map(|&child| index(child))
                        .collect()
                })
                .unwrap_or_default()
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "name",
        Function::new(ctx.clone(), move |id: u32| -> Option<String> {
            let document = lock(&s.document);
            match document.node(node(&document, id)?).data() {
                NodeData::Element(element) => Some(element.name().to_string()),
                NodeData::Doctype { name } => Some(name.to_string()),
                _ => None,
            }
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "isQuirksMode",
        Function::new(ctx.clone(), move || -> bool {
            lock(&s.document).is_quirks_mode()
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "isHtml",
        Function::new(ctx.clone(), move |id: u32| -> bool {
            let document = lock(&s.document);
            node(&document, id)
                .and_then(|id| document.node(id).as_element())
                .is_some_and(|element| element.is_html())
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "isSvg",
        Function::new(ctx.clone(), move |id: u32| -> bool {
            let document = lock(&s.document);
            node(&document, id)
                .and_then(|id| document.node(id).as_element())
                .is_some_and(|element| element.is_svg())
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "getAttribute",
        Function::new(
            ctx.clone(),
            move |id: u32, name: String| -> Option<String> {
                let document = lock(&s.document);
                let element = document.node(node(&document, id)?).as_element()?;
                let name = if element.is_html() {
                    name.to_ascii_lowercase()
                } else {
                    name
                };
                element.attribute(&name).map(str::to_string)
            },
        )?,
    )?;

    let s = reader(shared);
    functions.set(
        "templateContents",
        Function::new(ctx.clone(), move |id: u32| -> Option<u32> {
            let document = lock(&s.document);
            node(&document, id)
                .and_then(|id| document.node(id).as_element())
                .and_then(|element| element.template_contents())
                .map(index)
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "attributeNames",
        Function::new(ctx.clone(), move |id: u32| -> Vec<String> {
            let document = lock(&s.document);
            node(&document, id)
                .and_then(|id| document.node(id).as_element())
                .map(|element| {
                    element
                        .attributes()
                        .iter()
                        .map(|attribute| attribute.name.clone())
                        .collect()
                })
                .unwrap_or_default()
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "setAttribute",
        Function::new(ctx.clone(), move |id: u32, name: String, value: String| {
            let mut document = lock(&s.document);
            if let Some(id) = node(&document, id) {
                document.set_attribute(id, &name, &value);
                s.touched();
            }
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "removeAttribute",
        Function::new(ctx.clone(), move |id: u32, name: String| {
            let mut document = lock(&s.document);
            if let Some(id) = node(&document, id) {
                document.remove_attribute(id, &name);
                s.touched();
            }
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "textContent",
        Function::new(ctx.clone(), move |id: u32| -> String {
            let document = lock(&s.document);
            node(&document, id)
                .map(|id| document.text_content(id))
                .unwrap_or_default()
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "setTextContent",
        Function::new(ctx.clone(), move |id: u32, text: String| {
            let mut document = lock(&s.document);
            if let Some(id) = node(&document, id) {
                document.set_text_content(id, &text);
                s.touched();
            }
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "innerHtml",
        Function::new(ctx.clone(), move |id: u32| -> String {
            let document = lock(&s.document);
            node(&document, id).map_or_else(String::new, |id| document.inner_html(id))
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "outerHtml",
        Function::new(ctx.clone(), move |id: u32| -> String {
            let document = lock(&s.document);
            node(&document, id).map_or_else(String::new, |id| document.outer_html(id))
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "setInnerHtml",
        Function::new(ctx.clone(), move |id: u32, html: String| {
            let mut document = lock(&s.document);
            if let Some(id) = node(&document, id) {
                document.set_inner_html(id, &html);
                s.touched();
            }
        })?,
    )?;

    // Returns a new fragment, outside the tree, holding what `html` makes
    // when it is parsed inside `context`.
    let s = reader(shared);
    functions.set(
        "parseFragment",
        Function::new(
            ctx.clone(),
            move |context: u32, html: String| -> Option<u32> {
                let mut document = lock(&s.document);
                let context = node(&document, context)?;
                Some(index(document.parse_fragment(context, &html)))
            },
        )?,
    )?;

    let s = reader(shared);
    functions.set(
        "query",
        Function::new(
            ctx.clone(),
            move |scope: u32, selectors: String, all: bool| -> Option<Vec<u32>> {
                let document = lock(&s.document);
                // `None` for a selector we can't parse: `dom.js` throws.
                let selectors = Selector::parse_list(&selectors)?;
                let Some(scope) = node(&document, scope) else {
                    return Some(Vec::new());
                };
                Some(query(&document, scope, &selectors, all))
            },
        )?,
    )?;

    let s = reader(shared);
    functions.set(
        "matches",
        Function::new(
            ctx.clone(),
            move |id: u32, selectors: String| -> Option<bool> {
                let document = lock(&s.document);
                let selectors = Selector::parse_list(&selectors)?;
                let id = node(&document, id)?;
                Some(
                    selectors
                        .iter()
                        .any(|selector| selector.matches(&document, id)),
                )
            },
        )?,
    )?;

    let s = reader(shared);
    functions.set(
        "elementById",
        Function::new(ctx.clone(), move |wanted: String| -> Option<u32> {
            lock(&s.document).element_by_id(&wanted).map(index)
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "currentScript",
        Function::new(ctx.clone(), move || -> Option<u32> {
            lock(&s.current_script).map(index)
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "createElement",
        Function::new(ctx.clone(), move |name: String| -> u32 {
            index(lock(&s.document).create_element(&name))
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "cloneNode",
        Function::new(ctx.clone(), move |id: u32, deep: bool| -> Option<u32> {
            let mut document = lock(&s.document);
            let id = node(&document, id)?;
            Some(index(document.clone_node(id, deep)))
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "createHtmlDocument",
        Function::new(ctx.clone(), move |title: Option<String>| -> u32 {
            index(lock(&s.document).create_html_document(title.as_deref()))
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "createElementNs",
        Function::new(ctx.clone(), move |namespace: String, name: String| -> u32 {
            index(lock(&s.document).create_element_ns(&namespace, &name))
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "createFragment",
        Function::new(ctx.clone(), move || -> u32 {
            index(lock(&s.document).create_fragment())
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "createText",
        Function::new(ctx.clone(), move |text: String| -> u32 {
            index(lock(&s.document).create_text(&text))
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "createComment",
        Function::new(ctx.clone(), move |text: String| -> u32 {
            index(lock(&s.document).create_comment(&text))
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "insertBefore",
        Function::new(
            ctx.clone(),
            // 0 if done, 1 if not allowed there, 2 if `before` is not a
            // child of `parent`: `dom.js` throws for those.
            move |parent: u32, child: u32, before: Option<u32>| -> i32 {
                let mut document = lock(&s.document);
                let (Some(parent), Some(child)) = (node(&document, parent), node(&document, child))
                else {
                    return 1;
                };
                let before = match before {
                    Some(before) => match node(&document, before) {
                        Some(before) => Some(before),
                        None => return 2,
                    },
                    None => None,
                };
                match document.insert_before(parent, child, before) {
                    Ok(()) => {
                        s.touched();
                        0
                    }
                    Err(InsertError::Hierarchy) => 1,
                    Err(InsertError::NotFound) => 2,
                }
            },
        )?,
    )?;

    let s = reader(shared);
    functions.set(
        "detach",
        Function::new(ctx.clone(), move |id: u32| {
            let mut document = lock(&s.document);
            if let Some(id) = node(&document, id) {
                document.detach(id);
                s.touched();
            }
        })?,
    )?;

    install_custom_elements(ctx, &functions, shared)?;
    install_shadow(ctx, &functions, shared)?;
    install_forms(ctx, &functions, shared)?;
    ctx.globals().set("__termantula_dom", functions)
}

/// Adds the functions for form controls to `functions`: their values,
/// checkedness and chosen options, which the document keeps apart from
/// their attributes, and the form they belong to.
fn install_forms<'js>(
    ctx: &Ctx<'js>,
    functions: &Object<'js>,
    shared: &Arc<Shared>,
) -> rquickjs::Result<()> {
    let s = Arc::clone(shared);
    functions.set(
        "value",
        Function::new(ctx.clone(), move |id: u32| -> String {
            let document = lock(&s.document);
            node(&document, id).map_or_else(String::new, |id| document.value(id))
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "setValue",
        Function::new(ctx.clone(), move |id: u32, value: String| {
            let mut document = lock(&s.document);
            if let Some(id) = node(&document, id) {
                document.set_value(id, &value);
                s.touched();
            }
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "checked",
        Function::new(ctx.clone(), move |id: u32| -> bool {
            let document = lock(&s.document);
            node(&document, id).is_some_and(|id| document.checked(id))
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "setChecked",
        Function::new(ctx.clone(), move |id: u32, checked: bool| {
            let mut document = lock(&s.document);
            if let Some(id) = node(&document, id) {
                document.set_checked(id, checked);
                s.touched();
            }
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "radioGroup",
        Function::new(ctx.clone(), move |id: u32| -> Vec<u32> {
            let document = lock(&s.document);
            node(&document, id).map_or_else(Vec::new, |id| {
                document.radio_group(id).into_iter().map(index).collect()
            })
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "options",
        Function::new(ctx.clone(), move |id: u32| -> Vec<u32> {
            let document = lock(&s.document);
            node(&document, id).map_or_else(Vec::new, |id| {
                let options = document.select_options(id);
                options.iter().map(|option| index(option.node)).collect()
            })
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "optionSelected",
        Function::new(ctx.clone(), move |id: u32| -> bool {
            let document = lock(&s.document);
            node(&document, id).is_some_and(|id| document.option_selected(id))
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "setOptionSelected",
        Function::new(ctx.clone(), move |id: u32, selected: bool| {
            let mut document = lock(&s.document);
            if let Some(id) = node(&document, id) {
                document.set_option_selected(id, selected);
                s.touched();
            }
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "formOwner",
        Function::new(ctx.clone(), move |id: u32| -> Option<u32> {
            let document = lock(&s.document);
            node(&document, id)
                .and_then(|id| document.form_owner(id))
                .map(index)
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "formControls",
        Function::new(ctx.clone(), move |id: u32| -> Vec<u32> {
            let document = lock(&s.document);
            node(&document, id).map_or_else(Vec::new, |id| {
                document.form_controls(id).into_iter().map(index).collect()
            })
        })?,
    )?;

    // The data a form sends, as [name, value, "file" or "text"] for each
    // entry: for `FormData`.
    let s = Arc::clone(shared);
    functions.set(
        "formData",
        Function::new(
            ctx.clone(),
            move |id: u32, submitter: Option<u32>| -> Vec<Vec<String>> {
                let document = lock(&s.document);
                let Some(form) = node(&document, id) else {
                    return Vec::new();
                };
                let submitter = submitter.and_then(|id| node(&document, id));
                document
                    .form_data(form, submitter)
                    .into_iter()
                    .map(|entry| {
                        let kind = if entry.file { "file" } else { "text" };
                        vec![entry.name, entry.value, kind.to_string()]
                    })
                    .collect()
            },
        )?,
    )?;

    install_submission(ctx, functions, shared)?;
    crate::fetch::install(ctx, functions, shared)?;
    crate::location::install(ctx, functions, shared)?;
    crate::view::install(ctx, functions, shared)?;
    crate::navigator::install(ctx, functions)?;
    crate::crypto::install(ctx, functions)?;
    crate::sheets::install(ctx, functions, shared)?;
    crate::storage::install(ctx, functions, shared)?;
    crate::rendering::install(ctx, functions, shared)?;
    crate::running::install(ctx, functions, shared)
}

/// Adds the functions for sending and resetting forms to `functions`.
fn install_submission<'js>(
    ctx: &Ctx<'js>,
    functions: &Object<'js>,
    shared: &Arc<Shared>,
) -> rquickjs::Result<()> {
    // What clicking element `id` does to its form: "submit", "reset", or
    // "" for nothing (not a button that does either, or disabled).
    let s = Arc::clone(shared);
    functions.set(
        "buttonKind",
        Function::new(ctx.clone(), move |id: u32| -> &'static str {
            let document = lock(&s.document);
            let Some(id) = node(&document, id) else {
                return "";
            };
            if document.is_disabled(id) {
                return "";
            }
            match document.control(id) {
                Some(Control::Button(ButtonKind::Submit)) => "submit",
                Some(Control::Button(ButtonKind::Reset)) => "reset",
                _ => "",
            }
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "missingRequired",
        Function::new(ctx.clone(), move |id: u32| -> Vec<u32> {
            let document = lock(&s.document);
            node(&document, id)
                .map(|id| document.all_missing_required(id))
                .unwrap_or_default()
                .into_iter()
                .map(index)
                .collect::<Vec<u32>>()
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "submitForm",
        Function::new(ctx.clone(), move |id: u32, submitter: Option<u32>| {
            let document = lock(&s.document);
            if let Some(form) = node(&document, id) {
                let submitter = submitter.and_then(|id| node(&document, id));
                lock(&s.requests).push(PageRequest::Submit { form, submitter });
            }
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "reportInvalid",
        Function::new(ctx.clone(), move |id: u32| {
            let document = lock(&s.document);
            if let Some(id) = node(&document, id) {
                lock(&s.requests).push(PageRequest::Invalid(id));
            }
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "resetForm",
        Function::new(ctx.clone(), move |id: u32| {
            let mut document = lock(&s.document);
            if let Some(id) = node(&document, id) {
                document.reset_form(id);
                s.touched();
            }
        })?,
    )?;

    Ok(())
}

/// The node a script's id names, if it names one.
pub(crate) fn node(document: &Document, id: u32) -> Option<NodeId> {
    document.node_id(usize::try_from(id).ok()?)
}

/// A node's id, as scripts see it. A document has fewer than 2^32 nodes:
/// it would need more memory than scripts may use.
pub(crate) fn index(id: NodeId) -> u32 {
    u32::try_from(id.index()).unwrap_or(u32::MAX)
}

/// The elements inside `scope` (not `scope` itself) that match any of
/// `selectors`, in document order: all of them, or only the first.
fn query(document: &Document, scope: NodeId, selectors: &[Selector], all: bool) -> Vec<u32> {
    let mut found = Vec::new();
    let mut stack: Vec<NodeId> = document
        .node(scope)
        .children()
        .iter()
        .rev()
        .copied()
        .collect();
    while let Some(id) = stack.pop() {
        let node = document.node(id);
        if node.as_element().is_some()
            && selectors
                .iter()
                .any(|selector| selector.matches(document, id))
        {
            found.push(index(id));
            if !all {
                break;
            }
        }
        stack.extend(node.children().iter().rev());
    }
    found
}

/// The functions custom.js needs for custom elements: which names may be
/// custom elements, which elements have such names, and marking those a
/// script has defined, for `:defined`.
fn install_custom_elements<'js>(
    ctx: &Ctx<'js>,
    functions: &Object<'js>,
    shared: &Arc<Shared>,
) -> rquickjs::Result<()> {
    let reader = |shared: &Arc<Shared>| Arc::clone(shared);
    let ids = |found: Vec<NodeId>| -> Vec<u32> { found.into_iter().map(index).collect() };
    functions.set(
        "isCustomName",
        Function::new(ctx.clone(), |name: String| {
            dom::is_custom_element_name(&name)
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "setDefined",
        Function::new(ctx.clone(), move |id: u32| {
            let mut document = lock(&s.document);
            if let Some(id) = node(&document, id) {
                document.set_custom_defined(id);
                s.touched();
            }
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "customWithin",
        Function::new(ctx.clone(), move |id: u32| -> Vec<u32> {
            let document = lock(&s.document);
            node(&document, id)
                .map(|id| ids(document.custom_elements_within(id)))
                .unwrap_or_default()
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "customFrom",
        Function::new(ctx.clone(), move |start: u32| -> Vec<u32> {
            let document = lock(&s.document);
            ids(document.custom_elements_from(start as usize))
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "nodeCount",
        Function::new(ctx.clone(), move || -> u32 {
            u32::try_from(lock(&s.document).len()).unwrap_or(u32::MAX)
        })?,
    )?;
    Ok(())
}

/// The functions dom.js needs for shadow trees: attaching them, finding
/// them, and which `<slot>` shows which node.
fn install_shadow<'js>(
    ctx: &Ctx<'js>,
    functions: &Object<'js>,
    shared: &Arc<Shared>,
) -> rquickjs::Result<()> {
    let reader = |shared: &Arc<Shared>| Arc::clone(shared);

    // Gives the new shadow root's id, or -1 if the element can't have one.
    let s = reader(shared);
    functions.set(
        "attachShadow",
        Function::new(
            ctx.clone(),
            move |id: u32,
                  open: bool,
                  delegates_focus: bool,
                  clonable: bool,
                  serializable: bool|
                  -> i64 {
                let mut document = lock(&s.document);
                let Some(id) = node(&document, id) else {
                    return -1;
                };
                let init = dom::ShadowRootInit {
                    mode: if open {
                        dom::ShadowRootMode::Open
                    } else {
                        dom::ShadowRootMode::Closed
                    },
                    delegates_focus,
                    clonable,
                    serializable,
                };
                match document.attach_shadow(id, init) {
                    Ok(root) => {
                        s.touched();
                        i64::from(index(root))
                    }
                    Err(dom::ShadowError::NotSupported) => -1,
                }
            },
        )?,
    )?;

    // An element's shadow root, open or closed (dom.js hides closed ones).
    let s = reader(shared);
    functions.set(
        "shadowRoot",
        Function::new(ctx.clone(), move |id: u32| -> Option<u32> {
            let document = lock(&s.document);
            node(&document, id)
                .and_then(|id| document.shadow_root(id))
                .map(index)
        })?,
    )?;

    // What a shadow root says of itself, as numbers: its host, then 1 or
    // 0 for whether it is open, delegatesFocus, clonable and
    // serializable; or nothing for any other node.
    let s = reader(shared);
    functions.set(
        "shadowInfo",
        Function::new(ctx.clone(), move |id: u32| -> Option<Vec<u32>> {
            let document = lock(&s.document);
            let shadow = document.shadow(node(&document, id)?)?;
            Some(vec![
                index(shadow.host()),
                u32::from(shadow.mode == dom::ShadowRootMode::Open),
                u32::from(shadow.delegates_focus),
                u32::from(shadow.clonable),
                u32::from(shadow.serializable),
            ])
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "rootOf",
        Function::new(ctx.clone(), move |id: u32, composed: bool| -> Option<u32> {
            let document = lock(&s.document);
            node(&document, id).map(|id| index(document.root_of(id, composed)))
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "isConnected",
        Function::new(ctx.clone(), move |id: u32| -> bool {
            let document = lock(&s.document);
            node(&document, id).is_some_and(|id| document.is_connected(id))
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "assignedNodes",
        Function::new(ctx.clone(), move |id: u32| -> Vec<u32> {
            let document = lock(&s.document);
            node(&document, id)
                .map(|id| document.assigned_nodes(id).into_iter().map(index).collect())
                .unwrap_or_default()
        })?,
    )?;

    let s = reader(shared);
    functions.set(
        "assignedSlot",
        Function::new(ctx.clone(), move |id: u32| -> Option<u32> {
            let document = lock(&s.document);
            node(&document, id)
                .and_then(|id| document.assigned_slot(id))
                .map(index)
        })?,
    )?;
    Ok(())
}
