//! The cookie jar: the cookies servers set, sent back to them with later
//! requests, and kept in a file between runs.
//! See https://datatracker.ietf.org/doc/html/rfc6265

use std::fs;
use std::io::{self, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use cookie_store::{CookieStore, RawCookie};
use reqwest::header::HeaderValue;
use url::Url;

/// The cookies of a [`Client`](crate::Client). Several threads may use a
/// client at once, so the store is behind a lock.
pub(crate) struct Jar {
    store: Mutex<CookieStore>,
    /// Whether a cookie has been set or removed since the jar was loaded
    /// or saved.
    changed: AtomicBool,
}

impl Jar {
    /// An empty jar.
    pub(crate) fn new() -> Jar {
        Jar::holding(CookieStore::new())
    }

    fn holding(store: CookieStore) -> Jar {
        Jar {
            store: Mutex::new(store),
            changed: AtomicBool::new(false),
        }
    }

    /// The jar saved in `file`. An empty jar if there is no such file yet.
    /// A file that can't be read as cookies is moved aside (to
    /// `cookies.json.broken`) and an empty jar returned, with a warning.
    pub(crate) fn load(file: &Path) -> (Jar, Option<String>) {
        let opened = match fs::File::open(file) {
            Ok(opened) => opened,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return (Jar::new(), None),
            Err(error) => {
                let warning = format!("could not read {}: {error}", file.display());
                return (Jar::new(), Some(warning));
            }
        };
        match cookie_store::serde::json::load(BufReader::new(opened)) {
            Ok(store) => (Jar::holding(store), None),
            Err(error) => {
                let aside = file.with_extension("json.broken");
                let _ = fs::rename(file, &aside);
                let warning = format!(
                    "could not read the cookies in {} ({error}); moved it to {}",
                    file.display(),
                    aside.display()
                );
                (Jar::new(), Some(warning))
            }
        }
    }

    /// Saves the cookies that last beyond this run (those with an expiry
    /// date) to `file`, if any changed. Cookies that end when the browser
    /// closes are not saved. Only you can read the file.
    pub(crate) fn save(&self, file: &Path) -> io::Result<()> {
        if !self.changed.swap(false, Ordering::SeqCst) {
            return Ok(());
        }
        let mut json = Vec::new();
        {
            let store = self.lock();
            cookie_store::serde::json::save(&store, &mut json).map_err(io::Error::other)?;
        }
        let result = write_privately(file, &json);
        if result.is_err() {
            // Try again next time.
            self.changed.store(true, Ordering::SeqCst);
        }
        result
    }

    /// The store, locked for this thread. If another thread panicked while
    /// holding the lock, the store is still used: at worst a cookie is
    /// half-updated, which is better than losing them all.
    fn lock(&self) -> std::sync::MutexGuard<'_, CookieStore> {
        self.store
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// reqwest asks the jar which cookies to send with each request, and hands
/// it the `Set-Cookie` headers of each response, redirects included.
impl reqwest::cookie::CookieStore for Jar {
    fn set_cookies(&self, cookie_headers: &mut dyn Iterator<Item = &HeaderValue>, url: &Url) {
        let mut store = self.lock();
        for header in cookie_headers {
            let Ok(text) = header.to_str() else {
                continue;
            };
            if !allowed_domain(text, url) {
                continue;
            }
            // Cookies the store rejects (for another domain, say) are
            // skipped, as browsers do.
            if store.parse(text, url).is_ok() {
                self.changed.store(true, Ordering::SeqCst);
            }
        }
    }

    fn cookies(&self, url: &Url) -> Option<HeaderValue> {
        let store = self.lock();
        // Cookies for longer paths go first, as RFC 6265 says; then by
        // name, so the order is always the same.
        // See https://datatracker.ietf.org/doc/html/rfc6265#section-5.4
        let mut cookies = store.matches(url);
        cookies.sort_by(|a, b| {
            let path = |cookie: &cookie_store::Cookie| String::from(&cookie.path).len();
            path(b).cmp(&path(a)).then_with(|| a.name().cmp(b.name()))
        });
        let header = cookies
            .iter()
            .map(|cookie| format!("{}={}", cookie.name(), cookie.value()))
            .collect::<Vec<_>>()
            .join("; ");
        if header.is_empty() {
            return None;
        }
        HeaderValue::from_str(&header).ok()
    }
}

/// Whether a `Set-Cookie` header from `url` may be stored, as far as its
/// `Domain` goes. A cookie for a whole top-level domain (`Domain=com`)
/// would be sent to every site in it, so it is refused, unless it comes
/// from that very host (such as `localhost`).
///
/// Browsers refuse every "public suffix", such as `co.uk` and
/// `github.io`, from a list of them; that list is not used here.
fn allowed_domain(header: &str, url: &Url) -> bool {
    let Ok(cookie) = RawCookie::parse(header) else {
        return true;
    };
    match cookie.domain() {
        Some(domain) => {
            let domain = domain.trim_start_matches('.');
            domain.contains('.')
                || url
                    .host_str()
                    .is_some_and(|host| host.eq_ignore_ascii_case(domain))
        }
        None => true,
    }
}

/// Writes `contents` to `file`, readable and writable only by you (on
/// Unix), creating its folder if needed. The file is written under another
/// name, then renamed, so a crash never leaves half a file.
fn write_privately(file: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        create_private_folder(folder)?;
    }
    let temporary = file.with_extension("json.new");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut writer = options.open(&temporary)?;
    writer.write_all(contents)?;
    writer.sync_all()?;
    fs::rename(&temporary, file)
}

/// Creates `folder` and its parents, if they don't exist, readable only by
/// you (on Unix).
fn create_private_folder(folder: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(folder)
}

/// Where the viewer keeps its cookies: `termantula/cookies.json` in the
/// folder for user data, `$XDG_DATA_HOME` (`~/.local/share` if not set).
/// On Windows, without those, it is under `%APPDATA%`. `None` if none of
/// these is known.
pub fn default_cookie_file() -> Option<PathBuf> {
    let absolute = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let data = absolute("XDG_DATA_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".local/share")))
        .or_else(|| absolute("APPDATA"))?;
    Some(data.join("termantula").join("cookies.json"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::cookie::CookieStore as _;

    fn url(address: &str) -> Url {
        Url::parse(address).expect("valid URL")
    }

    /// Hands `headers` to `jar` as a response from `from` would.
    fn receive(jar: &Jar, from: &str, headers: &[&str]) {
        let values: Vec<HeaderValue> = headers
            .iter()
            .map(|header| HeaderValue::from_str(header).expect("valid header"))
            .collect();
        jar.set_cookies(&mut values.iter(), &url(from));
    }

    /// The Cookie header `jar` sends to `to`.
    fn sent(jar: &Jar, to: &str) -> String {
        jar.cookies(&url(to))
            .and_then(|value| value.to_str().map(str::to_string).ok())
            .unwrap_or_default()
    }

    #[test]
    fn cookies_go_back_to_the_site_that_set_them() {
        let jar = Jar::new();
        receive(
            &jar,
            "https://example.com/login",
            &[
                "session=abc; Path=/",
                "theme=dark; Domain=example.com",
                "admin=1; Path=/admin",
            ],
        );
        assert_eq!(
            sent(&jar, "https://example.com/"),
            "session=abc; theme=dark"
        );
        assert_eq!(sent(&jar, "https://www.example.com/"), "theme=dark");
        assert_eq!(sent(&jar, "https://example.org/"), "");
    }

    #[test]
    fn secure_cookies_only_go_over_https() {
        let jar = Jar::new();
        receive(&jar, "https://example.com/", &["id=1; Secure"]);
        assert_eq!(sent(&jar, "http://example.com/"), "");
        assert_eq!(sent(&jar, "https://example.com/"), "id=1");
    }

    #[test]
    fn cookies_for_other_sites_or_whole_top_level_domains_are_refused() {
        let jar = Jar::new();
        receive(
            &jar,
            "https://evil.example/",
            &[
                "a=1; Domain=com",
                "b=2; Domain=.org",
                "c=3; Domain=bank.example",
            ],
        );
        assert_eq!(sent(&jar, "https://bank.com/"), "");
        assert_eq!(sent(&jar, "https://bank.org/"), "");
        assert_eq!(sent(&jar, "https://bank.example/"), "");

        receive(&jar, "http://localhost/", &["d=4; Domain=localhost"]);
        assert_eq!(sent(&jar, "http://localhost/"), "d=4");
    }

    #[test]
    fn expired_cookies_are_removed() {
        let jar = Jar::new();
        receive(&jar, "https://example.com/", &["id=1"]);
        receive(
            &jar,
            "https://example.com/",
            &["id=gone; Expires=Thu, 01 Jan 1970 00:00:00 GMT"],
        );
        assert_eq!(sent(&jar, "https://example.com/"), "");
    }

    /// A new, empty folder for one test.
    fn test_folder(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("termantula-cookies-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn lasting_cookies_are_saved_and_loaded_again() {
        let folder = test_folder("save");
        let file = folder.join("termantula").join("cookies.json");
        let jar = Jar::new();
        receive(
            &jar,
            "https://example.com/",
            &[
                "lasting=1; Max-Age=3600",
                "session=2",
                "expired=3; Max-Age=0",
            ],
        );
        jar.save(&file).expect("save");

        let (loaded, warning) = Jar::load(&file);
        assert_eq!(warning, None);
        assert_eq!(
            sent(&loaded, "https://example.com/"),
            "lasting=1",
            "session cookies end with the browser"
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| {
                fs::metadata(path)
                    .map(|metadata| metadata.permissions().mode() & 0o777)
                    .expect("metadata")
            };
            assert_eq!(mode(&file), 0o600, "only you can read the cookies");
            assert_eq!(mode(&folder.join("termantula")), 0o700);
        }
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn nothing_is_written_if_nothing_changed() {
        let folder = test_folder("unchanged");
        let file = folder.join("cookies.json");
        Jar::new().save(&file).expect("save");
        assert!(!file.exists());
    }

    #[test]
    fn a_missing_file_is_an_empty_jar_and_a_broken_one_is_moved_aside() {
        let folder = test_folder("broken");
        let file = folder.join("cookies.json");
        let (jar, warning) = Jar::load(&file);
        assert_eq!(
            (sent(&jar, "https://example.com/"), warning),
            (String::new(), None)
        );

        fs::create_dir_all(&folder).expect("folder");
        fs::write(&file, "not json").expect("write");
        let (_, warning) = Jar::load(&file);
        assert!(warning.is_some_and(|warning| warning.contains("moved it to")));
        assert!(folder.join("cookies.json.broken").exists());
        assert!(!file.exists());
        let _ = fs::remove_dir_all(&folder);
    }
}
