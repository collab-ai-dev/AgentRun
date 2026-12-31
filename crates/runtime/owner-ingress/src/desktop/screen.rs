//! The screen as a PNG: of the framebuffer, or of what an Android guest writes of its own.
//!
//! A picture is 8 MB to read and to encode, and those who look at a screen poll it, so three
//! things bound the work. A screen that has not changed since the picture whose tag the client
//! names is read and not encoded. Requests for one screen that wait for a read share it: a
//! picture is never older than the request, because a request joins a read only before its first
//! row. And the node reads no more screens at once than a share of its CPUs.
//!
//! The encoder converts rows of four bytes a pixel to RGB and compresses them with the Up filter at deflate's
//! fastest level, holding one row of each kind and the image.

use std::fs::File;
use std::future::Future;
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

use agentrun_desktop_protocol::bounds::{DISPLAY_HEIGHT, DISPLAY_WIDTH};
use ahash::RandomState;
use bytes::Bytes;
use flate2::Compression;
use flate2::write::ZlibEncoder;
use http::header::HeaderValue;
use parking_lot::Mutex;
use tokio::sync::{OnceCell, Semaphore};

use crate::metrics::METRICS;

/// The bytes of one pixel: three colours, and one that is not used.
const PIXEL: usize = 4;
/// The rows that a look at the screen reads at once.
const LOOK_ROWS: usize = 16;

/// What a look at a screen answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Look {
    /// The picture is the one that the client has.
    Same(u64),
    /// A picture and its tag.
    New(u64, Bytes),
}

/// The order of a pixel's bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// Blue, green, red: a VM's framebuffer.
    Bgrx,
    /// Red, green, blue: Android's.
    Rgbx,
}

impl Order {
    /// Where red, green and blue are.
    const fn places(self) -> [usize; 3] {
        match self {
            Order::Bgrx => [2, 1, 0],
            Order::Rgbx => [0, 1, 2],
        }
    }
}

/// A screen that a guest wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub order: Order,
    /// Four bytes for each pixel, and no more.
    pub data: Vec<u8>,
}

/// What a guest writes of its screen, when it is asked.
pub(crate) type GuestScreen = Pin<Box<dyn Future<Output = Result<Pixels, ScreenError>> + Send>>;

/// Where a picture comes from.
pub(crate) enum Source {
    /// The framebuffer that this link names.
    Framebuffer(PathBuf),
    /// The guest.
    Guest(GuestScreen),
}

/// Why there is no picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenError {
    /// The node reads as many screens as it may.
    Busy,
    /// The VM has no framebuffer.
    NoDisplay,
    /// The framebuffer cannot be read, or is not one.
    Unreadable,
    /// The guest writes none now.
    NotNow(String),
    /// The guest has nothing that writes one.
    Never(String),
}

/// The bound of the node's reads, and what its tags are made with.
#[derive(Debug)]
pub struct Screens {
    places: Arc<Semaphore>,
    /// The guests that are asked for their screens at once: each picture waits here in memory.
    guests: Arc<Semaphore>,
    /// New with each process: after a restart, a client pays one picture that it had.
    tags: RandomState,
}

/// One sandbox's reads of its screen: one at a time, and the next one, which requests join.
#[derive(Debug, Default)]
pub struct ScreenTurns {
    turn: Arc<tokio::sync::Mutex<()>>,
    next: Mutex<Option<Arc<OneRead>>>,
}

/// A read that has not begun, and then its outcome.
#[derive(Debug)]
struct OneRead {
    known: Option<u64>,
    done: OnceCell<Result<Look, ScreenError>>,
}

impl Screens {
    /// At most `places` reads at once, and four times as many guests that are asked: most of
    /// their time is the guest's.
    pub fn new(places: usize) -> Self {
        let places = places.max(1);
        Screens {
            places: Arc::new(Semaphore::new(places)),
            guests: Arc::new(Semaphore::new(places * 4)),
            tags: RandomState::new(),
        }
    }

    /// A quarter of the CPUs: the streams of the other sandboxes use the same ones.
    pub fn for_this_host() -> Self {
        let cpus = std::thread::available_parallelism().map_or(1, usize::from);
        Screens::new(cpus / 4)
    }

    /// The screen that `source` shows, unless it is the one tagged `known`.
    pub(crate) async fn look(
        &self,
        turns: &ScreenTurns,
        source: Source,
        known: Option<u64>,
    ) -> Result<Look, ScreenError> {
        let mine = {
            let mut next = turns.next.lock();
            match next.as_ref().filter(|read| read.known == known) {
                Some(read) => Arc::clone(read),
                None => Arc::clone(next.insert(Arc::new(OneRead {
                    known,
                    done: OnceCell::new(),
                }))),
            }
        };
        let look = mine.done.get_or_init(|| async {
            let turn = Arc::clone(&turns.turn).lock_owned().await;
            // The read begins: whoever comes from here on waits for the one after it.
            {
                let mut next = turns.next.lock();
                if next.as_ref().is_some_and(|read| Arc::ptr_eq(read, &mine)) {
                    *next = None;
                }
            }
            let tags = self.tags.clone();
            // The places go with the read, which a client that leaves does not stop.
            match source {
                Source::Framebuffer(path) => {
                    let Ok(place) = Arc::clone(&self.places).try_acquire_owned() else {
                        return Err(ScreenError::Busy);
                    };
                    let read = tokio::task::spawn_blocking(move || {
                        let _places = (turn, place);
                        read(&path, known, &tags)
                    });
                    read.await.unwrap_or(Err(ScreenError::Unreadable))
                }
                Source::Guest(screen) => {
                    let Ok(guest) = Arc::clone(&self.guests).try_acquire_owned() else {
                        return Err(ScreenError::Busy);
                    };
                    let places = Arc::clone(&self.places);
                    let read = tokio::spawn(async move {
                        let _places = (turn, guest);
                        let pixels = screen.await?;
                        let place = places.acquire_owned().await;
                        let read = tokio::task::spawn_blocking(move || {
                            let _place = place;
                            read_pixels(&pixels, known, &tags)
                        });
                        read.await.unwrap_or(Err(ScreenError::Unreadable))
                    });
                    read.await.unwrap_or(Err(ScreenError::Unreadable))
                }
            }
        });
        look.await.clone()
    }
}

/// A picture's tag as a response carries it.
pub(crate) fn etag(tag: u64) -> HeaderValue {
    HeaderValue::from_str(&format!("\"{tag:016x}\"")).unwrap_or(HeaderValue::from_static("\"\""))
}

/// The tag that a request names; none for another form, which then gets the picture.
pub(crate) fn tag_of(value: &HeaderValue) -> Option<u64> {
    let text = value.to_str().ok()?.trim();
    let text = text.strip_prefix("W/").unwrap_or(text);
    let hex = text.strip_prefix('"')?.strip_suffix('"')?;
    (hex.len() == 16).then(|| u64::from_str_radix(hex, 16).ok())?
}

fn read(path: &Path, known: Option<u64>, tags: &RandomState) -> Result<Look, ScreenError> {
    let (width, height) = (u32::from(DISPLAY_WIDTH), u32::from(DISPLAY_HEIGHT));
    let unreadable = |_| ScreenError::Unreadable;
    let mut file = open(path)?;
    if let Some(known) = known {
        let now = tag(&mut file, width, height, tags).map_err(unreadable)?;
        if now == known {
            return Ok(Look::Same(now));
        }
        file = open(path)?;
    }
    let began = Instant::now();
    let mut hasher = tags.build_hasher();
    let see = |row: &[u8]| hasher.write(row);
    let png = encode_png(file, width, height, Order::Bgrx, see).map_err(unreadable)?;
    METRICS
        .desktop_screen_encode_seconds
        .observe_duration(began.elapsed());
    // Of the rows that were sent, not of the look before: the guest may have drawn between them.
    Ok(Look::New(hasher.finish(), Bytes::from(png)))
}

/// The picture of what a guest wrote.
fn read_pixels(
    pixels: &Pixels,
    known: Option<u64>,
    tags: &RandomState,
) -> Result<Look, ScreenError> {
    let unreadable = |_| ScreenError::Unreadable;
    let data = pixels.data.as_slice();
    let (width, height) = (pixels.width, pixels.height);
    let now = tag(data, width, height, tags).map_err(unreadable)?;
    if known == Some(now) {
        return Ok(Look::Same(now));
    }
    let began = Instant::now();
    let png = encode_png(data, width, height, pixels.order, |_| {}).map_err(unreadable)?;
    METRICS
        .desktop_screen_encode_seconds
        .observe_duration(began.elapsed());
    Ok(Look::New(now, Bytes::from(png)))
}

/// Opens the framebuffer that the VM's run directory names by a link. The link is the node's
/// own; what it names is a file that the VMM maps, and nothing else is read as a screen.
fn open(link: &Path) -> Result<File, ScreenError> {
    let missing = |error: io::Error| match error.kind() {
        io::ErrorKind::NotFound => ScreenError::NoDisplay,
        _ => ScreenError::Unreadable,
    };
    let path: PathBuf = match std::fs::read_link(link) {
        Ok(path) => path,
        // The file itself, where the route names it.
        Err(error) if error.kind() == io::ErrorKind::InvalidInput => link.to_path_buf(),
        Err(error) => return Err(missing(error)),
    };
    let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
    let file = File::options()
        .read(true)
        .custom_flags(flags.bits().cast_signed())
        .open(path)
        .map_err(missing)?;
    let metadata = file.metadata().map_err(missing)?;
    let screen = usize::from(DISPLAY_WIDTH) * usize::from(DISPLAY_HEIGHT) * PIXEL;
    if !metadata.is_file() || metadata.len() < screen as u64 {
        return Err(ScreenError::Unreadable);
    }
    Ok(file)
}

/// The tag of the picture in `frame`: of the same rows as [`encode_png`] hands to its caller.
fn tag(mut frame: impl Read, width: u32, height: u32, tags: &RandomState) -> io::Result<u64> {
    let row = width as usize * PIXEL;
    let mut hasher = tags.build_hasher();
    let mut rows = vec![0u8; row * LOOK_ROWS];
    let mut left = height as usize;
    while left > 0 {
        let count = left.min(LOOK_ROWS);
        let part = &mut rows[..row * count];
        frame.read_exact(part)?;
        // Row by row: what a hash makes of bytes depends on how they were given to it.
        for one in part.chunks_exact(row) {
            hasher.write(one);
        }
        left -= count;
    }
    Ok(hasher.finish())
}

/// Encodes `height` rows of `width` pixels in `order` read from `frame` as an RGB PNG: the Up
/// filter, deflate's fastest level. Each row is shown to `see` as it was read.
pub fn encode_png(
    mut frame: impl Read,
    width: u32,
    height: u32,
    order: Order,
    mut see: impl FnMut(&[u8]),
) -> io::Result<Vec<u8>> {
    let pixels = width as usize;
    let [red, green, blue] = order.places();
    let mut line = vec![0u8; pixels * PIXEL];
    let mut previous = vec![0u8; pixels * 3];
    let mut row = vec![0u8; pixels * 3 + 1];
    let mut deflate = ZlibEncoder::new(Vec::new(), Compression::fast());
    for _ in 0..height {
        frame.read_exact(&mut line)?;
        see(&line);
        row[0] = 2; // Up
        for (index, pixel) in line.chunks_exact(PIXEL).enumerate() {
            let rgb = [pixel[red], pixel[green], pixel[blue]];
            for (channel, value) in rgb.into_iter().enumerate() {
                let at = index * 3 + channel;
                row[at + 1] = value.wrapping_sub(previous[at]);
                previous[at] = value;
            }
        }
        deflate.write_all(&row)?;
    }
    let data = deflate.finish()?;

    let mut png = Vec::with_capacity(data.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut header = Vec::with_capacity(13);
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut png, b"IHDR", &header);
    chunk(&mut png, b"IDAT", &data);
    chunk(&mut png, b"IEND", &[]);
    Ok(png)
}

fn chunk(png: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    png.extend_from_slice(&(data.len() as u32).to_be_bytes());
    png.extend_from_slice(kind);
    png.extend_from_slice(data);
    let mut crc = flate2::Crc::new();
    crc.update(kind);
    crc.update(data);
    png.extend_from_slice(&crc.sum().to_be_bytes());
}

#[cfg(test)]
#[path = "screen.test.rs"]
mod tests;
