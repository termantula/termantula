//! A page's stylesheets as they stand, for the cascade and for scripts:
//! one for each `<style>` element and each loaded `<link rel=stylesheet>`
//! in the document, in document order, with the rules scripts add to them
//! (`insertRule`) and take away (`deleteRule`).
//!
//! A sheet is made from its element's CSS, and kept, with what scripts
//! did to it, until that CSS changes or the element leaves the page; then
//! it is made again from the CSS, as in browsers.
//! See <https://drafts.csswg.org/cssom/#css-style-sheets>

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use dom::{Document, NodeId};
use rquickjs::{Ctx, Function, Object};
use style::{StyleSource, Stylesheet};

use crate::dom::{Shared, index, node};
use crate::lock;

/// The JavaScript for the CSS object model: `CSSStyleSheet` and the rest.
pub(crate) const CSSOM_JS: &str = include_str!("cssom.js");

/// Adds the functions cssom.js is built on to `functions`. Those that
/// change a sheet give the name of the `DOMException` to throw, or `null`.
pub(crate) fn install<'js>(
    ctx: &Ctx<'js>,
    functions: &Object<'js>,
    shared: &Arc<Shared>,
) -> rquickjs::Result<()> {
    // `CSS.supports`: whether a declaration, or an `@supports` condition,
    // is one the browser understands.
    functions.set(
        "supportsDeclaration",
        Function::new(ctx.clone(), |property: String, value: String| {
            style::supports_declaration(&property, &value)
        })?,
    )?;
    functions.set(
        "supportsCondition",
        Function::new(ctx.clone(), |condition: String| {
            style::supports_condition(&condition)
        })?,
    )?;

    // The elements whose sheets the page has, in order.
    let s = Arc::clone(shared);
    functions.set(
        "sheetOwners",
        Function::new(ctx.clone(), move || -> Vec<u32> {
            let document = lock(&s.document);
            let owners = lock(&s.rendering).sheets.owners(&document);
            owners.into_iter().map(index).collect()
        })?,
    )?;

    // The text of each rule of element `id`'s sheet, or `null` if it has
    // none.
    let s = Arc::clone(shared);
    functions.set(
        "sheetRules",
        Function::new(ctx.clone(), move |id: u32| -> Option<Vec<String>> {
            let document = lock(&s.document);
            let owner = node(&document, id)?;
            lock(&s.rendering).sheets.rules(&document, owner)
        })?,
    )?;

    // Puts `text`, a rule, into element `id`'s sheet at `at`.
    let s = Arc::clone(shared);
    functions.set(
        "insertSheetRule",
        Function::new(
            ctx.clone(),
            move |id: u32, text: String, at: u32| -> Option<&'static str> {
                let document = lock(&s.document);
                let Some(owner) = node(&document, id) else {
                    return Some(SheetError::NoSheet.name());
                };
                let at = usize::try_from(at).unwrap_or(usize::MAX);
                let mut rendering = lock(&s.rendering);
                let result = rendering.sheets.insert(&document, owner, &text, at);
                changed(&s, &mut rendering, result)
            },
        )?,
    )?;

    // Takes the rule at `at` out of element `id`'s sheet.
    let s = Arc::clone(shared);
    functions.set(
        "deleteSheetRule",
        Function::new(
            ctx.clone(),
            move |id: u32, at: u32| -> Option<&'static str> {
                let document = lock(&s.document);
                let Some(owner) = node(&document, id) else {
                    return Some(SheetError::NoSheet.name());
                };
                let at = usize::try_from(at).unwrap_or(usize::MAX);
                let mut rendering = lock(&s.rendering);
                let result = rendering.sheets.delete(&document, owner, at);
                changed(&s, &mut rendering, result)
            },
        )?,
    )
}

/// After a change to a sheet that gave `result`: if it was made, the page
/// is to be styled again. The name of the `DOMException` to throw if it
/// wasn't, or `None`.
fn changed(
    shared: &Shared,
    rendering: &mut crate::rendering::Rendering,
    result: Result<(), SheetError>,
) -> Option<&'static str> {
    match result {
        Ok(()) => {
            shared.changed.store(true, Ordering::Relaxed);
            rendering.forget_styles();
            None
        }
        Err(error) => Some(error.name()),
    }
}

/// Why a script's change to a sheet was refused, named as the
/// `DOMException` browsers throw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SheetError {
    /// The text isn't one rule.
    Syntax,
    /// There is no rule at that index.
    IndexSize,
    /// The element has no sheet.
    NoSheet,
}

impl SheetError {
    /// The `DOMException`'s name.
    pub(crate) fn name(self) -> &'static str {
        match self {
            SheetError::Syntax => "SyntaxError",
            SheetError::IndexSize => "IndexSizeError",
            SheetError::NoSheet => "InvalidStateError",
        }
    }
}

/// The page's stylesheets, by the element each comes from (its owner).
#[derive(Debug, Default)]
pub(crate) struct Sheets {
    /// The CSS of each linked stylesheet, by its `<link>`, once the browser
    /// has loaded them. Until then, and for links it couldn't load or that
    /// were added since, links have no sheet.
    linked: Option<HashMap<NodeId, String>>,
    /// The stylesheets each sheet imports, loaded, by its owner and then by
    /// the `@import`'s URL as written.
    imported: HashMap<NodeId, Arc<Imported>>,
    /// Each sheet, by its owner.
    owned: HashMap<NodeId, Sheet>,
    /// The owners in document order, as last found.
    order: Vec<NodeId>,
    /// Whether `order` is up to date: the document hasn't changed since it
    /// was found.
    found: bool,
    /// The sheets in order, for the cascade, as last put together.
    list: Option<Arc<Vec<Stylesheet>>>,
}

/// The stylesheets a sheet imports, by the `@import`'s URL as written.
pub type Imported = HashMap<String, Stylesheet>;

/// One stylesheet.
#[derive(Debug)]
struct Sheet {
    /// The CSS it was made from, and its element's `media` attribute: if
    /// the element's change, it is made again.
    css: String,
    media: String,
    /// All its rules, parsed, for the cascade.
    parsed: Stylesheet,
    /// Its top-level rules, as text and parsed, once a script has asked
    /// for them or changed them.
    rules: Option<Vec<(String, Stylesheet)>>,
    /// The stylesheets it imports, which the browser loaded.
    imported: Arc<Imported>,
}

impl Sheet {
    /// A sheet made from `css`, for `media`, with the rules of the
    /// stylesheets it imports, from `imported`.
    fn new(css: String, media: String, imported: Arc<Imported>) -> Sheet {
        let parsed = Stylesheet::parse_for_media(&css, &media)
            .with_imports(&media, |href| imported.get(href));
        Sheet {
            parsed,
            css,
            media,
            rules: None,
            imported,
        }
    }

    /// Its top-level rules, split from its CSS if they weren't.
    fn rules(&mut self) -> &mut Vec<(String, Stylesheet)> {
        let media = &self.media;
        let css = &self.css;
        self.rules.get_or_insert_with(|| {
            style::split_rules(css)
                .into_iter()
                .map(|text| {
                    let parsed = Stylesheet::parse_for_media(&text, media);
                    (text, parsed)
                })
                .collect()
        })
    }

    /// Puts `parsed` together again from its rules, after a change.
    fn reparse(&mut self) {
        let mut sheet = Stylesheet::default();
        for (_, parsed) in self.rules().iter() {
            sheet.append(parsed);
        }
        let imported = &self.imported;
        self.parsed = sheet.with_imports(&self.media, |href| imported.get(href));
    }
}

impl Sheets {
    /// Notes that the document may have changed: its sheets are found
    /// again when next asked for.
    pub(crate) fn forget(&mut self) {
        self.found = false;
        self.list = None;
    }

    /// Takes the CSS of the page's linked stylesheets, by their `<link>`
    /// elements, once the browser has loaded them.
    pub(crate) fn set_linked(&mut self, linked: HashMap<NodeId, String>) {
        self.linked = Some(linked);
        self.forget();
    }

    /// Takes the stylesheets the page's sheets import, by the element each
    /// importing sheet comes from, once the browser has loaded them.
    pub(crate) fn set_imported(&mut self, imported: HashMap<NodeId, Imported>) {
        self.imported = imported
            .into_iter()
            .map(|(owner, sheets)| (owner, Arc::new(sheets)))
            .collect();
        // Sheets already made take them, keeping what scripts did to them.
        for (owner, sheet) in &mut self.owned {
            if let Some(imported) = self.imported.get(owner) {
                sheet.imported = imported.clone();
                sheet.reparse();
            }
        }
        self.forget();
    }

    /// The page's stylesheets in order, for the cascade.
    pub(crate) fn list(&mut self, document: &Document) -> Arc<Vec<Stylesheet>> {
        self.find(document);
        if let Some(list) = &self.list {
            return Arc::clone(list);
        }
        let list: Vec<Stylesheet> = self
            .order
            .iter()
            .filter_map(|owner| self.owned.get(owner))
            .map(|sheet| sheet.parsed.clone())
            .collect();
        let list = Arc::new(list);
        self.list = Some(Arc::clone(&list));
        list
    }

    /// The owners of the page's stylesheets, in order: for
    /// `document.styleSheets`.
    pub(crate) fn owners(&mut self, document: &Document) -> Vec<NodeId> {
        self.find(document);
        self.order.clone()
    }

    /// The text of each top-level rule of `owner`'s sheet, or `None` if it
    /// has none.
    pub(crate) fn rules(&mut self, document: &Document, owner: NodeId) -> Option<Vec<String>> {
        self.find(document);
        let sheet = self.owned.get_mut(&owner)?;
        Some(sheet.rules().iter().map(|(text, _)| text.clone()).collect())
    }

    /// Puts `text`, one rule, into `owner`'s sheet at `index`.
    pub(crate) fn insert(
        &mut self,
        document: &Document,
        owner: NodeId,
        text: &str,
        index: usize,
    ) -> Result<(), SheetError> {
        self.find(document);
        let sheet = self.owned.get_mut(&owner).ok_or(SheetError::NoSheet)?;
        let mut split = style::split_rules(text);
        let rule = match (split.pop(), split.is_empty()) {
            (Some(rule), true) => rule,
            _ => return Err(SheetError::Syntax),
        };
        let parsed = Stylesheet::parse_for_media(&rule, &sheet.media);
        let rules = sheet.rules();
        if index > rules.len() {
            return Err(SheetError::IndexSize);
        }
        rules.insert(index, (rule, parsed));
        sheet.reparse();
        self.list = None;
        Ok(())
    }

    /// Takes the rule at `index` out of `owner`'s sheet.
    pub(crate) fn delete(
        &mut self,
        document: &Document,
        owner: NodeId,
        index: usize,
    ) -> Result<(), SheetError> {
        self.find(document);
        let sheet = self.owned.get_mut(&owner).ok_or(SheetError::NoSheet)?;
        let rules = sheet.rules();
        if index >= rules.len() {
            return Err(SheetError::IndexSize);
        }
        rules.remove(index);
        sheet.reparse();
        self.list = None;
        Ok(())
    }

    /// Finds the page's sheets again, if the document may have changed:
    /// a sheet whose CSS is the same is kept, with what scripts did to it;
    /// one that is new, or whose CSS changed, is made from its CSS; those
    /// whose element has left the page are forgotten.
    fn find(&mut self, document: &Document) {
        if self.found {
            return;
        }
        let mut order = Vec::new();
        let mut owned = HashMap::new();
        for (owner, source) in style::style_sources_with_owners(document) {
            let (css, media) = match source {
                StyleSource::Inline { css, media } => (css, media),
                StyleSource::Link { media, .. } => {
                    match self.linked.as_ref().and_then(|linked| linked.get(&owner)) {
                        Some(css) => (css.clone(), media),
                        None => continue,
                    }
                }
            };
            let sheet = match self.owned.remove(&owner) {
                Some(sheet) if sheet.css == css && sheet.media == media => sheet,
                _ => {
                    let imported = self.imported.get(&owner).cloned().unwrap_or_default();
                    Sheet::new(css, media, imported)
                }
            };
            owned.insert(owner, sheet);
            order.push(owner);
        }
        self.owned = owned;
        self.order = order;
        self.found = true;
        self.list = None;
    }
}
