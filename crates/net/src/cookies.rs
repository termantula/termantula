//! The cookie jar: the cookies servers set, sent back to them with later
//! requests, and kept in a file between runs.
//! See <https://datatracker.ietf.org/doc/html/rfc6265>

use std::fs;
use std::io::{self, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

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

/// A handle on a [`Client`](crate::Client)'s cookies for a page's scripts:
/// `document.cookie`. Scripts see and set only what pages may: never
/// `HttpOnly` cookies, which are the server's alone. Cheap to clone; every
/// clone is the same jar.
/// See <https://html.spec.whatwg.org/multipage/dom.html#dom-document-cookie>
#[derive(Clone)]
pub struct Cookies(pub(crate) Arc<Jar>);

impl std::fmt::Debug for Cookies {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Cookies").finish_non_exhaustive()
    }
}

impl Cookies {
    /// What `document.cookie` reads on the page at `url`: its cookies but
    /// the `HttpOnly` ones, as `name=value; name2=value2`, in the order
    /// they would be sent. Empty if it has none.
    pub fn for_script(&self, url: &Url) -> String {
        let store = self.0.lock();
        let mut cookies: Vec<_> = store
            .matches(url)
            .into_iter()
            .filter(|cookie| !cookie.http_only().unwrap_or(false))
            .collect();
        sort_for_sending(&mut cookies);
        cookies
            .iter()
            .map(|cookie| {
                // A cookie with no name is just its value.
                if cookie.name().is_empty() {
                    cookie.value().to_string()
                } else {
                    format!("{}={}", cookie.name(), cookie.value())
                }
            })
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// What setting `document.cookie` to `text` does on the page at `url`:
    /// stores the cookie as a `Set-Cookie` header from it would be, unless
    /// it is `HttpOnly`, or would replace an `HttpOnly` cookie. An expiry
    /// date in the past removes it.
    pub fn set_from_script(&self, url: &Url, text: &str) {
        if !matches!(url.scheme(), "http" | "https")
            || !allowed_domain(text, url)
            || !allowed_same_site(text)
        {
            return;
        }
        let Ok(cookie) = cookie_store::Cookie::parse(text, url) else {
            return;
        };
        if cookie.http_only().unwrap_or(false) {
            return;
        }
        let mut store = self.0.lock();
        if let Some(domain) = cookie.domain.as_cow()
            && store
                .get(&domain, &cookie.path, cookie.name())
                .is_some_and(|old| old.http_only().unwrap_or(false))
        {
            return;
        }
        if store.insert(cookie.into_owned(), url).is_ok() {
            self.0.changed.store(true, Ordering::SeqCst);
        }
    }
}

/// Puts cookies in the order they are sent: those for longer paths first,
/// as RFC 6265 says; then by name, so the order is always the same.
/// See <https://datatracker.ietf.org/doc/html/rfc6265#section-5.4>
fn sort_for_sending(cookies: &mut [&cookie_store::Cookie<'static>]) {
    cookies.sort_by(|a, b| {
        let path = |cookie: &cookie_store::Cookie| String::from(&cookie.path).len();
        path(b).cmp(&path(a)).then_with(|| a.name().cmp(b.name()))
    });
}

/// Who asked for a request. This decides which `SameSite` cookies are sent
/// with it, so that another site can't make you do something on a site
/// you're logged in to.
/// See <https://datatracker.ietf.org/doc/html/draft-ietf-httpbis-rfc6265bis#section-5.2>
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Initiator {
    /// You: an address typed in the URL bar or on the command line, or
    /// Back and Forward. Requests you make are never cross-site.
    User,
    /// The page at this URL: one of its links, forms or stylesheets.
    Page(Url),
}

/// What a request is, as far as cookies go.
pub(crate) struct Context<'a> {
    pub(crate) initiator: &'a Initiator,
    /// Whether it loads a page to show (rather than, say, a stylesheet).
    pub(crate) navigation: bool,
    /// Whether it is a GET, which shouldn't change anything on the server
    /// (rather than a POST).
    pub(crate) safe_method: bool,
}

impl Context<'_> {
    /// Whether a request to `url` is from the same site that started it.
    fn same_site(&self, url: &Url) -> bool {
        match self.initiator {
            Initiator::User => true,
            Initiator::Page(page) => site(page) == site(url),
        }
    }
}

impl Jar {
    /// Stores the cookies in the `Set-Cookie` headers of a response from
    /// `url`. Cookies the store rejects (for another domain, say) are
    /// skipped, as browsers do.
    pub(crate) fn receive<'h>(&self, headers: impl Iterator<Item = &'h HeaderValue>, url: &Url) {
        let mut store = self.lock();
        for header in headers {
            let Ok(text) = header.to_str() else {
                continue;
            };
            if !allowed_domain(text, url) || !allowed_same_site(text) {
                continue;
            }
            if store.parse(text, url).is_ok() {
                self.changed.store(true, Ordering::SeqCst);
            }
        }
    }

    /// The `Cookie` header to send with a request to `url`: the cookies for
    /// it whose `SameSite` allows them in `context`. `None` if there are
    /// none.
    pub(crate) fn header(&self, url: &Url, context: &Context) -> Option<String> {
        let store = self.lock();
        let same_site = context.same_site(url);
        let mut cookies: Vec<_> = store
            .matches(url)
            .into_iter()
            .filter(|cookie| match cookie.same_site() {
                Some(mode) if mode.is_none() => true,
                Some(mode) if mode.is_strict() => same_site,
                // `Lax`, and a cookie that doesn't say, which is treated as
                // `Lax` as Chrome does: it goes with links from other
                // sites, but not with their forms that POST, or with their
                // stylesheets.
                _ => same_site || (context.navigation && context.safe_method),
            })
            .collect();
        sort_for_sending(&mut cookies);
        let header = cookies
            .iter()
            .map(|cookie| format!("{}={}", cookie.name(), cookie.value()))
            .collect::<Vec<_>>()
            .join("; ");
        if header.is_empty() {
            None
        } else {
            Some(header)
        }
    }
}

/// The site a URL belongs to, for `SameSite` cookies: its scheme and its
/// registrable domain, the part of its host that a person or company
/// registers (`example.com` for `www.example.com`, `bbc.co.uk` for
/// `www.bbc.co.uk`).
///
/// Browsers find the registrable domain with the public suffix list, which
/// is not used here. Instead, it is the host's last two labels, or its
/// last three when the top-level domain is a country's (two letters) and
/// the label before it is short (`co`, `com`, `org`, `ac`...). This is
/// wrong for a few hosts: `user.github.io` counts as the same site as
/// `other.github.io`, and `a.xy.de` not the same as `b.xy.de`.
/// See <https://html.spec.whatwg.org/multipage/browsers.html#sites>
pub(crate) fn site(url: &Url) -> (String, String) {
    let scheme = url.scheme().to_string();
    let domain = match url.host() {
        Some(url::Host::Domain(host)) => {
            let host = host.trim_end_matches('.').to_ascii_lowercase();
            let labels: Vec<&str> = host.split('.').collect();
            let count = labels.len();
            let keep = if count >= 3 && labels[count - 1].len() == 2 && labels[count - 2].len() <= 3
            {
                3
            } else {
                2
            };
            labels[count.saturating_sub(keep)..].join(".")
        }
        // An IP address is a site of its own.
        Some(host) => host.to_string(),
        None => String::new(),
    };
    (scheme, domain)
}

/// Whether a `Set-Cookie` header may be stored, as far as `SameSite` goes:
/// a `SameSite=None` cookie, sent to other sites' requests too, must be
/// `Secure`.
/// See <https://datatracker.ietf.org/doc/html/draft-ietf-httpbis-rfc6265bis#section-5.7>
fn allowed_same_site(header: &str) -> bool {
    match RawCookie::parse(header) {
        Ok(cookie) => {
            !cookie.same_site().is_some_and(|mode| mode.is_none()) || cookie.secure() == Some(true)
        }
        Err(_) => true,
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
pub fn write_privately(file: &Path, contents: &[u8]) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        create_private_folder(folder)?;
    }
    let mut temporary = file.as_os_str().to_owned();
    temporary.push(".new");
    let temporary = PathBuf::from(temporary);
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

/// Where the viewer keeps its cookies: `cookies.json` in [`data_folder`].
pub fn default_cookie_file() -> Option<PathBuf> {
    Some(data_folder()?.join("cookies.json"))
}

/// The folder the viewer keeps what it remembers in, such as cookies:
/// `termantula` in the folder for user data, `$XDG_DATA_HOME`
/// (`~/.local/share` if not set). On Windows, without those, it is under
/// `%APPDATA%`. `None` if none of these is known.
pub fn data_folder() -> Option<PathBuf> {
    let absolute = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let data = absolute("XDG_DATA_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".local/share")))
        .or_else(|| absolute("APPDATA"))?;
    Some(data.join("termantula"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(address: &str) -> Url {
        Url::parse(address).expect("valid URL")
    }

    /// Hands `headers` to `jar` as a response from `from` would.
    fn receive(jar: &Jar, from: &str, headers: &[&str]) {
        let values: Vec<HeaderValue> = headers
            .iter()
            .map(|header| HeaderValue::from_str(header).expect("valid header"))
            .collect();
        jar.receive(values.iter(), &url(from));
    }

    /// The Cookie header `jar` sends with a page you load from `to`.
    fn sent(jar: &Jar, to: &str) -> String {
        sent_from(jar, to, &Initiator::User, true, true)
    }

    /// The Cookie header `jar` sends with a request to `to` started by
    /// `initiator`: a page load or not, a GET or a POST.
    fn sent_from(
        jar: &Jar,
        to: &str,
        initiator: &Initiator,
        navigation: bool,
        safe_method: bool,
    ) -> String {
        let context = Context {
            initiator,
            navigation,
            safe_method,
        };
        jar.header(&url(to), &context).unwrap_or_default()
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

    #[test]
    fn same_site_decides_what_other_sites_can_send() {
        let jar = Jar::new();
        receive(
            &jar,
            "https://bank.example/",
            &[
                "strict=1; SameSite=Strict",
                "lax=2; SameSite=Lax",
                "unsaid=3",
                "none=4; SameSite=None; Secure",
            ],
        );
        let bank = "https://bank.example/pay";
        let own = Initiator::Page(url("https://www.bank.example/"));
        let other = Initiator::Page(url("https://evil.example/"));
        let all = "lax=2; none=4; strict=1; unsaid=3";

        assert_eq!(sent(&jar, bank), all, "typed by you");
        assert_eq!(
            sent_from(&jar, bank, &own, true, false),
            all,
            "its own form"
        );
        assert_eq!(
            sent_from(&jar, bank, &other, true, true),
            "lax=2; none=4; unsaid=3",
            "a link from another site"
        );
        assert_eq!(
            sent_from(&jar, bank, &other, true, false),
            "none=4",
            "another site's form that POSTs"
        );
        assert_eq!(
            sent_from(&jar, bank, &other, false, true),
            "none=4",
            "another site's stylesheet"
        );
    }

    #[test]
    fn same_site_none_cookies_must_be_secure() {
        let jar = Jar::new();
        receive(&jar, "https://example.com/", &["a=1; SameSite=None"]);
        assert_eq!(sent(&jar, "https://example.com/"), "");
    }

    #[test]
    fn sites() {
        let site = |address: &str| site(&url(address));
        let same = |a: &str, b: &str| site(a) == site(b);
        assert!(same(
            "https://www.example.com/",
            "https://login.example.com/x"
        ));
        assert!(same("https://www.bbc.co.uk/", "https://news.bbc.co.uk/"));
        assert!(!same("https://bbc.co.uk/", "https://itv.co.uk/"));
        assert!(
            !same("https://example.com/", "http://example.com/"),
            "scheme"
        );
        assert!(!same("https://example.com/", "https://example.org/"));
        assert!(same("http://127.0.0.1:1/", "http://127.0.0.1:2/"), "ports");
        assert!(!same("http://127.0.0.1/", "http://127.0.0.2/"));
        assert_eq!(site("https://WWW.Example.COM./").1, "example.com");
        assert_eq!(site("https://localhost/").1, "localhost");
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
