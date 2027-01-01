use std::fs::OpenOptions;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use agentrun_artifact_format::{
    DiskChainDocument, Extent, FilesystemProfile, Manifest, ObjectName, RootRole, crc32c,
};
use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest, TenantId};
use agentrun_layer_codec::{ChainReader, ReadScratch, TAR_BLOCK};
use sha2::{Digest, Sha256};

use super::{
    DISK_CHAIN_MEDIA_TYPE, EncodeOptions, EncodedImage, LAYER_MEDIA_TYPE, MAX_PREFETCH_BYTES,
    MAX_PREFETCH_RANGES, ObjectCompression, PIECE, RemoteImage, Run, cap_prefetch, move_up,
    subject_of, verify_payload,
};
use crate::erofs::{FileSource, write_image};
use crate::recipe::{ImageRole, Recipe};
use crate::testkit::{Kit, put, symlink, tree};

fn artifact() -> ArtifactId {
    ArtifactId::new_v7(false, TenantId::parse("t0a1b2c3").unwrap())
}

/// An EROFS layer image on disk.
fn erofs_image(kit: &mut Kit) -> PathBuf {
    let mut t = tree();
    for i in 0..50 {
        let bytes: Vec<u8> = (0..(i * 997 + 1)).map(|j| (j % 251) as u8 + 1).collect();
        put(
            &mut t,
            &format!("dir{}/file{i}", i % 5),
            kit.file(&bytes, 0o644),
        );
    }
    put(&mut t, "link", symlink(b"dir0/file0"));
    let path = kit.path("lower.erofs");
    let options = Recipe::new("sha256:x", ImageRole::Layer(1), &[]).erofs_options(0, Vec::new());
    let mut file = std::fs::File::create(&path).unwrap();
    write_image(&t, &kit.store, &options, &mut file, &path).unwrap();
    path
}

/// A sparse image whose superblock reads as a template's ext4 disk: data at the start, a run
/// in the middle, holes elsewhere.
fn ext4_image(dir: &Path) -> PathBuf {
    let path = dir.join("upper.ext4");
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(64 << 20).unwrap();
    let mut sb = vec![0u8; 1024];
    sb[0x18..0x1c].copy_from_slice(&2u32.to_le_bytes());
    sb[0x38..0x3a].copy_from_slice(&0xEF53u16.to_le_bytes());
    sb[0x60..0x64].copy_from_slice(&0x2c2u32.to_le_bytes());
    file.write_all_at(&sb, 1024).unwrap();
    file.write_all_at(&[0xa5; 3 * 4096], 32 << 20).unwrap();
    // A block that is written but reads as zero carries nothing.
    file.write_all_at(&[0u8; 4096], 40 << 20).unwrap();
    path
}

fn out_dir(kit: &Kit, name: &str) -> PathBuf {
    let out = kit.path(name);
    std::fs::create_dir(&out).unwrap();
    out
}

fn encode(
    image: &Path,
    role: RootRole,
    out: &Path,
    compression: ObjectCompression,
) -> EncodedImage {
    let profile = RemoteImage::profile(image).unwrap();
    let metadata = match profile {
        FilesystemProfile::Erofs { .. } => Some(RemoteImage::erofs_metadata(image).unwrap()),
        _ => None,
    };
    let options = EncodeOptions {
        compression,
        ..EncodeOptions::default()
    };
    RemoteImage::encode(image, role, profile, metadata, artifact(), out, &options).unwrap()
}

fn read_disk(encoded: &EncodedImage) -> Vec<u8> {
    let source = FileSource::open(&encoded.layer.path).unwrap();
    let reader = ChainReader::open(encoded.document.document(), vec![source]).unwrap();
    let mut disk = vec![0u8; reader.virtual_size() as usize];
    reader.read(0, &mut disk, &mut ReadScratch::new()).unwrap();
    disk
}

fn check_objects(encoded: &EncodedImage, out: &Path) {
    for object in [&encoded.layer, &encoded.chain] {
        let bytes = std::fs::read(&object.path).unwrap();
        assert_eq!(bytes.len() as u64, object.size);
        let digest = ObjectDigest::from_bytes(Sha256::digest(&bytes).into());
        assert_eq!(object.name, ObjectName::Content(digest));
        assert_eq!(object.path, out.join(digest.to_string()));
    }
    assert_eq!(encoded.layer.media_type, LAYER_MEDIA_TYPE);
    assert_eq!(encoded.chain.media_type, DISK_CHAIN_MEDIA_TYPE);
    // Nothing but objects is left in the directory.
    for entry in std::fs::read_dir(out).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        assert!(name.starts_with("sha256:"), "{name}");
    }
}

#[test]
fn a_layer_encodes_and_reads_back_as_its_image() {
    for compression in [
        ObjectCompression::Lz4 { block_kib: 16 },
        ObjectCompression::Lz4 { block_kib: 4 },
        ObjectCompression::Zstd {
            level: 1,
            block_kib: 16,
        },
        ObjectCompression::Zstd {
            level: 19,
            block_kib: 64,
        },
        ObjectCompression::None,
    ] {
        let mut kit = Kit::new();
        let image = erofs_image(&mut kit);
        let out = out_dir(&kit, "out");
        let encoded = encode(&image, RootRole::OverlayLower, &out, compression);
        check_objects(&encoded, &out);
        let bytes = std::fs::read(&image).unwrap();
        assert_eq!(read_disk(&encoded), bytes, "{compression:?}");

        let document = encoded.document.document();
        assert_eq!(document.virtual_size, bytes.len() as u64);
        let layer = encoded.layer.name.content().unwrap();
        assert_eq!(document.subject, subject_of(bytes.len() as u64, &layer));
        assert_eq!(document.logical_block_size, 4096);
        assert_eq!(document.root, RootRole::OverlayLower);
        assert_eq!(document.lowers.len(), 1);
        assert_eq!(document.lowers[0].name, encoded.layer.name);
        assert_eq!(document.lowers[0].encoded_size, encoded.layer.size);
        // The layer omits the image's zero blocks: its padding to 2 MiB costs nothing.
        assert!(document.lowers[0].layer_size < bytes.len() as u64);
        // A layer's bootstrap bytes are never carried inline.
        assert!(document.bootstrap.iter().all(|b| b.bytes.is_none()));
        assert_eq!(document.bootstrap[0].extent.offset, 0);
        for b in &document.bootstrap {
            assert!(b.extent.end().unwrap() <= encoded.layer.size);
        }
        // The prefetch hints start at the superblock and stay in bounds.
        assert_eq!(document.prefetch[0].offset, 0);
        assert!(document.prefetch.len() <= MAX_PREFETCH_RANGES);
        for p in &document.prefetch {
            assert!(p.end().unwrap() <= document.virtual_size);
            assert!(p.offset.is_multiple_of(4096));
        }
        // The stored document is the frozen one.
        let stored = std::fs::read(&encoded.chain.path).unwrap();
        assert_eq!(
            DiskChainDocument::decode(&stored).unwrap().document(),
            document
        );
    }
}

#[test]
fn the_bootstrap_extents_alone_open_the_layer() {
    for compression in [
        ObjectCompression::Lz4 { block_kib: 16 },
        ObjectCompression::Lz4 { block_kib: 64 },
        ObjectCompression::Zstd {
            level: 3,
            block_kib: 16,
        },
        ObjectCompression::None,
    ] {
        let mut kit = Kit::new();
        let image = erofs_image(&mut kit);
        let out = out_dir(&kit, "out");
        let encoded = encode(&image, RootRole::OverlayLower, &out, compression);
        let object = std::fs::read(&encoded.layer.path).unwrap();
        // Every byte the bootstrap does not name is garbage: opening reads none of them.
        let mut held = vec![0xeeu8; object.len()];
        let document = encoded.document.document();
        for b in &document.bootstrap {
            let range = b.extent.offset as usize..b.extent.end().unwrap() as usize;
            held[range.clone()].copy_from_slice(&object[range]);
        }
        let layer = &document.lowers[0];
        let open = agentrun_layer_codec::OpenLayer::open_payload(held, layer.payload).unwrap();
        assert_eq!(open.lsmt().index(), layer.index, "{compression:?}");
        assert_eq!(open.layer_size(), layer.layer_size);
    }
}

#[test]
fn the_manifest_names_the_document_and_the_layer() {
    let mut kit = Kit::new();
    let image = erofs_image(&mut kit);
    let out = out_dir(&kit, "out");
    let encoded = encode(
        &image,
        RootRole::OverlayLower,
        &out,
        ObjectCompression::Lz4 { block_kib: 16 },
    );
    let manifest = Manifest::decode(encoded.manifest.bytes()).unwrap();
    assert_eq!(
        manifest.document().kind,
        agentrun_artifact_format::ArtifactKind::Rootfs
    );
    let blobs = &manifest.document().blobs;
    assert_eq!(blobs.len(), 2);
    assert_eq!(blobs[0].name, "chain");
    assert_eq!(Some(blobs[0].digest), encoded.chain.name.content());
    assert_eq!(blobs[0].media_type, DISK_CHAIN_MEDIA_TYPE);
    assert_eq!(blobs[1].name, "layers/0");
    assert_eq!(Some(blobs[1].digest), encoded.layer.name.content());
    assert_eq!(blobs[1].size, encoded.layer.size);
}

#[test]
fn one_image_encodes_to_one_layer_and_document() {
    let mut kit = Kit::new();
    let image = erofs_image(&mut kit);
    let a = encode(
        &image,
        RootRole::OverlayLower,
        &out_dir(&kit, "a"),
        ObjectCompression::Lz4 { block_kib: 16 },
    );
    let b = encode(
        &image,
        RootRole::OverlayLower,
        &out_dir(&kit, "b"),
        ObjectCompression::Lz4 { block_kib: 16 },
    );
    assert_eq!(a.layer.name, b.layer.name);
    assert_eq!(a.document.bytes(), b.document.bytes());
    // Encoding into the same directory again keeps the objects it holds.
    let out = kit.path("a");
    let c = encode(
        &image,
        RootRole::OverlayLower,
        &out,
        ObjectCompression::Lz4 { block_kib: 16 },
    );
    assert_eq!(c.layer.path, a.layer.path);
}

#[test]
fn a_sparse_upper_reads_only_its_data_and_carries_its_bootstrap_inline() {
    let kit = Kit::new();
    let image = ext4_image(kit.dir.path());
    let out = out_dir(&kit, "out");
    let role = RootRole::OverlayUpper {
        layers: vec![ContentDigest::from_bytes([1; 32])],
        metadata: None,
        direct: vec!["/workspace".into()],
        runtime: None,
    };
    let encoded = encode(
        &image,
        role.clone(),
        &out,
        ObjectCompression::Lz4 { block_kib: 16 },
    );
    check_objects(&encoded, &out);
    let bytes = std::fs::read(&image).unwrap();
    assert_eq!(read_disk(&encoded), bytes);
    let document = encoded.document.document();
    assert_eq!(document.root, role);
    assert!(matches!(
        document.filesystem,
        FilesystemProfile::Ext4 {
            block_size: 4096,
            ..
        }
    ));
    // Two runs of data: the superblock's block and the three blocks in the middle.
    assert_eq!(document.lowers[0].index_entries, 2);
    assert_eq!(
        document.prefetch,
        [
            Extent {
                offset: 0,
                length: 4096
            },
            Extent {
                offset: 32 << 20,
                length: 3 * 4096
            }
        ]
    );
    // An upper's bootstrap is carried inline, each extent's bytes the object's.
    let object = std::fs::read(&encoded.layer.path).unwrap();
    for b in &document.bootstrap {
        let bytes = b.bytes.as_ref().unwrap();
        let start = b.extent.offset as usize;
        assert_eq!(bytes.as_slice(), &object[start..start + bytes.len()]);
    }
}

/// A writable disk is a large file with little in it: neither the encode nor its check reads
/// what is not there. This one would take many minutes to hash.
#[test]
fn an_encode_costs_what_the_image_holds_and_not_its_size() {
    let kit = Kit::new();
    let image = ext4_image(kit.dir.path());
    let small = encode(
        &image,
        RootRole::Disk,
        &out_dir(&kit, "small"),
        ObjectCompression::Lz4 { block_kib: 16 },
    );
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(&image)
        .unwrap();
    file.set_len(1 << 40).unwrap();
    let out = out_dir(&kit, "large");
    let large = encode(
        &image,
        RootRole::Disk,
        &out,
        ObjectCompression::Lz4 { block_kib: 16 },
    );
    check_objects(&large, &out);
    let document = large.document.document();
    assert_eq!(document.virtual_size, 1 << 40);
    assert_eq!(document.lowers[0].index_entries, 2);
    assert_ne!(document.subject, small.document.document().subject);
}

/// The check of a layer sees a changed block, a block it lacks and one it has too much.
#[test]
fn a_layer_that_is_not_the_image_is_refused() {
    let kit = Kit::new();
    let image = ext4_image(kit.dir.path());
    let encoded = encode(
        &image,
        RootRole::Disk,
        &out_dir(&kit, "out"),
        ObjectCompression::None,
    );
    let layer = &encoded.document.document().lowers[0];
    let size = 64 << 20;
    let bytes = std::fs::read(&image).unwrap();
    let run = |offset: usize, length: usize| Run {
        offset: offset as u64,
        length,
        crc: crc32c(&bytes[offset..offset + length]),
    };
    let check = |runs: &[Run]| verify_payload(&encoded.layer.path, layer.payload, size, runs);
    check(&[run(0, 4096), run(32 << 20, 3 * 4096)]).unwrap();
    check(&[run(0, 4096)]).unwrap_err();
    check(&[run(0, 4096), run(32 << 20, 3 * 4096), run(48 << 20, 4096)]).unwrap_err();
    let mut changed = run(32 << 20, 3 * 4096);
    changed.crc ^= 1;
    check(&[run(0, 4096), changed]).unwrap_err();
}

/// A payload of 8 GiB and more lies behind wider headers than it was written after.
#[test]
fn a_payload_moves_up_whole_over_itself() {
    let kit = Kit::new();
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(kit.path("object"))
        .unwrap();
    let payload: Vec<u8> = (0..2 * PIECE + 4096).map(|i| (i % 251) as u8).collect();
    file.write_all_at(&payload, TAR_BLOCK).unwrap();
    move_up(&file, TAR_BLOCK, 3 * TAR_BLOCK, payload.len() as u64).unwrap();
    let mut moved = vec![0u8; payload.len()];
    file.read_exact_at(&mut moved, 3 * TAR_BLOCK).unwrap();
    assert!(moved == payload);
}

#[test]
fn images_the_encode_cannot_take_are_refused() {
    let kit = Kit::new();
    let out = out_dir(&kit, "out");
    let options = EncodeOptions::default();
    let profile = FilesystemProfile::Ext4 {
        block_size: 4096,
        incompat_features: 0x2,
        ro_compat_features: 0,
    };
    let odd = kit.path("odd");
    std::fs::write(&odd, vec![1u8; 5000]).unwrap();
    assert!(
        RemoteImage::encode(
            &odd,
            RootRole::Disk,
            profile,
            None,
            artifact(),
            &out,
            &options
        )
        .is_err()
    );
    let zeros = kit.path("zeros");
    std::fs::File::create(&zeros)
        .unwrap()
        .set_len(1 << 20)
        .unwrap();
    let error = RemoteImage::encode(
        &zeros,
        RootRole::Disk,
        profile,
        None,
        artifact(),
        &out,
        &options,
    )
    .unwrap_err();
    assert!(error.to_string().contains("zero"), "{error}");
    // A layer's role over an ext4 disk.
    let image = ext4_image(kit.dir.path());
    assert!(
        RemoteImage::encode(
            &image,
            RootRole::OverlayLower,
            profile,
            None,
            artifact(),
            &out,
            &options
        )
        .is_err()
    );
    // Nothing partial is left behind.
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
}

#[test]
fn object_compression_parses_lz4_zstd_and_none() {
    assert_eq!(
        ObjectCompression::parse("lz4", 16).unwrap(),
        ObjectCompression::Lz4 { block_kib: 16 }
    );
    assert_eq!(
        ObjectCompression::parse("none", 16).unwrap(),
        ObjectCompression::None
    );
    assert!(ObjectCompression::parse("lz4", 3).is_err());
    assert!(ObjectCompression::parse("lz4", 128).is_err());
    assert_eq!(
        ObjectCompression::parse("zstd:3", 16).unwrap(),
        ObjectCompression::Zstd {
            level: 3,
            block_kib: 16
        }
    );
    assert!(ObjectCompression::parse("zstd:0", 16).is_err());
    assert!(ObjectCompression::parse("zstd:23", 16).is_err());
    assert!(ObjectCompression::parse("zstd", 16).is_err());
    assert!(ObjectCompression::parse("zstd:3", 3).is_err());
    assert!(ObjectCompression::parse("gzip", 16).is_err());
}

#[test]
fn prefetch_hints_are_capped_in_ranges_and_bytes() {
    let many: Vec<(u64, u64)> = (0..3000u64).map(|i| (i * 3 * 4096, 4096)).collect();
    let capped = cap_prefetch(many, 1 << 40);
    assert!(capped.len() <= MAX_PREFETCH_RANGES);
    assert_eq!(capped[0].offset, 0);
    let big = vec![(0, 100 << 20), (200 << 20, 10 << 20)];
    let capped = cap_prefetch(big, 1 << 40);
    assert_eq!(
        capped.iter().map(|e| e.length).sum::<u64>(),
        MAX_PREFETCH_BYTES
    );
    assert_eq!(capped.len(), 1);
    // Unaligned extents are widened to blocks and merged.
    let capped = cap_prefetch(vec![(10, 10), (4000, 200)], 1 << 20);
    assert_eq!(
        capped,
        [Extent {
            offset: 0,
            length: 8192
        }]
    );
}

#[test]
fn profiles_are_read_from_superblocks() {
    let mut kit = Kit::new();
    let erofs = erofs_image(&mut kit);
    assert!(matches!(
        RemoteImage::profile(&erofs).unwrap(),
        FilesystemProfile::Erofs {
            inline_data: false,
            ..
        }
    ));
    let extents = RemoteImage::erofs_metadata(&erofs).unwrap();
    assert_eq!(extents[0].0, 0);
    let ext4 = ext4_image(kit.dir.path());
    assert!(matches!(
        RemoteImage::profile(&ext4).unwrap(),
        FilesystemProfile::Ext4 { .. }
    ));
    let other = kit.path("other");
    std::fs::write(&other, vec![0u8; 4096]).unwrap();
    assert!(RemoteImage::profile(&other).is_err());
}
