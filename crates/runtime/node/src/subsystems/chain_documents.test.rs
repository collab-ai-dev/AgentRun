#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use agentrun_artifact_format::{
    BootstrapExtent, DiskChainDocument, DiskLayer, Extent, FilesystemProfile, ObjectName, RootRole,
};
use agentrun_identity::{CopyId, ObjectDigest};

use super::{
    HeldAt, LayerCopies, Recorded, ServedChain, assembly_text, decoded_assembly, decoded_image,
    entry_path, layer_copies, record, shared_base, tell, tell_base, template_base, told,
};
use agentrun_publication::ChainBase;

/// A document of one layer named `layer`, produced by `producer`.
fn document(layer: &[u8], producer: &str) -> Vec<u8> {
    let layer = DiskLayer {
        media_type: "application/vnd.oci.image.layer.v1.tar".into(),
        name: ObjectName::Content(ObjectDigest::of_bytes(layer)),
        encoded_size: 1 << 22,
        payload: Extent {
            offset: 512,
            length: (1 << 22) - 1024,
        },
        layer_size: 1 << 30,
        index: Extent {
            offset: 4096,
            length: 16 * 256,
        },
        index_entries: 256,
    };
    DiskChainDocument {
        minimum_reader_major: 2,
        subject: ObjectDigest::of_bytes(b"image"),
        logical_block_size: 4096,
        virtual_size: 1 << 30,
        filesystem: FilesystemProfile::Ext4 {
            block_size: 4096,
            incompat_features: 0x2c2,
            ro_compat_features: 0x46b,
        },
        root: RootRole::Disk,
        bootstrap: vec![BootstrapExtent {
            object: layer.name,
            extent: Extent {
                offset: 0,
                length: 4,
            },
            bytes: None,
        }],
        lowers: vec![layer],
        writable_upper_alignment: 4096,
        max_layer_depth: 16,
        producer: producer.into(),
        prefetch: Vec::new(),
    }
    .freeze()
    .unwrap()
    .bytes()
    .to_vec()
}

fn assembly_of(bytes: &[u8]) -> [u8; 32] {
    *DiskChainDocument::decode(bytes)
        .unwrap()
        .assembly_digest()
        .as_bytes()
}

#[test]
fn a_recorded_chain_is_told_back_by_its_assembly() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = document(b"layer", "agentrun 1");
    let assembly = record(dir.path(), &bytes).unwrap();
    assert_eq!(assembly, assembly_of(&bytes));
    let found = told(dir.path(), &assembly).unwrap();
    assert_eq!(found.bytes(), bytes.as_slice());
    // Nothing staged stays beside the entry.
    let names: Vec<_> = fs::read_dir(entry_path(dir.path(), &assembly).parent().unwrap())
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(names.len(), 1, "{names:?}");
    // Another assembly is not told.
    let other = assembly_of(&document(b"other", "agentrun 1"));
    assert!(told(dir.path(), &other).is_none());
}

#[test]
fn an_entry_is_written_once_for_its_assembly() {
    let dir = tempfile::tempdir().unwrap();
    let first = document(b"layer", "agentrun 1");
    let second = document(b"layer", "agentrun 2");
    assert_ne!(first, second);
    let assembly = record(dir.path(), &first).unwrap();
    // A second document of the same assembly names the same layers: the first stays.
    assert_eq!(record(dir.path(), &second).unwrap(), assembly);
    assert_eq!(
        told(dir.path(), &assembly).unwrap().bytes(),
        first.as_slice()
    );
}

#[test]
fn an_entry_of_another_assembly_or_that_does_not_decode_is_not_told() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = document(b"layer", "agentrun 1");
    let assembly = record(dir.path(), &bytes).unwrap();
    let other = assembly_of(&document(b"other", "agentrun 1"));
    // A file filed under another assembly than its document's.
    fs::copy(
        entry_path(dir.path(), &assembly),
        entry_path(dir.path(), &other),
    )
    .unwrap();
    assert!(told(dir.path(), &other).is_none());
    fs::write(entry_path(dir.path(), &assembly), b"{}").unwrap();
    assert!(told(dir.path(), &assembly).is_none());
    // A document that does not decode is not recorded.
    assert!(record(dir.path(), b"not a document").is_err());
}

#[test]
fn a_decoded_image_names_its_assembly() {
    let assembly = assembly_of(&document(b"layer", "agentrun 1"));
    let name = format!("{}.img", assembly_text(&assembly).replace(':', "-"));
    let data = Path::new("/data");
    assert_eq!(
        decoded_assembly(&data.join("decoded").join(&name)),
        Some(assembly)
    );
    assert_eq!(decoded_assembly(&data.join("tools").join(&name)), None);
    assert_eq!(
        decoded_assembly(&data.join("decoded").join("holes-1073741824.img")),
        None
    );
    assert_eq!(
        decoded_assembly(&data.join("decoded").join("sha256-00.img")),
        None
    );
}

#[test]
fn each_origin_s_copies_of_a_chain_s_layers_are_kept_and_the_newest_stay() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = document(b"layer", "agentrun 1");
    let chain = told(dir.path(), &record(dir.path(), &bytes).unwrap()).unwrap();
    let assembly = assembly_of(&bytes);
    let layer = chain.lowers[0].name;
    let of = |origin: &str| layer_copies(dir.path(), &assembly, &chain, origin);
    assert_eq!(of("o1"), LayerCopies::Unknown);

    // A template whose layers have no known copy tells its document alone.
    let none = BTreeMap::new();
    let teller = |copies| HeldAt {
        origin: "o1",
        copies,
    };
    assert_eq!(tell(dir.path(), &bytes, teller(&none)).unwrap(), assembly);
    assert_eq!(of("o1"), LayerCopies::Unknown);

    let tell_copy = |origin: &str, copy: CopyId| {
        let copies = BTreeMap::from([(layer.to_string(), copy.to_string())]);
        let held = HeldAt {
            origin,
            copies: &copies,
        };
        tell(dir.path(), &bytes, held).unwrap();
    };
    let known = |origin: &str| match of(origin) {
        LayerCopies::Known(copies) => {
            assert_eq!(copies.len(), 1);
            assert_eq!(copies[0].name, layer);
            copies[0].copy
        }
        other => panic!("{other:?}"),
    };
    let (first, second, elsewhere) = (CopyId::new_v7(), CopyId::new_v7(), CopyId::new_v7());
    tell_copy("o1", first);
    assert_eq!(known("o1"), first);
    assert_eq!(of("o2"), LayerCopies::Elsewhere);
    tell_copy("o2", elsewhere);
    tell_copy("o1", second);
    assert_eq!((known("o1"), known("o2")), (second, elsewhere));
    // The copies are no chain: the map tells its one chain as before.
    assert_eq!(
        super::told_identity(dir.path(), &chain.identity())
            .unwrap()
            .bytes(),
        bytes.as_slice()
    );
    // A record that does not read is no record.
    fs::write(super::copies_path(dir.path(), &assembly), b"[]").unwrap();
    assert_eq!(of("o1"), LayerCopies::Unknown);
}

#[test]
fn the_image_of_the_most_layers_a_chain_begins_with_is_its_base() {
    let dir = tempfile::tempdir().unwrap();
    let mut chain = DiskChainDocument::decode(&document(b"one", "agentrun 1"))
        .unwrap()
        .into_parts()
        .0;
    for layer in [&b"two"[..], b"three"] {
        let mut next = chain.lowers[0].clone();
        next.name = ObjectName::Content(ObjectDigest::of_bytes(layer));
        chain.lowers.push(next);
    }
    let image_of = |count: usize| {
        let mut lowest = chain.clone();
        lowest.lowers.truncate(count);
        decoded_image(dir.path(), lowest.assembly_digest().as_bytes())
    };
    assert_eq!(template_base(&[dir.path()], &chain), None);
    fs::create_dir_all(image_of(1).parent().unwrap()).unwrap();
    let place = |count: usize, size: u64| {
        fs::File::create(image_of(count))
            .and_then(|file| file.set_len(size))
            .unwrap();
    };
    place(1, chain.virtual_size);
    assert_eq!(template_base(&[dir.path()], &chain), Some((image_of(1), 1)));
    // One of another length is not whole.
    place(2, chain.virtual_size - 4096);
    assert_eq!(template_base(&[dir.path()], &chain), Some((image_of(1), 1)));
    place(2, chain.virtual_size);
    assert_eq!(template_base(&[dir.path()], &chain), Some((image_of(2), 2)));
    // A disk of another size is not laid out over the template, whatever its layers are.
    let mut grown = chain.clone();
    grown.virtual_size *= 2;
    assert_eq!(template_base(&[dir.path()], &grown), None);
}

/// A longer chain says what its template's layers are, not what else the template's document says:
/// that one takes its place once the node is told it.
#[test]
fn a_template_known_from_a_longer_chain_makes_way_for_its_own_document() {
    let dir = tempfile::tempdir().unwrap();
    let template = document(b"template", "agentrun 1");
    let own = DiskChainDocument::decode(&template).unwrap();
    let mut chain = own.document().clone();
    let mut above = chain.lowers[0].clone();
    above.name = ObjectName::Content(ObjectDigest::of_bytes(b"what a guest wrote"));
    chain.bootstrap.push(BootstrapExtent {
        object: above.name,
        ..chain.bootstrap[0].clone()
    });
    chain.lowers.push(above);
    chain.producer = "agentrun 2".to_owned();
    let base = ChainBase::of(&chain, 1).unwrap();
    assert_eq!(base.image.as_bytes(), own.assembly_digest().as_bytes());
    assert_eq!(shared_base(dir.path(), &chain), None);

    let copies: BTreeMap<String, String> = (chain.lowers.iter())
        .map(|layer| (layer.name.to_string(), CopyId::new_v7().to_string()))
        .collect();
    let held = HeldAt {
        origin: "o1",
        copies: &copies,
    };
    tell_base(dir.path(), &chain, &base, held);
    let known = told(dir.path(), base.image.as_bytes()).unwrap();
    assert_eq!(known.document().lowers, chain.lowers[..1]);
    assert_eq!(known.document().bootstrap.len(), 1);
    assert_eq!(shared_base(dir.path(), &chain), Some(base));
    let whole = ChainBase::of(&chain, 2).unwrap();
    record(dir.path(), chain.clone().freeze().unwrap().bytes()).unwrap();
    assert_ne!(shared_base(dir.path(), &chain), Some(whole));

    // Its own document replaces that one, and no longer chain replaces it.
    tell(dir.path(), &template, held).unwrap();
    let text = || fs::read(entry_path(dir.path(), base.image.as_bytes())).unwrap();
    assert_eq!(text(), template);
    tell_base(dir.path(), &chain, &base, held);
    record(dir.path(), &document(b"template", "agentrun 3")).unwrap();
    assert_eq!(text(), template);
}

#[test]
fn a_served_disk_s_document_is_decoded_once_and_recorded_again_where_its_entry_went() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = document(b"a layer", "one");
    let chain = ServedChain {
        manifest: String::from_utf8(bytes.clone()).unwrap(),
        document: ObjectDigest::of_bytes(&bytes),
    };
    let recorded = Recorded::default();
    recorded.record_or_warn(dir.path(), &chain);
    let entry = entry_path(dir.path(), &assembly_of(&bytes));
    assert_eq!(fs::read(&entry).unwrap(), bytes);
    // The next start reads no text: one that does not decode is not even looked at.
    let unread = ServedChain {
        manifest: "no document".to_owned(),
        document: chain.document,
    };
    recorded.record_or_warn(dir.path(), &unread);
    assert_eq!(fs::read(&entry).unwrap(), bytes);
    fs::remove_file(&entry).unwrap();
    recorded.record_or_warn(dir.path(), &chain);
    assert_eq!(fs::read(&entry).unwrap(), bytes);
}
