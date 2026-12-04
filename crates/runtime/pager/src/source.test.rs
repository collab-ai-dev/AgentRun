use agentrun_artifact_format::{
    FrameCodec, Generation, GenerationBitmap, MemoryChainDocument, PageRun, Region, VmmIdentity,
};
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
