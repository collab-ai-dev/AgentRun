use agentrun_identity::{ContentDigest, ObjectDigest};

use super::VersionImages;
use crate::error::{FormatError, Result};
use crate::frozen::Frozen;
use crate::manifest::{ArtifactKind, Manifest};
use crate::roles::{FilesystemProfile, RootRole};
use crate::test_support::{blob, image, manifest, windows};

fn upper(layers: &[&Frozen<Manifest>], metadata: Option<&Frozen<Manifest>>) -> RootRole {
    RootRole::OverlayUpper {
        layers: layers.iter().map(|layer| layer.digest()).collect(),
        metadata: metadata.map(|image| image.digest()),
        direct: Vec::new(),
        runtime: None,
    }
}

/// The refusal's text.
fn why(checked: Result<VersionImages>) -> String {
    let refused: FormatError = checked.unwrap_err();
    refused.to_string()
}

#[test]
fn an_overlay_is_accepted_with_exactly_the_layers_its_document_names() {
    let (one, _) = image("one", RootRole::OverlayLower);
    let (two, _) = image("two", RootRole::OverlayLower);
    let digests = vec![one.digest(), two.digest()];
    let (metadata, _) = image("both", RootRole::OverlayMetadata { layers: digests });
    let (root, chain) = image("top", upper(&[&one, &two], Some(&metadata)));
    let check =
        |lowers: Vec<Frozen<Manifest>>| VersionImages::check(root.clone(), chain.bytes(), lowers);

    let checked = check(vec![one.clone(), metadata.clone(), two.clone()]).unwrap();
    assert_eq!(checked.digest(), root.digest());
    assert_eq!(checked.virtual_size(), 64 << 30);
    assert_eq!(checked.runtime(), None);
    // In a node's order, whatever the caller's: the metadata, then the layers.
    let lowers: Vec<ContentDigest> = checked
        .lowers()
        .iter()
        .map(|lower| lower.digest())
        .collect();
    assert_eq!(lowers, [metadata.digest(), one.digest(), two.digest()]);
    // Each image's content and its document.
    assert_eq!(checked.objects().len(), 8);

    let missing = why(check(vec![one.clone(), metadata.clone()]));
    assert!(missing.contains(&two.digest().to_string()), "{missing}");
    let (stray, _) = image("stray", RootRole::OverlayLower);
    let named = why(check(vec![
        one.clone(),
        two.clone(),
        metadata.clone(),
        stray.clone(),
    ]));
    assert!(named.contains(&stray.digest().to_string()), "{named}");
    let twice = why(check(vec![one.clone(), one, two, metadata]));
    assert!(twice.contains("twice"), "{twice}");
}

#[test]
fn a_whole_disk_states_its_runtime_and_has_no_layer() {
    let (root, chain) = image("disk", RootRole::WholeDisk { runtime: windows() });
    let checked = VersionImages::check(root.clone(), chain.bytes(), Vec::new()).unwrap();
    assert_eq!(checked.runtime(), Some(&windows()));
    assert!(checked.lowers().is_empty());

    let (stray, _) = image("stray", RootRole::OverlayLower);
    let refused = why(VersionImages::check(root, chain.bytes(), vec![stray]));
    assert!(refused.contains("names not"), "{refused}");
}

#[test]
fn a_root_that_does_not_boot_is_refused() {
    let (layer, _) = image("one", RootRole::OverlayLower);
    let layers = vec![layer.digest(), ContentDigest::of_bytes(b"other")];
    for role in [
        RootRole::Disk,
        RootRole::OverlayLower,
        RootRole::OverlayMetadata { layers },
    ] {
        let kind = role.kind();
        let (root, chain) = image("top", role);
        let refused = why(VersionImages::check(root, chain.bytes(), Vec::new()));
        assert!(refused.contains(kind), "{refused}");
    }
}

#[test]
fn a_filesystem_that_no_drive_of_a_guest_holds_is_refused() {
    let (layer, _) = image("one", RootRole::OverlayLower);
    let (_, chain) = image("top", upper(&[&layer], None));
    for (block_size, boots) in [(512, false), (1_024, false), (4_096, true), (8_192, false)] {
        let mut document = chain.document().clone();
        document.filesystem = FilesystemProfile::Ext4 {
            block_size,
            incompat_features: 0x2c2,
            ro_compat_features: 0x46b,
        };
        let document = document.freeze().unwrap();
        let named = ObjectDigest::of_bytes(document.bytes());
        let size = document.bytes().len() as u64;
        let root = manifest(ArtifactKind::Rootfs, vec![blob("chain", named, size)]);
        let checked = VersionImages::check(root, document.bytes(), vec![layer.clone()]);
        assert_eq!(checked.is_ok(), boots, "{block_size}");
        if !boots {
            assert!(why(checked).contains(&format!("{block_size}-byte blocks")));
        }
    }
}

#[test]
fn a_document_is_the_one_that_its_manifest_names() {
    let (layer, _) = image("one", RootRole::OverlayLower);
    let (root, _) = image("top", upper(&[&layer], None));
    let (_, other) = image("another", upper(&[&layer], None));
    let refused = why(VersionImages::check(
        root,
        other.bytes(),
        vec![layer.clone()],
    ));
    assert!(refused.contains("is not the"), "{refused}");

    let bare = manifest(
        ArtifactKind::Rootfs,
        vec![blob("layers/0", ObjectDigest::of_bytes(b"x"), 1)],
    );
    let refused = why(VersionImages::check(bare, other.bytes(), vec![layer]));
    assert!(refused.contains("no disk chain document"), "{refused}");
}

#[test]
fn a_checkpoint_is_no_image_of_a_version() {
    let (layer, _) = image("one", RootRole::OverlayLower);
    let (root, chain) = image("top", upper(&[&layer], None));
    let blobs = root.document().blobs.clone();
    let checkpoint = manifest(ArtifactKind::Snapshot, blobs.clone());
    let refused = why(VersionImages::check(
        checkpoint,
        chain.bytes(),
        vec![layer.clone()],
    ));
    assert!(refused.contains("snapshot"), "{refused}");
    let toolkit = manifest(ArtifactKind::Toolkit, blobs);
    let refused = why(VersionImages::check(root, chain.bytes(), vec![toolkit]));
    assert!(refused.contains("toolkit"), "{refused}");
}
