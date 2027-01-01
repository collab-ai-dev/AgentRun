use agentrun_artifact_format::{
    FrameCodec, Generation, GenerationBitmap, MemoryChainDocument, PageRun, Region, VmmIdentity,
};
use agentrun_error::BoxError;
use agentrun_identity::ArtifactId;

use super::*;
use crate::chain::GenerationPages;
use crate::fetch::tests::{data, generation, object};

/// A base of 16 data pages; a layer owning pages 2, 3 (data), 4 and 10 (zero) and 12 (data).
fn chain() -> GenerationChain {
    let mut base = GenerationPages {
        owned: GenerationBitmap::new(16),
        zero: GenerationBitmap::new(16),
    };
    for p in 0..16 {
        base.owned.set(p);
    }
    let mut layer = GenerationPages {
        owned: GenerationBitmap::new(16),
        zero: GenerationBitmap::new(16),
    };
    for p in [2, 3, 4, 10, 12] {
        layer.owned.set(p);
    }
    layer.zero.set(4);
    layer.zero.set(10);
    GenerationChain::from_bitmaps(16, vec![base, layer]).unwrap()
}

#[test]
fn a_part_packs_its_ranges_that_hold_data() {
    let part = chain().window(1, 1).unwrap();
    let packed = PackedRanges::of(&part);
    assert_eq!(packed.ranges(), &[2..5, 12..13]);
    assert_eq!(packed.pages(), 4);
    assert_eq!(packed.image_page(0), Some((2, 3)));
    assert_eq!(packed.image_page(2), Some((4, 1)));
    assert_eq!(packed.image_page(3), Some((12, 1)));
    assert_eq!(packed.image_page(4), None);
    assert_eq!(packed.device_page(4), Some(2));
    assert_eq!(packed.device_page(12), Some(3));
    assert_eq!(packed.device_page(10), None);
    assert_eq!(packed.device_page(0), None);
}

fn readers() -> Vec<(PageFetch, Option<Vec<u8>>)> {
    let base = data(16);
    let layer: Vec<u8> = data(3).iter().map(|b| b ^ 0xff).collect();
    let g0 = generation(
        16,
        0,
        GenerationData::Raw {
            object: object(1, base.len() as u64),
        },
    );
    let g1 = generation(
        5,
        2,
        GenerationData::Raw {
            object: object(2, layer.len() as u64),
        },
    );
    vec![
        (PageFetch::open(&g0, None).unwrap(), Some(base)),
        (PageFetch::open(&g1, None).unwrap(), Some(layer)),
    ]
}

#[test]
fn a_part_device_reads_its_packed_pages() {
    let part = chain().window(1, 1).unwrap();
    let source = DeviceSource::new(DeviceKind::Part, part, readers()).unwrap();
    assert_eq!(source.len(), 4 * 4096);
    let mut all = vec![0u8; 4 * 4096];
    source.read_exact_at(0, &mut all).unwrap();
    let layer: Vec<u8> = data(3).iter().map(|b| b ^ 0xff).collect();
    assert_eq!(&all[..2 * 4096], &layer[..2 * 4096]);
    assert!(all[2 * 4096..3 * 4096].iter().all(|&b| b == 0));
    assert_eq!(&all[3 * 4096..], &layer[2 * 4096..]);
    // An unaligned read inside a page.
    let mut some = vec![0u8; 100];
    source.read_exact_at(4096 + 50, &mut some).unwrap();
    assert_eq!(&some[..], &layer[4096 + 50..4096 + 150]);
    assert!(source.read_exact_at(4 * 4096 - 1, &mut [0u8; 2]).is_err());
}

#[test]
fn a_whole_device_reads_the_image() {
    let source = DeviceSource::new(DeviceKind::Whole, chain(), readers()).unwrap();
    assert!(source.packed().is_none());
    assert_eq!(source.len(), 16 * 4096);
    let mut all = vec![0u8; 16 * 4096];
    source.read_exact_at(0, &mut all).unwrap();
    let base = data(16);
    let layer: Vec<u8> = data(3).iter().map(|b| b ^ 0xff).collect();
    assert_eq!(&all[..2 * 4096], &base[..2 * 4096]);
    assert_eq!(&all[2 * 4096..4 * 4096], &layer[..2 * 4096]);
    assert!(all[4 * 4096..5 * 4096].iter().all(|&b| b == 0));
    assert_eq!(&all[5 * 4096..10 * 4096], &base[5 * 4096..10 * 4096]);
    assert_eq!(&all[12 * 4096..13 * 4096], &layer[2 * 4096..]);
    assert!(DeviceSource::new(DeviceKind::Whole, chain(), readers().split_off(1)).is_err());
}

fn document(subject: &str) -> MemoryChainDocument {
    let pages = 16_384u64;
    let bitmap = pages / 64 * 8 + 4;
    let g = |seed: u8| Generation {
        owned: object(seed, bitmap),
        zero: object(seed + 1, bitmap),
        data: GenerationData::Zfile {
            codec: FrameCodec::Lz4,
            object: object(seed + 2, 1 << 20),
            index: object(seed + 3, 1024 + 4 * 16),
        },
        owned_pages: 256,
        zero_pages: 0,
    };
    MemoryChainDocument {
        minimum_reader_major: 2,
        subject: ArtifactId::parse(subject).unwrap(),
        regions: vec![Region {
            guest_base: 0,
            len: 64 << 20,
        }],
        vmm: VmmIdentity {
            backend: "firecracker".into(),
            snapshot_format: "v1".into(),
            cpu_template: "none".into(),
        },
        generations: vec![g(10), g(20)],
        state: object(99, 1024),
        max_generation_depth: 8,
        producer: "test".into(),
        prefetch: vec![PageRun {
            first_page: 0,
            pages: 1,
        }],
    }
}

#[test]
fn a_key_names_the_generations_and_the_shape_alone() {
    let shape = KeyShape {
        queues: 4,
        queue_depth: 64,
        max_io_bytes: 256 << 10,
    };
    let a = document("art1-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3");
    let b = document("art1-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c4");
    let key = memory_device_key(DeviceKind::Whole, &a, 0..2, shape).unwrap();
    assert_eq!(key.len(), 32);
    assert!(
        key.bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    );
    // Another checkpoint of the same generations maps the same device.
    assert_eq!(
        memory_device_key(DeviceKind::Whole, &b, 0..2, shape).unwrap(),
        key
    );
    assert_ne!(
        memory_device_key(DeviceKind::Part, &a, 0..2, shape).unwrap(),
        key
    );
    assert_ne!(
        memory_device_key(DeviceKind::Whole, &a, 0..1, shape).unwrap(),
        key
    );
    let deeper = KeyShape {
        queue_depth: 128,
        ..shape
    };
    assert_ne!(
        memory_device_key(DeviceKind::Whole, &a, 0..2, deeper).unwrap(),
        key
    );
    assert!(memory_device_key(DeviceKind::Part, &a, 1..3, shape).is_err());
    assert!(memory_device_key(DeviceKind::Part, &a, 1..1, shape).is_err());
}

#[test]
fn a_held_read_of_a_device_equals_its_read_and_declines_a_missing_byte() {
    let source = DeviceSource::new(DeviceKind::Whole, chain(), readers()).unwrap();
    assert!(source.holds(0, 16 * 4096));
    let mut held = vec![0u8; 16 * 4096];
    assert!(source.read_held(0, &mut held).unwrap());
    let mut read = vec![0u8; 16 * 4096];
    source.read_exact_at(0, &mut read).unwrap();
    assert_eq!(held, read);
    let mut some = vec![0u8; 100];
    assert!(source.read_held(4096 + 50, &mut some).unwrap());
    assert_eq!(&some[..], &read[4096 + 50..4096 + 150]);

    /// The layer's object holds nothing.
    struct Cold(Vec<u8>);
    impl ByteSource for Cold {
        type Error = agentrun_layer_codec::SliceError;
        fn len(&self) -> u64 {
            self.0.len() as u64
        }
        fn read_exact_at(
            &self,
            offset: u64,
            buf: &mut [u8],
        ) -> std::result::Result<(), Self::Error> {
            self.0.as_slice().read_exact_at(offset, buf)
        }
    }
    let cold: Vec<(PageFetch, Option<Cold>)> = readers()
        .into_iter()
        .map(|(fetch, bytes)| (fetch, bytes.map(Cold)))
        .collect();
    let source = DeviceSource::new(DeviceKind::Whole, chain(), cold).unwrap();
    // Pages 4 (zero) and 10 (zero in the layer) wait on nothing; a data page does.
    assert!(source.holds(4 * 4096, 4096));
    assert!(!source.holds(0, 4096));
    let mut page = vec![0u8; 4096];
    assert!(!source.read_held(0, &mut page).unwrap());
    assert!(source.read_held(4 * 4096, &mut page).unwrap());
    assert!(page.iter().all(|&b| b == 0));
}

/// The bytes `readers` reads, by the object each generation names.
fn held_objects() -> crate::fetch::tests::Objects {
    let mut objects = crate::fetch::tests::Objects::default();
    for (fetch, bytes) in readers() {
        if let (Some(object), Some(bytes)) = (fetch.object(), bytes) {
            objects.bytes.insert(object.name, bytes);
        }
    }
    objects
}

#[tokio::test]
async fn a_waiting_read_of_a_device_reads_what_its_blocking_read_does() {
    let source = DeviceSource::new(DeviceKind::Whole, chain(), readers()).unwrap();
    let objects = held_objects();
    let mut read = vec![0u8; 16 * 4096];
    source.read_exact_at(0, &mut read).unwrap();
    let mut waiting = vec![0u8; 16 * 4096];
    source
        .read_waiting(0, &mut waiting, &objects, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(waiting, read);
    // Bytes within a page, and a read of the zero pages alone.
    let mut some = vec![0u8; 100];
    source
        .read_waiting(4096 + 50, &mut some, &objects, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(&some[..], &read[4096 + 50..4096 + 150]);
    let mut zero = vec![0xffu8; 4096];
    source
        .read_waiting(4 * 4096, &mut zero, &objects, ReadKind::Guest)
        .await
        .unwrap();
    assert!(zero.iter().all(|&b| b == 0));
    // Nothing is read past the device.
    let mut past = vec![0u8; 4096];
    assert!(
        source
            .read_waiting(16 * 4096, &mut past, &objects, ReadKind::Guest)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_waiting_read_of_a_compressed_generation_decodes_its_frames() {
    let (bytes, file, fetch) = crate::fetch::tests::compressed(16);
    let mut objects = crate::fetch::tests::Objects::default();
    let object = fetch.object().unwrap().name;
    objects.bytes.insert(object, file);
    let mut whole = GenerationPages {
        owned: GenerationBitmap::new(16),
        zero: GenerationBitmap::new(16),
    };
    for p in 0..16 {
        whole.owned.set(p);
    }
    let chain = GenerationChain::from_bitmaps(16, vec![whole]).unwrap();
    let source: DeviceSource<Vec<u8>> =
        DeviceSource::new(DeviceKind::Whole, chain, vec![(fetch, None)]).unwrap();
    let mut waiting = vec![0u8; 16 * 4096];
    source
        .read_waiting(0, &mut waiting, &objects, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(waiting, bytes);
    // A later page alone, decoded from the frame it lies in.
    let mut page = vec![0u8; 4096];
    source
        .read_waiting(9 * 4096, &mut page, &objects, ReadKind::Guest)
        .await
        .unwrap();
    assert_eq!(page, bytes[9 * 4096..10 * 4096]);
}

#[test]
fn a_read_s_object_bytes_are_named_by_generation_in_device_order() {
    let source = DeviceSource::new(DeviceKind::Whole, chain(), readers()).unwrap();
    let page = 4096u64;
    assert_eq!(
        source.object_ranges(0, 16 * page),
        vec![
            (0, 0..2 * page),
            (1, 0..2 * page),
            // Page 4 is zero: nothing names it.
            (0, 5 * page..10 * page),
            (0, 11 * page..12 * page),
            (1, 2 * page..3 * page),
            (0, 13 * page..16 * page),
        ]
    );
    // Within a page, and zero pages alone.
    assert_eq!(source.object_ranges(page + 7, 9), vec![(0, page..2 * page)]);
    assert!(source.object_ranges(4 * page, page).is_empty());
    assert!(source.object_ranges(16 * page, 1).is_empty());
    // A part's packed pages name the part's generation alone; its runs either side of the zero
    // page lie end to end in the object: one range.
    let part =
        DeviceSource::new(DeviceKind::Part, chain().window(1, 1).unwrap(), readers()).unwrap();
    assert_eq!(part.object_ranges(0, 4 * page), vec![(1, 0..3 * page)]);
}

#[tokio::test]
async fn a_warm_past_the_device_is_refused() {
    let source = DeviceSource::new(DeviceKind::Whole, chain(), readers()).unwrap();
    let objects = crate::fetch::tests::Objects::default();
    // Sixteen pages: a warm that ends past them names nothing, and is refused rather than done.
    assert!(source.warm(16 * 4096, 4096, &objects).await.is_err());
    assert!(source.warm(15 * 4096, 2 * 4096, &objects).await.is_err());
    assert!(source.warm(u64::MAX, 2, &objects).await.is_err());
    assert!(objects.reads.lock().is_empty());
}

/// Objects whose reads end only once as many as `together` of them were asked.
struct Together {
    objects: crate::fetch::tests::Objects,
    asked: tokio::sync::Barrier,
}

impl DataReader for Together {
    fn read<'a>(
        &'a self,
        object: &'a agentrun_remote_reads::ObjectRef,
        offset: u64,
        buf: &'a mut [u8],
        kind: ReadKind,
    ) -> agentrun_remote_reads::BoxFuture<'a, std::result::Result<(), BoxError>> {
        Box::pin(async move {
            self.asked.wait().await;
            self.objects.read(object, offset, buf, kind).await
        })
    }
}

/// A request over two generations pays one round trip to an origin and not two.
#[tokio::test(start_paused = true)]
async fn a_request_asks_for_the_runs_of_its_generations_together() {
    let source = DeviceSource::new(DeviceKind::Whole, chain(), readers()).unwrap();
    let mut whole = vec![0u8; 16 * 4096];
    source.read_exact_at(0, &mut whole).unwrap();
    let (first, apart) = (0..15u64)
        .find_map(|page| {
            let ranges = source.object_ranges(page * 4096, 2 * 4096);
            (ranges.len() == 2).then_some((page, ranges))
        })
        .expect("two pages of two generations beside each other");
    assert_ne!(apart[0].0, apart[1].0);
    let together = Together {
        objects: held_objects(),
        asked: tokio::sync::Barrier::new(2),
    };
    let mut read = vec![0u8; 2 * 4096];
    tokio::time::timeout(
        std::time::Duration::from_secs(5),
        source.read_waiting(first * 4096, &mut read, &together, ReadKind::Guest),
    )
    .await
    .expect("both runs are asked before one is answered")
    .unwrap();
    let at = (first * 4096) as usize;
    assert_eq!(read, whole[at..at + 2 * 4096]);
}
