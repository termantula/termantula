//! Turning a page's text styles into terminal styles, with colours that are
//! readable on the terminal's background.
//!
//! Most pages assume black text on a white page. On a dark terminal that
//! text would be close to invisible, so each colour is checked against the
//! background it will be drawn on, and moved towards white (or, on a light
//! terminal, black) until it is readable. Its hue stays the same, so a blue
//! link is still blue.
//!
//! Backgrounds are drawn by how much they stand out from the page's own
//! background, which the terminal's stands in for: a white panel on a white
//! page is not drawn at all, and a dark header bar on it is, toned down so
//! it does not glare.
//!
//! Readability is measured as WCAG contrast.
//! See <https://www.w3.org/TR/WCAG21/#dfn-contrast-ratio>

use std::sync::Arc;

use layout::{Rgba, ScreenColors, TextStyle};
use ratatui::style::{Color, Modifier, Style};

/// The contrast text needs against its background: WCAG's level AA for
/// normal text.
const MIN_TEXT_CONTRAST: f32 = 4.5;
/// The most a background (such as `<code>`'s) may stand out from the
/// terminal's own. More than this and it is toned down, so it does not
/// glare.
const MAX_BACKGROUND_CONTRAST: f32 = 1.6;
/// The least a background of a different colour from the page's stands out
/// from the terminal's, however close its brightness is to the page's: a
/// yellow highlight is about as bright as white, but stands out anyway.
const MIN_COLOURED_BACKGROUND_CONTRAST: f32 = 1.3;
/// A background that is only lighter or darker than the page's is not drawn
/// if its contrast with it is below this, such as Wikipedia's white panels
/// on its `#f8f9fa` page (1.05). Drawn, they would be slabs barely
/// different from the terminal's background, but in our guess at its colour
/// rather than the real one. `<code>`'s usual `#eee` on white (1.16) is
/// still drawn.
const SAME_AS_PAGE_CONTRAST: f32 = 1.1;
/// As [`SAME_AS_PAGE_CONTRAST`], for a background of a different colour
/// from the page's.
const SAME_AS_PAGE_COLOURED_CONTRAST: f32 = 1.02;
/// The page background browsers use when a page sets none.
pub(crate) const DEFAULT_PAGE_BACKGROUND: Rgba = rgb(255, 255, 255);
/// How far each step moves a colour, from 0.0 to 1.0.
const STEP: f32 = 0.01;
/// Colours whose channels differ by at most this much are greys.
const GREY_SPREAD: u8 = 24;

/// Whether the terminal's background is dark or light.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Background {
    /// Light text on a dark background: the default.
    #[default]
    Dark,
    /// Dark text on a light background.
    Light,
}

impl Background {
    /// The colour the terminal's own text is taken to be: light grey on a
    /// dark background, black on a light one. (Terminals don't say.)
    pub(crate) fn text_color(self) -> Rgba {
        match self {
            Background::Dark => rgb(229, 229, 229),
            Background::Light => rgb(0, 0, 0),
        }
    }

    /// The terminal's colours, for the pages shown on it: its text colour,
    /// and how a page's colours are made readable on it, as text is.
    pub(crate) fn screen_colors(self) -> ScreenColors {
        ScreenColors {
            text: self.text_color(),
            readable: Arc::new(move |color, behind, page| {
                readable_color(color, behind, page, self)
            }),
        }
    }

    /// Guesses the background from the `COLORFGBG` environment variable,
    /// which some terminals set (like `15;0`: white text, background colour
    /// 0, black). Without it, assumes a dark background.
    pub fn from_environment() -> Background {
        std::env::var("COLORFGBG")
            .ok()
            .and_then(|value| Background::from_colorfgbg(&value))
            .unwrap_or_default()
    }

    /// Reads a `COLORFGBG` value: the last number is the background's
    /// colour from the terminal's 16-colour palette.
    fn from_colorfgbg(value: &str) -> Option<Background> {
        let background: u8 = value.rsplit(';').next()?.trim().parse().ok()?;
        // 7 is light grey and 15 white; 9 to 14 are bright colours, but a
        // background set to one of those is rare.
        Some(match background {
            7 | 15 => Background::Light,
            _ => Background::Dark,
        })
    }

    /// The colour we assume the terminal's background is. The real one is
    /// not known, so this is a typical one.
    fn color(self) -> Rgba {
        match self {
            Background::Dark => rgb(24, 24, 24),
            Background::Light => rgb(255, 255, 255),
        }
    }

    /// The colour that colours are moved towards to stand out from the
    /// background.
    fn opposite(self) -> Rgba {
        match self {
            Background::Dark => rgb(255, 255, 255),
            Background::Light => rgb(0, 0, 0),
        }
    }
}

/// The terminal style to draw text in `text_style` with, on a terminal with
/// `background`, for a page whose own background is `page`.
pub(crate) fn terminal_style(text_style: &TextStyle, background: Background, page: Rgba) -> Style {
    let terminal_background = background.color();
    let mut style = Style::new();

    let behind = match text_style
        .background
        .and_then(|color| terminal_background_for(color, page, background))
    {
        Some(color) => {
            style = style.bg(to_terminal(color));
            color
        }
        None => terminal_background,
    };

    if let Some(color) = text_style
        .color
        .and_then(|color| readable_on(color, behind, background))
    {
        style = style.fg(to_terminal(color));
    }

    let modifiers = [
        (text_style.bold, Modifier::BOLD),
        (text_style.italic, Modifier::ITALIC),
        (text_style.underline, Modifier::UNDERLINED),
        (text_style.line_through, Modifier::CROSSED_OUT),
    ];
    for (on, modifier) in modifiers {
        if on {
            style = style.add_modifier(modifier);
        }
    }
    style
}

/// The colour to draw text in `color` in, on `behind` (a colour on the
/// terminal), on a terminal with `background`: `color`, or if that is not
/// readable, one moved towards the terminal's text colour until it is.
/// `None` for the terminal's own text colour.
fn readable_on(color: Rgba, behind: Rgba, background: Background) -> Option<Rgba> {
    let color = blend(color, behind);
    if contrast(color, behind) >= MIN_TEXT_CONTRAST {
        Some(color)
    } else if is_grey(color) {
        // Dark grey body text, say: the terminal's own text colour suits
        // the reader's theme better than a grey we pick.
        None
    } else {
        Some(move_until(color, background.opposite(), |color| {
            contrast(color, behind) >= MIN_TEXT_CONTRAST
        }))
    }
}

/// A page colour `color` made readable on a terminal with `background`, as
/// text is, over the page background `behind` (`None`: the page's own),
/// for a page whose own background is `page` (`None`: white). For the
/// colours of inline SVGs.
fn readable_color(
    color: Rgba,
    behind: Option<Rgba>,
    page: Option<Rgba>,
    background: Background,
) -> Rgba {
    let page = page.unwrap_or(DEFAULT_PAGE_BACKGROUND);
    let behind = behind
        .and_then(|color| terminal_background_for(color, page, background))
        .unwrap_or(background.color());
    readable_on(color, behind, background).unwrap_or(background.text_color())
}

/// The colour to draw a page background `color` in, on a terminal with
/// `background`, for a page whose own background is `page`: one that
/// stands out from the terminal's background about as much as `color`
/// stands out from the page's, toned down so it does not glare. `None` if
/// it is the page's own colour, or near enough.
fn terminal_background_for(color: Rgba, page: Rgba, background: Background) -> Option<Rgba> {
    let page = blend(page, DEFAULT_PAGE_BACKGROUND);
    let seen = blend(color, page);
    let stands_out = contrast(seen, page);
    let recoloured = differs_in_colour(seen, page);
    let threshold = if recoloured {
        SAME_AS_PAGE_COLOURED_CONTRAST
    } else {
        SAME_AS_PAGE_CONTRAST
    };
    if stands_out < threshold {
        return None;
    }
    let mut wanted = stands_out.min(MAX_BACKGROUND_CONTRAST);
    if recoloured {
        wanted = wanted.max(MIN_COLOURED_BACKGROUND_CONTRAST);
    }
    // From the terminal's background towards the colour, keeping its hue,
    // until it stands out enough.
    let terminal = background.color();
    Some(move_until(terminal, seen, |moved| {
        contrast(moved, terminal) >= wanted
    }))
}

/// Moves `color` towards `target` a step at a time, until `good_enough`
/// says to stop (or it reaches `target`).
fn move_until(color: Rgba, target: Rgba, good_enough: impl Fn(Rgba) -> bool) -> Rgba {
    let mut amount = 0.0;
    loop {
        let moved = mix(color, target, amount);
        if good_enough(moved) || amount >= 1.0 {
            return moved;
        }
        amount += STEP;
    }
}

/// `from` moved `amount` (0.0 to 1.0) of the way to `to`.
fn mix(from: Rgba, to: Rgba, amount: f32) -> Rgba {
    let amount = amount.clamp(0.0, 1.0);
    let channel = |from: u8, to: u8| {
        (f32::from(from) + (f32::from(to) - f32::from(from)) * amount).round() as u8
    };
    rgb(
        channel(from.red, to.red),
        channel(from.green, to.green),
        channel(from.blue, to.blue),
    )
}

/// A colour that may be see-through, drawn over `behind`: the colour seen.
fn blend(color: Rgba, behind: Rgba) -> Rgba {
    mix(
        behind,
        Rgba {
            alpha: 255,
            ..color
        },
        f32::from(color.alpha) / 255.0,
    )
}

/// Whether two colours differ in colour, rather than only in brightness:
/// whether what it takes to go from one to the other is not a grey. Yellow
/// and white do; white and `#f8f9fa` do not.
fn differs_in_colour(one: Rgba, other: Rgba) -> bool {
    let differences = [
        i16::from(one.red) - i16::from(other.red),
        i16::from(one.green) - i16::from(other.green),
        i16::from(one.blue) - i16::from(other.blue),
    ];
    let (Some(high), Some(low)) = (differences.iter().max(), differences.iter().min()) else {
        return false;
    };
    high - low > i16::from(GREY_SPREAD)
}

/// Whether `color` is a grey (or nearly).
fn is_grey(color: Rgba) -> bool {
    let channels = [color.red, color.green, color.blue];
    let (Some(high), Some(low)) = (channels.iter().max(), channels.iter().min()) else {
        return false;
    };
    high - low <= GREY_SPREAD
}

/// The WCAG contrast ratio of two colours, from 1.0 (the same) to 21.0
/// (black and white).
fn contrast(one: Rgba, other: Rgba) -> f32 {
    let (one, other) = (luminance(one), luminance(other));
    let (lighter, darker) = if one > other {
        (one, other)
    } else {
        (other, one)
    };
    (lighter + 0.05) / (darker + 0.05)
}

/// How bright a colour looks, from 0.0 (black) to 1.0 (white).
/// See <https://www.w3.org/TR/WCAG21/#dfn-relative-luminance>
fn luminance(color: Rgba) -> f32 {
    let linear = |channel: u8| {
        let value = f32::from(channel) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.red) + 0.7152 * linear(color.green) + 0.0722 * linear(color.blue)
}

const fn rgb(red: u8, green: u8, blue: u8) -> Rgba {
    Rgba {
        red,
        green,
        blue,
        alpha: 255,
    }
}

fn to_terminal(color: Rgba) -> Color {
    Color::Rgb(color.red, color.green, color.blue)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: Rgba = DEFAULT_PAGE_BACKGROUND;

    fn colored(color: Rgba) -> TextStyle {
        TextStyle {
            color: Some(color),
            ..TextStyle::default()
        }
    }

    fn rgb_of(color: Option<Color>) -> Rgba {
        match color {
            Some(Color::Rgb(red, green, blue)) => rgb(red, green, blue),
            other => panic!("expected an RGB colour, got {other:?}"),
        }
    }

    #[test]
    fn contrast_matches_wcag() {
        assert!((contrast(rgb(0, 0, 0), rgb(255, 255, 255)) - 21.0).abs() < 0.01);
        assert!((contrast(rgb(0x77, 0x77, 0x77), rgb(255, 255, 255)) - 4.48).abs() < 0.01);
        assert_eq!(contrast(rgb(9, 9, 9), rgb(9, 9, 9)), 1.0);
    }

    #[test]
    fn readable_colours_are_kept() {
        let style = terminal_style(&colored(rgb(0xff, 0xa5, 0)), Background::Dark, WHITE);
        assert_eq!(style.fg, Some(Color::Rgb(0xff, 0xa5, 0)));
        let style = terminal_style(&colored(rgb(0, 0, 0xee)), Background::Light, WHITE);
        assert_eq!(style.fg, Some(Color::Rgb(0, 0, 0xee)));
    }

    #[test]
    fn dark_colours_are_lightened_on_a_dark_terminal() {
        // Wikipedia's link blue.
        let style = terminal_style(&colored(rgb(0x33, 0x66, 0xcc)), Background::Dark, WHITE);
        let color = rgb_of(style.fg);
        assert!(contrast(color, Background::Dark.color()) >= MIN_TEXT_CONTRAST);
        assert!(
            color.blue > color.red && color.blue > color.green,
            "still blue: {color:?}"
        );
    }

    #[test]
    fn light_colours_are_darkened_on_a_light_terminal() {
        let style = terminal_style(&colored(rgb(0xff, 0xff, 0x66)), Background::Light, WHITE);
        let color = rgb_of(style.fg);
        assert!(contrast(color, rgb(255, 255, 255)) >= MIN_TEXT_CONTRAST);
    }

    #[test]
    fn unreadable_greys_use_the_terminal_text_colour() {
        let style = terminal_style(&colored(rgb(0x20, 0x21, 0x22)), Background::Dark, WHITE);
        assert_eq!(style.fg, None);
    }

    #[test]
    fn bright_backgrounds_are_toned_down_and_text_stays_readable() {
        let code = TextStyle {
            color: Some(rgb(0x33, 0x33, 0x33)),
            background: Some(rgb(0xee, 0xee, 0xee)),
            ..TextStyle::default()
        };
        let style = terminal_style(&code, Background::Dark, WHITE);
        let behind = rgb_of(style.bg);
        assert!(contrast(behind, Background::Dark.color()) <= MAX_BACKGROUND_CONTRAST);
        // The grey text is unreadable there, so the terminal's own colour
        // is used.
        assert_eq!(style.fg, None);

        let mark = TextStyle {
            color: Some(rgb(0xc8, 0, 0)),
            background: Some(rgb(0xff, 0xff, 0)),
            ..TextStyle::default()
        };
        let style = terminal_style(&mark, Background::Dark, WHITE);
        let (text, behind) = (rgb_of(style.fg), rgb_of(style.bg));
        assert!(contrast(text, behind) >= MIN_TEXT_CONTRAST);
    }

    #[test]
    fn backgrounds_stand_out_from_the_terminal_as_from_the_page() {
        let on = |color: Rgba, page: Rgba, background: Background| {
            let style = terminal_style(
                &TextStyle {
                    background: Some(color),
                    ..TextStyle::default()
                },
                background,
                page,
            );
            style.bg.map(|bg| rgb_of(Some(bg)))
        };
        let dark = Background::Dark.color();

        // The page's own colour, or nearly, is not drawn.
        assert_eq!(on(WHITE, WHITE, Background::Dark), None);
        assert_eq!(on(rgb(0xfd, 0xfd, 0xfd), WHITE, Background::Dark), None);
        assert_eq!(
            on(WHITE, rgb(0xf8, 0xf9, 0xfa), Background::Dark),
            None,
            "Wikipedia's panels"
        );
        let navy = rgb(0, 0, 0x80);
        assert_eq!(on(navy, navy, Background::Dark), None);

        // A faint grey panel is faint on the terminal too.
        let panel = on(rgb(0xf0, 0xf0, 0xf0), WHITE, Background::Dark).expect("drawn");
        assert!(contrast(panel, dark) < 1.2, "{panel:?}");

        // A dark header bar stands out, but is toned down (to within a
        // step of the most a background may stand out).
        let header = on(rgb(0x3a, 0x3c, 0x3e), WHITE, Background::Dark).expect("drawn");
        let header_contrast = contrast(header, dark);
        assert!(
            (1.3..=MAX_BACKGROUND_CONTRAST + 0.02).contains(&header_contrast),
            "{header_contrast}"
        );

        // Yellow is about as bright as white, but stands out by its colour.
        let mark = on(rgb(0xff, 0xff, 0), WHITE, Background::Dark).expect("drawn");
        assert!(contrast(mark, dark) >= MIN_COLOURED_BACKGROUND_CONTRAST);
        assert!(mark.red > mark.blue && mark.green > mark.blue, "{mark:?}");

        // On a dark page, a white panel stands out.
        let page = rgb(0x22, 0x22, 0x22);
        let panel = on(WHITE, page, Background::Dark).expect("drawn");
        assert!(contrast(panel, dark) >= 1.5);
    }

    #[test]
    fn colour_differences() {
        let white = WHITE;
        assert!(differs_in_colour(rgb(255, 255, 0), white));
        assert!(differs_in_colour(rgb(0xcc, 0xcc, 0xff), white));
        assert!(!differs_in_colour(white, rgb(0xf8, 0xf9, 0xfa)));
        assert!(!differs_in_colour(rgb(0x33, 0x33, 0x33), white));
        // A paler yellow on a yellow page is only lighter.
        assert!(!differs_in_colour(rgb(255, 255, 0xe0), rgb(250, 250, 0xd0)));
    }

    #[test]
    fn see_through_colours_are_blended() {
        let faint = Rgba {
            alpha: 0,
            ..rgb(255, 0, 0)
        };
        let style = terminal_style(&colored(faint), Background::Dark, WHITE);
        assert_eq!(style.fg, None, "invisible text is the background: a grey");
    }

    #[test]
    fn modifiers() {
        let style = terminal_style(
            &TextStyle {
                bold: true,
                italic: true,
                underline: true,
                line_through: true,
                ..TextStyle::default()
            },
            Background::Dark,
            WHITE,
        );
        assert_eq!(
            style.add_modifier,
            Modifier::BOLD | Modifier::ITALIC | Modifier::UNDERLINED | Modifier::CROSSED_OUT
        );
        assert_eq!(style.fg, None);
        assert_eq!(style.bg, None);
    }

    #[test]
    fn svg_colours_are_made_readable_as_text_is() {
        let screen = Background::Dark.screen_colors();
        let readable = |color, behind| (screen.readable)(color, behind, None);
        // A black logo, on a white bar on a white page: the terminal's own
        // text colour, as black text would be.
        assert_eq!(readable(rgb(0, 0, 0), None), Background::Dark.text_color());
        // A dark blue one is lightened, still blue.
        let blue = readable(rgb(0, 0, 0x99), None);
        assert!(contrast(blue, Background::Dark.color()) >= MIN_TEXT_CONTRAST);
        assert!(blue.blue > blue.red);
        // White on a red bar is readable as it is.
        let white = rgb(255, 255, 255);
        assert_eq!(readable(white, Some(rgb(0xbb, 0x19, 0x19))), white);
        // On a light terminal, white on a white page is darkened.
        let screen = Background::Light.screen_colors();
        assert_eq!(
            (screen.readable)(white, None, None),
            Background::Light.text_color()
        );
    }

    #[test]
    fn colorfgbg() {
        assert_eq!(Background::from_colorfgbg("15;0"), Some(Background::Dark));
        assert_eq!(Background::from_colorfgbg("0;15"), Some(Background::Light));
        assert_eq!(
            Background::from_colorfgbg("0;default;7"),
            Some(Background::Light)
        );
        assert_eq!(Background::from_colorfgbg("rubbish"), None);
    }

    /// The colours a cell drawn in `style` is shown in on the terminal:
    /// its text colour and its background colour.
    fn shown_colors(style: &Style, background: Background) -> (Rgba, Rgba) {
        let text = style
            .fg
            .map_or(background.text_color(), |fg| rgb_of(Some(fg)));
        let behind = style.bg.map_or(background.color(), |bg| rgb_of(Some(bg)));
        (text, behind)
    }

    #[test]
    fn every_test_page_is_readable_on_dark_and_light_terminals() {
        // Success test A in docs/GOALS.md: no text colour too close to the
        // background it is drawn on.
        let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/pages");
        if !tests.is_dir() {
            // Outside the repository, as in the published crate.
            eprintln!("skipped: no test pages at {}", tests.display());
            return;
        }
        let mut pages = Vec::new();
        for dir in [tests.clone(), tests.join("real")] {
            pages.extend(
                std::fs::read_dir(&dir)
                    .expect("read the test pages")
                    .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                    .filter(|path| {
                        path.extension()
                            .is_some_and(|extension| extension == "html")
                    }),
            );
        }
        pages.sort();
        assert!(
            pages.len() > 10,
            "test pages missing from {}",
            tests.display()
        );
        let mut unreadable = Vec::new();
        for path in pages {
            let html = std::fs::read_to_string(&path).expect("read a corpus page");
            let url = url::Url::parse("https://example.com/").expect("a URL");
            let page = engine::Page::from_html(&html, url, engine::viewport_for_cells(80, 24));
            let list = page.paint(80);
            let grid = paint::Grid::new(&list);
            let canvas = list.canvas.unwrap_or(DEFAULT_PAGE_BACKGROUND);
            for background in [Background::Dark, Background::Light] {
                for row in 0..grid.len() {
                    for cell in grid.row(row) {
                        if cell.symbol.trim().is_empty() {
                            continue;
                        }
                        let style = terminal_style(&cell.style, background, canvas);
                        let (text, behind) = shown_colors(&style, background);
                        let ratio = contrast(text, behind);
                        if ratio < MIN_TEXT_CONTRAST - 0.01 {
                            unreadable.push(format!(
                                "{}, {background:?}, row {row}: {:?} {text:?} on {behind:?} ({ratio:.2})",
                                path.file_name().unwrap_or_default().display(),
                                grid.row_text(row).trim(),
                            ));
                            break;
                        }
                    }
                }
            }
        }
        assert!(
            unreadable.is_empty(),
            "{} rows:\n{}",
            unreadable.len(),
            unreadable.join("\n")
        );
    }
}
