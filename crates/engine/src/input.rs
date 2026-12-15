//! What the reader does to a page: typing in form fields, checking boxes,
//! choosing options, resetting forms and clicking.

use super::*;

impl Page {
    /// Sets the value of text field or textarea `id`, as if typed. If
    /// that changed it, the page's scripts hear `input` and `change`.
    /// Values don't change any style, so the page is restyled only if the
    /// scripts change it.
    pub fn set_value(&mut self, id: NodeId, value: &str) {
        let before = self.document.value(id);
        self.document.set_value(id, value);
        if self.document.value(id) != before {
            self.changed(id);
        }
    }

    /// Checks or unchecks checkbox or radio button `id` (see
    /// [`Document::set_checked`]), and restyles the page, for `:checked`.
    pub fn set_checked(&mut self, id: NodeId, checked: bool) {
        self.document.set_checked(id, checked);
        self.restyle();
    }

    /// Chooses `option` in `<select>` `select` (see
    /// [`Document::choose_option`]), and restyles the page, for `:checked`.
    /// If that changed which are chosen, the page's scripts hear `input`
    /// and `change`.
    pub fn choose_option(&mut self, select: NodeId, option: NodeId) {
        let chosen = |document: &Document| -> Vec<NodeId> {
            let options = document.select_options(select);
            options
                .iter()
                .filter(|option| option.selected)
                .map(|option| option.node)
                .collect()
        };
        let before = chosen(&self.document);
        self.document.choose_option(select, option);
        self.restyle();
        if chosen(&self.document) != before {
            self.changed(select);
        }
    }

    /// Tells the page's scripts, if they run, that you changed form field
    /// `id`.
    pub(super) fn changed(&mut self, id: NodeId) {
        if let Some(engine) = &mut self.scripts {
            engine.changed(id, &mut self.document);
            self.after_scripts();
        }
    }

    /// Puts form `form`'s controls back as the page had them, and restyles
    /// the page.
    pub fn reset_form(&mut self, form: NodeId) {
        self.document.reset_form(form);
        self.restyle();
    }

    /// Clicks `node`: tells the page's scripts, if they run, and restyles
    /// the page if they changed it. Its listeners may cancel the click, so
    /// check [`Clicked::go_on`] before doing what the click does.
    ///
    /// A checkbox or radio button is checked (or unchecked) by the click
    /// itself, before its listeners hear of it, as the HTML standard says:
    /// if they cancel the click, it is put back.
    pub fn click(&mut self, node: NodeId) -> Clicked {
        let Some(engine) = &mut self.scripts else {
            let toggled = match self.document.control(node) {
                Some(Control::Checkbox) => {
                    let checked = self.document.checked(node);
                    self.set_checked(node, !checked);
                    true
                }
                Some(Control::Radio) => {
                    self.set_checked(node, true);
                    true
                }
                _ => false,
            };
            return Clicked {
                go_on: true,
                changed: toggled,
            };
        };
        let go_on = engine.click(node, &mut self.document);
        let changed = self.after_scripts();
        Clicked { go_on, changed }
    }
}
