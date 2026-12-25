#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use tar::{EntryType, Header};

use super::{MAX_LAYERS, NextLayer, NextVersion};
use crate::content::ContentStore;
use crate::erofs::{ErofsImage, FileSource};
use crate::overlay::write_layer;
use crate::recipe::{ImageRole, Recipe};
use crate::testkit::{Kit, describe_image, dir, put, tree};
use crate::tree::StagingTree;

const OPAQUE: &str = "SCHILY.xattr.trusted.overlay.opaque";

/// Writes `layers` (base first) as a version's layer images into `dir`.
fn version(kit: &Kit, dir: &Path, layers: &[StagingTree]) -> Vec<PathBuf> {
    std::fs::create_dir_all(dir).unwrap();
    layers
        .iter()
        .enumerate()
        .map(|(i, layer)| {
            let role = ImageRole::Layer(u8::try_from(i + 1).unwrap());
            let recipe = Recipe::new("sha256:version", role, &[]);
            write_layer(layer, &kit.store, &recipe, 0, Vec::new(), dir)
                .unwrap()
                .path
        })
        .collect()
}

/// A change stream: entries of `(path, kind, data, opaque)`.
fn change(entries: &[(&str, EntryType, &[u8], bool)]) -> Vec<u8> {
    let mut out = tar::Builder::new(Vec::new());
    for (path, kind, data, opaque) in entries {
        if *opaque {
            out.append_pax_extensions([(OPAQUE, &b"y"[..])]).unwrap();
        }
        let mut header = Header::new_ustar();
        header.set_entry_type(*kind);
        header.set_mode(if *kind == EntryType::Directory {
            0o755
        } else {
            0o644
        });
        header.set_size(data.len() as u64);
        header.set_uid(0);
        header.set_gid(0);
        header.set_mtime(1);
        if *kind == EntryType::Char {
            header.set_device_major(0).unwrap();
            header.set_device_minor(0).unwrap();
        }
        out.append_data(&mut header, path, *data).unwrap();
    }
    out.into_inner().unwrap()
}

fn base_layer(kit: &mut Kit) -> StagingTree {
    let mut layer = tree();
    let keep = kit.file(b"kept", 0o644);
    put(&mut layer, "keep", keep);
    put(&mut layer, "etc", dir(0o755));
    let conf = kit.file(b"conf", 0o644);
    put(&mut layer, "etc/conf", conf);
    layer
}

fn open(path: &Path) -> ErofsImage<FileSource> {
    ErofsImage::open(FileSource::open(path).unwrap()).unwrap()
}

#[test]
fn a_change_over_one_layer_is_a_second_layer_under_an_image_of_metadata() {
    let mut kit = Kit::new();
    let base = base_layer(&mut kit);
    let layers = version(&kit, &kit.path("version"), &[base]);
    let stream = change(&[
        ("new", EntryType::Regular, b"fresh", false),
        ("keep", EntryType::Char, b"", false),
        ("etc/", EntryType::Directory, b"", true),
        ("etc/other", EntryType::Regular, b"other", false),
    ]);
    let out = kit.path("out");
    std::fs::create_dir(&out).unwrap();
    let mut store = ContentStore::create(&kit.path("spill2")).unwrap();
    let next = NextVersion {
        input: "publication",
        layers: &layers,
        direct: &[],
    }
    .build(&mut stream.as_slice(), &mut store, &out)
    .unwrap();
    assert!(!next.folded);
    assert_eq!(next.layers.len(), 2);
    assert!(matches!(&next.layers[0], NextLayer::Kept(path) if *path == layers[0]));
    let NextLayer::Built(built) = &next.layers[1] else {
        panic!("the change is no layer of its own");
    };
    assert_eq!(built.role, ImageRole::Layer(2));
    // The merged view: the new file, the whiteout hides `keep`, the opaque `etc` hides `conf`.
    let metadata = open(&next.metadata.path);
    let devices = [open(&layers[0]), open(&built.path)];
    let merged = describe_image(&metadata, &devices);
    assert_eq!(merged["new"].data, b"fresh");
    assert_eq!(merged["etc/other"].data, b"other");
    assert!(!merged.contains_key("keep"));
    assert!(!merged.contains_key("etc/conf"));
}

#[test]
fn a_change_over_four_layers_folds_into_the_top_layer() {
    let mut kit = Kit::new();
    let base = base_layer(&mut kit);
    let mut second = tree();
    let two = kit.file(b"two", 0o644);
    put(&mut second, "two", two);
    let mut third = tree();
    let three = kit.file(b"three", 0o644);
    put(&mut third, "three", three);
    let mut top = tree();
    put(&mut top, "opaque", dir(0o755));
    top.meta_mut(top.find(b"opaque", false).unwrap().unwrap())
        .unwrap()
        .xattrs
        .insert(b"trusted.overlay.opaque".to_vec(), b"y".to_vec());
    let inside = kit.file(b"inside", 0o644);
    put(&mut top, "opaque/inside", inside);
    let four = kit.file(b"four", 0o644);
    put(&mut top, "four", four);
    let layers = version(&kit, &kit.path("version"), &[base, second, third, top]);
    assert_eq!(layers.len(), MAX_LAYERS);
    let stream = change(&[
        ("added", EntryType::Regular, b"added", false),
        ("two", EntryType::Char, b"", false),
        ("four", EntryType::Regular, b"four again", false),
        ("opaque/", EntryType::Directory, b"", false),
        ("opaque/more", EntryType::Regular, b"more", false),
    ]);
    let out = kit.path("out");
    std::fs::create_dir(&out).unwrap();
    let mut store = ContentStore::create(&kit.path("spill2")).unwrap();
    let next = NextVersion {
        input: "publication",
        layers: &layers,
        direct: &[],
    }
    .build(&mut stream.as_slice(), &mut store, &out)
    .unwrap();
    assert!(next.folded);
    assert_eq!(next.layers.len(), MAX_LAYERS);
    for (i, layer) in next.layers[..3].iter().enumerate() {
        assert!(matches!(layer, NextLayer::Kept(path) if *path == layers[i]));
    }
    let NextLayer::Built(folded) = &next.layers[3] else {
        panic!("the top layer is not replaced");
    };
    assert_eq!(folded.role, ImageRole::Layer(4));
    // The folded layer: the top's own files, the change over them, the whiteout kept for the
    // layer below, and the top's opaque directory still opaque with both entries.
    let alone = describe_image::<_, FileSource>(&open(&folded.path), &[]);
    assert_eq!(alone["four"].data, b"four again");
    assert_eq!(alone["added"].data, b"added");
    assert_eq!(alone["opaque/inside"].data, b"inside");
    assert_eq!(alone["opaque/more"].data, b"more");
    assert_eq!(alone["two"].mode & 0o170_000, crate::tree::S_IFCHR);
    assert_eq!(
        alone["opaque"]
            .xattrs
            .get(&b"trusted.overlay.opaque"[..])
            .map(Vec::as_slice),
        Some(&b"y"[..])
    );
    let devices: Vec<_> = next.layers.iter().map(|l| open(l.path())).collect();
    let merged = describe_image(&open(&next.metadata.path), &devices);
    assert!(!merged.contains_key("two"));
    assert_eq!(merged["three"].data, b"three");
    assert_eq!(merged["keep"].data, b"kept");
}

#[test]
fn a_version_of_no_layer_or_past_four_is_refused() {
    let mut kit = Kit::new();
    let base = base_layer(&mut kit);
    let one = version(&kit, &kit.path("version"), &[base]);
    let five = vec![one[0].clone(); MAX_LAYERS + 1];
    let mut store = ContentStore::create(&kit.path("spill2")).unwrap();
    for layers in [Vec::new(), five] {
        let error = NextVersion {
            input: "publication",
            layers: &layers,
            direct: &[],
        }
        .build(&mut [].as_slice(), &mut store, &kit.path("out"))
        .unwrap_err();
        assert!(error.to_string().contains("layers"), "{error}");
    }
}

/// The whole path on a real ext4 disk (Linux: `mkfs.ext4` reads tar streams since e2fsprogs
/// 1.47.1): a sandbox's disk made by `mkfs.ext4` from a tree, its change encoded in user space,
/// the next version's images built over the version, and its writable disk built from the direct
/// stream, each checked by `fsck.erofs` and `e2fsck` where installed.
#[cfg(target_os = "linux")]
#[test]
fn a_sandboxs_real_ext4_disk_publishes_its_next_version() {
    use crate::erofs::FileSource as Source;
    use crate::ext4read::Ext4Reader;
    use crate::sandbox::SandboxLayer;
    use crate::upper::build_disk_from_stream;

    let mut kit = Kit::new();
    let base = base_layer(&mut kit);
    let layers = version(&kit, &kit.path("version"), &[base]);
    // The sandbox's disk as its guest left it: a new file, a whiteout of `/keep`, and a direct
    // subtree with a file.
    let mut tree = tar::Builder::new(Vec::new());
    for (path, kind, data) in [
        ("upper/", EntryType::Directory, &b""[..]),
        ("upper/new", EntryType::Regular, &b"fresh"[..]),
        ("upper/keep", EntryType::Char, &b""[..]),
        ("work/", EntryType::Directory, &b""[..]),
        ("direct/", EntryType::Directory, &b""[..]),
        ("direct/data/", EntryType::Directory, &b""[..]),
        (
            "direct/data/note",
            EntryType::Regular,
            &b"kept on the disk"[..],
        ),
    ] {
        let mut header = Header::new_ustar();
        header.set_entry_type(kind);
        header.set_mode(if kind == EntryType::Directory {
            0o755
        } else {
            0o644
        });
        header.set_uid(1000);
        header.set_gid(1000);
        header.set_mtime(5);
        header.set_size(data.len() as u64);
        if kind == EntryType::Char {
            header.set_device_major(0).unwrap();
            header.set_device_minor(0).unwrap();
        }
        tree.append_data(&mut header, path, data).unwrap();
    }
    let source_tar = kit.path("source.tar");
    std::fs::write(&source_tar, tree.into_inner().unwrap()).unwrap();
    let disk = kit.path("disk.ext4");
    if let Err(error) = build_disk_from_stream(&source_tar, &disk, 64 << 20, &[7; 16], 5) {
        eprintln!("skipped: mkfs.ext4 does not build from a tar stream here: {error}");
        return;
    }
    let reader = Ext4Reader::open(Source::open(&disk).unwrap()).unwrap();
    let lower = crate::MountedVersion::open(Source::open(&layers[0]).unwrap(), Vec::new()).unwrap();
    let mut change = Vec::new();
    let mut direct = Vec::new();
    let stats = SandboxLayer::default()
        .encode(&reader, &lower, &mut change, &mut direct)
        .unwrap();
    assert_eq!(stats.whiteouts, 1);
    let out = kit.path("out");
    std::fs::create_dir(&out).unwrap();
    let mut store = ContentStore::create(&kit.path("spill2")).unwrap();
    let next = NextVersion {
        input: "publication",
        layers: &layers,
        direct: &[],
    }
    .build(&mut change.as_slice(), &mut store, &out)
    .unwrap();
    let devices: Vec<_> = next.layers.iter().map(|l| open(l.path())).collect();
    let merged = describe_image(&open(&next.metadata.path), &devices);
    assert_eq!(merged["new"].data, b"fresh");
    assert!(!merged.contains_key("keep"));
    assert_eq!(merged["etc/conf"].data, b"conf");
    let paths: Vec<&Path> = next.layers.iter().map(NextLayer::path).collect();
    crate::testkit::kernel::fsck(&next.metadata.path, &paths);
    // The next version's writable disk: `upper/` and `work/` empty, the direct subtree whole.
    let direct_tar = kit.path("direct.tar");
    std::fs::write(&direct_tar, &direct).unwrap();
    let upper = kit.path("upper.ext4");
    build_disk_from_stream(&direct_tar, &upper, 64 << 20, &[9; 16], 5).unwrap();
    let built = Ext4Reader::open(Source::open(&upper).unwrap()).unwrap();
    let names = |reader: &Ext4Reader<Source>, inode| -> Vec<Vec<u8>> {
        let mut names: Vec<Vec<u8>> = reader
            .read_dir(&inode)
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .filter(|n| {
                n.as_slice() != b"." && n.as_slice() != b".." && n.as_slice() != b"lost+found"
            })
            .collect();
        names.sort();
        names
    };
    let root = built.root().unwrap();
    assert_eq!(
        names(&built, root.clone()),
        [b"direct".to_vec(), b"upper".to_vec(), b"work".to_vec()]
    );
    let entries = built.read_dir(&root).unwrap();
    let find = |name: &[u8]| entries.iter().find(|e| e.name == name).unwrap().ino;
    assert!(names(&built, built.inode(find(b"upper")).unwrap()).is_empty());
    let data = built
        .read_dir(&built.inode(find(b"direct")).unwrap())
        .unwrap();
    let data = data.iter().find(|e| e.name == b"data").unwrap().ino;
    let note = built.read_dir(&built.inode(data).unwrap()).unwrap();
    let note = built
        .inode(note.iter().find(|e| e.name == b"note").unwrap().ino)
        .unwrap();
    assert_eq!(built.read_all(&note, 1 << 20).unwrap(), b"kept on the disk");
    assert_eq!((note.uid, note.gid), (1000, 1000));
    match std::process::Command::new("e2fsck")
        .args(["-fn"])
        .arg(&upper)
        .output()
    {
        Ok(out) => assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        ),
        Err(_) => eprintln!("skipped: e2fsck is not installed"),
    }
}
