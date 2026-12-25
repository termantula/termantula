//! Presentational hints: the old HTML attributes that style a page, such as
//! `<td align="right">` or `<table bgcolor="#eee">`, turned into CSS.
//!
//! They count as the page's own CSS, but lose to any rule of it.
//! See <https://html.spec.whatwg.org/multipage/rendering.html#presentational-hints>

use dom::{Document, NodeId};

use crate::{Declaration, parse_declarations};

/// The declarations the attributes of element `id` stand for.
pub(crate) fn hints(document: &Document, id: NodeId) -> Vec<Declaration> {
    let Some(element) = document.node(id).as_element() else {
        return Vec::new();
    };
    if !element.is_html() {
        return Vec::new();
    }
    let name = element.name();
    let attribute = |name: &str| element.attribute(name);
    // Each hint is CSS we write ourselves, from checked values, so no
    // attribute can add declarations of its own.
    let mut css: Vec<String> = Vec::new();

    // Alignment of text in cells, rows and blocks.
    // See https://html.spec.whatwg.org/multipage/rendering.html#tables-2 and
    // https://html.spec.whatwg.org/multipage/rendering.html#align-descendants
    let aligned = matches!(
        name,
        "td" | "th"
            | "tr"
            | "thead"
            | "tbody"
            | "tfoot"
            | "p"
            | "div"
            | "caption"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
    );
    if aligned && let Some(align) = attribute("align").and_then(text_align) {
        css.push(format!("text-align: {align}"));
    }

    if matches!(name, "td" | "th" | "tr" | "thead" | "tbody" | "tfoot")
        && let Some(valign) = attribute("valign").and_then(vertical_align)
    {
        css.push(format!("vertical-align: {valign}"));
    }

    if matches!(name, "table" | "td" | "th" | "img")
        && let Some(width) = attribute("width").and_then(dimension)
    {
        css.push(format!("width: {width}"));
    }
    // An image's size, as CSS would give it.
    // See https://html.spec.whatwg.org/multipage/rendering.html#dimRendering
    if name == "img"
        && let Some(height) = attribute("height").and_then(dimension)
    {
        css.push(format!("height: {height}"));
    }

    if matches!(
        name,
        "table" | "td" | "th" | "tr" | "thead" | "tbody" | "tfoot" | "body"
    ) && let Some(color) = attribute("bgcolor").and_then(legacy_color)
    {
        css.push(format!("background-color: {color}"));
    }

    // `<body text>` and `<font color>`: the text colour.
    let color_attribute = match name {
        "body" => attribute("text"),
        "font" => attribute("color"),
        _ => None,
    };
    if let Some(color) = color_attribute.and_then(legacy_color) {
        css.push(format!("color: {color}"));
    }

    // A centred table: the only `align` of a table that isn't a float.
    if name == "table"
        && attribute("align").is_some_and(|align| align.trim().eq_ignore_ascii_case("center"))
    {
        css.push("margin-left: auto; margin-right: auto".to_string());
    }

    // `<table cellpadding>` pads each of the table's cells.
    if matches!(name, "td" | "th")
        && let Some(padding) = table_of(document, id)
            .and_then(|table| document.node(table).as_element())
            .and_then(|table| table.attribute("cellpadding"))
            .and_then(|value| value.trim().parse::<u32>().ok())
    {
        css.push(format!("padding: {padding}px"));
    }

    if css.is_empty() {
        return Vec::new();
    }
    parse_declarations(&css.join("; "))
}

/// The table a cell is in: its nearest `<table>` ancestor.
fn table_of(document: &Document, cell: NodeId) -> Option<NodeId> {
    let mut node = document.node(cell).parent();
    while let Some(id) = node {
        if document
            .node(id)
            .as_element()
            .is_some_and(|element| element.name() == "table")
        {
            return Some(id);
        }
        node = document.node(id).parent();
    }
    None
}

/// The `text-align` an `align` attribute stands for.
fn text_align(value: &str) -> Option<&'static str> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "left" => "left",
        "right" => "right",
        "center" | "middle" => "center",
        "justify" => "justify",
        _ => return None,
    })
}

/// The `vertical-align` a `valign` attribute stands for.
fn vertical_align(value: &str) -> Option<&'static str> {
    Some(match value.trim().to_ascii_lowercase().as_str() {
        "top" => "top",
        "middle" | "center" => "middle",
        "bottom" => "bottom",
        "baseline" => "baseline",
        _ => return None,
    })
}

/// A dimension such as `width="200"` or `width="50%"` as CSS: pixels, or
/// a percentage. Anything after the number but a `%` is ignored, as is a
/// width of zero.
/// See <https://html.spec.whatwg.org/multipage/common-microsyntaxes.html#rules-for-parsing-dimension-values>
pub(crate) fn dimension(value: &str) -> Option<String> {
    let value = value.trim_start();
    let end = value
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(value.len());
    let number: f32 = value[..end].trim_end_matches('.').parse().ok()?;
    if !(number > 0.0 && number.is_finite()) {
        return None;
    }
    if value[end..].starts_with('%') {
        Some(format!("{number}%"))
    } else {
        Some(format!("{number}px"))
    }
}

/// A colour attribute such as `bgcolor` as CSS: a colour name, or hex
/// digits with or without a `#`. (HTML's rules make a colour of almost any
/// text, `bgcolor="chucknorris"` famously being red; we take only these.)
/// See <https://html.spec.whatwg.org/multipage/common-microsyntaxes.html#rules-for-parsing-a-legacy-colour-value>
pub(crate) fn legacy_color(value: &str) -> Option<String> {
    let value = value.trim();
    if value.is_empty() || value.eq_ignore_ascii_case("transparent") {
        return None;
    }
    let hex = value.strip_prefix('#').unwrap_or(value);
    if matches!(hex.len(), 3 | 6) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(format!("#{hex}"));
    }
    if value.chars().all(|c| c.is_ascii_alphabetic()) {
        return Some(value.to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dimensions() {
        assert_eq!(dimension("200").as_deref(), Some("200px"));
        assert_eq!(dimension(" 50%").as_deref(), Some("50%"));
        assert_eq!(dimension("12.5px").as_deref(), Some("12.5px"));
        assert_eq!(dimension("0"), None);
        assert_eq!(dimension("wide"), None);
        assert_eq!(dimension("-5"), None);
    }

    #[test]
    fn legacy_colors() {
        assert_eq!(legacy_color("#ff6600").as_deref(), Some("#ff6600"));
        assert_eq!(legacy_color("f60").as_deref(), Some("#f60"));
        assert_eq!(legacy_color(" Red ").as_deref(), Some("Red"));
        assert_eq!(legacy_color("transparent"), None);
        // Not a colour we read, nor anything that could add CSS.
        assert_eq!(legacy_color("red; display: none"), None);
        assert_eq!(legacy_color("#12345"), None);
    }
}
