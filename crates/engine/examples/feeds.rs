//! A small feed reader: prints the items of an RSS or Atom feed, each
//! item's HTML rendered to text by Termantula's engine.
//!
//! It shows how a program embeds the engine to show HTML from elsewhere,
//! as feed readers and mail clients do, without a browser or the network.
//!
//! ```text
//! cargo run -p termantula-engine --example feeds -- crates/engine/examples/sample-feed.xml
//! cargo run -p termantula-engine --example feeds -- --columns 60 feed.xml
//! ```

use std::process::ExitCode;

use termantula_engine::{RenderOptions, render};
use url::Url;

/// One item of a feed, as read from its XML.
#[derive(Debug, PartialEq)]
struct Item {
    title: String,
    /// The item's page, if it gives one.
    link: Option<String>,
    /// When it was published or updated, as the feed writes it.
    date: Option<String>,
    /// Its content as HTML.
    html: String,
}

/// A feed: its title, its page and its items.
#[derive(Debug, PartialEq)]
struct Feed {
    title: String,
    link: Option<String>,
    items: Vec<Item>,
}

fn main() -> ExitCode {
    let mut columns = 80;
    let mut path = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--columns" {
            match args.next().and_then(|value| value.parse().ok()) {
                Some(value) => columns = value,
                None => return usage("--columns needs a number"),
            }
        } else {
            path = Some(arg);
        }
    }
    let Some(path) = path else {
        return usage("no feed file given");
    };
    let xml = match std::fs::read_to_string(&path) {
        Ok(xml) => xml,
        Err(error) => {
            eprintln!("feeds: can't read {path}: {error}");
            return ExitCode::FAILURE;
        }
    };
    match read_feed(&xml) {
        Ok(feed) => {
            print!("{}", show_feed(&feed, columns));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("feeds: {path} is not a feed: {error}");
            ExitCode::FAILURE
        }
    }
}

fn usage(problem: &str) -> ExitCode {
    eprintln!("feeds: {problem}\nusage: feeds [--columns N] <feed.xml>");
    ExitCode::FAILURE
}

/// Reads an RSS 2.0 or Atom feed.
fn read_feed(xml: &str) -> Result<Feed, String> {
    let options = roxmltree::ParsingOptions {
        // Some RSS feeds start with a DOCTYPE.
        allow_dtd: true,
        ..Default::default()
    };
    let document =
        roxmltree::Document::parse_with_options(xml, options).map_err(|error| error.to_string())?;
    let root = document.root_element();
    match root.tag_name().name() {
        "rss" => {
            let channel = child(root, "channel").ok_or("an RSS feed with no <channel>")?;
            Ok(Feed {
                title: text_of(channel, "title").unwrap_or_default(),
                link: text_of(channel, "link"),
                items: channel
                    .children()
                    .filter(|node| node.has_tag_name("item"))
                    .map(rss_item)
                    .collect(),
            })
        }
        "feed" => Ok(Feed {
            title: text_of(root, "title").unwrap_or_default(),
            link: atom_link(root),
            items: root
                .children()
                .filter(|node| node.has_tag_name("entry"))
                .map(atom_entry)
                .collect(),
        }),
        other => Err(format!(
            "its root element is <{other}>, not <rss> or <feed>"
        )),
    }
}

/// An RSS `<item>`. Its full content (`<content:encoded>`) is preferred to
/// its `<description>`, which is often only a summary.
fn rss_item(item: roxmltree::Node) -> Item {
    Item {
        title: text_of(item, "title").unwrap_or_default(),
        link: text_of(item, "link"),
        date: text_of(item, "pubDate"),
        html: text_of(item, "encoded")
            .or_else(|| text_of(item, "description"))
            .unwrap_or_default(),
    }
}

/// An Atom `<entry>`. Its `<content>` is preferred to its `<summary>`; text
/// that isn't HTML is escaped, so it shows as written.
fn atom_entry(entry: roxmltree::Node) -> Item {
    let body = child(entry, "content").or_else(|| child(entry, "summary"));
    let html = match body {
        Some(body) => {
            let text = body.text().unwrap_or_default();
            match body.attribute("type") {
                Some("html") => text.to_string(),
                // `xhtml` content is XML: its text is kept, not its markup.
                _ => format!("<p>{}</p>", escape(&all_text(body))),
            }
        }
        None => String::new(),
    };
    Item {
        title: text_of(entry, "title").unwrap_or_default(),
        link: atom_link(entry),
        date: text_of(entry, "updated").or_else(|| text_of(entry, "published")),
        html,
    }
}

/// An Atom element's page: its `<link>` with `rel="alternate"`, or none.
fn atom_link(node: roxmltree::Node) -> Option<String> {
    node.children()
        .filter(|link| link.has_tag_name("link"))
        .find(|link| matches!(link.attribute("rel"), None | Some("alternate")))
        .and_then(|link| link.attribute("href"))
        .map(str::to_string)
}

/// The first child element of `node` called `name` (in any namespace).
fn child<'a, 'input>(
    node: roxmltree::Node<'a, 'input>,
    name: &str,
) -> Option<roxmltree::Node<'a, 'input>> {
    node.children().find(|child| child.has_tag_name(name))
}

/// The text of `node`'s child called `name`, trimmed, if it has any.
fn text_of(node: roxmltree::Node, name: &str) -> Option<String> {
    let text = all_text(child(node, name)?);
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// All the text inside `node`.
fn all_text(node: roxmltree::Node) -> String {
    node.descendants()
        .filter(|node| node.is_text())
        .filter_map(|node| node.text())
        .collect()
}

/// `text` with the characters HTML gives meaning to escaped.
fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;")
}

/// The feed as text: its title, then each item with its title, date and
/// link, its rendered content, and the addresses of the links in it.
fn show_feed(feed: &Feed, columns: usize) -> String {
    let options = RenderOptions::default().columns(columns);
    let mut out = String::new();
    out.push_str(&feed.title);
    out.push('\n');
    out.push_str(&"=".repeat(feed.title.chars().count()));
    out.push('\n');
    for item in &feed.items {
        out.push('\n');
        out.push_str(&item.title);
        out.push('\n');
        for line in [&item.date, &item.link].into_iter().flatten() {
            out.push_str(line);
            out.push('\n');
        }
        out.push('\n');
        // Relative links in an item are relative to its page, or the feed's.
        let base = item
            .link
            .as_deref()
            .or(feed.link.as_deref())
            .and_then(|link| Url::parse(link).ok())
            .unwrap_or_else(blank);
        let rendered = render(&item.html, &base, &options);
        out.push_str(&rendered.text());
        if !rendered.links().is_empty() {
            out.push('\n');
            for link in rendered.links() {
                out.push_str(&format!("  [{}] {}\n", link.number, link.url));
            }
        }
    }
    out
}

/// `about:blank`, the base for an item with no page to resolve links on.
fn blank() -> Url {
    Url::parse("about:blank").unwrap_or_else(|_| unreachable!("about:blank is a valid URL"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RSS: &str = r#"<?xml version="1.0"?>
<rss version="2.0" xmlns:content="http://purl.org/rss/1.0/modules/content/">
  <channel>
    <title>A blog</title>
    <link>https://blog.example/</link>
    <item>
      <title>Hello</title>
      <link>https://blog.example/hello/</link>
      <pubDate>Thu, 24 Dec 2026 10:00:00 GMT</pubDate>
      <description>A summary</description>
      <content:encoded><![CDATA[<p>The <em>full</em> post, with <a href="more">a link</a>.</p>]]></content:encoded>
    </item>
  </channel>
</rss>"#;

    const ATOM: &str = r#"<feed xmlns="http://www.w3.org/2005/Atom">
  <title>Notes</title>
  <link rel="self" href="https://notes.example/feed.xml"/>
  <link href="https://notes.example/"/>
  <entry>
    <title>Plain</title>
    <updated>2026-12-24T10:00:00Z</updated>
    <summary>1 &lt; 2, as text</summary>
  </entry>
  <entry>
    <title>Marked up</title>
    <link rel="alternate" href="https://notes.example/b"/>
    <content type="html">&lt;ul&gt;&lt;li&gt;one&lt;/li&gt;&lt;/ul&gt;</content>
  </entry>
</feed>"#;

    #[test]
    fn rss_items_prefer_their_full_content() {
        let feed = read_feed(RSS);
        let Ok(feed) = feed else {
            panic!("{feed:?}");
        };
        assert_eq!(feed.title, "A blog");
        assert_eq!(feed.items.len(), 1);
        assert_eq!(
            feed.items[0].date.as_deref(),
            Some("Thu, 24 Dec 2026 10:00:00 GMT")
        );
        assert!(feed.items[0].html.starts_with("<p>The <em>full</em>"));
    }

    #[test]
    fn a_feed_shows_each_item_rendered() {
        let Ok(feed) = read_feed(RSS) else {
            panic!("the RSS sample is a feed");
        };
        assert_eq!(
            show_feed(&feed, 40),
            "A blog\n======\n\nHello\nThu, 24 Dec 2026 10:00:00 GMT\n\
             https://blog.example/hello/\n\n\
             The full post, with [1]a link.\n\n  [1] https://blog.example/hello/more\n"
        );
    }

    #[test]
    fn atom_text_is_shown_as_written() {
        let Ok(feed) = read_feed(ATOM) else {
            panic!("the Atom sample is a feed");
        };
        assert_eq!(feed.link.as_deref(), Some("https://notes.example/"));
        assert_eq!(
            feed.items[1].link.as_deref(),
            Some("https://notes.example/b")
        );
        assert_eq!(
            show_feed(&feed, 40),
            "Notes\n=====\n\nPlain\n2026-12-24T10:00:00Z\n\n1 < 2, as text\n\n\
             Marked up\nhttps://notes.example/b\n\n   * one\n"
        );
    }

    #[test]
    fn other_xml_is_not_a_feed() {
        assert!(read_feed("<html></html>").is_err());
        assert!(read_feed("not xml").is_err());
    }
}
