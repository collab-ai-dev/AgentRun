#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use agentrun_artifact_format::DiskChainDocument;
use agentrun_node_store::{BodyCodec, WriterUse};
use agentrun_vmm_ir::HostPath;

use crate::SnapshotRequest;
use crate::entry::image_uses;
use crate::flat::DiskGuardReport;
use crate::subsystems::StartAssembly as _;
use crate::subsystems::{LocalAssembly, ServedClosure, chain_documents};
use crate::testing::{FakeNode, TEMPLATE, mutation, sandbox};

/// The bytes that an image here takes on disk, as long as it may be.
const DATA: u64 = 8_192;

fn node(managed: bool) -> FakeNode {
    let node = FakeNode::local_tuned(|settings| settings.managed = managed);
    fs::create_dir_all(node.dir.path().join("decoded")).unwrap();
    node
}

fn local(node: &FakeNode) -> &LocalAssembly {
    node.local.as_deref().unwrap()
}

fn aged(path: &Path, secs: u64) {
    let file = fs::File::open(path).unwrap();
    file.set_modified(SystemTime::now() - Duration::from_secs(secs))
        .unwrap();
}

/// A decoded image of 1 GiB that takes [`DATA`] bytes, written `secs` ago.
fn image(node: &FakeNode, name: &str, secs: u64) -> PathBuf {
    let path = node.dir.path().join("decoded").join(format!("{name}.img"));
    fs::write(&path, vec![7; DATA as usize]).unwrap();
    let file = fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_len(1 << 30).unwrap();
    aged(&path, secs);
    path
}

/// A template held whole whose root stands on `disk` and whose overlay is `lowers`, its record
/// written `secs` ago.
fn template(node: &FakeNode, reference: &str, disk: &Path, lowers: &[&Path], secs: u64) {
    let local = local(node);
    let mut record = (*local.template(TEMPLATE).unwrap()).clone();
    record.reference = reference.to_owned();
    record.disk_base = Some(disk.to_path_buf());
    let overlay = record.spec.overlay.as_mut().unwrap();
    for (image, lower) in overlay.images.iter_mut().zip(lowers) {
        image.path = HostPath::from_path(lower).unwrap();
    }
    local.install_template(record).unwrap();
    aged(&record_of(node, reference), secs);
}

fn record_of(node: &FakeNode, reference: &str) -> PathBuf {
    let held = local(node).held_templates().unwrap();
    let held = held.into_iter().find(|held| held.reference == reference);
    held.unwrap().record
}

fn holds(node: &FakeNode, reference: &str) -> bool {
    let held = local(node).held_templates().unwrap();
    held.iter().any(|held| held.reference == reference)
}

/// Long after every look at an image or a template.
fn long_after(node: &FakeNode) {
    for entry in fs::read_dir(node.dir.path().join("decoded")).unwrap() {
        image_uses::forget(&entry.unwrap().path());
    }
    for held in local(node).held_templates().unwrap() {
        image_uses::forget(&held.record);
    }
}

/// A pass of the guard on a filesystem that is to give up `images` images.
fn guard(node: &FakeNode, images: u64) -> DiskGuardReport {
    // Used to 90 percent, and to 75 in the end: a little less than the images' bytes.
    let size = (images * DATA - DATA / 2) * 100 / 15;
    node.disk.set(size, size / 10);
    let report = node.engine().guard_disk();
    *node.disk.0.lock() = None;
    report
}

#[test]
fn unnamed_images_go_first_then_the_templates_least_recently_used_first() {
    let node = node(false);
    let [stray, a, b, shared] =
        [("stray", 10), ("a", 900), ("b", 900), ("shared", 900)].map(|(n, s)| image(&node, n, s));
    template(&node, "a", &a, &[&shared], 600);
    template(&node, "b", &b, &[&shared], 300);

    let full = node.engine().guard_disk();
    assert_eq!(full.images_evicted, 0, "nothing goes where there is room");
    let report = guard(&node, 1);
    assert_eq!((report.images_evicted, report.templates_evicted), (1, 0));
    assert_eq!(report.images_evicted_bytes, DATA);
    assert!(!stray.exists() && a.exists() && b.exists());

    let report = guard(&node, 1);
    assert_eq!((report.images_evicted, report.templates_evicted), (1, 1));
    assert!(!holds(&node, "a") && !a.exists());
    assert!(
        local(&node).template("a").is_err(),
        "its next start pulls it"
    );
    assert!(holds(&node, "b") && b.exists() && shared.exists());

    let report = guard(&node, 9);
    assert_eq!((report.images_evicted, report.templates_evicted), (2, 1));
    assert!(!holds(&node, "b") && !b.exists() && !shared.exists());
    let left = fs::read_dir(node.dir.path().join("decoded")).unwrap();
    assert_eq!(left.count(), 0, "an image that went leaves no other name");
    assert!(
        holds(&node, TEMPLATE),
        "one with no image here frees nothing"
    );
}

#[test]
fn a_managed_node_keeps_every_template_until_a_push_says_which_it_wants() {
    let node = node(true);
    let [a, b, stray] = [("a", 900), ("b", 900), ("stray", 900)].map(|(n, s)| image(&node, n, s));
    template(&node, "a", &a, &[], 600);
    template(&node, "b", &b, &[], 300);

    let report = guard(&node, 9);
    assert_eq!((report.images_evicted, report.templates_evicted), (1, 0));
    assert!(!stray.exists());

    node.engine().keep_templates(["a".to_owned()]);
    let report = guard(&node, 9);
    assert_eq!((report.images_evicted, report.templates_evicted), (1, 1));
    assert!(holds(&node, "a") && a.exists() && !b.exists());

    node.engine().keep_templates([]);
    assert_eq!(guard(&node, 9).images_evicted, 1);
    assert!(!holds(&node, "a") && !a.exists());
}

#[test]
fn what_a_start_looked_up_lately_stays_with_its_images() {
    let node = node(false);
    let a = image(&node, "a", 900);
    template(&node, "a", &a, &[], 600);
    local(&node).template("a").unwrap();
    assert_eq!(guard(&node, 9).templates_evicted, 0);
    assert!(holds(&node, "a") && a.exists());

    // An image that a pull found before any record names it.
    let found = image(&node, "found", 900);
    image_uses::uses(&found);
    assert_eq!(guard(&node, 9).images_evicted, 0);

    long_after(&node);
    assert_eq!(guard(&node, 9).images_evicted, 2);
    assert!(!holds(&node, "a") && !a.exists() && !found.exists());
}

#[test]
fn the_held_image_under_a_served_disk_is_named_by_the_disk_s_chain() {
    let template = crate::testing::image_chain(b"template");
    let mut document = DiskChainDocument::decode(template.as_bytes())
        .unwrap()
        .into_parts()
        .0;
    let image = chain_documents::decoded_name(document.assembly_digest().as_bytes());
    let mut written = document.lowers[0].clone();
    written.name = agentrun_artifact_format::ObjectName::Content(
        agentrun_identity::ObjectDigest::of_bytes(b"run"),
    );
    document.lowers.push(written);
    let whole = chain_documents::decoded_name(document.assembly_digest().as_bytes());
    let frozen = document.freeze().unwrap();
    let mut named = super::Named::default();
    named.closure(&ServedClosure {
        source: "sha256:00".to_owned(),
        artifact: None,
        grants: Vec::new(),
        memory: None,
        disks: vec![crate::subsystems::ServedDisk {
            drive: 1,
            chain: crate::subsystems::ServedChain {
                document: agentrun_identity::ObjectDigest::of_bytes(frozen.bytes()),
                manifest: String::from_utf8(frozen.bytes().to_vec()).unwrap(),
            },
        }],
        images: Vec::new(),
        image_reads: None,
    });
    let expected = [image, whole].map(std::ffi::OsString::from);
    assert_eq!(named.images, expected.into_iter().collect());
}

#[test]
fn an_image_under_a_sandbox_or_a_snapshot_stays_until_both_are_gone() {
    let node = node(false);
    let [root, lower] = [("root", 900), ("lower", 900)].map(|(n, s)| image(&node, n, s));
    template(&node, "a", &root, &[&lower], 600);
    let id = sandbox();
    node.engine()
        .create(node.template_request(id, "a"))
        .unwrap();
    long_after(&node);
    let report = guard(&node, 9);
    assert_eq!((report.images_evicted, report.templates_evicted), (0, 0));

    // With the template's record gone too, the VM names its images and its disk links its base.
    assert!(local(&node).let_go_template("a").unwrap());
    long_after(&node);
    assert_eq!(guard(&node, 9).images_evicted, 0);
    assert!(root.exists() && lower.exists());

    let snapshot = node
        .engine()
        .snapshot(
            id,
            SnapshotRequest {
                mutation: mutation(),
                hook_timeout_ms: None,
            },
        )
        .unwrap()
        .artifact_id;
    node.engine().kill(id, mutation()).unwrap();
    long_after(&node);
    assert_eq!(guard(&node, 9).images_evicted, 0, "the snapshot names them");
    assert!(root.exists() && lower.exists());

    // A row that does not read may name any image.
    let store = node.engine().store().node();
    let row = store
        .read(|view| view.artifact(&snapshot))
        .unwrap()
        .unwrap();
    let mut unread = row.clone();
    unread.body = BodyCodec::json("artifacts", &serde_json::json!({ "later": 1 })).unwrap();
    let put = |row| {
        store
            .write(WriterUse::StepRecords, |txn| txn.put_artifact(row))
            .unwrap();
    };
    let stray = image(&node, "stray", 900);
    put(&unread);
    assert_eq!(guard(&node, 9).images_evicted, 0);
    put(&row);
    assert_eq!(guard(&node, 9).images_evicted, 1);
    assert!(!stray.exists() && root.exists() && lower.exists());
}

#[test]
fn an_image_that_a_link_leads_to_stays() {
    let node = node(false);
    let [held, linked] = [("held", 900), ("linked", 900)].map(|(n, s)| image(&node, n, s));
    let hold = node.dir.path().join("deltas/holds/a-hold");
    fs::create_dir_all(&hold).unwrap();
    std::os::unix::fs::symlink(&held, hold.join("drive-0.base")).unwrap();
    let copy = node.dir.path().join("linked-elsewhere");
    fs::hard_link(&linked, &copy).unwrap();
    assert_eq!(guard(&node, 9).images_evicted, 0);
    assert!(held.exists() && linked.exists());

    fs::remove_dir_all(hold).unwrap();
    fs::remove_file(copy).unwrap();
    assert_eq!(guard(&node, 9).images_evicted, 2);
}
