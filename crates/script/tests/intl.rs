//! Intl, and the locale methods of numbers, dates and strings. The
//! expected text is what Chromium gives for the same calls, with the
//! locale en-US and the time zone UTC.

use dom::Document;
use termantula_script::{Level, Scripts};

/// What each expression gives, as text, or "!" and the error's name.
fn results(expressions: &[&str]) -> Vec<String> {
    let mut document = Document::parse_with_scripting("", true);
    let mut scripts = Scripts::new().expect("engine");
    let script: String = expressions
        .iter()
        .map(|expression| {
            format!(
                "try {{ console.log(String({expression})); }} \
                 catch (error) {{ console.log('!' + error.name); }}\n"
            )
        })
        .collect();
    let _ = scripts.run(&script, "test.js", &mut document);
    scripts
        .take_messages()
        .into_iter()
        .map(|message| match message.level {
            Level::Error => format!("!{}", message.text),
            _ => message.text,
        })
        .collect()
}

/// Runs the cases, and lists every one that differs before failing.
fn check(cases: &[(&str, &str)]) {
    let expressions: Vec<&str> = cases.iter().map(|(expression, _)| *expression).collect();
    let got = results(&expressions);
    let mut wrong = Vec::new();
    for (index, (expression, expected)) in cases.iter().enumerate() {
        let actual = got.get(index).map(String::as_str).unwrap_or("(nothing)");
        if actual != *expected {
            wrong.push(format!(
                "{expression}\n  expected {expected:?}\n  got      {actual:?}"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn intl_matches_chromium() {
    check(CASES);
}

#[test]
fn intl_handles_edge_cases_as_chromium_does() {
    check(MORE_CASES);
}

const CASES: &[(&str, &str)] = &[
    (
        "new Intl.NumberFormat('en-US').format(1234567.891)",
        "1,234,567.891",
    ),
    (
        "new Intl.NumberFormat('de-DE').format(1234567.891)",
        "1.234.567,891",
    ),
    (
        "new Intl.NumberFormat('fr-FR').format(1234567.891)",
        "1\u{202f}234\u{202f}567,891",
    ),
    ("new Intl.NumberFormat().format(-0.5)", "-0.5"),
    ("(1234.5).toLocaleString()", "1,234.5"),
    (
        "(1234.5).toLocaleString('en-US', { minimumFractionDigits: 2 })",
        "1,234.50",
    ),
    (
        "new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 }).format(2.5)",
        "3",
    ),
    (
        "new Intl.NumberFormat('en-US', { maximumSignificantDigits: 3 }).format(123456)",
        "123,000",
    ),
    (
        "new Intl.NumberFormat('en-US', { minimumIntegerDigits: 3 }).format(7)",
        "007",
    ),
    (
        "new Intl.NumberFormat('en-US', { useGrouping: false }).format(12345)",
        "12345",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'percent' }).format(0.256)",
        "26%",
    ),
    (
        "new Intl.NumberFormat('de-DE', { style: 'percent' }).format(0.256)",
        "26\u{a0}%",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD' }).format(-1234.5)",
        "-$1,234.50",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'currency', currency: 'EUR' }).format(9.99)",
        "\u{20ac}9.99",
    ),
    (
        "new Intl.NumberFormat('de-DE', { style: 'currency', currency: 'EUR' }).format(1234.5)",
        "1.234,50\u{a0}\u{20ac}",
    ),
    (
        "new Intl.NumberFormat('en-GB', { style: 'currency', currency: 'GBP' }).format(3)",
        "\u{a3}3.00",
    ),
    (
        "new Intl.NumberFormat('ja-JP', { style: 'currency', currency: 'JPY' }).format(1234.5)",
        "\u{ffe5}1,235",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD', currencyDisplay: 'code' }).format(1)",
        "USD\u{a0}1.00",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD', currencyDisplay: 'name' }).format(2)",
        "2.00 US dollars",
    ),
    (
        "new Intl.NumberFormat('en-US', { notation: 'compact' }).format(1234)",
        "1.2K",
    ),
    (
        "new Intl.NumberFormat('en-US', { notation: 'compact' }).format(1250000)",
        "1.3M",
    ),
    (
        "new Intl.NumberFormat('en-US', { notation: 'compact', compactDisplay: 'long' }).format(3400000000)",
        "3.4 billion",
    ),
    (
        "new Intl.NumberFormat('en-US', { notation: 'compact' }).format(999)",
        "999",
    ),
    (
        "new Intl.NumberFormat('en-US', { notation: 'compact' }).format(15300)",
        "15K",
    ),
    (
        "new Intl.NumberFormat('en-US', { notation: 'scientific' }).format(123456)",
        "1.235E5",
    ),
    (
        "new Intl.NumberFormat('en-US', { notation: 'engineering' }).format(123456)",
        "123.456E3",
    ),
    (
        "new Intl.NumberFormat('en-US', { signDisplay: 'always' }).format(5)",
        "+5",
    ),
    (
        "new Intl.NumberFormat('en-US', { signDisplay: 'exceptZero' }).format(0)",
        "0",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'unit', unit: 'kilometer-per-hour' }).format(50)",
        "50 km/h",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'unit', unit: 'megabyte', unitDisplay: 'long' }).format(1.5)",
        "1.5 megabytes",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'unit', unit: 'celsius' }).format(21)",
        "21\u{b0}C",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'unit', unit: 'second', unitDisplay: 'narrow' }).format(3)",
        "3s",
    ),
    (
        "JSON.stringify(new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD' }).formatToParts(-1234.5))",
        "[{\"type\":\"minusSign\",\"value\":\"-\"},{\"type\":\"currency\",\"value\":\"$\"},{\"type\":\"integer\",\"value\":\"1\"},{\"type\":\"group\",\"value\":\",\"},{\"type\":\"integer\",\"value\":\"234\"},{\"type\":\"decimal\",\"value\":\".\"},{\"type\":\"fraction\",\"value\":\"50\"}]",
    ),
    (
        "JSON.stringify(new Intl.NumberFormat('en-US').resolvedOptions())",
        "{\"locale\":\"en-US\",\"numberingSystem\":\"latn\",\"style\":\"decimal\",\"minimumIntegerDigits\":1,\"minimumFractionDigits\":0,\"maximumFractionDigits\":3,\"useGrouping\":\"auto\",\"notation\":\"standard\",\"signDisplay\":\"auto\",\"roundingIncrement\":1,\"roundingMode\":\"halfExpand\",\"roundingPriority\":\"auto\",\"trailingZeroDisplay\":\"auto\"}",
    ),
    (
        "new Intl.NumberFormat('en-US').format(NaN) + ' ' + new Intl.NumberFormat('en-US').format(-Infinity)",
        "NaN -\u{221e}",
    ),
    (
        "new Intl.NumberFormat('en-US').format(1e21)",
        "1,000,000,000,000,000,000,000",
    ),
    ("new Intl.NumberFormat('en-US').format(0.000001234)", "0"),
    ("new Intl.NumberFormat('en-US').format('1234.5')", "1,234.5"),
    (
        "new Intl.NumberFormat('en-US').format(12345678901234567890n)",
        "12,345,678,901,234,567,890",
    ),
    (
        "new Intl.NumberFormat('en-US').formatRange(3, 5)",
        "3\u{2013}5",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "1/2/2024",
    ),
    (
        "new Intl.DateTimeFormat('en-GB', { timeZone: 'UTC' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "02/01/2024",
    ),
    (
        "new Intl.DateTimeFormat('de-DE', { timeZone: 'UTC' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "2.1.2024",
    ),
    (
        "new Intl.DateTimeFormat('fr-FR', { timeZone: 'UTC' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "02/01/2024",
    ),
    (
        "new Intl.DateTimeFormat('ja-JP', { timeZone: 'UTC' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "2024/1/2",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', dateStyle: 'full' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "Tuesday, January 2, 2024",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', dateStyle: 'long' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "January 2, 2024",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', dateStyle: 'medium' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "Jan 2, 2024",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', dateStyle: 'short' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "1/2/24",
    ),
    (
        "new Intl.DateTimeFormat('en-GB', { timeZone: 'UTC', dateStyle: 'full' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "Tuesday, 2 January 2024",
    ),
    (
        "new Intl.DateTimeFormat('en-GB', { timeZone: 'UTC', dateStyle: 'medium' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "2 Jan 2024",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', timeStyle: 'short' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "3:04 PM",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', timeStyle: 'medium' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "3:04:05 PM",
    ),
    (
        "new Intl.DateTimeFormat('en-GB', { timeZone: 'UTC', timeStyle: 'short' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "15:04",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', dateStyle: 'medium', timeStyle: 'short' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "Jan 2, 2024, 3:04 PM",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', dateStyle: 'long', timeStyle: 'short' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "January 2, 2024 at 3:04 PM",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', month: 'long', day: 'numeric', year: 'numeric' }).format(new Date(Date.UTC(2024, 0, 2)))",
        "January 2, 2024",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', month: 'short', day: 'numeric' }).format(new Date(Date.UTC(2024, 0, 2)))",
        "Jan 2",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', weekday: 'long' }).format(new Date(Date.UTC(2024, 0, 2)))",
        "Tuesday",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', weekday: 'short', month: 'short', day: 'numeric' }).format(new Date(Date.UTC(2024, 0, 2)))",
        "Tue, Jan 2",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', month: 'long', year: 'numeric' }).format(new Date(Date.UTC(2024, 0, 2)))",
        "January 2024",
    ),
    (
        "new Intl.DateTimeFormat('en-GB', { timeZone: 'UTC', day: 'numeric', month: 'long', year: 'numeric' }).format(new Date(Date.UTC(2024, 0, 2)))",
        "2 January 2024",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', year: '2-digit', month: '2-digit', day: '2-digit' }).format(new Date(Date.UTC(2024, 0, 2)))",
        "01/02/24",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', hour: 'numeric', minute: '2-digit' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "3:04 PM",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', hour: '2-digit', minute: '2-digit', hour12: false }).format(new Date(Date.UTC(2024, 0, 2, 5, 4, 5)))",
        "05:04",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', hour: 'numeric' }).format(new Date(Date.UTC(2024, 0, 2, 0, 4, 5)))",
        "12 AM",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', hour: 'numeric', minute: 'numeric', timeZoneName: 'short' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "3:04 PM UTC",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', year: 'numeric', month: 'numeric', day: 'numeric', hour: 'numeric', minute: 'numeric', second: 'numeric' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "1/2/2024, 3:04:05 PM",
    ),
    (
        "new Intl.DateTimeFormat('de-DE', { timeZone: 'UTC', dateStyle: 'long', timeStyle: 'short' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5)))",
        "2. January 2024, 15:04",
    ), // English words everywhere
    (
        "new Date(Date.UTC(2024, 0, 2, 15, 4, 5)).toLocaleString('en-US', { timeZone: 'UTC' })",
        "1/2/2024, 3:04:05 PM",
    ),
    (
        "new Date(Date.UTC(2024, 0, 2, 15, 4, 5)).toLocaleDateString('en-US', { timeZone: 'UTC' })",
        "1/2/2024",
    ),
    (
        "new Date(Date.UTC(2024, 0, 2, 15, 4, 5)).toLocaleTimeString('en-US', { timeZone: 'UTC' })",
        "3:04:05 PM",
    ),
    (
        "new Date(Date.UTC(2024, 0, 2, 15, 4, 5)).toLocaleDateString('en-US', { timeZone: 'UTC', month: 'long' })",
        "January",
    ),
    (
        "JSON.stringify(new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', month: 'short', day: 'numeric', hour: 'numeric' }).formatToParts(new Date(Date.UTC(2024, 0, 2, 15))))",
        "[{\"type\":\"month\",\"value\":\"Jan\"},{\"type\":\"literal\",\"value\":\" \"},{\"type\":\"day\",\"value\":\"2\"},{\"type\":\"literal\",\"value\":\", \"},{\"type\":\"hour\",\"value\":\"3\"},{\"type\":\"literal\",\"value\":\" \"},{\"type\":\"dayPeriod\",\"value\":\"PM\"}]",
    ),
    (
        "JSON.stringify(new Intl.DateTimeFormat('en-US', { timeZone: 'UTC' }).resolvedOptions())",
        "{\"locale\":\"en-US\",\"calendar\":\"gregory\",\"numberingSystem\":\"latn\",\"timeZone\":\"UTC\",\"year\":\"numeric\",\"month\":\"numeric\",\"day\":\"numeric\"}",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', fractionalSecondDigits: 3, second: 'numeric', minute: 'numeric' }).format(new Date(Date.UTC(2024, 0, 2, 15, 4, 5, 67)))",
        "04:05.067",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', dayPeriod: 'short', hour: 'numeric' }).format(new Date(Date.UTC(2024, 0, 2, 15)))",
        "3 in the afternoon",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', era: 'short', year: 'numeric' }).format(new Date(Date.UTC(2024, 0, 2, 15)))",
        "2024 AD",
    ),
    (
        "String(new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', month: 'narrow' }).format(new Date(Date.UTC(2024, 8, 2))))",
        "S",
    ),
    (
        "['en', 'fr', 'ru', 'pl', 'ja'].map((l) => [0, 1, 2, 5, 21, 1.5].map((n) => new Intl.PluralRules(l).select(n)).join(' ')).join(' | ')",
        "other one other other other other | one one other other other one | many one few many one other | many one few many many other | other other other other other other",
    ),
    (
        "[1, 2, 3, 4, 11, 12, 13, 21, 22, 23, 101].map((n) => new Intl.PluralRules('en', { type: 'ordinal' }).select(n)).join(' ')",
        "one two few other other other other one two few one",
    ),
    (
        "JSON.stringify(new Intl.PluralRules('en').resolvedOptions().pluralCategories)",
        "[\"one\",\"other\"]",
    ),
    (
        "['year','quarter','month','week','day','hour','minute','second'].map((u) => new Intl.RelativeTimeFormat('en').format(-2, u) + '/' + new Intl.RelativeTimeFormat('en').format(1, u)).join(' ; ')",
        "2 years ago/in 1 year ; 2 quarters ago/in 1 quarter ; 2 months ago/in 1 month ; 2 weeks ago/in 1 week ; 2 days ago/in 1 day ; 2 hours ago/in 1 hour ; 2 minutes ago/in 1 minute ; 2 seconds ago/in 1 second",
    ),
    (
        "['year','month','week','day','hour','minute','second'].map((u) => [-1, 0, 1].map((n) => new Intl.RelativeTimeFormat('en', { numeric: 'auto' }).format(n, u)).join('/')).join(' ; ')",
        "last year/this year/next year ; last month/this month/next month ; last week/this week/next week ; yesterday/today/tomorrow ; 1 hour ago/this hour/in 1 hour ; 1 minute ago/this minute/in 1 minute ; 1 second ago/now/in 1 second",
    ),
    (
        "['year','month','week','day','hour','minute','second'].map((u) => new Intl.RelativeTimeFormat('en', { style: 'short' }).format(-3, u)).join(' ; ')",
        "3 yr. ago ; 3 mo. ago ; 3 wk. ago ; 3 days ago ; 3 hr. ago ; 3 min. ago ; 3 sec. ago",
    ),
    (
        "['year','month','week','day','hour','minute','second'].map((u) => new Intl.RelativeTimeFormat('en', { style: 'narrow' }).format(3, u)).join(' ; ')",
        "in 3y ; in 3mo ; in 3w ; in 3d ; in 3h ; in 3m ; in 3s",
    ),
    (
        "new Intl.RelativeTimeFormat('en').format(-1.5, 'days')",
        "1.5 days ago",
    ),
    (
        "JSON.stringify(new Intl.RelativeTimeFormat('en').formatToParts(-1234, 'day'))",
        "[{\"type\":\"integer\",\"value\":\"1\",\"unit\":\"day\"},{\"type\":\"group\",\"value\":\",\",\"unit\":\"day\"},{\"type\":\"integer\",\"value\":\"234\",\"unit\":\"day\"},{\"type\":\"literal\",\"value\":\" days ago\"}]",
    ),
    (
        "new Intl.ListFormat('en').format(['a', 'b', 'c']) + ' / ' + new Intl.ListFormat('en').format(['a', 'b'])",
        "a, b, and c / a and b",
    ),
    (
        "new Intl.ListFormat('en', { type: 'disjunction' }).format(['a', 'b', 'c'])",
        "a, b, or c",
    ),
    (
        "new Intl.ListFormat('en', { style: 'short', type: 'unit' }).format(['a', 'b', 'c'])",
        "a, b, c",
    ),
    (
        "new Intl.ListFormat('en', { style: 'narrow', type: 'unit' }).format(['a', 'b', 'c'])",
        "a b c",
    ),
    (
        "new Intl.ListFormat('en-GB').format(['a', 'b', 'c'])",
        "a, b and c",
    ),
    (
        "new Intl.ListFormat('en', { style: 'short' }).format(['a', 'b', 'c'])",
        "a, b, & c",
    ),
    (
        "['b', 'a', 'B', '\u{e1}', 'A', 'c', 'Z', 'z10', 'z9', '\u{e9}', 'e'].sort(new Intl.Collator('en').compare).join(' ')",
        "a A \u{e1} b B c e \u{e9} Z z10 z9",
    ),
    (
        "['z10', 'z9', 'z1'].sort(new Intl.Collator('en', { numeric: true }).compare).join(' ')",
        "z1 z9 z10",
    ),
    (
        "['a', 'A', '\u{e1}'].map((x) => new Intl.Collator('en', { sensitivity: 'base' }).compare('a', x)).join(' ')",
        "0 0 0",
    ),
    (
        "['a', 'A', '\u{e1}'].map((x) => new Intl.Collator('en', { sensitivity: 'accent' }).compare('a', x)).join(' ')",
        "0 0 -1",
    ),
    (
        "'a'.localeCompare('B') + ' ' + 'a'.localeCompare('A') + ' ' + 'r\u{e9}sum\u{e9}'.localeCompare('resume') + ' ' + 'a'.localeCompare('a')",
        "-1 -1 1 0",
    ),
    (
        "['_a', 'a', '1', ' b', '\u{c4}'].sort((x, y) => x.localeCompare(y)).join('|')",
        " b|_a|1|a|\u{c4}",
    ),
    (
        "[...new Intl.Segmenter('en', { granularity: 'word' }).segment('Hello, world! 42')].map((s) => s.segment + (s.isWordLike ? '*' : '')).join('|')",
        "Hello*|,| |world*|!| |42*",
    ),
    (
        "[...new Intl.Segmenter('en').segment('e\\u0301\u{1f44d}\u{1f3fd}\u{1f1eb}\u{1f1f7}a')].map((s) => s.segment).length",
        "4",
    ),
    (
        "[...new Intl.Segmenter('en', { granularity: 'sentence' }).segment('One. Two? Three!')].map((s) => s.segment).join('|')",
        "One. |Two? |Three!",
    ),
    (
        "new Intl.DisplayNames(['en'], { type: 'region' }).of('US') + '/' + new Intl.DisplayNames(['en'], { type: 'language' }).of('fr') + '/' + new Intl.DisplayNames(['en'], { type: 'currency' }).of('EUR')",
        "United States/French/Euro",
    ),
    (
        "new Intl.Locale('en-Latn-US').language + ' ' + new Intl.Locale('en-Latn-US').script + ' ' + new Intl.Locale('en-latn-us').region + ' ' + new Intl.Locale('EN-us').toString() + ' ' + new Intl.Locale('en', { region: 'GB' }).baseName",
        "en Latn US en-US en-GB",
    ),
    (
        "JSON.stringify(Intl.getCanonicalLocales(['EN-us', 'de']))",
        "[\"en-US\",\"de\"]",
    ),
    (
        "JSON.stringify(Intl.NumberFormat.supportedLocalesOf(['en-US', 'de']))",
        "[\"en-US\",\"de\"]",
    ),
    ("typeof Intl.DateTimeFormat().format", "function"),
    ("Object.prototype.toString.call(Intl)", "[object Intl]"),
    (
        "[1234.5, new Date(Date.UTC(2024,0,2))].toLocaleString()",
        "1,234.5,1/2/2024, 12:00:00 AM",
    ),
];

const MORE_CASES: &[(&str, &str)] = &[
    (
        "[1.5, 2.5, -1.5, -2.5].map((n) => ['ceil', 'floor', 'trunc', 'expand', 'halfEven', 'halfTrunc'].map((m) => new Intl.NumberFormat('en', { maximumFractionDigits: 0, roundingMode: m }).format(n)).join(',')).join(' ')",
        "2,1,1,2,2,1 3,2,2,3,2,2 -1,-2,-1,-2,-2,-1 -2,-3,-2,-3,-2,-2",
    ),
    (
        "new Intl.NumberFormat('en-US', { notation: 'compact' }).format(999999)",
        "1M",
    ),
    (
        "new Intl.NumberFormat('en-US', { notation: 'compact' }).format(-1500)",
        "-1.5K",
    ),
    (
        "new Intl.NumberFormat('en-US', { notation: 'compact', maximumFractionDigits: 2 }).format(1234567)",
        "1.23M",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD', currencySign: 'accounting' }).format(-5)",
        "($5.00)",
    ),
    (
        "new Intl.NumberFormat('en-IN').format(123456789.5)",
        "12,34,56,789.5",
    ),
    (
        "new Intl.NumberFormat('es-ES').format(1234) + ' ' + new Intl.NumberFormat('es-ES').format(12345)",
        "1234 12.345",
    ),
    (
        "new Intl.NumberFormat('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 }).format(1.005)",
        "1.01",
    ),
    (
        "new Intl.NumberFormat('en-US', { maximumSignificantDigits: 2 }).format(0.012345)",
        "0.012",
    ),
    (
        "new Intl.NumberFormat('en-US', { minimumSignificantDigits: 3 }).format(5)",
        "5.00",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'percent', maximumFractionDigits: 1 }).format(0.12345)",
        "12.3%",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'currency', currency: 'JPY' }).format(1234.5)",
        "\u{a5}1,235",
    ),
    (
        "new Intl.NumberFormat('en-CA', { style: 'currency', currency: 'CAD' }).format(5) + ' ' + new Intl.NumberFormat('en-US', { style: 'currency', currency: 'CAD' }).format(5)",
        "$5.00 CA$5.00",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD', minimumFractionDigits: 0 }).format(5)",
        "$5",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD', trailingZeroDisplay: 'stripIfInteger' }).format(5) + ' ' + new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD', trailingZeroDisplay: 'stripIfInteger' }).format(5.5)",
        "$5 $5.50",
    ),
    (
        "new Intl.NumberFormat('en-US', { signDisplay: 'negative' }).format(-0) + ' ' + new Intl.NumberFormat().format(-0)",
        "0 -0",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'unit', unit: 'megabyte-per-second' }).format(3)",
        "3 MB/s",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'unit', unit: 'day', unitDisplay: 'long' }).format(1)",
        "1 day",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'unit', unit: 'percent' }).format(40)",
        "40%",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'currency' }).format(1)",
        "!TypeError",
    ),
    (
        "new Intl.NumberFormat('en-US', { style: 'unit', unit: 'parsec' }).format(1)",
        "!RangeError",
    ),
    (
        "new Intl.NumberFormat('nope_nope').format(1)",
        "!RangeError",
    ),
    (
        "new Intl.NumberFormat('en-US', { maximumFractionDigits: 101 }).format(1)",
        "!RangeError",
    ),
    ("(0.1 + 0.2).toLocaleString()", "0.3"),
    (
        "(123.456).toLocaleString('en-US', { maximumFractionDigits: 1 })",
        "123.5",
    ),
    (
        "(1e-7).toLocaleString('en-US', { maximumSignificantDigits: 3 })",
        "0.0000001",
    ),
    (
        "new Intl.NumberFormat('en-US', { notation: 'scientific' }).format(0.00012)",
        "1.2E-4",
    ),
    (
        "new Intl.NumberFormat('en-US', { notation: 'compact', compactDisplay: 'long' }).format(1000)",
        "1 thousand",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'America/New_York', dateStyle: 'medium', timeStyle: 'long' }).format(new Date(Date.UTC(2024, 6, 4, 18, 30)))",
        "Jul 4, 2024, 2:30:00 PM EDT",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'America/New_York', dateStyle: 'medium', timeStyle: 'long' }).format(new Date(Date.UTC(2024, 0, 15, 18, 30)))",
        "Jan 15, 2024, 1:30:00 PM EST",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'Europe/Paris', hour: 'numeric', minute: 'numeric', timeZoneName: 'short' }).format(new Date(Date.UTC(2024, 6, 4, 18, 30)))",
        "8:30 PM GMT+2",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'Asia/Kolkata', hour: 'numeric', minute: 'numeric', timeZoneName: 'short' }).format(new Date(Date.UTC(2024, 0, 15, 18, 30)))",
        "12:00 AM GMT+5:30",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'Australia/Sydney', dateStyle: 'short', timeStyle: 'short' }).format(new Date(Date.UTC(2024, 0, 15, 18, 30)))",
        "1/16/24, 5:30 AM",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'America/Los_Angeles', timeZoneName: 'long', hour: 'numeric' }).format(new Date(Date.UTC(2024, 6, 4, 18, 30)))",
        "11 AM Pacific Daylight Time",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'utc' }).resolvedOptions().timeZone",
        "UTC",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'Mars/Olympus' }).format(new Date(Date.UTC(2024, 6, 4, 18, 30)))",
        "7/4/2024",
    ), // unknown zones are UTC
    (
        "new Intl.DateTimeFormat('en-US', { dateStyle: 'short', year: 'numeric' })",
        "!TypeError",
    ),
    (
        "new Intl.DateTimeFormat('en-US').format(new Date(NaN))",
        "!RangeError",
    ),
    ("new Date(NaN).toLocaleString()", "Invalid Date"),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', hour: 'numeric', hourCycle: 'h23' }).format(new Date(Date.UTC(2024, 6, 4, 18, 30)))",
        "18",
    ),
    (
        "new Intl.DateTimeFormat('en-GB', { timeZone: 'UTC', hour: 'numeric', minute: 'numeric', hour12: true }).format(new Date(Date.UTC(2024, 6, 4, 18, 30)))",
        "6:30 pm",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', weekday: 'short', year: 'numeric', month: 'numeric', day: 'numeric' }).format(new Date(Date.UTC(2024, 6, 4, 18, 30)))",
        "Thu, 7/4/2024",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', month: 'short', year: 'numeric' }).format(new Date(Date.UTC(2024, 6, 4, 18, 30)))",
        "Jul 2024",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', month: 'numeric', day: 'numeric' }).format(new Date(Date.UTC(2024, 6, 4, 18, 30)))",
        "7/4",
    ),
    (
        "new Intl.DateTimeFormat('en-GB', { timeZone: 'UTC', month: 'numeric', year: 'numeric' }).format(new Date(Date.UTC(2024, 6, 4, 18, 30)))",
        "07/2024",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', year: 'numeric' }).format(new Date(Date.UTC(2024, 6, 4, 18, 30)))",
        "2024",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', day: 'numeric' }).format(new Date(Date.UTC(2024, 6, 4, 18, 30)))",
        "4",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', minute: '2-digit' }).format(new Date(Date.UTC(2024, 6, 4, 18, 30)))",
        "30",
    ),
    (
        "new Intl.DateTimeFormat('en-US', { timeZone: 'UTC', dateStyle: 'medium' }).formatRange(new Date(Date.UTC(2024, 0, 15, 18, 30)), new Date(Date.UTC(2024, 6, 4, 18, 30)))",
        "Jan 15, 2024\u{2009}\u{2013}\u{2009}Jul 4, 2024",
    ), // nothing shared is merged
    (
        "new Date(Date.UTC(2024, 6, 4, 18, 30)).toLocaleTimeString('en-US', { timeZone: 'UTC', hour: '2-digit', minute: '2-digit' })",
        "06:30 PM",
    ),
    (
        "new Date(Date.UTC(2024, 6, 4, 18, 30)).toLocaleDateString(undefined, { timeZone: 'UTC', weekday: 'long', year: 'numeric', month: 'long', day: 'numeric' })",
        "Thursday, July 4, 2024",
    ),
    (
        "new Date(Date.UTC(2024, 6, 4, 18, 30)).toLocaleDateString('en-US', { timeZone: 'UTC', timeStyle: 'short' })",
        "!TypeError",
    ),
    (
        "new Date(Date.UTC(2024, 6, 4, 18, 30)).toLocaleString('sv-SE', { timeZone: 'UTC' })",
        "2024-07-04 18:30:00",
    ),
    (
        "new Date(Date.UTC(2024, 6, 4, 18, 30)).toLocaleString('en-CA', { timeZone: 'UTC' }).slice(0, 10)",
        "2024-07-04",
    ),
    (
        "new Date(Date.UTC(2024, 6, 4, 18, 30)).toLocaleDateString('ko-KR', { timeZone: 'UTC' })",
        "2024. 7. 4.",
    ),
    (
        "new Date(Date.UTC(2024, 6, 4, 18, 30)).toLocaleDateString('ru-RU', { timeZone: 'UTC' }) + ' ' + new Date(Date.UTC(2024, 6, 4, 18, 30)).toLocaleDateString('nl-NL', { timeZone: 'UTC' }) + ' ' + new Date(Date.UTC(2024, 6, 4, 18, 30)).toLocaleDateString('pl-PL', { timeZone: 'UTC' })",
        "04.07.2024 4-7-2024 4.07.2024",
    ),
    (
        "new Date(Date.UTC(2024, 6, 4, 18, 30)).toLocaleTimeString('de-DE', { timeZone: 'UTC' }) + ' ' + new Date(Date.UTC(2024, 6, 4, 18, 30)).toLocaleTimeString('ja-JP', { timeZone: 'UTC' })",
        "18:30:00 18:30:00",
    ),
    (
        "new Intl.RelativeTimeFormat('en', { numeric: 'auto', style: 'short' }).format(-1, 'month')",
        "last mo.",
    ),
    (
        "new Intl.RelativeTimeFormat('en').format(0, 'day') + ' / ' + new Intl.RelativeTimeFormat('en').format(-0, 'day')",
        "in 0 days / 0 days ago",
    ),
    (
        "new Intl.RelativeTimeFormat('en').format(1, 'fortnight')",
        "!RangeError",
    ),
    (
        "new Intl.PluralRules('en', { minimumFractionDigits: 1 }).select(1)",
        "other",
    ),
    ("new Intl.PluralRules('en').select(-1)", "one"),
    (
        "new Intl.ListFormat('en').format([]) + '|' + new Intl.ListFormat('en').format(['x'])",
        "|x",
    ),
    (
        "new Intl.ListFormat('de').format(['a', 'b', 'c'])",
        "a, b und c",
    ),
    (
        "JSON.stringify(new Intl.ListFormat('en').formatToParts(['a', 'b']))",
        "[{\"type\":\"element\",\"value\":\"a\"},{\"type\":\"literal\",\"value\":\" and \"},{\"type\":\"element\",\"value\":\"b\"}]",
    ),
    (
        "['\u{e4}', 'a', 'z'].sort(new Intl.Collator('de').compare).join('')",
        "a\u{e4}z",
    ),
    (
        "['item 10', 'item 2', 'Item 1'].sort(new Intl.Collator(undefined, { numeric: true, sensitivity: 'base' }).compare).join(',')",
        "Item 1,item 2,item 10",
    ),
    (
        "['B', 'a', 'b', 'A'].sort(new Intl.Collator('en', { caseFirst: 'upper' }).compare).join('')",
        "AaBb",
    ),
    (
        "new Intl.Collator('en', { ignorePunctuation: true }).compare('a-b', 'ab')",
        "0",
    ),
    (
        "['co-op', 'coop', 'co op'].sort(new Intl.Collator('en').compare).join('|')",
        "co op|co-op|coop",
    ),
    (
        "JSON.stringify(new Intl.Collator().resolvedOptions())",
        "{\"locale\":\"en-US\",\"usage\":\"sort\",\"sensitivity\":\"variant\",\"ignorePunctuation\":false,\"collation\":\"default\",\"numeric\":false,\"caseFirst\":\"false\"}",
    ),
    (
        "JSON.stringify(new Intl.Segmenter('en', { granularity: 'word' }).segment('Hello world').containing(7))",
        "{\"segment\":\"world\",\"index\":6,\"input\":\"Hello world\",\"isWordLike\":true}",
    ),
    (
        "[...new Intl.Segmenter('en', { granularity: 'word' }).segment(\"don't stop 3.14 now\")].filter((s) => s.isWordLike).map((s) => s.segment).join('|')",
        "don't|stop|3.14|now",
    ),
    (
        "[...new Intl.Segmenter('en', { granularity: 'sentence' }).segment('See e.g. this. Next one.')].map((s) => s.segment).join('|')",
        "See e.g. this. |Next one.",
    ),
    (
        "[...new Intl.Segmenter().segment('\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}x')].length",
        "2",
    ),
    (
        "new Intl.Locale('en').maximize().toString() + ' ' + new Intl.Locale('en-Latn-US').minimize().toString()",
        "en-Latn-US en",
    ),
    (
        "new Intl.Locale('en-US-u-hc-h23').hourCycle + ' ' + new Intl.Locale('en', { calendar: 'gregory' }).toString()",
        "h23 en-u-ca-gregory",
    ),
    (
        "new Intl.DisplayNames('en', { type: 'region' }).of('XX') + ' ' + new Intl.DisplayNames('en', { type: 'region', fallback: 'none' }).of('XX')",
        "XX undefined",
    ),
    (
        "new Intl.DisplayNames('en', { type: 'language' }).of('en-US') + ' / ' + new Intl.DisplayNames('en', { type: 'language' }).of('pt-BR')",
        "American English / Brazilian Portuguese",
    ),
    ("Intl.supportedValuesOf('calendar').join()", "gregory"), // the only calendar here
    ("typeof Intl.NumberFormat.prototype.format", "!TypeError"),
    (
        "Object.prototype.toString.call(new Intl.NumberFormat())",
        "[object Intl.NumberFormat]",
    ),
    ("Intl.PluralRules('en')", "!TypeError"),
    (
        "(12345.678).toLocaleString('de-DE', { style: 'currency', currency: 'EUR' })",
        "12.345,68\u{a0}\u{20ac}",
    ),
    (
        "(12345.678).toLocaleString('fr-FR', { style: 'currency', currency: 'EUR' })",
        "12\u{202f}345,68\u{a0}\u{20ac}",
    ),
    ("(12345.678).toLocaleString('ja-JP')", "12,345.678"),
    (
        "(0.5).toLocaleString('fr-FR', { style: 'percent' })",
        "50\u{a0}%",
    ),
    ("(1234n).toLocaleString('de')", "1.234"),
    (
        "Number.prototype.toLocaleString.length + ' ' + Object.keys(Number.prototype).length",
        "0 0",
    ),
];
