//! Fetching what a page needs (stylesheets, imports, scripts), several at a
//! time, and describing what fails.

use super::*;

/// An error and its causes, as one line.
pub(super) fn error_chain(error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    let mut cause = error.source();
    while let Some(error) = cause {
        message.push_str(": ");
        message.push_str(&error.to_string());
        cause = error.source();
    }
    message
}

/// How many stylesheets are fetched at once, at most. Browsers open up to
/// six connections to a server at a time.
pub(super) const PARALLEL_FETCHES: usize = 6;

/// Fetches every URL in `urls` with `fetch`, several at once, and returns
/// the results in the same order as `urls`. A result is `None` only if a
/// fetch panicked.
pub(super) fn fetch_all<T: Send>(
    urls: &[Url],
    fetch: &(impl Fn(&Url) -> T + Sync),
) -> Vec<Option<T>> {
    // The index of the next URL for a thread to take.
    let next = AtomicUsize::new(0);
    // Each thread fetches URLs until there are none left, and returns them
    // with their places in `urls`.
    let work = || {
        let mut done = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(url) = urls.get(index) else {
                return done;
            };
            done.push((index, fetch(url)));
        }
    };

    let finished: Vec<(usize, T)> = thread::scope(|scope| {
        // This thread works too, so one fewer is started. A thread that
        // can't be started just leaves more for the others.
        let helpers: Vec<_> = (1..PARALLEL_FETCHES.min(urls.len()))
            .filter_map(|_| {
                thread::Builder::new()
                    .name("termantula-fetch".to_string())
                    .spawn_scoped(scope, work)
                    .ok()
            })
            .collect();
        let mut results = work();
        for helper in helpers {
            // A helper that panicked loses its results, leaving their
            // places empty.
            if let Ok(done) = helper.join() {
                results.extend(done);
            }
        }
        results
    });
    let mut results: Vec<Option<T>> = urls.iter().map(|_| None).collect();
    for (index, result) in finished {
        results[index] = Some(result);
    }
    results
}

/// Whether a page at `page_url` may load a resource from `url`. A page from
/// the web must not read files on this computer: only a local page may load
/// local files.
/// An error and what caused it, on one line, for a page's console: such
/// as `could not fetch https://example.com/: connection refused`.
pub(super) fn describe(error: &FetchError) -> String {
    let mut text = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

/// Whether a page at `page_url` may show the image at `url`: one it may
/// load, or one carried in a `data:` URL.
pub(super) fn may_load_image(page_url: &Url, url: &Url) -> bool {
    url.scheme() == "data" || may_load(page_url, url)
}

/// How deep `@import`s may go: a stylesheet importing one that imports
/// another, and so on. Browsers have no limit but loops; this keeps a
/// server making up new stylesheets forever from stopping the page.
pub(super) const MAX_IMPORT_DEPTH: usize = 8;

/// The stylesheets `sheet` imports with `@import`, fetched relative to
/// `sheet_url`, each with the stylesheets it imports in turn, by the
/// `@import`'s URL as written. `chain` is the URLs of `sheet` and the
/// stylesheets importing it: a stylesheet that imports one of them is
/// left out, so loops end. Those that fail are left out, with a warning.
pub(super) fn load_imports(
    sheet: &Stylesheet,
    sheet_url: &Url,
    page_url: &Url,
    fetch: &(impl Fn(&Url) -> Result<String, String> + Sync),
    chain: &mut Vec<Url>,
    warnings: &mut Vec<String>,
) -> HashMap<String, Stylesheet> {
    let mut wanted = Vec::new();
    for import in &sheet.imports {
        match sheet_url.join(&import.href) {
            Ok(url) if !may_load(page_url, &url) => warnings.push(format!(
                "skipped stylesheet {}: {} stylesheets are not allowed on this page",
                import.href,
                url.scheme()
            )),
            Ok(url) if chain.contains(&url) || chain.len() >= MAX_IMPORT_DEPTH => {
                warnings.push(format!(
                    "skipped stylesheet {}: imported in a loop",
                    import.href
                ));
            }
            Ok(url) => wanted.push((import.href.clone(), url)),
            Err(_) => warnings.push(format!(
                "skipped stylesheet {}: not a valid URL",
                import.href
            )),
        }
    }
    let urls: Vec<Url> = wanted.iter().map(|(_, url)| url.clone()).collect();
    let fetched = fetch_all(&urls, fetch);
    let mut loaded = HashMap::new();
    for ((href, url), result) in wanted.into_iter().zip(fetched) {
        let css = match result.unwrap_or_else(|| Err("not fetched".to_string())) {
            Ok(css) => css,
            Err(error) => {
                warnings.push(format!("skipped stylesheet {href}: {error}"));
                continue;
            }
        };
        let imported = Stylesheet::parse(&css);
        chain.push(url.clone());
        let inner = load_imports(&imported, &url, page_url, fetch, chain, warnings);
        chain.pop();
        loaded.insert(href, imported.with_imports("", |href| inner.get(href)));
    }
    loaded
}

/// Whether a page at `page_url` may load `url`, such as a stylesheet or
/// script: from the web, or from a file if it is a file itself.
pub(super) fn may_load(page_url: &Url, url: &Url) -> bool {
    match url.scheme() {
        "http" | "https" => true,
        "file" => page_url.scheme() == "file",
        _ => false,
    }
}
