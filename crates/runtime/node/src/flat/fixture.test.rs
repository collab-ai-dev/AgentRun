//! Image directories for the tests of the flat memory catalog.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use agentrun_identity::{ChainIdentity, ObjectDigest, Uuid};

use crate::flat::entry::{FlatEntry, GenerationNames, IMAGE_FILE, ImageId, ReadRun};

/// A generation whose objects are named for `tag`.
pub(crate) fn generation(tag: &str) -> GenerationNames {
    let name = |what: &str| ObjectDigest::of_bytes(format!("{tag}:{what}").as_bytes()).to_string();
    GenerationNames {
        owned: name("owned"),
        zero: name("zero"),
        data: Some(name("data")),
        index: None,
    }
}

/// Generations 1 to `n` of the chain `tag`.
pub(crate) fn chain(tag: &str, n: usize) -> Vec<GenerationNames> {
    (1..=n)
        .map(|at| generation(&format!("{tag}{at}")))
        .collect()
}

/// The identity of the chain `tag`.
pub(crate) fn chain_id(tag: &str) -> ChainIdentity {
    ChainIdentity::of_bytes(tag.as_bytes())
}

/// The image ID numbered `n`: a lower `n` is a lower ID.
pub(crate) fn image_id(n: u8) -> ImageId {
    let mut bytes = [0x01u8; 16];
    bytes[15] = n;
    ImageId::from_uuid(Uuid::from_bytes(bytes))
}

/// Writes a complete image directory of `generations` as image `id` under `root`: an image of
/// `pages` pages, read only, and its entry. Answers the directory.
pub(crate) fn write_image(
    root: &Path,
    id: ImageId,
    generations: Vec<GenerationNames>,
    pages: u64,
) -> PathBuf {
    let dir = root.join(id.to_string());
    fs::create_dir_all(&dir).unwrap();
    write_image_in(&dir, id, generations, pages);
    dir
}

/// Writes image `id`'s file and its entry into `dir`.
pub(crate) fn write_image_in(
    dir: &Path,
    id: ImageId,
    generations: Vec<GenerationNames>,
    pages: u64,
) {
    let image = dir.join(IMAGE_FILE);
    fs::write(&image, vec![0x5a; usize::try_from(pages * 4096).unwrap()]).unwrap();
    fs::set_permissions(&image, fs::Permissions::from_mode(0o444)).unwrap();
    let entry = FlatEntry::describe(
        dir,
        id,
        chain_id("x"),
        generations,
        IMAGE_FILE,
        vec![ReadRun {
            offset: 0,
            len: 4096,
        }],
    )
    .unwrap();
    entry.write(dir).unwrap();
}

/// Gives the image file of `dir` its write bit: the entry is no longer complete.
pub(crate) fn make_writable(dir: &Path) {
    fs::set_permissions(dir.join(IMAGE_FILE), fs::Permissions::from_mode(0o644)).unwrap();
}
