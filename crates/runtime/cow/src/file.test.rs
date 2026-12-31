use std::fs;
use std::os::unix::fs::{FileExt, MetadataExt};

use super::*;
use crate::delta::{FlushPolicy, Ownership, ParentKind, PayloadCache};

fn header(size: u64) -> DeltaHeader {
    DeltaHeader {
        size,
        sealed: false,
        parent_kind: ParentKind::RawFile,
        parent_name: "base".to_owned(),
        flush_policy: FlushPolicy::Order,
        payload_cache: PayloadCache::Direct,
        level: 0,
        part_kind: PartKind::Payload,
        allocate_ahead: 0,
        rebase: false,
        remote: None,
    }
}

/// Writes payload block `block` as a writer does: its data, and its map byte where the map
/// records data writes.
fn write_block(file: &File, header: &DeltaHeader, block: u64, byte: u8) {
    file.write_all_at(&[byte; 4096], header.payload_offset() + block * BLOCK)
        .unwrap();
    if RECORDS_DATA {
        file.write_all_at(&[1], HEADER + block).unwrap();
    }
}

fn open(path: &Path) -> (File, PositionalIo) {
    let file = File::options().read(true).write(true).open(path).unwrap();
    let io = PositionalIo::new(file.try_clone().unwrap());
    (file, io)
}

#[test]
fn a_file_is_a_delta_no_delta_or_a_damaged_one() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.cow");
    let header = header(1 << 20);
    let file = create_delta(&path, &header).unwrap();
    assert_eq!(delta_header(&file).unwrap(), Some(header));
    // A raw disk, whatever its first bytes, and a file shorter than a header.
    let raw = dir.path().join("raw");
    fs::write(&raw, vec![7; 8192]).unwrap();
    assert_eq!(delta_header(&File::open(&raw).unwrap()).unwrap(), None);
    fs::write(&raw, b"ARCOW001").unwrap();
    assert_eq!(delta_header(&File::open(&raw).unwrap()).unwrap(), None);
    assert_eq!(
        delta_header(&File::open(dir.path()).unwrap()).unwrap(),
        None
    );
    // One bit of the header off, and a version that this build does not know.
    file.write_all_at(&[0xff], 8).unwrap();
    delta_header(&file).unwrap_err();
    file.write_all_at(b"ARCOW999", 0).unwrap();
    delta_header(&file).unwrap_err();
}

#[test]
fn a_new_delta_has_its_header_and_exact_sparse_length() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.cow");
    let header = header(1 << 20);
    let file = create_delta(&path, &header).unwrap();
    assert_eq!(file.metadata().unwrap().len(), header.file_length());
    assert_eq!(file.metadata().unwrap().mode() & 0o777, 0o600);
    let (file, io) = open(&path);
    assert_eq!(read_header(&io).unwrap(), header);
    check_length(&file, &header).unwrap();
    assert!(
        rebuild_writer_map(&file, &io, &header)
            .unwrap()
            .owned()
            .next()
            .is_none()
    );
    // The name exists: a second create fails and leaves the file.
    assert!(create_delta(&path, &header).is_err());
    assert!(path.exists());
}

#[test]
fn a_delta_made_uncached_is_the_same_file_with_nothing_of_it_in_the_page_cache() {
    let dir = crate::testkit::extent_dir();
    let header = header(1 << 20);
    let (cached, uncached) = (dir.path().join("a.cow"), dir.path().join("b.cow"));
    create_delta(&cached, &header).unwrap();
    let file = create_uncached_delta(&uncached, &header).unwrap();
    // Linux only: a read that may not wait for the disk finds no page. It comes first, since any
    // other read leaves one.
    #[cfg(target_os = "linux")]
    {
        let mut bytes = [0u8; 512];
        let read = rustix::io::preadv2(
            &file,
            &mut [std::io::IoSliceMut::new(&mut bytes)],
            0,
            rustix::io::ReadWriteFlags::NOWAIT,
        );
        assert_eq!(read, Err(rustix::io::Errno::AGAIN));
    }
    assert_eq!(file.metadata().unwrap().mode() & 0o777, 0o600);
    assert_eq!(
        std::fs::read(&uncached).unwrap(),
        std::fs::read(&cached).unwrap()
    );
    assert!(create_uncached_delta(&uncached, &header).is_err());
}

#[test]
fn a_writer_map_rebuilds_from_its_allocation_and_recorded_zeros() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.cow");
    let header = header(1 << 20);
    create_delta(&path, &header).unwrap();
    let (file, io) = open(&path);
    // Recorded zeros of blocks 1 and 5; block 5 is written after its zero.
    file.write_all_at(&[2], HEADER + 1).unwrap();
    file.write_all_at(&[2], HEADER + 5).unwrap();
    write_block(&file, &header, 4, 7);
    write_block(&file, &header, 5, 7);
    let map = rebuild_writer_map(&file, &io, &header).unwrap();
    assert_eq!(map.get(1), Some(Ownership::Zero));
    assert_eq!(map.get(4), Some(Ownership::Data));
    assert_eq!(map.get(5), Some(Ownership::Data));
    assert_eq!(map.get(6), Some(Ownership::Inherit));
    if !RECORDS_DATA {
        // The allocation alone records the writes.
        assert_eq!(written_blocks(&file, &header).unwrap(), vec![4..6]);
    }
}

/// What a rebuild tells of the blocks, in the order it tells it.
fn recovered(path: &Path, header: &DeltaHeader) -> Vec<(Range<u64>, Ownership)> {
    let (file, io) = open(path);
    let mut runs = Vec::new();
    recover_writer(&file, &io, header, &mut |blocks, ownership| {
        runs.push((blocks, ownership));
        Ok(())
    })
    .unwrap();
    runs
}

#[test]
fn a_rebuild_tells_of_the_changed_blocks_only() {
    let dir = crate::testkit::extent_dir();
    let path = dir.path().join("w.cow");
    let size = 12 * MAP_PAGE * BLOCK;
    let header = header(size);
    let file = create_delta(&path, &header).unwrap();
    assert!(recovered(&path, &header).is_empty());
    // Zeros in map pages 0 and 9, one run over the end of a page, and data in page 3.
    file.write_all_at(&[2; 3], HEADER + 5).unwrap();
    file.write_all_at(&[2; 8], HEADER + 9 * MAP_PAGE - 4)
        .unwrap();
    write_block(&file, &header, 3 * MAP_PAGE + 1, 7);
    let mut runs = recovered(&path, &header);
    runs.sort_by_key(|(blocks, _)| blocks.start);
    // The filesystem may cut a run in two at a page of its own.
    let mut joined: Vec<(Range<u64>, Ownership)> = Vec::new();
    for (blocks, ownership) in runs {
        match joined.last_mut() {
            Some((last, same)) if last.end == blocks.start && *same == ownership => {
                last.end = blocks.end;
            }
            _ => joined.push((blocks, ownership)),
        }
    }
    let data = 3 * MAP_PAGE + 1;
    assert_eq!(
        joined,
        vec![
            (5..8, Ownership::Zero),
            (data..data + 1, Ownership::Data),
            (9 * MAP_PAGE - 4..9 * MAP_PAGE + 4, Ownership::Zero),
        ]
    );
}

#[test]
fn a_rebuild_refuses_a_map_byte_that_is_no_ownership() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.cow");
    let header = header(1 << 20);
    let file = create_delta(&path, &header).unwrap();
    for (at, byte) in [(4u64, 3u8), (256, 1)] {
        file.write_all_at(&[byte], HEADER + at).unwrap();
        let (file, io) = open(&path);
        let error = rebuild_writer_map(&file, &io, &header).unwrap_err();
        assert!(
            matches!(error, crate::EngineError::Format { .. }),
            "{error:?}"
        );
        file.write_all_at(&[0], HEADER + at).unwrap();
        rebuild_writer_map(&file, &io, &header).unwrap();
    }
}

/// Linux only: elsewhere a filesystem may report a hole as data.
#[cfg(target_os = "linux")]
#[test]
fn a_file_nobody_wrote_to_holds_only_its_header() {
    let dir = crate::testkit::extent_dir();
    for (name, write) in [
        ("map", HEADER + 3),
        ("payload", header(1 << 30).payload_offset()),
    ] {
        let path = dir.path().join(name);
        let header = header(1 << 30);
        let file = create_delta(&path, &header).unwrap();
        assert!(holds_only_its_header(&file, &header).unwrap());
        file.write_all_at(&[1], write).unwrap();
        assert!(!holds_only_its_header(&file, &header).unwrap(), "{name}");
    }
}

#[test]
fn a_seal_of_a_writer_no_engine_holds_loads_back_as_its_rebuilt_map() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.cow");
    // Three map pages: the middle one stays a hole.
    let size = 2 * MAP_PAGE * BLOCK + 64 * BLOCK;
    let header = header(size);
    create_delta(&path, &header).unwrap();
    let (file, io) = open(&path);
    write_block(&file, &header, 3, 1);
    let far = 2 * MAP_PAGE + 10;
    file.write_all_at(&[2], HEADER + far).unwrap();
    let rebuilt = rebuild_writer_map(&file, &io, &header).unwrap();
    let sealed = seal_file(&file, &io).unwrap();
    assert!(sealed.sealed);
    let (file, io) = open(&path);
    let loaded = load_sealed_map(&file, &io, &sealed).unwrap();
    assert_eq!(loaded, rebuilt);
    assert_eq!(loaded.get(3), Some(Ownership::Data));
    assert_eq!(loaded.get(far), Some(Ownership::Zero));
    // The middle map page is still a hole, and its CRC is the CRC of zeros.
    let mut page = vec![1u8; PAGE];
    file.read_exact_at(&mut page, HEADER + MAP_PAGE).unwrap();
    assert!(page.iter().all(|b| *b == 0));
    // A seal of a sealed file changes nothing.
    let before = fs::read(&path).unwrap();
    seal_file(&file, &io).unwrap();
    assert_eq!(fs::read(&path).unwrap(), before);
    // The format's reader agrees.
    let decoded = crate::SealedDelta::decode(&before).unwrap();
    assert_eq!(decoded.map(), &loaded);
}

#[test]
fn a_map_written_whole_and_left_unsealed_loads_back_exactly() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.cow");
    let size = 2 * MAP_PAGE * BLOCK + 64 * BLOCK;
    let header = header(size);
    create_delta(&path, &header).unwrap();
    let (file, io) = open(&path);
    // Block 3 was written, then owned as zero: its payload stays allocated, and its map says zero.
    file.write_all_at(&[9; 4096], header.payload_offset() + 3 * BLOCK)
        .unwrap();
    file.write_all_at(&[9; 4096], header.payload_offset() + 7 * BLOCK)
        .unwrap();
    let far = 2 * MAP_PAGE + 10;
    let mut map = OwnershipMap::new(size).unwrap();
    map.set_range(3..4, Ownership::Zero).unwrap();
    map.set_range(7..8, Ownership::Data).unwrap();
    map.set_range(far..far + 2, Ownership::Data).unwrap();
    let layout = header.layout();
    let pages = (0..layout.map_pages()).filter(|page| !map.page_is_inherit(*page));
    write_map_pages(&io, &layout, pages, |page, out| {
        out.copy_from_slice(map.page(page).unwrap());
    })
    .unwrap();
    let loaded = load_written_map(&file, &io, &header).unwrap();
    assert_eq!(loaded, map);
    assert_eq!(loaded.get(3), Some(Ownership::Zero));
    assert_eq!(loaded.get(far + 1), Some(Ownership::Data));
    // A sealed delta's map loads with its CRCs, not so.
    let sealed = seal_file(&file, &io).unwrap();
    assert!(load_written_map(&file, &io, &sealed).is_err());
}

#[test]
fn a_seal_interrupted_before_its_header_is_sealed_again_whole() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.cow");
    let header = header(1 << 20);
    create_delta(&path, &header).unwrap();
    let (file, io) = open(&path);
    write_block(&file, &header, 0, 1);
    // A seal that wrote its map page and died: the page is there, the header is a writer's.
    let map = rebuild_writer_map(&file, &io, &header).unwrap();
    write_map_pages(&io, &header.layout(), [0], |p, out| {
        out.copy_from_slice(map.page(p).unwrap());
    })
    .unwrap();
    assert!(!read_header(&io).unwrap().sealed);
    // The rebuild takes the written map byte as a recorded zero, then the allocation as data.
    let again = rebuild_writer_map(&file, &io, &header).unwrap();
    assert_eq!(again, map);
    let sealed = seal_file(&file, &io).unwrap();
    assert_eq!(load_sealed_map(&file, &io, &sealed).unwrap(), map);
}

#[test]
fn an_unseal_keeps_the_map_and_zeroes_the_crcs() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.cow");
    let header = header(1 << 20);
    create_delta(&path, &header).unwrap();
    let (file, io) = open(&path);
    write_block(&file, &header, 0, 1);
    seal_file(&file, &io).unwrap();
    let writer = unseal_file(&file, &io).unwrap();
    assert!(!writer.sealed);
    let layout = header.layout();
    let mut crcs = vec![1u8; layout.crc_len as usize];
    file.read_exact_at(&mut crcs, layout.crc_offset()).unwrap();
    assert!(crcs.iter().all(|b| *b == 0));
    let map = rebuild_writer_map(&file, &io, &writer).unwrap();
    assert_eq!(map.get(0), Some(Ownership::Data));
    // An unseal of a writer changes nothing.
    assert_eq!(unseal_file(&file, &io).unwrap(), writer);
}

#[test]
fn a_sealed_map_whose_hole_page_crc_is_not_the_zero_crc_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.cow");
    let header = header(1 << 20);
    create_delta(&path, &header).unwrap();
    let (file, io) = open(&path);
    let sealed = seal_file(&file, &io).unwrap();
    load_sealed_map(&file, &io, &sealed).unwrap();
    file.write_all_at(&[0, 0, 0, 0], header.layout().crc_offset())
        .unwrap();
    let error = load_sealed_map(&file, &io, &sealed).unwrap_err();
    assert!(
        matches!(error, crate::EngineError::Format { .. }),
        "{error:?}"
    );
    // A writer is not loaded as a sealed map.
    assert!(load_sealed_map(&file, &io, &header).is_err());
}

#[test]
fn a_remote_part_descriptor_is_not_a_writer() {
    let mut descriptor = header(1 << 20);
    descriptor.sealed = true;
    descriptor.part_kind = PartKind::RemoteDescriptor;
    descriptor.remote = Some(crate::delta::RemotePart {
        digest: [1; 32],
        first: 1,
        last: 1,
    });
    assert!(check_writer(&descriptor).is_err());
    assert!(check_writer(&header(1 << 20)).is_ok());
}

#[test]
fn the_lock_is_exclusive_and_waits_a_bounded_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.cow");
    create_delta(&path, &header(1 << 20)).unwrap();
    let first = File::open(&path).unwrap();
    lock_exclusive(&first, &path, Duration::ZERO).unwrap();
    let second = File::open(&path).unwrap();
    let started = Instant::now();
    let error = lock_exclusive(&second, &path, Duration::from_millis(30)).unwrap_err();
    assert!(
        matches!(error, crate::EngineError::Locked { .. }),
        "{error:?}"
    );
    assert!(started.elapsed() >= Duration::from_millis(30));
    unlock(&first).unwrap();
    lock_exclusive(&second, &path, Duration::ZERO).unwrap();
    drop(second);
    lock_exclusive(&first, &path, Duration::ZERO).unwrap();
}

#[test]
fn a_descriptor_holds_its_map_and_part_and_no_payload() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("part.m.cow");
    let size = 64 * BLOCK;
    let mut map = OwnershipMap::new(size).unwrap();
    map.set_range(2..5, Ownership::Data).unwrap();
    map.set_range(5..7, Ownership::Zero).unwrap();
    map.set(40, Ownership::Data).unwrap();
    let part = crate::delta::RemotePart {
        digest: [7; 32],
        first: 2,
        last: 3,
    };
    let descriptor = DeltaHeader {
        sealed: true,
        part_kind: PartKind::RemoteDescriptor,
        remote: Some(part),
        ..header(size)
    };
    // A descriptor is sealed and names its part.
    assert!(write_descriptor(&path, &header(size), &map).is_err());
    assert!(!path.exists());

    write_descriptor(&path, &descriptor, &map).unwrap();
    let (file, io) = open(&path);
    let read = read_header(&io).unwrap();
    assert_eq!(read, descriptor);
    assert_eq!(fs::metadata(&path).unwrap().len(), descriptor.file_length());
    assert!(
        descriptor.file_length() <= descriptor.payload_offset(),
        "it holds no payload"
    );
    assert_eq!(load_sealed_map(&file, &io, &read).unwrap(), map);
    // The name stands: a second write is refused.
    assert!(write_descriptor(&path, &descriptor, &map).is_err());
}

/// A file's reads, counted.
#[derive(Debug)]
struct CountedReads(PositionalIo, std::sync::atomic::AtomicUsize);

impl FileIo for CountedReads {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
        self.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.0.read_at(buf, offset)
    }

    fn write_at(&self, buf: &[u8], offset: u64) -> std::io::Result<usize> {
        self.0.write_at(buf, offset)
    }

    fn punch_hole(&self, offset: u64, len: u64) -> std::io::Result<()> {
        self.0.punch_hole(offset, len)
    }

    fn allocate(&self, offset: u64, len: u64) -> std::io::Result<()> {
        self.0.allocate(offset, len)
    }

    fn sync_data(&self) -> std::io::Result<()> {
        self.0.sync_data()
    }
}

#[test]
fn a_sealed_map_of_many_short_runs_is_read_sixteen_pages_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("w.cow");
    let pages = 128;
    let header = header(pages * MAP_PAGE * BLOCK);
    create_delta(&path, &header).unwrap();
    let (file, io) = open(&path);
    // Every second map page has one block that is owned.
    for page in (0..pages).step_by(2) {
        write_block(&file, &header, page * MAP_PAGE + 7, 1);
    }
    let sealed = seal_file(&file, &io).unwrap();
    let counted = CountedReads(io, Default::default());
    let map = load_sealed_map(&file, &counted, &sealed).unwrap();
    for page in 0..pages {
        let owned = map.get(page * MAP_PAGE + 7) == Some(Ownership::Data);
        assert_eq!(owned, page % 2 == 0, "page {page}");
    }
    let reads = counted.1.into_inner();
    assert!(reads <= 1 + 8, "the CRC table and eight reads: {reads}");
}
