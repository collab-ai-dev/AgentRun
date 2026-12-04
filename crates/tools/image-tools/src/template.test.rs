use std::path::Path;

use agentrun_image_builder::erofs::{ErofsImage, FileSource, check_metadata_image};
use agentrun_image_builder::{DirectSubtree, LOOPBACK_NAMES};

use super::{TemplateOptions, UpperMode, build_template, suggest_start};
use crate::oci::PlatformSpec;
use crate::testimage::{LayerSpec, TestImage, base_and_child, write_layout};

fn options(layout: &Path, reference: &str, output: &Path) -> TemplateOptions {
    TemplateOptions {
        layout: layout.to_path_buf(),
        reference: Some(reference.to_owned()),
        platform: PlatformSpec::parse("linux/amd64").unwrap(),
        size: 256 << 20,
        direct: Vec::new(),
        base: None,
        output: output.to_path_buf(),
        upper: UpperMode::TreeOnly,
    }
}

/// Reads a file of an EROFS image whose data it holds itself.
fn read_file(image: &ErofsImage<FileSource>, path: &str) -> Option<Vec<u8>> {
    let mut inode = image.root().unwrap();
    for part in path.split('/') {
        let entry = image
            .read_dir(&inode)
            .unwrap()
            .into_iter()
            .find(|e| e.name == part.as_bytes())?;
        inode = image.inode(entry.nid).unwrap();
    }
    Some(image.read_all(&inode, 1 << 20).unwrap())
}

#[test]
fn an_image_builds_into_one_layer_and_the_disks_tree() {
    let dir = tempfile::tempdir().unwrap();
    let (base, child) = base_and_child();
    let layout = dir.path().join("layout");
    write_layout(&layout, &[(&base, "base"), (&child, "child")]);
    let output = dir.path().join("template");
    let mut opts = options(&layout, "child", &output);
    opts.direct = vec![DirectSubtree::parse("/workspace:1000:1000:2770").unwrap()];
    let report = build_template(&opts).unwrap();

    assert_eq!(report.format, "overlay");
    assert_eq!(report.manifest_digest, child.manifest.digest);
    assert_eq!(report.platform, "linux/amd64");
    assert_eq!(report.image_layers, 2);
    assert_eq!(report.layers.len(), 1);
    assert_eq!(report.layers[0].file, "lower.erofs");
    assert!(report.metadata.is_none());
    assert!(report.base.is_none());
    assert_eq!(report.hosts, "written");
    assert_eq!(report.size, 256 << 20);
    assert_eq!(report.upper.tree.as_deref(), Some("upper.tree"));
    assert_eq!(report.start.argv, ["python3", "/srv/app.py"]);
    assert_eq!(report.start.cwd.as_deref(), Some("/srv"));
    assert_eq!(report.start.env["LANG"], "C.UTF-8");
    assert_eq!(report.direct.len(), 1);
    assert_eq!(report.direct[0].mode, "2770");
    assert_eq!(report.direct[0].hidden_entries, 0);
    assert!(report.entries > 5);

    let lower = ErofsImage::open(FileSource::open(&output.join("lower.erofs")).unwrap()).unwrap();
    assert_eq!(read_file(&lower, "etc/os-release").unwrap(), b"ID=child\n");
    assert!(
        read_file(&lower, "usr/bin/tool").is_none(),
        "the child whited it out"
    );
    assert_eq!(read_file(&lower, "etc/hosts").unwrap(), LOOPBACK_NAMES);
    assert!(
        read_file(&lower, "workspace").is_some(),
        "the mount point is in the image"
    );
    assert!(output.join("upper.tree/upper").is_dir());
    assert!(output.join("upper.tree/work").is_dir());
    assert!(output.join("upper.tree/direct/workspace").is_dir());
    assert!(!output.join(".scratch").exists());
    // Nothing is left beside the output.
    let mut names: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["layout", "template"]);
}

#[test]
fn over_a_base_the_template_shares_its_first_layer() {
    let dir = tempfile::tempdir().unwrap();
    let (base, child) = base_and_child();
    let base_layer = LayerSpec::new(true)
        .dir("etc/")
        .file("etc/hosts", b"")
        .file("etc/os-release", b"ID=base\n")
        .dir("usr/bin/")
        .file("usr/bin/tool", b"#!/bin/sh\necho base\n");
    let sibling = TestImage::build(
        &[
            base_layer,
            LayerSpec::new(false).file("opt/other", b"other"),
        ],
        "amd64",
        &["sh"],
    );
    let layout = dir.path().join("layout");
    write_layout(
        &layout,
        &[(&base, "base"), (&child, "child"), (&sibling, "sibling")],
    );
    let mut first = options(&layout, "child", &dir.path().join("child"));
    first.base = Some("base".to_owned());
    let report = build_template(&first).unwrap();
    assert_eq!(report.layers.len(), 2);
    assert_eq!(report.layers[0].file, "lower.erofs");
    assert_eq!(report.layers[1].file, "layer-2.erofs");
    assert_eq!(report.metadata.as_ref().unwrap().file, "metadata.erofs");
    assert_eq!(
        report.base.as_ref().unwrap().manifest_digest,
        base.manifest.digest
    );
    assert_eq!(report.hosts, "written");

    let mut second = options(&layout, "sibling", &dir.path().join("sibling"));
    second.base = Some("base".to_owned());
    build_template(&second).unwrap();
    let a = std::fs::read(dir.path().join("child/lower.erofs")).unwrap();
    let b = std::fs::read(dir.path().join("sibling/lower.erofs")).unwrap();
    assert_eq!(a, b, "one base, one layer 1, byte for byte");

    let open = |name: &str| {
        ErofsImage::open(FileSource::open(&dir.path().join("child").join(name)).unwrap()).unwrap()
    };
    let layers = [open("lower.erofs"), open("layer-2.erofs")];
    let metadata = open("metadata.erofs");
    check_metadata_image(&metadata, &layers).unwrap();
    // The base's layer holds the base alone; the hosts file the build wrote lands in layer 2.
    assert_eq!(read_file(&layers[0], "etc/hosts").unwrap(), b"");
    assert_eq!(read_file(&layers[1], "etc/hosts").unwrap(), LOOPBACK_NAMES);
}

#[test]
fn a_base_that_does_not_start_the_image_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (base, _) = base_and_child();
    let other = TestImage::build(&[LayerSpec::new(false).file("x", b"x")], "amd64", &["sh"]);
    let layout = dir.path().join("layout");
    write_layout(&layout, &[(&base, "base"), (&other, "other")]);
    let output = dir.path().join("out");
    let mut opts = options(&layout, "other", &output);
    opts.base = Some("base".to_owned());
    let error = build_template(&opts).unwrap_err();
    assert!(format!("{error:?}").contains("base's layers"), "{error:?}");
    assert!(!output.exists());
    assert!(!dir.path().join(".out.partial").exists());
}

#[test]
fn an_existing_output_is_never_written_over() {
    let dir = tempfile::tempdir().unwrap();
    let (base, _) = base_and_child();
    let layout = dir.path().join("layout");
    write_layout(&layout, &[(&base, "base")]);
    let output = dir.path().join("out");
    std::fs::create_dir(&output).unwrap();
    std::fs::write(output.join("keep"), b"mine").unwrap();
    assert!(build_template(&options(&layout, "base", &output)).is_err());
    assert_eq!(std::fs::read(output.join("keep")).unwrap(), b"mine");
}

#[test]
fn a_failed_build_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (base, _) = base_and_child();
    let layout = dir.path().join("layout");
    write_layout(&layout, &[(&base, "base")]);
    let output = dir.path().join("out");
    assert!(build_template(&options(&layout, "missing", &output)).is_err());
    let mut bad_size = options(&layout, "base", &output);
    bad_size.size = 1000;
    assert!(build_template(&bad_size).is_err());
    let names: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(names.len(), 1, "only the layout");
}

#[test]
fn the_start_follows_the_configuration() {
    let config = serde_json::json!({
        "Entrypoint": ["/entry"],
        "Cmd": ["--flag", ""],
        "Env": ["A=1", "B=x=y", "=bad", "NOEQ"],
        "WorkingDir": "",
        "User": "1000:1000",
    });
    let start = suggest_start(&config);
    assert_eq!(start.argv, ["/entry", "--flag"]);
    assert_eq!(start.env.len(), 2);
    assert_eq!(start.env["B"], "x=y");
    assert_eq!(start.cwd, None);
    assert_eq!(start.user.as_deref(), Some("1000:1000"));
    assert_eq!(suggest_start(&serde_json::Value::Null).argv, ["/bin/sh"]);
}

// Needs Linux, e2fsprogs and root: the writable disk is built with `mkfs.ext4` from a tree given
// to the image's user; skipped without them.
#[cfg(target_os = "linux")]
#[test]
fn the_build_makes_the_writable_disk() {
    let root = std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|ids| ids.split_whitespace().nth(1).map(|id| id == "0"))
        .unwrap_or(false);
    if !root {
        eprintln!(
            "skipped: the writable disk's tree is given to the image's user, which needs root"
        );
        return;
    }
    if std::process::Command::new("mkfs.ext4")
        .arg("-V")
        .output()
        .is_err()
    {
        eprintln!("skipped: mkfs.ext4 is not installed (e2fsprogs)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (base, _) = base_and_child();
    let layout = dir.path().join("layout");
    write_layout(&layout, &[(&base, "base")]);
    let output = dir.path().join("out");
    let mut opts = options(&layout, "base", &output);
    opts.upper = UpperMode::Build;
    let report = build_template(&opts).unwrap();
    assert_eq!(report.root, "upper.ext4");
    let disk = output.join("upper.ext4");
    assert_eq!(std::fs::metadata(&disk).unwrap().len(), 256 << 20);
}

/// Needs Linux: erofs-utils' `fsck.erofs` checks every image a template over a base writes (its
/// two layers, and its image of metadata with the layers as devices); as root, the kernel
/// mounts the image of metadata over the layers and shows the child's files. Each part that
/// cannot run here is skipped, saying why.
#[cfg(target_os = "linux")]
#[test]
fn the_kernel_and_fsck_read_a_templates_images() {
    use std::process::Command;

    let dir = tempfile::tempdir().unwrap();
    let (base, child) = base_and_child();
    let layout = dir.path().join("layout");
    write_layout(&layout, &[(&base, "base"), (&child, "child")]);
    let output = dir.path().join("child");
    let mut opts = options(&layout, "child", &output);
    opts.base = Some("base".to_owned());
    build_template(&opts).unwrap();
    let (lower, layer, metadata) = (
        output.join("lower.erofs"),
        output.join("layer-2.erofs"),
        output.join("metadata.erofs"),
    );

    let devices = [
        format!("--device={}", lower.display()),
        format!("--device={}", layer.display()),
    ];
    let fsck = |args: &[&dyn AsRef<std::ffi::OsStr>]| {
        let mut command = Command::new("fsck.erofs");
        for arg in args {
            command.arg(arg);
        }
        command.output()
    };
    match fsck(&[&lower]) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            eprintln!("skipped: fsck.erofs is not installed (erofs-utils)");
        }
        result => {
            for out in [
                result.unwrap(),
                fsck(&[&layer]).unwrap(),
                fsck(&[&devices[0], &devices[1], &metadata]).unwrap(),
            ] {
                assert!(
                    out.status.success(),
                    "fsck.erofs: {}{}",
                    String::from_utf8_lossy(&out.stdout),
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }
    }

    let root = std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|l| l.strip_prefix("Uid:"))
        .and_then(|ids| ids.split_whitespace().nth(1).map(|id| id == "0"))
        .unwrap_or(false);
    if !root {
        eprintln!("skipped: the kernel mount of a template's images needs root");
        return;
    }
    // Each image on a read-only loop device of its own: a device the table names must be a
    // block device.
    let mut loops = Vec::new();
    for file in [&metadata, &lower, &layer] {
        let out = Command::new("losetup")
            .args(["--find", "--show", "--read-only"])
            .arg(file)
            .output()
            .unwrap();
        assert!(out.status.success(), "losetup {}", file.display());
        loops.push(String::from_utf8(out.stdout).unwrap().trim().to_owned());
    }
    let detach = |loops: &[String]| {
        for device in loops {
            let _ = Command::new("losetup").args(["-d", device]).status();
        }
    };
    let mount = tempfile::tempdir().unwrap();
    let options = format!("ro,device={},device={}", loops[1], loops[2]);
    let out = Command::new("mount")
        .args(["-t", "erofs", "-o", &options])
        .arg(&loops[0])
        .arg(mount.path())
        .output()
        .unwrap();
    if !out.status.success() {
        detach(&loops);
        panic!(
            "the kernel refused the image of metadata: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let read = |path: &str| std::fs::read(mount.path().join(path));
    let seen = (
        read("etc/os-release"),
        read("etc/hosts"),
        read("usr/bin/tool"),
    );
    let unmounted = Command::new("umount").arg(mount.path()).status().unwrap();
    detach(&loops);
    assert_eq!(seen.0.unwrap(), b"ID=child\n");
    assert_eq!(seen.1.unwrap(), LOOPBACK_NAMES);
    assert!(seen.2.is_err(), "the child whited the tool out");
    assert!(unmounted.success());
}
