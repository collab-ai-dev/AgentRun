#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

/// The stand-in for `qemu-img`: a file of the repository, because a program that a test wrote
/// may be refused as busy while another test starts a process.
fn qemu_img() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/qemu-img.sh")
}

fn hex(bytes: &[u8]) -> String {
    let text = ObjectDigest::of_bytes(bytes).to_string();
    text.trim_start_matches("sha256:").to_owned()
}

/// A version 3 image of 64 KiB clusters, `change` applied to its header.
fn image(change: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut bytes: Vec<u8> = (0..3_000_000u32).map(|at| (at % 251) as u8).collect();
    bytes[..HEADER_V3].fill(0);
    bytes[..4].copy_from_slice(b"QFI\xfb");
    bytes[7] = 3;
    bytes[23] = 16;
    bytes[103] = 104;
    change(&mut bytes);
    bytes
}

struct Parts {
    dir: tempfile::TempDir,
    parts: Vec<PathBuf>,
    sums: PathBuf,
    whole: ObjectDigest,
}

impl Parts {
    /// `bytes` in parts of 1,300,000 bytes, with their checksums.
    fn of(bytes: &[u8]) -> Parts {
        let dir = tempfile::tempdir().unwrap();
        let mut parts = Vec::new();
        let mut sums = String::new();
        for (at, piece) in bytes.chunks(1_300_000).enumerate() {
            let name = format!("disk.{at:03}");
            let path = dir.path().join(&name);
            std::fs::write(&path, piece).unwrap();
            sums.push_str(&format!("{}  {name}\n", hex(piece)));
            parts.push(path);
        }
        let list = dir.path().join("SHA256SUMS");
        std::fs::write(&list, sums).unwrap();
        Parts {
            dir,
            parts,
            sums: list,
            whole: ObjectDigest::of_bytes(bytes),
        }
    }

    fn import(&self, name: &str) -> Result<PathBuf> {
        let out = self.dir.path().join(name);
        import(&self.parts, &self.sums, self.whole, &out, &qemu_img()).map(|()| out)
    }

    /// Refused for `why`, with neither the image nor a part of it left behind.
    fn refused(&self, name: &str, why: &str) {
        let error = self.import(name).unwrap_err().to_string();
        assert!(error.contains(why), "{error}\nexpected: {why}");
        let left: Vec<_> = std::fs::read_dir(self.dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.contains("base"))
            .collect();
        assert!(left.is_empty(), "{left:?}");
    }
}

#[test]
fn parts_become_one_read_only_image_that_passes_the_same_checks_again() {
    let bytes = image(|_| {});
    let parts = Parts::of(&bytes);
    assert_eq!(parts.parts.len(), 3);
    let out = parts.import("base.qcow2").unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), bytes);
    assert!(std::fs::metadata(&out).unwrap().permissions().readonly());
    verify(&out, parts.whole, &qemu_img()).unwrap();
    assert!(verify(&out, ObjectDigest::of_bytes(b"other"), &qemu_img()).is_err());
    // What is there stays.
    let error = parts.import("base.qcow2").unwrap_err().to_string();
    assert!(error.contains("is there already"), "{error}");
    // A file that anyone may still write is not vouched for.
    let open = parts.dir.path().join("open.qcow2");
    std::fs::write(&open, &bytes).unwrap();
    let error = verify(&open, parts.whole, &qemu_img()).unwrap_err();
    assert!(error.to_string().contains("writable"), "{error}");
}

#[test]
fn each_part_and_the_whole_have_their_checksums() {
    let bytes = image(|_| {});
    let mut parts = Parts::of(&bytes);
    parts.parts.swap(1, 2);
    parts.refused("base", "the joined image has");
    let mut parts = Parts::of(&bytes);
    std::fs::write(&parts.parts[1], b"other").unwrap();
    parts.refused("base", "the part `disk.001` has");
    let last = parts.parts.pop().unwrap();
    parts.refused("base", "`disk.002` of the checksums is missing");
    parts.parts.extend([last.clone(), last]);
    parts.refused("base", "named twice");
    parts.parts.clear();
    parts.refused("base", "0 parts");
    let sum = hex(b"");
    for (text, why) in [
        (format!("{sum}  disk.000\n"), "has no checksum"),
        (format!("{sum}  ../disk.000\n"), "no file's name"),
        (
            format!("{sum}  disk.000\n{sum} *disk.000\n"),
            "two checksums",
        ),
        (format!("{sum} disk.000\n"), "no line of sha256sum"),
        (format!("{}  disk.000\n", "zz".repeat(32)), "--checksums"),
    ] {
        let parts = Parts::of(&bytes);
        std::fs::write(&parts.sums, text).unwrap();
        parts.refused("base", why);
    }
    // A link to a part is not a part: what it names could be anything.
    let parts = Parts::of(&bytes);
    let elsewhere = parts.dir.path().join("elsewhere");
    std::fs::rename(&parts.parts[0], &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &parts.parts[0]).unwrap();
    parts.refused("base", "no regular file");
}

#[test]
fn an_image_that_would_open_another_file_is_refused_before_it_is_opened() {
    type Change = fn(&mut Vec<u8>);
    let cases: [(Change, &str); 9] = [
        (|header| header[3] = 0, "no qcow2 image"),
        (|header| header[7] = 4, "version 4"),
        (|header| header[23] = 22, "clusters of 2^22"),
        (|header| header[15] = 1, "a backing file"),
        (|header| header[19] = 1, "a backing file"),
        (|header| header[35] = 2, "encrypted"),
        (|header| header[79] = 4, "needs a feature"),
        (|header| header[103] = 103, "a header of 103 bytes"),
        (|header| header.truncate(90), "cut short"),
    ];
    for (change, why) in cases {
        // Its name would make the check fail in another way: the check is not reached.
        Parts::of(&image(change)).refused("base-broken", why);
    }
    // Version 2 has no features and no length of its own.
    let old = image(|header| {
        header[7] = 2;
        header[72..HEADER_V3].fill(0xff);
    });
    Parts::of(&old).import("base").unwrap();
}

#[test]
fn a_check_that_fails_or_says_too_much_or_never_ends_refuses_the_image() {
    let bytes = image(|_| {});
    let parts = Parts::of(&bytes);
    parts.refused("base-broken", "3 errors were found");
    parts.refused("base-loud", "more than 64 KiB");
    let slow = parts.dir.path().join("slow");
    std::fs::write(&slow, &bytes).unwrap();
    let error = check_tables(&slow, &qemu_img(), Duration::from_millis(50)).unwrap_err();
    assert!(error.to_string().contains("did not end"), "{error}");
    let error = check_tables(&slow, Path::new("/no/qemu-img"), CHECK_TIME).unwrap_err();
    assert!(error.to_string().contains("cannot run"), "{error}");
}
