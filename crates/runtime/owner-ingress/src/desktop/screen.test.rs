#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::Cursor;
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicU8, Ordering};

use flate2::read::ZlibDecoder;

use super::*;

fn decode(png: &[u8]) -> (u32, u32, Vec<u8>) {
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    let mut at = 8;
    let (mut width, mut height, mut data) = (0, 0, Vec::new());
    while at < png.len() {
        let length = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
        let kind = &png[at + 4..at + 8];
        let body = &png[at + 8..at + 8 + length];
        let crc = u32::from_be_bytes(png[at + 8 + length..at + 12 + length].try_into().unwrap());
        let mut check = flate2::Crc::new();
        check.update(kind);
        check.update(body);
        assert_eq!(check.sum(), crc, "chunk CRC");
        match kind {
            b"IHDR" => {
                width = u32::from_be_bytes(body[..4].try_into().unwrap());
                height = u32::from_be_bytes(body[4..8].try_into().unwrap());
                assert_eq!(&body[8..], &[8, 2, 0, 0, 0]);
            }
            b"IDAT" => data.extend_from_slice(body),
            _ => {}
        }
        at += 12 + length;
    }
    let mut raw = Vec::new();
    ZlibDecoder::new(data.as_slice())
        .read_to_end(&mut raw)
        .unwrap();
    (width, height, raw)
}

#[test]
fn the_screen_is_an_rgb_png_with_the_up_filter() {
    let (width, height) = (3u32, 2u32);
    // Row 0: blue, green, red pixels in BGRX; row 1: white, black, grey.
    let frame: Vec<u8> = [
        [255, 0, 0, 0],
        [0, 255, 0, 0],
        [0, 0, 255, 0],
        [255, 255, 255, 0],
        [0, 0, 0, 0],
        [128, 128, 128, 0],
    ]
    .concat();
    let png = encode_png(Cursor::new(frame), width, height, Order::Bgrx, |_| {}).unwrap();
    let (w, h, raw) = decode(&png);
    assert_eq!((w, h), (3, 2));
    let stride = 1 + 3 * 3;
    assert_eq!(raw.len(), stride * 2);
    // Undo the Up filter.
    let mut previous = vec![0u8; 9];
    let mut pixels = Vec::new();
    for row in raw.chunks(stride) {
        assert_eq!(row[0], 2);
        let line: Vec<u8> = row[1..]
            .iter()
            .zip(&previous)
            .map(|(a, b)| a.wrapping_add(*b))
            .collect();
        pixels.extend_from_slice(&line);
        previous = line;
    }
    assert_eq!(
        pixels,
        vec![
            0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 0, 0, 0, 128, 128, 128
        ]
    );
}

#[test]
fn a_short_framebuffer_fails() {
    assert!(encode_png(Cursor::new(vec![0u8; 10]), 3, 2, Order::Bgrx, |_| {}).is_err());
}

/// A framebuffer as a VMM's run directory names it: a link to a file in the display directory.
fn framebuffer(dir: &Path) -> PathBuf {
    let file = dir.join("vm.fb");
    File::create(&file).unwrap().set_len(8 << 20).unwrap();
    let link = dir.join("framebuffer");
    std::os::unix::fs::symlink(&file, &link).unwrap();
    link
}

/// The source of a screen in the file that `link` names.
fn shown(link: &Path) -> Source {
    Source::Framebuffer(link.to_path_buf())
}

fn draw(link: &Path, at: u64, pixel: [u8; 4]) {
    let file = File::options().write(true).open(link).unwrap();
    file.write_all_at(&pixel, at * 4).unwrap();
}

fn picture(look: Look) -> (u64, Vec<u8>) {
    match look {
        Look::New(tag, png) => (tag, decode(&png).2),
        Look::Same(tag) => panic!("the picture {tag:x} again"),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_picture_is_encoded_again_only_when_the_screen_changed() {
    let dir = tempfile::tempdir().unwrap();
    let link = framebuffer(dir.path());
    let screens = Screens::new(1);
    let turns = ScreenTurns::default();
    let (black, first) = picture(screens.look(&turns, shown(&link), None).await.unwrap());
    assert_eq!(first.len(), 1_080 * (1_920 * 3 + 1));
    for _ in 0..3 {
        let look = screens
            .look(&turns, shown(&link), Some(black))
            .await
            .unwrap();
        assert_eq!(look, Look::Same(black));
    }
    // The last pixel of the display is part of the picture, and what lies past it is not.
    let last = 1_920 * 1_080 - 1;
    draw(&link, last + 1, [1, 2, 3, 4]);
    let look = screens
        .look(&turns, shown(&link), Some(black))
        .await
        .unwrap();
    assert_eq!(look, Look::Same(black));
    draw(&link, last, [1, 2, 3, 0]);
    let (changed, _) = picture(
        screens
            .look(&turns, shown(&link), Some(black))
            .await
            .unwrap(),
    );
    assert_ne!(changed, black);
    let look = screens
        .look(&turns, shown(&link), Some(changed))
        .await
        .unwrap();
    assert_eq!(look, Look::Same(changed));
}

#[tokio::test(flavor = "multi_thread")]
async fn requests_that_wait_share_one_read_which_is_never_older_than_they_are() {
    let screens = Arc::new(Screens::new(8));
    let turns = Arc::new(ScreenTurns::default());
    // Each read of this guest finds another picture.
    let reads = Arc::new(AtomicU8::new(0));
    // Another read of the screen runs: these wait for the one after it.
    let running = Arc::clone(&turns.turn).lock_owned().await;
    let ask = || {
        let (screens, turns, reads) = (screens.clone(), turns.clone(), reads.clone());
        let source = Source::Guest(Box::pin(async move {
            let read = reads.fetch_add(1, Ordering::SeqCst);
            Ok(Pixels {
                width: 1,
                height: 1,
                order: Order::Rgbx,
                data: vec![read, 0, 0, 0],
            })
        }));
        tokio::spawn(async move { screens.look(&turns, source, None).await.unwrap() })
    };
    let waiting: Vec<_> = (0..20).map(|_| ask()).collect();
    while turns
        .next
        .lock()
        .as_ref()
        .is_none_or(|next| Arc::strong_count(next) < 21)
    {
        tokio::task::yield_now().await;
    }
    assert_eq!(reads.load(Ordering::SeqCst), 0);
    drop(running);
    let mut looks = Vec::new();
    for one in waiting {
        looks.push(one.await.unwrap());
    }
    assert!(looks.iter().all(|look| *look == looks[0]));
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    // One that comes now sees what was drawn since.
    assert_ne!(ask().await.unwrap(), looks[0]);
    assert_eq!(reads.load(Ordering::SeqCst), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_reads_no_more_screens_than_it_has_places() {
    let dir = tempfile::tempdir().unwrap();
    let link = framebuffer(dir.path());
    let screens = Screens::new(1);
    let place = Arc::clone(&screens.places).try_acquire_owned().unwrap();
    let turns = ScreenTurns::default();
    let error = screens.look(&turns, shown(&link), None).await.unwrap_err();
    assert_eq!(error, ScreenError::Busy);
    drop(place);
    screens.look(&turns, shown(&link), None).await.unwrap();
}

/// A guest that writes `pixels`, or says why not.
fn written(pixels: Result<Pixels, ScreenError>) -> Source {
    Source::Guest(Box::pin(async move { pixels }))
}

#[tokio::test(flavor = "multi_thread")]
async fn a_guest_s_own_picture_is_its_size_and_its_order_of_colours() {
    let screens = Screens::new(1);
    let turns = ScreenTurns::default();
    let pixels = Pixels {
        width: 2,
        height: 1,
        order: Order::Rgbx,
        data: vec![1, 2, 3, 255, 4, 5, 6, 255],
    };
    let look = screens
        .look(&turns, written(Ok(pixels.clone())), None)
        .await;
    let Ok(Look::New(tag, png)) = look else {
        panic!("{look:?}");
    };
    assert_eq!(decode(&png), (2, 1, vec![2, 1, 2, 3, 4, 5, 6]));
    let look = screens.look(&turns, written(Ok(pixels)), Some(tag)).await;
    assert_eq!(look.unwrap(), Look::Same(tag));
    // A guest that writes none is no reason to refuse the next one.
    let none = ScreenError::NotNow("booting".to_owned());
    let look = screens.look(&turns, written(Err(none.clone())), None).await;
    assert_eq!(look.unwrap_err(), none);

    let all: Vec<_> = (0..4)
        .map(|_| Arc::clone(&screens.guests).try_acquire_owned().unwrap())
        .collect();
    let look = screens.look(&turns, written(Err(none)), None).await;
    assert_eq!(look.unwrap_err(), ScreenError::Busy);
    drop(all);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_no_framebuffer_is_not_read_as_one() {
    let dir = tempfile::tempdir().unwrap();
    let screens = Screens::new(1);
    let look = async |path: &Path| {
        let turns = ScreenTurns::default();
        screens.look(&turns, shown(path), None).await.unwrap_err()
    };
    let link = framebuffer(dir.path());
    let file = dir.path().join("vm.fb");
    File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_len(1_000)
        .unwrap();
    assert_eq!(look(&link).await, ScreenError::Unreadable);
    // A link to a link, and a directory.
    let far = dir.path().join("far");
    std::os::unix::fs::symlink(&link, &far).unwrap();
    assert_eq!(look(&far).await, ScreenError::Unreadable);
    assert_eq!(look(dir.path()).await, ScreenError::Unreadable);
    std::fs::remove_file(&file).unwrap();
    assert_eq!(look(&link).await, ScreenError::NoDisplay);
    std::fs::remove_file(&link).unwrap();
    assert_eq!(look(&link).await, ScreenError::NoDisplay);
}

#[test]
fn a_tag_is_read_as_it_was_written() {
    for tag in [0, 7, u64::MAX] {
        assert_eq!(tag_of(&etag(tag)), Some(tag));
    }
    let weak = HeaderValue::from_static("W/\"00000000000000ff\"");
    assert_eq!(tag_of(&weak), Some(255));
    for other in [
        "*",
        "",
        "\"ff\"",
        "00000000000000ff",
        "\"00000000000000fg\"",
    ] {
        assert_eq!(tag_of(&HeaderValue::from_str(other).unwrap()), None);
    }
}
