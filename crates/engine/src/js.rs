//! Which sites' scripts run: a default for every site, and the choices
//! made for some sites, which can be saved to a file and read back.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use url::Url;

/// The file the viewer keeps its choices in, in the user data folder.
const FILE_NAME: &str = "javascript.txt";

/// Whether each site's scripts run.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct JsSettings {
    /// Whether scripts run on a site with no choice of its own.
    default: bool,
    /// The choices made for some sites, by [`site`].
    sites: BTreeMap<String, bool>,
    /// Where [`JsSettings::save`] writes the choices, if anywhere.
    file: Option<PathBuf>,
}

impl JsSettings {
    /// Settings with no site's own choice: scripts run everywhere if
    /// `default`, else nowhere. They are not saved anywhere.
    pub fn new(default: bool) -> JsSettings {
        JsSettings {
            default,
            ..JsSettings::default()
        }
    }

    /// Reads the choices saved in `file` by [`JsSettings::save`], with
    /// `default` for other sites, and saves changes there. A file that
    /// isn't there yet holds no choices. If it can't be read, says why,
    /// and starts with none.
    pub fn from_file(file: PathBuf, default: bool) -> (JsSettings, Option<String>) {
        let mut settings = JsSettings {
            file: Some(file.clone()),
            ..JsSettings::new(default)
        };
        let warning = match std::fs::read_to_string(&file) {
            Ok(text) => {
                settings.sites = parse(&text);
                None
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => Some(format!("could not read {}: {error}", file.display())),
        };
        (settings, warning)
    }

    /// Where the viewer keeps its choices: `javascript.txt` in the user
    /// data folder, next to the cookies. `None` if there is no such folder.
    pub fn default_file() -> Option<PathBuf> {
        Some(net::data_folder()?.join(FILE_NAME))
    }

    /// Whether the scripts of the page at `url` run.
    pub fn allows(&self, url: &Url) -> bool {
        self.sites.get(&site(url)).copied().unwrap_or(self.default)
    }

    /// Makes the scripts of `url`'s site run, or not. The choice is kept
    /// even if it is the default, so it stays if the default changes.
    pub fn set(&mut self, url: &Url, run: bool) {
        self.sites.insert(site(url), run);
    }

    /// Writes the sites' choices to the file they were read from, if any.
    pub fn save(&self) -> io::Result<()> {
        match &self.file {
            Some(file) => self.write(file),
            None => Ok(()),
        }
    }

    /// Writes the sites' choices to `file`, one site per line.
    fn write(&self, file: &Path) -> io::Result<()> {
        let mut text = String::from(
            "# Which sites' scripts Termantula runs: `on` or `off`, then the site.\n\
             # Press J in the viewer to change the page's site.\n",
        );
        for (site, run) in &self.sites {
            let word = if *run { "on" } else { "off" };
            text.push_str(&format!("{word} {site}\n"));
        }
        net::write_privately(file, text.as_bytes())
    }
}

/// The site a choice is kept for: the URL's host (`www.example.com`), or
/// for a URL with none, such as a local file's, its scheme (`file:`).
fn site(url: &Url) -> String {
    match url.host_str() {
        Some(host) => host.to_ascii_lowercase(),
        None => format!("{}:", url.scheme()),
    }
}

/// Reads the lines [`JsSettings::write`] writes. Blank lines, comments and
/// lines it doesn't understand are skipped.
fn parse(text: &str) -> BTreeMap<String, bool> {
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let run = match words.next()? {
                "on" => true,
                "off" => false,
                _ => return None,
            };
            let site = words.next()?;
            match words.next() {
                Some(_) => None,
                None => Some((site.to_ascii_lowercase(), run)),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(address: &str) -> Url {
        Url::parse(address).expect("valid URL")
    }

    #[test]
    fn a_sites_choice_beats_the_default() {
        let mut settings = JsSettings::new(false);
        assert!(!settings.allows(&url("https://example.com/")));
        settings.set(&url("https://Example.com/page"), true);
        assert!(settings.allows(&url("https://example.com/other")));
        assert!(settings.allows(&url("http://example.com:8080/")));
        // Only that host: not its subdomains.
        assert!(!settings.allows(&url("https://www.example.com/")));
        // Local files are one site.
        settings.set(&url("file:///home/a.html"), true);
        assert!(settings.allows(&url("file:///tmp/b.html")));

        let mut settings = JsSettings::new(true);
        settings.set(&url("https://example.com/"), false);
        assert!(!settings.allows(&url("https://example.com/")));
        assert!(settings.allows(&url("https://example.org/")));
    }

    #[test]
    fn choices_are_saved_and_read_back() {
        let folder = std::env::temp_dir().join(format!("termantula-js-{}", std::process::id()));
        let file = folder.join("javascript.txt");
        let (mut settings, warning) = JsSettings::from_file(file.clone(), false);
        assert_eq!(warning, None, "no file yet is not a problem");
        settings.set(&url("https://on.example/"), true);
        settings.set(&url("https://off.example/"), false);
        settings.save().expect("saved");

        // With a default of on, the saved `off` still counts.
        let (read, warning) = JsSettings::from_file(file.clone(), true);
        assert_eq!(warning, None);
        assert!(read.allows(&url("https://on.example/")));
        assert!(!read.allows(&url("https://off.example/")));
        assert!(read.allows(&url("https://other.example/")));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn lines_it_does_not_understand_are_skipped() {
        let sites =
            parse("# a comment\n\non a.example\noff  B.example \nmaybe c.example\non\non d e\n");
        let expected: BTreeMap<String, bool> = [
            ("a.example".to_string(), true),
            ("b.example".to_string(), false),
        ]
        .into();
        assert_eq!(sites, expected);
    }
}
