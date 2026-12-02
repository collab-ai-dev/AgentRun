use super::{ImageRole, LABEL_NOINLINE, PRODUCER, Recipe};
use crate::erofs::{ErofsImage, write_image};
use crate::testkit::{Kit, tree};

fn recipe() -> Recipe {
    Recipe::new(
        "sha256:abc",
        ImageRole::Layer(1),
        &["/home/user".to_owned()],
    )
}

#[test]
fn one_recipe_gives_one_version_8_uuid() {
    let uuid = recipe().uuid();
    assert_eq!(uuid, recipe().uuid());
    assert_eq!(uuid[6] >> 4, 8, "version 8");
    assert_eq!(uuid[8] >> 6, 0b10, "RFC variant");
}

#[test]
fn every_field_of_a_recipe_changes_its_uuid() {
    let base = recipe().uuid();
    let mut other = recipe();
    other.input = "sha256:abd".into();
    assert_ne!(other.uuid(), base);
    let mut other = recipe();
    other.role = ImageRole::Layer(2);
    assert_ne!(other.uuid(), base);
    let mut other = recipe();
    other.direct.clear();
    assert_ne!(other.uuid(), base);
    let mut other = recipe();
    other.producer = "another release".into();
    assert_ne!(other.uuid(), base);
    // Fields are delimited: moving bytes between them changes the UUID.
    let a = Recipe::new("ab", ImageRole::Metadata, &["/c".to_owned()]);
    let b = Recipe::new("a", ImageRole::Metadata, &["b/c".to_owned()]);
    assert_ne!(a.uuid(), b.uuid());
}

#[test]
fn roles_print_as_their_file_stems() {
    assert_eq!(ImageRole::Layer(1).to_string(), "layer-1");
    assert_eq!(ImageRole::Metadata.to_string(), "metadata");
    assert_eq!(ImageRole::Upper.to_string(), "upper");
    assert!(PRODUCER.starts_with("agentrun-image-builder "));
}

#[test]
fn a_written_image_agrees_with_its_recipe() {
    let kit = Kit::new();
    let r = recipe();
    let options = r.erofs_options(0, Vec::new());
    assert_eq!(options.label, LABEL_NOINLINE.as_bytes());
    let mut bytes = Vec::new();
    write_image(&tree(), &kit.store, &options, &mut bytes, &kit.path("x")).unwrap();
    let image = ErofsImage::open(bytes.as_slice()).unwrap();
    let profile = r.check_erofs(&image, 0, 0).unwrap();
    assert_eq!(
        profile,
        agentrun_artifact_format::FilesystemProfile::Erofs {
            block_size: 4096,
            inline_data: false,
            incompat_features: 0,
            extra_devices: 0,
        }
    );
    // Another recipe, build time or device count disagrees.
    let other = Recipe::new("sha256:other", ImageRole::Layer(1), &[]);
    let error = other.check_erofs(&image, 0, 0).unwrap_err();
    assert!(error.to_string().contains("UUID"), "{error}");
    assert!(r.check_erofs(&image, 7, 0).is_err());
    assert!(r.check_erofs(&image, 0, 1).is_err());
    // A truncated image is not whole 2 MiB.
    let short = &bytes[..bytes.len() - 4096];
    let image = ErofsImage::open(short);
    if let Ok(image) = image {
        assert!(r.check_erofs(&image, 0, 0).is_err());
    }
}

/// Needs Linux: an image written with a recipe's options passes `fsck.erofs`, and as root the
/// kernel mounts it.
#[cfg(target_os = "linux")]
#[test]
fn an_image_of_a_recipe_passes_fsck_and_mounts() {
    use crate::testkit::{describe_tree, put};
    let mut kit = Kit::new();
    let r = recipe();
    let mut t = tree();
    put(&mut t, "home/user/notes", kit.file(b"kept", 0o600));
    put(&mut t, "etc/hostname", kit.file(b"sandbox\n", 0o644));
    let mut bytes = Vec::new();
    write_image(
        &t,
        &kit.store,
        &r.erofs_options(1_700_000_000, Vec::new()),
        &mut bytes,
        &kit.path("x"),
    )
    .unwrap();
    let path = kit.path("recipe.erofs");
    std::fs::write(&path, &bytes).unwrap();
    crate::testkit::kernel::check(&path, &[], &describe_tree(&t, &kit.store));
}
