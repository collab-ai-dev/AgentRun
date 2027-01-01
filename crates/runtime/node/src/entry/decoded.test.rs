#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::fs::MetadataExt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_launch::RefusalCode;

use super::*;
use crate::entry::pull::TemplateDisk;
use crate::testing::{FakeNode, sandbox};

const SIZE: u64 = 8_192;

fn names(dir: &Path) -> Vec<String> {
    let entries = fs::read_dir(dir).unwrap().flatten();
    let mut names: Vec<String> = entries
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Makes the image `path` as a decode does: whole under a name of its own, then placed.
fn make(path: &Path, byte: u8) -> Result<()> {
    let staged = path.with_file_name(temporary_name("image", "test"));
    fs::write(&staged, vec![byte; SIZE as usize]).unwrap();
    place(&staged, path, SIZE)
}

#[test]
fn callers_that_want_one_image_at_once_make_it_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.img");
    let made = AtomicUsize::new(0);
    std::thread::scope(|threads| {
        for _ in 0..4 {
            threads.spawn(|| {
                hold(&path, SIZE, None, || {
                    made.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(50));
                    make(&path, 7)
                })
                .unwrap();
                assert!(stands(&path, SIZE));
            });
        }
    });
    assert_eq!(made.load(Ordering::SeqCst), 1);
    assert_eq!(names(dir.path()), ["a.img"]);
    assert!(!MAKING.lock().contains_key(&path), "nobody makes it now");
}

#[test]
fn a_caller_waits_for_another_s_image_until_its_own_deadline_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.img");
    let (started, starts) = std::sync::mpsc::channel();
    let (go, gone) = std::sync::mpsc::channel::<()>();
    let image = path.as_path();
    std::thread::scope(|threads| {
        let maker = threads.spawn(move || {
            hold(image, SIZE, Some(Instant::now()), || {
                started.send(()).unwrap();
                gone.recv().unwrap();
                make(image, 7)
            })
        });
        starts.recv().unwrap();
        let until = Instant::now() + Duration::from_millis(20);
        let error = hold(&path, SIZE, Some(until), || unreachable!()).unwrap_err();
        assert_eq!(error.refusal().unwrap().code(), RefusalCode::NodeBusy);
        go.send(()).unwrap();
        // The maker's own deadline is long past, and it goes on.
        maker.join().unwrap().unwrap();
    });
    hold(&path, SIZE, None, || unreachable!()).unwrap();
}

#[test]
fn the_next_caller_makes_what_the_one_before_it_could_not() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.img");
    let failed = hold(&path, SIZE, None, || Err(EngineError::invalid("no layer")));
    assert!(failed.is_err());
    assert!(!MAKING.lock().contains_key(&path));
    hold(&path, SIZE, None, || make(&path, 7)).unwrap();
    assert!(stands(&path, SIZE));
}

#[test]
fn an_image_that_stands_is_never_replaced_and_a_file_of_another_size_makes_way() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.img");
    make(&path, 7).unwrap();
    let inode = fs::metadata(&path).unwrap().ino();
    make(&path, 9).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().ino(), inode);
    assert_eq!(fs::read(&path).unwrap()[0], 7);

    fs::write(&path, b"short").unwrap();
    make(&path, 9).unwrap();
    assert_eq!(fs::read(&path).unwrap(), vec![9; SIZE as usize]);
    assert_eq!(names(dir.path()), ["a.img"]);
}

#[test]
fn a_decode_writes_no_block_that_holds_only_zeros() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("image");
    let file = fs::File::create_new(&path).unwrap();
    let at = 1u64 << 20;
    // Zeros, data, zeros, data that ends within a unit; then a piece that is one hole.
    let mut piece = vec![0u8; 5 * HOLE + 512];
    piece[HOLE + 9] = 1;
    piece[2 * HOLE] = 2;
    piece[5 * HOLE + 511] = 3;
    file.set_len(at * 3).unwrap();
    write_data(&file, &piece, at).unwrap();
    write_data(&file, &vec![0; HOLE], 2 * at).unwrap();
    let read = fs::read(&path).unwrap();
    let start = at as usize;
    assert!(read[start..start + piece.len()] == piece[..]);
    assert!(read[..start].iter().all(|byte| *byte == 0));
    let meta = fs::metadata(&path).unwrap();
    let (blocks, data) = (meta.blocks() * 512, 3 * HOLE as u64);
    assert!(blocks <= data + 64 * 1024, "{blocks} bytes for {data}");
}

#[test]
fn a_decode_that_cannot_read_a_layer_leaves_nothing() {
    let node = FakeNode::local();
    let (disk, _) = node.publish_chain(1 << 30, 1, false);
    let document = DiskChainDocument::decode(&disk.document).unwrap();
    let dir = tempfile::tempdir().unwrap();
    // Each layer's file is there and none is a layer.
    let layer = dir.path().join("layer");
    fs::write(&layer, vec![0x5a; 4_096]).unwrap();
    let layers = vec![layer; document.lowers.len()];
    let into = dir.path().join("a.img");
    decode_chain(&document, &layers, &into).unwrap_err();
    assert_eq!(names(dir.path()), ["layer"]);
}

#[test]
fn templates_over_one_image_pulled_together_decode_it_once() {
    let node = Arc::new(FakeNode::local());
    let (disk, shown) = node.publish_chain(1 << 30, 1, false);
    *node.remote.delay.lock() = Duration::from_millis(100);
    let starts: Vec<_> = (0..4)
        .map(|n| {
            let node = Arc::clone(&node);
            let document = disk.document.clone();
            std::thread::spawn(move || {
                let reference = format!("t0a1b2c3/pulled:{n}");
                let disk = TemplateDisk::Chain { document };
                let pull = node.template_pull(&reference, "origin-1", disk);
                let request = node.template_request(sandbox(), &reference);
                node.engine().create_pulling(request, pull).unwrap();
                let local = node.local.as_ref().unwrap();
                local.template(&reference).unwrap().disk_base.clone()
            })
        })
        .collect();
    let bases: Vec<_> = starts
        .into_iter()
        .map(|start| start.join().unwrap().unwrap())
        .collect();
    assert_eq!(node.remote.fetches.load(Ordering::SeqCst), 1);
    assert!(bases.windows(2).all(|two| two[0] == two[1]));
    let mut read = vec![0u8; shown.len()];
    let image = fs::File::open(&bases[0]).unwrap();
    image.read_exact_at(&mut read, 0).unwrap();
    assert!(read == shown, "the image reads as the chain");
}

#[test]
fn an_image_is_shared_out_in_pieces_that_are_all_of_it() {
    let chunk = CHUNK;
    // Small runs side by side are one thread's; a long run is cut.
    let shared = batches([0..4_096, 8_192..12_288, chunk..3 * chunk + 512].into_iter());
    assert_eq!(shared[0], [0..4_096, 8_192..12_288, chunk..2 * chunk]);
    let (whole, rest) = (2 * chunk..3 * chunk, 3 * chunk..3 * chunk + 512);
    assert_eq!(shared[1..].concat(), [whole, rest]);
    assert_eq!(shared.len(), 3);
    assert!(batches(std::iter::empty()).is_empty());
}

#[test]
fn every_batch_is_done_once_and_a_failure_ends_the_rest() {
    let numbers: Vec<usize> = (0..500).collect();
    let done = Mutex::new(Vec::new());
    share_out(&numbers, DECODERS, |own| {
        for number in own {
            done.lock().push(*number);
        }
        Ok(())
    })
    .unwrap();
    let mut done = done.into_inner();
    done.sort_unstable();
    assert_eq!(done, numbers);

    let begun = AtomicUsize::new(0);
    let failed = share_out(&numbers, DECODERS, |own| {
        for number in own {
            begun.fetch_add(1, Ordering::SeqCst);
            if *number == 3 {
                return Err(EngineError::invalid("this one does not decode"));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    });
    assert!(failed.unwrap_err().to_string().contains("does not decode"));
    assert!(begun.load(Ordering::SeqCst) < numbers.len());
}
