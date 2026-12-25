//! `localStorage` and `sessionStorage`: the native functions storage.js
//! is built on. They keep items for the page's origin in the stores the
//! browser gave (see [`crate::Scripts::set_storage`]).
//! See <https://html.spec.whatwg.org/multipage/webstorage.html>

use std::sync::Arc;

use rquickjs::{Ctx, Function, Object};

use crate::dom::Shared;
use crate::lock;

/// The JavaScript for `Storage`, `localStorage` and `sessionStorage`.
pub(crate) const STORAGE_JS: &str = include_str!("storage.js");

/// The store `area` names, `0` for `localStorage` and `1` for
/// `sessionStorage`, and the origin its items are kept under: `None` for a
/// page whose origin may not use storage, or before the browser has said
/// where the page is.
fn area(shared: &Shared, area: u32) -> Option<(net::Storage, String)> {
    let origin = net::storage_origin(&lock(&shared.urls).as_ref()?.page)?;
    let stores = lock(&shared.storage);
    let store = stores.get(usize::try_from(area).ok()?)?.clone();
    Some((store, origin))
}

/// Adds the storage functions to `functions`.
pub(crate) fn install<'js>(
    ctx: &Ctx<'js>,
    functions: &Object<'js>,
    shared: &Arc<Shared>,
) -> rquickjs::Result<()> {
    // Whether the page may use storage at all.
    let s = Arc::clone(shared);
    functions.set(
        "storageAllowed",
        Function::new(ctx.clone(), move || area(&s, 0).is_some())?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "storageGet",
        Function::new(ctx.clone(), move |which: u32, key: String| {
            let (store, origin) = area(&s, which)?;
            store.get(&origin, &key)
        })?,
    )?;

    // Whether the item was kept: false if the origin's quota is used up.
    let s = Arc::clone(shared);
    functions.set(
        "storageSet",
        Function::new(
            ctx.clone(),
            move |which: u32, key: String, value: String| match area(&s, which) {
                Some((store, origin)) => store.set(&origin, &key, &value).is_ok(),
                None => true,
            },
        )?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "storageRemove",
        Function::new(ctx.clone(), move |which: u32, key: String| {
            if let Some((store, origin)) = area(&s, which) {
                store.remove(&origin, &key);
            }
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "storageClear",
        Function::new(ctx.clone(), move |which: u32| {
            if let Some((store, origin)) = area(&s, which) {
                store.clear(&origin);
            }
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "storageKeys",
        Function::new(ctx.clone(), move |which: u32| -> Vec<String> {
            area(&s, which)
                .map(|(store, origin)| store.keys(&origin))
                .unwrap_or_default()
        })?,
    )?;

    let s = Arc::clone(shared);
    functions.set(
        "storageLength",
        Function::new(ctx.clone(), move |which: u32| -> u32 {
            area(&s, which).map_or(0, |(store, origin)| {
                u32::try_from(store.len(&origin)).unwrap_or(u32::MAX)
            })
        })?,
    )?;
    Ok(())
}
