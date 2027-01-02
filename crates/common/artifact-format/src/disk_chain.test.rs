use agentrun_identity::ObjectDigest;

use super::{BootstrapExtent, DiskChainDocument, DiskLayer};
use crate::error::Refusal;
use crate::names::{Extent, ObjectName};
use crate::roles::{FilesystemProfile, RootRole};

fn document() -> DiskChainDocument {
    let layer = DiskLayer {
        media_type: "application/vnd.oci.image.layer.v1.tar".into(),
        name: ObjectName::Content(ObjectDigest::of_bytes(b"layer")),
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
        lowers: vec![layer.clone()],
        writable_upper_alignment: 4096,
        max_layer_depth: 16,
        producer: "agentrun 1.0.0".into(),
        bootstrap: vec![BootstrapExtent {
            object: layer.name,
            extent: Extent {
                offset: 0,
                length: 4,
            },
            bytes: None,
        }],
        prefetch: Vec::new(),
    }
}

#[test]
fn a_document_round_trips_with_its_identity() {
    let mut doc = document();
    doc.prefetch = vec![Extent {
        offset: 0,
        length: 4096,
    }];
    doc.bootstrap[0].bytes = Some(vec![1, 2, 3, 4]);
    let frozen = doc.freeze().unwrap();
    let again = DiskChainDocument::decode(frozen.bytes()).unwrap();
    assert_eq!(again.identity(), frozen.identity());
    assert_eq!(again.document(), frozen.document());
    let text = std::str::from_utf8(frozen.bytes()).unwrap();
    assert!(text.contains(r#""bytes":"AQIDBA==""#), "{text}");
    assert!(text.ends_with(r#""prefetch":[{"logical":{"offset":0,"length":4096}}]}"#));
}

#[test]
fn the_assembly_digest_ignores_what_does_not_decide_the_bytes() {
    let a = document();
    let mut b = document();
    b.producer = "another 2.0".into();
    b.max_layer_depth = 32;
    b.prefetch = vec![Extent {
        offset: 0,
        length: 512,
    }];
    assert_eq!(a.assembly_digest(), b.assembly_digest());
    b.virtual_size *= 2;
    assert_ne!(a.assembly_digest(), b.assembly_digest());
}

#[test]
fn each_run_of_lowest_layers_has_the_digest_of_the_chain_it_is() {
    let mut whole = document();
    while whole.lowers.len() < 5 {
        let mut next = whole.lowers[0].clone();
        next.name = ObjectName::Content(ObjectDigest::of_bytes(&[whole.lowers.len() as u8]));
        whole.lowers.push(next);
    }
    let assemblies = whole.lowest_assemblies();
    assert_eq!(assemblies.len(), 5);
    for (at, assembly) in assemblies.iter().enumerate() {
        let mut lowest = whole.clone();
        lowest.lowers.truncate(at + 1);
        assert_eq!(*assembly, lowest.assembly_digest(), "{} layers", at + 1);
    }
    whole.lowers.clear();
    assert!(whole.lowest_assemblies().is_empty());
}

#[test]
fn bootstrap_bytes_are_all_or_none_and_never_in_a_layer() {
    let mut doc = document();
    doc.bootstrap.push(BootstrapExtent {
        object: doc.lowers[0].name,
        extent: Extent {
            offset: 8,
            length: 1,
        },
        bytes: Some(vec![0]),
    });
    assert!(doc.clone().freeze().is_err());
    let mut lower = document();
    lower.filesystem = FilesystemProfile::Erofs {
        block_size: 4096,
        inline_data: false,
        incompat_features: 0,
        extra_devices: 0,
    };
    lower.root = RootRole::OverlayLower;
    lower.clone().freeze().unwrap();
    lower.bootstrap[0].bytes = Some(vec![0; 4]);
    assert!(lower.freeze().is_err());
}

#[test]
fn a_reader_major_above_two_is_refused() {
    let mut doc = document();
    doc.minimum_reader_major = 3;
    assert_eq!(doc.freeze().unwrap_err().refusal(), Refusal::Version);
}

#[test]
fn layers_beyond_the_qualified_depth_are_refused() {
    let mut doc = document();
    doc.max_layer_depth = 1;
    doc.lowers.push(doc.lowers[0].clone());
    assert!(doc.freeze().is_err());
}

#[test]
fn a_layer_or_a_bootstrap_that_no_node_can_read_is_refused() {
    type Change = fn(&mut DiskChainDocument);
    let cases: [(&str, Change); 8] = [
        ("shorter than its header and trailer", |d| {
            d.lowers[0].layer_size = 8191;
            d.lowers[0].index.offset = 4096;
        }),
        ("an empty payload", |d| d.lowers[0].payload.length = 0),
        ("a payload past the object's end", |d| {
            d.lowers[0].encoded_size = 0;
        }),
        ("printable ASCII", |d| {
            d.lowers[0].media_type = "application/octet\nstream".into();
        }),
        ("none of its layers", |d| {
            d.bootstrap[0].object = ObjectName::Content(ObjectDigest::of_bytes(b"elsewhere"));
        }),
        ("empty or past its object", |d| {
            d.bootstrap[0].extent.length = 0;
            d.bootstrap[0].bytes = None;
        }),
        ("empty or past its object", |d| {
            d.bootstrap[0].extent.offset = d.lowers[0].encoded_size - 3;
            d.bootstrap[0].extent.length = 4;
        }),
        ("empty or past its object", |d| {
            d.bootstrap[0].extent.offset = u64::MAX;
        }),
    ];
    document().freeze().unwrap();
    for (reason, change) in cases {
        let mut changed = document();
        change(&mut changed);
        let error = changed.freeze().unwrap_err();
        assert_eq!(error.refusal(), Refusal::Invalid, "{reason}");
        assert!(error.to_string().contains(reason), "{error}, not {reason}");
    }
}
