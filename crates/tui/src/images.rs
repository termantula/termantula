//! Images: fetching and decoding them in the background, and drawing them
//! with the terminal's graphics protocol (Kitty, Sixel or iTerm2), or with
//! coloured half blocks where there is none.
//!
//! The [`Images`] store keeps what is known of each image and is used only
//! on the event loop's thread. The slow work (fetching, decoding and
//! encoding for the terminal) is done by [`Workers`] on threads of their
//! own; each [`Job`] comes back as a [`Done`].

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;

use engine::Client;
use image::{DynamicImage, ImageReader, Limits, imageops::FilterType};
use ratatui::Frame;
use ratatui::layout::{Rect, Size};
use ratatui_image::Resize;
use ratatui_image::picker::Picker;
use ratatui_image::sliced::{SignedPosition, SlicedImage, SlicedProtocol};
use url::Url;

/// How many images are fetched, decoded or encoded at once.
const WORKERS: usize = 4;

/// The widest or tallest an image is kept after decoding, in pixels. A
/// larger one is scaled down to this (its natural size is still what the
/// page is laid out with): more than enough for a terminal, and a bound on
/// the memory each image takes.
const MAX_KEPT_SIDE: u32 = 2048;

/// The widest or tallest image that is decoded at all, in pixels.
const MAX_DECODED_SIDE: u32 = 16_384;

/// The most memory decoding one image may take, in bytes.
const MAX_DECODE_MEMORY: u64 = 256 * 1024 * 1024;

/// The most columns or rows an image is drawn across. A larger one is
/// left blank.
const MAX_CELLS: usize = 1000;

/// An image at a size: what is encoded for the terminal.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Key {
    /// Where the image comes from.
    pub(crate) url: Url,
    /// Its size in cells.
    pub(crate) columns: u16,
    pub(crate) rows: u16,
}

/// Work for a [`Workers`] thread.
pub(crate) enum Job {
    /// Fetch the image at `url`, shown on the page at `page`, and decode it.
    Fetch {
        /// The image's address.
        url: Url,
        /// The page that shows it, which the request comes from.
        page: Url,
    },
    /// Encode an image for the terminal at a size.
    Encode {
        /// Which image, at which size.
        key: Key,
        /// The decoded image.
        image: Arc<DynamicImage>,
        /// How the terminal draws images.
        picker: Picker,
    },
}

/// A [`Job`] done.
pub(crate) enum Done {
    /// An image fetched and decoded: with its natural size in pixels, or
    /// why it couldn't be.
    Decoded {
        /// The image's address.
        url: Url,
        /// The image (perhaps scaled down) and its natural width and
        /// height, or an error.
        result: Result<(DynamicImage, u32, u32), String>,
    },
    /// An image encoded for the terminal, or why it couldn't be.
    Encoded {
        /// Which image, at which size.
        key: Key,
        /// What to draw.
        result: Result<SlicedProtocol, String>,
    },
}

/// What is known of an image.
enum Decoded {
    /// Being fetched and decoded.
    Loading,
    /// It could not be fetched or decoded.
    Failed,
    /// Ready to draw.
    Ready {
        /// The image, scaled down if it was large.
        image: Arc<DynamicImage>,
        /// Its natural size in pixels.
        width: u32,
        height: u32,
    },
}

/// An image encoded for the terminal at one size.
enum Encoded {
    /// Being encoded.
    Encoding,
    /// It could not be.
    Failed,
    /// What to draw.
    Ready(Box<SlicedProtocol>),
}

/// What the browser knows of the images of the pages in its tabs.
pub(crate) struct Images {
    /// How the terminal draws images, or `None` if images are not shown.
    picker: Option<Picker>,
    /// Every image asked for, by address.
    decoded: HashMap<Url, Decoded>,
    /// The images encoded for the terminal, at each size drawn.
    encoded: HashMap<Key, Encoded>,
    /// Work for the event loop to hand to the workers.
    jobs: Vec<Job>,
}

/// How an image has turned out, for the page that shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Status {
    /// Not known yet.
    Waiting,
    /// It could not be loaded.
    Failed,
    /// Loaded: its natural width and height in pixels.
    Loaded(u32, u32),
}

impl Images {
    /// A store that draws with `picker`, or shows no images if it is `None`.
    pub(crate) fn new(picker: Option<Picker>) -> Images {
        Images {
            picker,
            decoded: HashMap::new(),
            encoded: HashMap::new(),
            jobs: Vec::new(),
        }
    }

    /// Whether images are shown.
    pub(crate) fn shown(&self) -> bool {
        self.picker.is_some()
    }

    /// How the image at `url`, on the page at `page`, has turned out. One
    /// never asked for before is fetched.
    pub(crate) fn status(&mut self, url: &Url, page: &Url) -> Status {
        match self.decoded.get(url) {
            Some(Decoded::Ready { width, height, .. }) => Status::Loaded(*width, *height),
            Some(Decoded::Failed) => Status::Failed,
            Some(Decoded::Loading) => Status::Waiting,
            None => {
                if self.shown() {
                    self.decoded.insert(url.clone(), Decoded::Loading);
                    self.jobs.push(Job::Fetch {
                        url: url.clone(),
                        page: page.clone(),
                    });
                }
                Status::Waiting
            }
        }
    }

    /// Asks for the image `key` to be ready to draw: once it has loaded,
    /// it is encoded at that size.
    pub(crate) fn want(&mut self, key: &Key) {
        if self.encoded.contains_key(key)
            || usize::from(key.columns) > MAX_CELLS
            || usize::from(key.rows) > MAX_CELLS
        {
            return;
        }
        let (Some(picker), Some(Decoded::Ready { image, .. })) =
            (&self.picker, self.decoded.get(&key.url))
        else {
            return;
        };
        self.jobs.push(Job::Encode {
            key: key.clone(),
            image: Arc::clone(image),
            picker: picker.clone(),
        });
        self.encoded.insert(key.clone(), Encoded::Encoding);
    }

    /// Notes a job the workers have done.
    pub(crate) fn done(&mut self, done: Done) {
        match done {
            Done::Decoded { url, result } => {
                let decoded = match result {
                    Ok((image, width, height)) => Decoded::Ready {
                        image: Arc::new(image),
                        width,
                        height,
                    },
                    Err(_) => Decoded::Failed,
                };
                self.decoded.insert(url, decoded);
            }
            Done::Encoded { key, result } => {
                // Encoded for a size no longer wanted: dropped.
                if self.encoded.contains_key(&key) {
                    let encoded = match result {
                        Ok(protocol) => Encoded::Ready(Box::new(protocol)),
                        Err(_) => Encoded::Failed,
                    };
                    self.encoded.insert(key, encoded);
                }
            }
        }
    }

    /// Forgets the encoded images not in `wanted`: sizes no longer drawn.
    pub(crate) fn keep_encoded(&mut self, wanted: &HashSet<Key>) {
        self.encoded.retain(|key, _| wanted.contains(key));
    }

    /// The work to hand to the workers, which is then no longer here.
    pub(crate) fn take_jobs(&mut self) -> Vec<Job> {
        std::mem::take(&mut self.jobs)
    }

    /// Draws the image `key` with its top-left corner `row` rows below and
    /// `column` columns right of `area`'s, as much of it as is inside
    /// `area`. A row above the area is negative. Nothing is drawn until the
    /// image has loaded and been encoded (see [`Images::want`]).
    pub(crate) fn draw(&self, frame: &mut Frame, area: Rect, key: &Key, row: i64, column: usize) {
        let rows = i64::from(key.rows);
        if row >= i64::from(area.height) || row + rows <= 0 || column >= usize::from(area.width) {
            return;
        }
        // Both fit in an `i16` for any image that is encoded (no more than
        // MAX_CELLS rows): the row is within that of the area, and the
        // column inside it.
        let (Ok(y), Ok(x)) = (i16::try_from(row), i16::try_from(column)) else {
            return;
        };
        if let Some(Encoded::Ready(protocol)) = self.encoded.get(key) {
            frame.render_widget(SlicedImage::new(protocol, SignedPosition { x, y }), area);
        }
    }
}

/// Does a job: fetches and decodes, or encodes.
pub(crate) fn run(job: Job, client: &Client) -> Done {
    match job {
        Job::Fetch { url, page } => {
            let result = client
                .fetch_image(&url, &page)
                .map_err(|error| error.to_string())
                .and_then(|bytes| decode(&bytes));
            Done::Decoded { url, result }
        }
        Job::Encode { key, image, picker } => {
            let size = Size::new(key.columns, key.rows);
            let result = SlicedProtocol::new_with_resize(
                &picker,
                DynamicImage::clone(&image),
                size,
                Resize::Scale(Some(FilterType::Triangle)),
            )
            .map_err(|error| error.to_string());
            Done::Encoded { key, result }
        }
    }
}

/// Decodes an image in any format we know (PNG, JPEG, GIF, WebP, BMP, ICO
/// or SVG), into the image (scaled down if it is large) and its natural
/// width and height in pixels. An animated image is its first frame.
pub(crate) fn decode(bytes: &[u8]) -> Result<(DynamicImage, u32, u32), String> {
    if crate::svg::looks_like_svg(bytes) {
        return crate::svg::render(bytes, MAX_KEPT_SIDE);
    }
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DECODED_SIDE);
    limits.max_image_height = Some(MAX_DECODED_SIDE);
    limits.max_alloc = Some(MAX_DECODE_MEMORY);
    reader.limits(limits);
    let image = reader.decode().map_err(|error| error.to_string())?;
    let (width, height) = (image.width(), image.height());
    let image = if width.max(height) > MAX_KEPT_SIDE {
        image.resize(MAX_KEPT_SIDE, MAX_KEPT_SIDE, FilterType::Triangle)
    } else {
        image
    };
    Ok((image, width, height))
}

/// Jobs waiting for a worker: encoding first, as those images are on
/// screen, then fetching, in the order asked for.
#[derive(Default)]
struct Queue {
    encode: VecDeque<Job>,
    fetch: VecDeque<Job>,
    /// Set when the workers are no longer wanted.
    closed: bool,
}

/// What the workers share.
struct Shared {
    queue: Mutex<Queue>,
    /// Woken when a job arrives or the queue closes.
    ready: Condvar,
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, Queue> {
        // A worker that panicked can't have left the queue half-changed.
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What workers hand each [`Done`] to.
type Deliver = dyn Fn(Done) + Send + Sync;

/// Threads that do [`Job`]s and hand each [`Done`] to a function. They
/// stop when this is dropped (a fetch under way still finishes).
pub(crate) struct Workers {
    shared: Arc<Shared>,
    /// If no thread could be started: what to do jobs with, on the thread
    /// that hands them over (slower for the user, but images still come).
    inline: Option<(Arc<Client>, Arc<Deliver>)>,
}

impl Workers {
    /// Starts the workers, which fetch with `client` and hand what they
    /// have done to `deliver`.
    pub(crate) fn new(
        client: Arc<Client>,
        deliver: impl Fn(Done) + Send + Sync + 'static,
    ) -> Workers {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue::default()),
            ready: Condvar::new(),
        });
        let deliver: Arc<Deliver> = Arc::new(deliver);
        let mut started = false;
        for _ in 0..WORKERS {
            let (shared, client, deliver) = (
                Arc::clone(&shared),
                Arc::clone(&client),
                Arc::clone(&deliver),
            );
            let spawned = thread::Builder::new()
                .name("termantula-images".to_string())
                .spawn(move || {
                    while let Some(job) = next_job(&shared) {
                        deliver(run(job, &client));
                    }
                });
            started |= spawned.is_ok();
        }
        Workers {
            shared,
            inline: (!started).then_some((client, deliver)),
        }
    }

    /// Hands over jobs.
    pub(crate) fn start(&self, jobs: Vec<Job>) {
        if let Some((client, deliver)) = &self.inline {
            for job in jobs {
                deliver(run(job, client));
            }
            return;
        }
        if jobs.is_empty() {
            return;
        }
        let mut queue = self.shared.lock();
        for job in jobs {
            match job {
                Job::Encode { .. } => queue.encode.push_back(job),
                Job::Fetch { .. } => queue.fetch.push_back(job),
            }
        }
        drop(queue);
        self.shared.ready.notify_all();
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.ready.notify_all();
    }
}

/// Waits for the next job, encoding first. `None` once the queue closes.
fn next_job(shared: &Shared) -> Option<Job> {
    let mut queue = shared.lock();
    loop {
        if queue.closed {
            return None;
        }
        if let Some(job) = queue.encode.pop_front().or_else(|| queue.fetch.pop_front()) {
            return Some(job);
        }
        queue = shared
            .ready
            .wait(queue)
            .unwrap_or_else(PoisonError::into_inner);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::Browser;
    use crate::colors::Background;
    use engine::Page;
    use image::{ImageFormat, Rgb, RgbImage};
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    /// A red PNG, `width` by `height` pixels.
    fn png(width: u32, height: u32) -> Vec<u8> {
        let image = DynamicImage::ImageRgb8(RgbImage::from_pixel(width, height, Rgb([255, 0, 0])));
        let mut bytes = Cursor::new(Vec::new());
        image
            .write_to(&mut bytes, ImageFormat::Png)
            .expect("encode PNG");
        bytes.into_inner()
    }

    /// A folder for this test's files, under the system's temp folder.
    fn folder(test: &str) -> std::path::PathBuf {
        let folder =
            std::env::temp_dir().join(format!("termantula-images-{}-{test}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("temp folder");
        folder
    }

    /// A viewer 40x10 that draws images with half blocks, on `html` as a
    /// page in `folder` (so it may show the images there).
    fn viewer(folder: &std::path::Path, html: &str) -> Browser {
        let url = Url::from_file_path(folder.join("page.html")).expect("file URL");
        let page = Page::from_html(html, url, engine::Viewport::default());
        Browser::with_images(
            page,
            40,
            10,
            Background::Dark,
            Some(Picker::halfblocks()),
            engine::Spawner::manual(),
        )
    }

    /// Does the image work the viewer asks for, here and now, as the
    /// workers would, until there is none left.
    fn settle(viewer: &mut Browser) {
        let client = Client::new().expect("client");
        loop {
            viewer.update_images();
            let jobs = viewer.take_image_jobs();
            if jobs.is_empty() {
                return;
            }
            for job in jobs {
                viewer.image_done(run(job, &client));
            }
        }
    }

    /// The screen as text, one string per row, without trailing spaces.
    /// A cell of the (red) image is `#`.
    fn screen(viewer: &Browser) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(40, 10)).expect("test terminal");
        terminal.draw(|frame| viewer.draw(frame)).expect("draw");
        let buffer = terminal.backend().buffer();
        let red = ratatui::style::Color::Rgb(255, 0, 0);
        (0..buffer.area.height)
            .map(|y| {
                let row: String = (0..buffer.area.width)
                    .map(|x| match &buffer[(x, y)] {
                        cell if cell.bg == red => "#",
                        cell => cell.symbol(),
                    })
                    .collect();
                row.trim_end().to_string()
            })
            .collect()
    }

    #[test]
    fn decodes_and_keeps_the_natural_size() {
        let (image, width, height) = decode(&png(30, 20)).expect("decode");
        assert_eq!((width, height), (30, 20));
        assert_eq!((image.width(), image.height()), (30, 20));
    }

    #[test]
    fn large_images_are_kept_smaller() {
        let (image, width, height) = decode(&png(4096, 1024)).expect("decode");
        assert_eq!((width, height), (4096, 1024));
        assert_eq!((image.width(), image.height()), (2048, 512));
    }

    #[test]
    fn what_is_not_an_image_is_an_error() {
        assert!(decode(b"<html>Not found</html>").is_err());
        assert!(decode(b"").is_err());
        // A PNG cut short.
        assert!(decode(&png(10, 10)[..40]).is_err());
    }

    #[test]
    fn images_are_drawn_once_loaded() {
        let folder = folder("drawn");
        std::fs::write(folder.join("red.png"), png(80, 64)).expect("write image");
        let mut viewer = viewer(&folder, "<p>Before<p><img src=red.png alt=Red><p>After");
        // Until it has loaded: its alt text.
        assert_eq!(&screen(&viewer)[..5], ["Before", "", "Red", "", "After"]);
        settle(&mut viewer);
        // 80x64 pixels is 10 columns by 4 rows, drawn in half blocks.
        assert_eq!(
            &screen(&viewer)[..8],
            [
                "Before",
                "",
                "##########",
                "##########",
                "##########",
                "##########",
                "",
                "After"
            ]
        );
    }

    #[test]
    fn svg_images_and_inline_svgs_are_drawn() {
        let folder = folder("svg");
        let red = "<svg xmlns='http://www.w3.org/2000/svg' width='32' height='32'>\
                   <rect width='32' height='32' fill='red'/></svg>";
        std::fs::write(folder.join("red.svg"), red).expect("write image");
        let mut viewer = viewer(
            &folder,
            "<p>A<p><img src=red.svg><p>B<p>\
             <svg viewBox='0 0 8 8' width=32 height=32><rect width=8 height=8 fill=red /></svg>",
        );
        settle(&mut viewer);
        // 32 pixels square is 4 columns by 2 rows.
        assert_eq!(
            &screen(&viewer)[..9],
            ["A", "", "####", "####", "", "B", "", "####", "####"]
        );
    }

    #[test]
    fn an_image_that_fails_to_load_stays_its_alt_text() {
        let folder = folder("failed");
        std::fs::write(folder.join("bad.png"), b"not an image").expect("write file");
        let mut viewer = viewer(
            &folder,
            "<p><img src=bad.png width=80 height=64 alt=Broken> <img src=missing.png alt=Gone>",
        );
        settle(&mut viewer);
        assert_eq!(screen(&viewer)[0], "Broken Gone");
    }

    #[test]
    fn the_place_on_screen_is_kept_when_an_image_above_it_loads() {
        let folder = folder("place");
        std::fs::write(folder.join("tall.png"), png(80, 160)).expect("write image");
        let lines: String = (1..=30).map(|n| format!("<div>Line {n}</div>")).collect();
        let mut viewer = viewer(&folder, &format!("<img src=tall.png alt=Tall>{lines}"));
        let press = |viewer: &mut Browser, code| {
            viewer.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
        };
        for _ in 0..5 {
            press(&mut viewer, KeyCode::Char('j'));
        }
        assert_eq!(screen(&viewer)[0], "Line 5");
        // Ten rows taller above the screen: still at Line 5.
        settle(&mut viewer);
        assert_eq!(screen(&viewer)[0], "Line 5");

        // At the top, the image comes into view instead.
        let mut viewer = viewer_at_top(&folder, &lines);
        settle(&mut viewer);
        assert_eq!(screen(&viewer)[0], "##########");
    }

    fn viewer_at_top(folder: &std::path::Path, lines: &str) -> Browser {
        viewer(folder, &format!("<img src=tall.png alt=Tall>{lines}"))
    }

    #[test]
    fn without_a_picker_nothing_is_fetched() {
        let folder = folder("off");
        let url = Url::from_file_path(folder.join("page.html")).expect("file URL");
        let page = Page::from_html("<img src=a.png alt=A>", url, engine::Viewport::default());
        let mut viewer = Browser::with_images(
            page,
            40,
            10,
            Background::Dark,
            None,
            engine::Spawner::manual(),
        );
        viewer.update_images();
        assert!(viewer.take_image_jobs().is_empty());
        assert_eq!(screen(&viewer)[0], "A");
    }
}
