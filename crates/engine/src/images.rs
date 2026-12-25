//! The page's images: which to fetch, and laying the page out again as they
//! load or fail.

use super::*;

impl Page {
    /// Shows the page's images (`shown`), or their `alt` text. They are
    /// not shown at first, as `--dump` draws no images. Shown, an image is
    /// a blank box until it has loaded (see [`Page::image_loaded`]), or
    /// its `alt` text if its size isn't known until then.
    pub fn set_images_shown(&mut self, shown: bool) {
        self.images.shown = shown;
        self.tell_images();
    }

    /// Tells the page's scripts what is known of its images, which the
    /// sizes of its elements depend on.
    pub(super) fn tell_images(&mut self) {
        if let Some(engine) = &mut self.scripts {
            engine.set_images(self.images.clone());
        }
    }

    /// The addresses of the images the page shows, in the order they
    /// appear, each once: those to fetch. (Hidden images are left out, and
    /// so are those the page may not load, such as local files on a web
    /// page.)
    pub fn image_sources(&self) -> Vec<Url> {
        let shown = layout::Images {
            shown: true,
            ..self.images.clone()
        };
        let tree = layout::build_box_tree_with_images(&self.document, &self.styles, &shown);
        let base = paint::document_base_url(&self.document, &self.address);
        let mut sources: Vec<Url> = Vec::new();
        let mut stack: Vec<layout::BoxId> = tree.root().into_iter().collect();
        while let Some(id) = stack.pop() {
            let layout_box = tree.get(id);
            if let Some(image) = &layout_box.image
                && let Ok(url) = base.join(&image.src)
                && may_load_image(&self.url, &url)
                && !sources.contains(&url)
            {
                sources.push(url);
            }
            stack.extend(layout_box.positioned.iter().rev().map(|&(_, id)| id));
            stack.extend(layout_box.children.iter().rev());
        }
        sources
    }

    /// Notes that the image at `url` has loaded, and is `width` by
    /// `height` pixels: the page is laid out with it from now on. Returns
    /// whether that changes anything (it doesn't if this was known).
    pub fn image_loaded(&mut self, url: &Url, width: u32, height: u32) -> bool {
        let size = (width as f32, height as f32);
        let mut newly = Vec::new();
        for (src, elements) in self.images_at(url) {
            self.images.failed.remove(&src);
            if self.images.sizes.insert(src, size) != Some(size) {
                newly.extend(elements);
            }
        }
        self.images_settled(&newly, "load")
    }

    /// Notes that the image at `url` could not be loaded: it is shown as
    /// its `alt` text. Returns whether that changes anything.
    pub fn image_failed(&mut self, url: &Url) -> bool {
        let mut newly = Vec::new();
        for (src, elements) in self.images_at(url) {
            if self.images.failed.insert(src) {
                newly.extend(elements);
            }
        }
        self.images_settled(&newly, "error")
    }

    /// Tells the scripts that the images of `elements` have loaded (`kind`
    /// is `load`) or failed to (`error`), with that event at each. Returns
    /// whether the page changed: if there were any, it is drawn with them.
    /// See <https://html.spec.whatwg.org/multipage/images.html#updating-the-image-data>
    pub(super) fn images_settled(&mut self, elements: &[NodeId], kind: &str) -> bool {
        if elements.is_empty() {
            return false;
        }
        self.tell_images();
        if let Some(engine) = &mut self.scripts {
            for &element in elements {
                engine.fire(element, kind, &mut self.document);
            }
            self.after_scripts();
        }
        true
    }

    /// The `src` attributes, as written, of the page's images whose address
    /// is `url`, each with the `<img>` elements that have it.
    pub(super) fn images_at(&self, url: &Url) -> Vec<(String, Vec<NodeId>)> {
        let base = paint::document_base_url(&self.document, &self.address);
        let document = &self.document;
        let mut found: Vec<(String, Vec<NodeId>)> = Vec::new();
        let mut stack = vec![document.root()];
        while let Some(id) = stack.pop() {
            let node = document.node(id);
            if let Some(element) = node.as_element()
                && element.name() == "img"
                && let Some(src) = element.attribute("src").map(str::trim)
                && base.join(src).as_ref() == Ok(url)
            {
                match found.iter_mut().find(|(known, _)| known == src) {
                    Some((_, elements)) => elements.push(id),
                    None => found.push((src.to_string(), vec![id])),
                }
            }
            stack.extend(node.children().iter().rev());
        }
        found
    }
}
