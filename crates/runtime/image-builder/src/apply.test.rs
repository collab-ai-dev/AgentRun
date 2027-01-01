use std::io::Write;

use sha2::{Digest, Sha256};

use super::{LayerCompression, apply_layer, parse_pax_time, percent_decode, representable_xattr};
use crate::content::ContentStore;
use crate::tree::{FileData, Metadata, NodeKind, StagingTree};

/// Builds tar layers entry by entry.
struct Layer {
    builder: tar::Builder<Vec<u8>>,
}

impl Layer {
    fn new() -> Self {
        Layer {
            builder: tar::Builder::new(Vec::new()),
        }
    }

    fn header(kind: tar::EntryType, mode: u32) -> tar::Header {
        let mut header = tar::Header::new_gnu();
        header.set_entry_type(kind);
        header.set_mode(mode);
        header.set_uid(0);
        header.set_gid(0);
        header.set_mtime(1_600_000_000);
        header.set_size(0);
        header
    }

    fn dir(mut self, path: &str, mode: u32) -> Self {
        let mut header = Self::header(tar::EntryType::Directory, mode);
        self.builder
            .append_data(&mut header, path, std::io::empty())
            .unwrap();
        self
    }

    fn file(self, path: &str, data: &[u8]) -> Self {
        self.file_owned(path, data, 0o644, 0, 0)
    }

    fn file_owned(mut self, path: &str, data: &[u8], mode: u32, uid: u64, gid: u64) -> Self {
        let mut header = Self::header(tar::EntryType::Regular, mode);
        header.set_uid(uid);
        header.set_gid(gid);
        header.set_size(data.len() as u64);
        self.builder.append_data(&mut header, path, data).unwrap();
        self
    }

    fn symlink(mut self, path: &str, target: &str) -> Self {
        let mut header = Self::header(tar::EntryType::Symlink, 0o777);
        self.builder.append_link(&mut header, path, target).unwrap();
        self
    }

    fn hard_link(mut self, path: &str, target: &str) -> Self {
        let mut header = Self::header(tar::EntryType::Link, 0o644);
        self.builder.append_link(&mut header, path, target).unwrap();
        self
    }

    fn device(mut self, path: &str, kind: tar::EntryType, major: u32, minor: u32) -> Self {
        let mut header = Self::header(kind, 0o600);
        header.set_device_major(major).unwrap();
        header.set_device_minor(minor).unwrap();
        self.builder
            .append_data(&mut header, path, std::io::empty())
            .unwrap();
        self
    }

    fn pax(mut self, records: &[(&str, &[u8])]) -> Self {
        self.builder
            .append_pax_extensions(records.iter().map(|(k, v)| (*k, *v)))
            .unwrap();
        self
    }

    /// An entry whose name the builder would refuse, written raw.
    fn raw_file(mut self, name: &[u8], data: &[u8]) -> Self {
        let mut header = Self::header(tar::EntryType::Regular, 0o644);
        header.as_old_mut().name[..name.len()].copy_from_slice(name);
        header.set_size(data.len() as u64);
        header.set_cksum();
        self.builder.append(&header, data).unwrap();
        self
    }

    fn bytes(self) -> Vec<u8> {
        self.builder.into_inner().unwrap()
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    store: ContentStore,
    tree: StagingTree,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ContentStore::create(&dir.path().join("spill")).unwrap();
        Fixture {
            _dir: dir,
            store,
            tree: StagingTree::new(Metadata::with_mode(0o755)),
        }
    }

    fn apply(&mut self, layer: Layer) -> super::LayerStats {
        let bytes = layer.bytes();
        apply_layer(
            &mut self.tree,
            &mut self.store,
            &mut bytes.as_slice(),
            LayerCompression::None,
        )
        .unwrap()
    }

    fn try_apply(&mut self, layer: Layer) -> crate::Result<super::LayerStats> {
        let bytes = layer.bytes();
        apply_layer(
            &mut self.tree,
            &mut self.store,
            &mut bytes.as_slice(),
            LayerCompression::None,
        )
    }

    fn exists(&self, path: &str) -> bool {
        self.tree.find(path.as_bytes(), false).unwrap().is_some()
    }

    fn content(&self, path: &str) -> Vec<u8> {
        let id = self.tree.find(path.as_bytes(), false).unwrap().unwrap();
        match &self.tree.node(id).unwrap().kind {
            NodeKind::File(FileData::Stored(c)) => self.store.read_all(c, 1 << 20).unwrap(),
            other => panic!("{path} is not a stored file: {other:?}"),
        }
    }

    fn paths(&self) -> Vec<String> {
        self.tree
            .walk()
            .unwrap()
            .into_iter()
            .map(|(p, _)| String::from_utf8(p).unwrap())
            .collect()
    }
}

#[test]
fn entries_land_with_their_kind_and_metadata() {
    let mut f = Fixture::new();
    let layer = Layer::new()
        .dir("usr/", 0o755)
        .dir("usr/bin/", 0o755)
        .file_owned("usr/bin/tool", b"#!/bin/sh\n", 0o4755, 1000, 1001)
        .symlink("usr/bin/alias", "tool")
        .device("dev/null", tar::EntryType::Char, 1, 3)
        .device("dev/loop0", tar::EntryType::Block, 7, 0)
        .device("run/fifo", tar::EntryType::Fifo, 0, 0);
    let bytes = layer.bytes();
    let stats = apply_layer(
        &mut f.tree,
        &mut f.store,
        &mut bytes.as_slice(),
        LayerCompression::None,
    )
    .unwrap();
    assert_eq!(stats.entries, 7);
    assert_eq!(stats.diff_id, <[u8; 32]>::from(Sha256::digest(&bytes)));
    assert_eq!(stats.tar_bytes, bytes.len() as u64);

    let tool = f.tree.find(b"usr/bin/tool", false).unwrap().unwrap();
    let node = f.tree.node(tool).unwrap();
    assert_eq!(node.meta.mode, 0o4755);
    assert_eq!((node.meta.uid, node.meta.gid), (1000, 1001));
    assert_eq!(node.meta.mtime, 1_600_000_000);
    assert_eq!(f.content("usr/bin/tool"), b"#!/bin/sh\n");
    let alias = f.tree.find(b"usr/bin/alias", false).unwrap().unwrap();
    assert_eq!(
        f.tree.node(alias).unwrap().kind,
        NodeKind::Symlink(b"tool".to_vec())
    );
    let null = f.tree.find(b"dev/null", false).unwrap().unwrap();
    assert_eq!(
        f.tree.node(null).unwrap().kind,
        NodeKind::CharDevice { major: 1, minor: 3 }
    );
    let lo = f.tree.find(b"dev/loop0", false).unwrap().unwrap();
    assert_eq!(
        f.tree.node(lo).unwrap().kind,
        NodeKind::BlockDevice { major: 7, minor: 0 }
    );
    let fifo = f.tree.find(b"run/fifo", false).unwrap().unwrap();
    assert_eq!(f.tree.node(fifo).unwrap().kind, NodeKind::Fifo);
    // `dev` and `run` were implied: root's, 0755.
    let dev = f.tree.find(b"dev", false).unwrap().unwrap();
    assert_eq!(f.tree.node(dev).unwrap().meta, Metadata::with_mode(0o755));
}

#[test]
fn gzip_and_zstd_layers_apply_as_the_plain_stream() {
    let make = || {
        Layer::new()
            .dir("etc/", 0o755)
            .file("etc/os-release", b"ID=test\n")
            .bytes()
    };
    let plain = make();
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gz.write_all(&plain).unwrap();
    let gz = gz.finish().unwrap();
    let zst = zstd::stream::encode_all(plain.as_slice(), 3).unwrap();

    for (bytes, compression) in [
        (plain.clone(), LayerCompression::None),
        (gz, LayerCompression::Gzip),
        (zst, LayerCompression::Zstd),
    ] {
        let mut f = Fixture::new();
        let stats = apply_layer(
            &mut f.tree,
            &mut f.store,
            &mut bytes.as_slice(),
            compression,
        )
        .unwrap();
        assert_eq!(stats.diff_id, <[u8; 32]>::from(Sha256::digest(&plain)));
        assert_eq!(f.content("etc/os-release"), b"ID=test\n");
    }
}

#[test]
fn a_whiteout_removes_what_lower_layers_hold() {
    let mut f = Fixture::new();
    f.apply(
        Layer::new()
            .file("a/keep", b"k")
            .file("a/gone", b"g")
            .file("b/deep/x", b"x"),
    );
    let stats = f.apply(
        Layer::new()
            .file("a/.wh.gone", b"")
            .file(".wh.b", b"")
            .file("missing/.wh.nothing", b""),
    );
    assert_eq!(stats.whiteouts, 2);
    assert!(f.exists("a/keep"));
    assert!(!f.exists("a/gone"));
    assert!(!f.exists("b"));
    assert!(!f.exists("missing"));
    // Whiteout entries are never staged.
    assert!(!f.paths().iter().any(|p| p.contains(".wh.")));
    // Everything under the removed directory was freed.
    assert_eq!(f.tree.node_count(), 3);
}

#[test]
fn a_whiteout_keeps_what_its_own_layer_holds() {
    let mut f = Fixture::new();
    f.apply(Layer::new().file("x", b"old"));
    f.apply(Layer::new().file("x", b"new").file(".wh.x", b""));
    assert_eq!(f.content("x"), b"new");
}

#[test]
fn an_opaque_directory_hides_every_lower_entry_under_it() {
    let mut f = Fixture::new();
    f.apply(
        Layer::new()
            .file("d/lower", b"l")
            .file("d/sub/lower", b"l")
            .file("d/sub/other", b"o")
            .file("e/stays", b"s"),
    );
    // The marker after the layer's own entries: they survive, the lower ones do not, even
    // under a directory the layer reuses.
    let stats = f.apply(
        Layer::new()
            .file("d/new", b"n")
            .file("d/sub/new", b"n")
            .file("d/.wh..wh..opq", b""),
    );
    assert_eq!(stats.opaque_dirs, 1);
    let mut paths = f.paths();
    paths.sort();
    assert_eq!(paths, ["d", "d/new", "d/sub", "d/sub/new", "e", "e/stays"]);

    // The marker first: everything below goes, then the layer's entries land.
    let mut g = Fixture::new();
    g.apply(Layer::new().file("d/lower", b"l"));
    g.apply(Layer::new().file("d/.wh..wh..opq", b"").file("d/new", b"n"));
    assert_eq!(g.paths(), ["d", "d/new"]);
}

#[test]
fn aufs_records_are_ignored() {
    let mut f = Fixture::new();
    f.apply(Layer::new().file("x", b"x"));
    f.apply(
        Layer::new()
            .file(".wh..wh.plnk/1.2", b"")
            .file(".wh..wh.aufs", b""),
    );
    assert!(f.exists("x"));
    assert!(!f.paths().iter().any(|p| p.contains(".wh.")));
}

#[test]
fn hard_links_share_one_node() {
    let mut f = Fixture::new();
    f.apply(Layer::new().file("lower", b"shared"));
    f.apply(
        Layer::new()
            .file("bin/a", b"same")
            .hard_link("bin/b", "bin/a")
            .hard_link("bin/c", "/lower"),
    );
    let a = f.tree.find(b"bin/a", false).unwrap().unwrap();
    let b = f.tree.find(b"bin/b", false).unwrap().unwrap();
    assert_eq!(a, b);
    assert_eq!(f.tree.node(a).unwrap().links(), 2);
    let lower = f.tree.find(b"lower", false).unwrap().unwrap();
    assert_eq!(f.tree.find(b"bin/c", false).unwrap(), Some(lower));
    // A later layer replacing one name leaves the other with the old bytes.
    f.apply(Layer::new().file("bin/a", b"changed"));
    assert_eq!(f.content("bin/a"), b"changed");
    assert_eq!(f.content("bin/b"), b"same");
}

#[test]
fn a_hard_link_to_a_path_the_image_does_not_hold_is_refused() {
    let mut f = Fixture::new();
    let error = f
        .try_apply(Layer::new().hard_link("x", "nowhere"))
        .unwrap_err();
    assert!(error.to_string().contains("does not hold"), "{error}");

    let mut g = Fixture::new();
    let error = g
        .try_apply(Layer::new().dir("d/", 0o755).hard_link("x", "d"))
        .unwrap_err();
    assert!(error.to_string().contains("directory"), "{error}");
}

#[test]
fn a_dot_dot_component_refuses_the_image() {
    let mut f = Fixture::new();
    let error = f
        .try_apply(Layer::new().raw_file(b"../escape", b"x"))
        .unwrap_err();
    assert!(error.to_string().contains("`..`"), "{error}");
    let mut g = Fixture::new();
    let error = g
        .try_apply(Layer::new().raw_file(b"a/../../escape", b"x"))
        .unwrap_err();
    assert!(error.to_string().contains("`..`"), "{error}");
}

#[test]
fn a_parent_that_is_not_a_directory_refuses_the_image() {
    let mut f = Fixture::new();
    f.apply(Layer::new().file("a", b"file"));
    let error = f.try_apply(Layer::new().file("a/b", b"x")).unwrap_err();
    assert!(error.to_string().contains("not a directory"), "{error}");
}

#[test]
fn entries_under_a_link_land_inside_the_root() {
    let mut f = Fixture::new();
    f.apply(
        Layer::new()
            .dir("usr/lib/", 0o755)
            .symlink("lib", "usr/lib")
            .symlink("abs", "/usr/lib")
            .symlink("up", "../../../usr"),
    );
    f.apply(
        Layer::new()
            .file("lib/a.so", b"a")
            .file("abs/b.so", b"b")
            .file("up/c", b"c"),
    );
    assert_eq!(f.content("usr/lib/a.so"), b"a");
    assert_eq!(f.content("usr/lib/b.so"), b"b");
    assert_eq!(f.content("usr/c"), b"c");
    // The links themselves are untouched.
    let lib = f.tree.find(b"lib", false).unwrap().unwrap();
    assert!(matches!(
        f.tree.node(lib).unwrap().kind,
        NodeKind::Symlink(_)
    ));
}

#[test]
fn later_entries_replace_earlier_ones() {
    let mut f = Fixture::new();
    f.apply(
        Layer::new()
            .file("d/child", b"c")
            .file("f", b"file")
            .dir("keep/", 0o755)
            .file("keep/child", b"k"),
    );
    f.apply(
        Layer::new()
            .file("d", b"now a file")
            .dir("f/", 0o700)
            .dir("keep/", 0o750),
    );
    assert_eq!(f.content("d"), b"now a file");
    let dir = f.tree.find(b"f", false).unwrap().unwrap();
    assert!(f.tree.node(dir).unwrap().kind.is_dir());
    let keep = f.tree.find(b"keep", false).unwrap().unwrap();
    assert_eq!(f.tree.node(keep).unwrap().meta.mode, 0o750);
    assert!(f.exists("keep/child"));
}

#[test]
fn pax_records_carry_attributes_and_times() {
    let mut f = Fixture::new();
    let stats = f.apply(
        Layer::new()
            .pax(&[
                ("SCHILY.xattr.user.comment", b"hello"),
                ("SCHILY.xattr.trusted.overlay.opaque", b"y"),
                ("SCHILY.xattr.system.nfs4_acl", b"x"),
                (
                    "LIBARCHIVE.xattr.security.capability",
                    b"AQAAAgAgAAAAAAAAAAAAAAAAAAA",
                ),
                ("mtime", b"1700000000.25"),
                ("uid", b"70000"),
            ])
            .file("bin/ping", b"ping"),
    );
    assert_eq!(stats.dropped_xattrs, 2);
    let ping = f.tree.find(b"bin/ping", false).unwrap().unwrap();
    let meta = &f.tree.node(ping).unwrap().meta;
    assert_eq!(meta.mtime, 1_700_000_000);
    assert_eq!(meta.mtime_nsec, 250_000_000);
    assert_eq!(meta.uid, 70_000);
    assert_eq!(meta.xattrs.get(&b"user.comment"[..]).unwrap(), b"hello");
    let cap = meta.xattrs.get(&b"security.capability"[..]).unwrap();
    assert_eq!(cap.len(), 20);
    assert_eq!(cap[..4], [1, 0, 0, 2]);
    assert!(!meta.xattrs.contains_key(&b"trusted.overlay.opaque"[..]));
}

#[test]
fn the_root_entry_sets_the_roots_metadata() {
    let mut f = Fixture::new();
    f.apply(Layer::new().dir("./", 0o700));
    let root = f.tree.node(f.tree.root()).unwrap();
    assert_eq!(root.meta.mode, 0o700);
    assert_eq!(root.meta.mtime, 1_600_000_000);
}

#[test]
fn a_truncated_layer_is_refused() {
    let bytes = Layer::new().file("big", &[7u8; 10_000]).bytes();
    let cut = &bytes[..2048];
    let mut f = Fixture::new();
    assert!(
        apply_layer(
            &mut f.tree,
            &mut f.store,
            &mut &cut[..],
            LayerCompression::None
        )
        .is_err()
    );
}

#[test]
fn long_names_and_links_round_trip() {
    let long_dir = "d".repeat(150);
    let path = format!("{long_dir}/{}", "f".repeat(200));
    let mut f = Fixture::new();
    f.apply(
        Layer::new()
            .file(&path, b"long")
            .symlink("link", &format!("/{path}")),
    );
    assert_eq!(f.content(&path), b"long");
    let link = f.tree.find(b"link", false).unwrap().unwrap();
    assert_eq!(
        f.tree.node(link).unwrap().kind,
        NodeKind::Symlink(format!("/{path}").into_bytes())
    );
}

#[test]
fn media_types_name_their_compression() {
    for (media, want) in [
        (
            "application/vnd.oci.image.layer.v1.tar",
            Some(LayerCompression::None),
        ),
        (
            "application/vnd.oci.image.layer.v1.tar+gzip",
            Some(LayerCompression::Gzip),
        ),
        (
            "application/vnd.docker.image.rootfs.diff.tar.gzip",
            Some(LayerCompression::Gzip),
        ),
        (
            "application/vnd.oci.image.layer.v1.tar+zstd",
            Some(LayerCompression::Zstd),
        ),
        ("application/vnd.oci.image.config.v1+json", None),
    ] {
        assert_eq!(LayerCompression::from_media_type(media), want, "{media}");
    }
}

#[test]
fn pax_times_parse_with_fractions_and_signs() {
    assert_eq!(parse_pax_time(b"12"), Some((12, 0)));
    assert_eq!(parse_pax_time(b"12.5"), Some((12, 500_000_000)));
    assert_eq!(parse_pax_time(b"12.000000001999"), Some((12, 1)));
    assert_eq!(parse_pax_time(b"-1.5"), Some((-2, 500_000_000)));
    assert_eq!(parse_pax_time(b"-3"), Some((-3, 0)));
    assert_eq!(parse_pax_time(b"x"), None);
    assert_eq!(parse_pax_time(b"1.x"), None);
}

#[test]
fn attribute_names_decode_and_filter() {
    assert_eq!(percent_decode(b"user.a%3Db").unwrap(), b"user.a=b".to_vec());
    assert!(percent_decode(b"bad%z").is_none());
    assert!(representable_xattr(b"user.x", b""));
    assert!(representable_xattr(
        b"system.posix_acl_access",
        b"\x02\0\0\0"
    ));
    // As ext4 stores it on its disk, and one cut short.
    for wrong in [
        &b"\x01\0\0\0\x01\0\x06\0"[..],
        b"\x02\0\0\0\x01\0\x06\0",
        b"",
    ] {
        assert!(!representable_xattr(b"system.posix_acl_default", wrong));
    }
    assert!(!representable_xattr(b"system.other", b""));
    assert!(!representable_xattr(b"user.", b""));
    assert!(!representable_xattr(b"user.x", &vec![0; 70_000]));
}
