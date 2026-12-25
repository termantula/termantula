//! The viewport as scripts see it: the native functions `matchMedia`,
//! `innerWidth` and the like are built on (see view.js).
//! See <https://drafts.csswg.org/cssom-view/>

use std::sync::Arc;

use rquickjs::{Ctx, Function, Object};

use crate::dom::Shared;
use crate::lock;

/// The JavaScript for `matchMedia`, `innerWidth` and `resize`.
pub(crate) const VIEW_JS: &str = include_str!("view.js");

/// Adds the viewport's native functions to `functions`.
pub(crate) fn install<'js>(
    ctx: &Ctx<'js>,
    functions: &Object<'js>,
    shared: &Arc<Shared>,
) -> rquickjs::Result<()> {
    // Whether a media query list (`(min-width: 600px)`, `print`...)
    // matches, as it would in a stylesheet. Scripts are running, so
    // `(scripting: enabled)` does.
    let s = Arc::clone(shared);
    functions.set(
        "matchesMedia",
        Function::new(ctx.clone(), move |query: String| -> bool {
            let viewport = style::Viewport {
                scripting: true,
                ..*lock(&s.viewport)
            };
            style::MediaQueryList::parse(&query).matches(&viewport)
        })?,
    )?;

    // The viewport's width and height, in CSS pixels.
    let s = Arc::clone(shared);
    functions.set(
        "viewportSize",
        Function::new(ctx.clone(), move || -> Vec<f64> {
            let viewport = lock(&s.viewport);
            vec![f64::from(viewport.width), f64::from(viewport.height)]
        })?,
    )?;
    Ok(())
}
