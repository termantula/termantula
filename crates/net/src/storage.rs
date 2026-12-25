//! What pages' scripts keep in the browser with `localStorage` and
//! `sessionStorage`: text values under text keys, kept apart for each
//! origin. `localStorage` is kept in a file between runs.
//! See <https://html.spec.whatwg.org/multipage/webstorage.html>

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use url::Url;

/// How much one origin may keep: 5 MiB counted in UTF-16 code units of
/// its keys and values, as JavaScript counts a string's length. Chrome and
/// Firefox allow the same.
pub const STORAGE_QUOTA: usize = 5 * 1024 * 1024;

/// One origin's items, by key.
type Items = BTreeMap<String, String>;

/// The items of every origin, by origin (see [`storage_origin`]).
#[derive(Default)]
struct Areas {
    origins: BTreeMap<String, Items>,
    /// Whether anything changed since the file was read or last written.
    changed: AtomicBool,
    /// The file the items are kept in, if any.
    file: Option<PathBuf>,
}

/// A handle on a storage area, such as the browser's `localStorage` or a
/// tab's `sessionStorage`. Cheap to clone; every clone is the same store,
/// so pages in several tabs see each other's changes.
#[derive(Clone, Default)]
pub struct Storage(Arc<Mutex<Areas>>);

impl std::fmt::Debug for Storage {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Storage").finish_non_exhaustive()
    }
}

/// Why an item could not be set: the origin would keep more than
/// [`STORAGE_QUOTA`] allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaExceeded;

impl Storage {
    /// A store kept only while the browser runs, as `sessionStorage` is.
    pub fn in_memory() -> Storage {
        Storage::default()
    }

    /// The store saved in `file` by [`Storage::save`], which it saves to
    /// from then on. Empty if there is no such file yet. If the file can't
    /// be read, says why, and starts empty; it is then left alone until a
    /// page stores something.
    pub fn load(file: PathBuf) -> (Storage, Option<String>) {
        let (origins, warning) = match std::fs::read_to_string(&file) {
            Ok(text) => (parse(&text), None),
            Err(error) if error.kind() == io::ErrorKind::NotFound => (BTreeMap::new(), None),
            Err(error) => (
                BTreeMap::new(),
                Some(format!("could not read {}: {error}", file.display())),
            ),
        };
        let areas = Areas {
            origins,
            changed: AtomicBool::new(false),
            file: Some(file),
        };
        (Storage(Arc::new(Mutex::new(areas))), warning)
    }

    /// Writes the store to the file it was loaded from, if it has one and
    /// anything changed. Only you can read the file.
    pub fn save(&self) -> io::Result<()> {
        let areas = self.lock();
        let Some(file) = &areas.file else {
            return Ok(());
        };
        if !areas.changed.swap(false, Ordering::SeqCst) {
            return Ok(());
        }
        let result = crate::write_privately(file, write(&areas.origins).as_bytes());
        if result.is_err() {
            // Try again next time.
            areas.changed.store(true, Ordering::SeqCst);
        }
        result
    }

    /// The value kept under `key` for `origin`, if any.
    pub fn get(&self, origin: &str, key: &str) -> Option<String> {
        self.lock().origins.get(origin)?.get(key).cloned()
    }

    /// Keeps `value` under `key` for `origin`, unless the origin would
    /// then keep more than [`STORAGE_QUOTA`] allows.
    pub fn set(&self, origin: &str, key: &str, value: &str) -> Result<(), QuotaExceeded> {
        let mut areas = self.lock();
        let items = areas.origins.entry(origin.to_string()).or_default();
        if items.get(key).map(String::as_str) == Some(value) {
            return Ok(());
        }
        let old = items.get(key).map_or(0, |old| units(key) + units(old));
        if size(items) - old + units(key) + units(value) > STORAGE_QUOTA {
            if items.is_empty() {
                areas.origins.remove(origin);
            }
            return Err(QuotaExceeded);
        }
        items.insert(key.to_string(), value.to_string());
        areas.changed.store(true, Ordering::SeqCst);
        Ok(())
    }

    /// Removes the item under `key` for `origin`, if there is one.
    pub fn remove(&self, origin: &str, key: &str) {
        let mut areas = self.lock();
        let Some(items) = areas.origins.get_mut(origin) else {
            return;
        };
        if items.remove(key).is_some() {
            if items.is_empty() {
                areas.origins.remove(origin);
            }
            areas.changed.store(true, Ordering::SeqCst);
        }
    }

    /// Removes every item `origin` keeps.
    pub fn clear(&self, origin: &str) {
        let mut areas = self.lock();
        if areas.origins.remove(origin).is_some() {
            areas.changed.store(true, Ordering::SeqCst);
        }
    }

    /// The keys `origin` keeps items under, in a fixed order.
    pub fn keys(&self, origin: &str) -> Vec<String> {
        self.lock()
            .origins
            .get(origin)
            .map(|items| items.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// How many items `origin` keeps.
    pub fn len(&self, origin: &str) -> usize {
        self.lock().origins.get(origin).map_or(0, BTreeMap::len)
    }

    /// Whether `origin` keeps nothing.
    pub fn is_empty(&self, origin: &str) -> bool {
        self.len(origin) == 0
    }

    /// The store, locked for this thread. If another thread panicked while
    /// holding the lock, it is still used.
    fn lock(&self) -> MutexGuard<'_, Areas> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The origin a page at `url` keeps its items under, as text, such as
/// `https://example.com`. Local files share one, `file://`, as in Chrome.
/// `None` for pages whose origin is opaque (`data:` and `about:` URLs,
/// for example), which browsers don't let use storage.
pub fn storage_origin(url: &Url) -> Option<String> {
    if url.scheme() == "file" {
        return Some("file://".to_string());
    }
    let origin = url.origin();
    origin.is_tuple().then(|| origin.ascii_serialization())
}

/// Where the viewer keeps `localStorage`: `storage.txt` in the user data
/// folder.
pub fn default_storage_file() -> Option<PathBuf> {
    Some(crate::data_folder()?.join("storage.txt"))
}

/// How long `text` is to JavaScript: its UTF-16 code units.
fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// How much `items` keeps, as [`STORAGE_QUOTA`] counts it.
fn size(items: &Items) -> usize {
    items
        .iter()
        .map(|(key, value)| units(key) + units(value))
        .sum()
}

/// The text of the storage file: a comment, then a line for each item,
/// its origin, key and value separated by tabs. Tabs, line breaks and
/// backslashes in them are written as `\t`, `\n`, `\r` and `\\`.
fn write(origins: &BTreeMap<String, Items>) -> String {
    let mut text = String::from(
        "# What sites keep with localStorage: origin, key and value, separated by tabs.\n",
    );
    for (origin, items) in origins {
        for (key, value) in items {
            text.push_str(&format!(
                "{}\t{}\t{}\n",
                escape(origin),
                escape(key),
                escape(value)
            ));
        }
    }
    text
}

/// Reads what [`write`] writes. Comments, blank lines and lines it doesn't
/// understand are skipped.
fn parse(text: &str) -> BTreeMap<String, Items> {
    let mut origins: BTreeMap<String, Items> = BTreeMap::new();
    for line in text.lines() {
        if line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        if let [origin, key, value] = fields[..] {
            origins
                .entry(unescape(origin))
                .or_default()
                .insert(unescape(key), unescape(value));
        }
    }
    origins
}

fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '\t' => escaped.push_str("\\t"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            other => escaped.push(other),
        }
    }
    escaped
}

fn unescape(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut characters = text.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            plain.push(character);
            continue;
        }
        match characters.next() {
            Some('t') => plain.push('\t'),
            Some('n') => plain.push('\n'),
            Some('r') => plain.push('\r'),
            Some(other) => plain.push(other),
            None => plain.push('\\'),
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: &str = "https://example.com";

    #[test]
    fn items_are_kept_apart_for_each_origin() {
        let storage = Storage::in_memory();
        storage.set(ORIGIN, "a", "1").expect("fits");
        storage.set(ORIGIN, "b", "2").expect("fits");
        storage
            .set("https://other.example", "a", "other")
            .expect("fits");
        assert_eq!(storage.get(ORIGIN, "a").as_deref(), Some("1"));
        assert_eq!(storage.keys(ORIGIN), ["a", "b"]);
        assert_eq!(storage.len("https://other.example"), 1);
        storage.remove(ORIGIN, "a");
        assert_eq!(storage.get(ORIGIN, "a"), None);
        storage.clear(ORIGIN);
        assert!(storage.is_empty(ORIGIN));
        assert_eq!(
            storage.get("https://other.example", "a").as_deref(),
            Some("other")
        );
    }

    #[test]
    fn an_origin_can_keep_five_mebibytes() {
        let storage = Storage::in_memory();
        let big = "x".repeat(STORAGE_QUOTA - 2);
        storage.set(ORIGIN, "a", &big).expect("just fits");
        assert_eq!(storage.set(ORIGIN, "b", "y"), Err(QuotaExceeded));
        // Replacing an item counts only the new value.
        storage.set(ORIGIN, "a", "small").expect("fits");
        storage.set(ORIGIN, "b", "y").expect("fits now");
        // Lengths are counted as JavaScript counts them: 😀 is two units.
        storage.clear(ORIGIN);
        let emoji = "😀".repeat(STORAGE_QUOTA / 2);
        assert_eq!(storage.set(ORIGIN, "k", &emoji), Err(QuotaExceeded));
        assert!(storage.is_empty(ORIGIN));
    }

    #[test]
    fn origins_are_scheme_host_and_port() {
        let origin = |address: &str| storage_origin(&Url::parse(address).expect("valid URL"));
        assert_eq!(
            origin("https://example.com/a/b?c#d").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            origin("http://example.com:8080/").as_deref(),
            Some("http://example.com:8080")
        );
        assert_eq!(origin("file:///tmp/a.html").as_deref(), Some("file://"));
        assert_eq!(origin("data:text/html,hi"), None);
        assert_eq!(origin("about:blank"), None);
    }

    #[test]
    fn the_store_is_written_to_its_file_and_read_back() {
        let folder =
            std::env::temp_dir().join(format!("termantula-storage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let file = folder.join("storage.txt");
        let (storage, warning) = Storage::load(file.clone());
        assert_eq!(warning, None);
        assert_eq!(storage.lock().file.as_deref(), Some(file.as_path()));
        // Nothing changed: no file is written.
        storage.save().expect("saves");
        assert!(!file.exists());
        let awkward = "tab\there\nline \\ back\\slash\r";
        storage.set(ORIGIN, "key\twith tab", awkward).expect("fits");
        storage.set("file://", "k", "").expect("fits");
        storage.save().expect("saves");

        let (again, warning) = Storage::load(file.clone());
        assert_eq!(warning, None);
        assert_eq!(again.get(ORIGIN, "key\twith tab").as_deref(), Some(awkward));
        assert_eq!(again.get("file://", "k").as_deref(), Some(""));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
