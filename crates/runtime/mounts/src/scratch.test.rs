use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_domain::MountAccess;
use agentrun_error::{ErrorExt, InternalCode, StatusCode};
use agentrun_identity::OperationId;

use super::*;
use crate::declaration::MountSet;
use crate::session::SessionRecord;
use crate::test_support::{live, scratch};

/// Writes a marker where a filesystem's superblock would be, and counts its calls.
#[derive(Debug, Default)]
struct FakeFormatter {
    calls: AtomicUsize,
    fail: bool,
}

impl BaseFormatter for FakeFormatter {
    fn format(&self, fs: ScratchFs, file: &Path) -> std::result::Result<(), String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail {
            return Err("mkfs: no space".to_string());
        }
        let mut file = fs::OpenOptions::new()
            .write(true)
            .open(file)
            .map_err(|e| e.to_string())?;
        file.write_all(fs.as_str().as_bytes())
            .map_err(|e| e.to_string())
    }
}

fn bases(dir: &Path, formatter: Arc<FakeFormatter>) -> ScratchBases {
    ScratchBases::new(
        HostPath::from_path(&dir.join(SCRATCH_BASES_DIR)).unwrap(),
        formatter,
    )
}

fn shape(gib: u32) -> ScratchShape {
    ScratchShape::new(ScratchFs::Ext4, gib).unwrap()
}

#[test]
fn a_size_rounds_up_to_whole_gib() {
    let spec = |size_bytes| ScratchSpec {
        keeps_versions: false,
        from_version: None,
        size_bytes,
        fs: ScratchFs::Xfs,
        owner: None,
        mode: None,
    };
    assert_eq!(ScratchShape::of(&spec(1)).unwrap().size_gib(), 1);
    assert_eq!(ScratchShape::of(&spec(GIB)).unwrap().size_gib(), 1);
    assert_eq!(ScratchShape::of(&spec(GIB + 1)).unwrap().size_gib(), 2);
    assert_eq!(
        ScratchShape::of(&spec(10 * GIB)).unwrap().size_bytes(),
        10 * GIB
    );
    assert!(ScratchShape::of(&spec(u64::MAX)).is_err());
    assert!(ScratchShape::new(ScratchFs::Ext4, 0).is_err());
}

#[test]
fn a_base_name_stands_for_its_shape() {
    let s = ScratchShape::new(ScratchFs::Xfs, 16).unwrap();
    assert_eq!(s.base_name(), "xfs-16g.img");
    assert_eq!(ScratchShape::from_base_name("xfs-16g.img"), Some(s));
    for other in [
        "ext4-0g.img",
        "ext4-01g.img",
        "btrfs-1g.img",
        "ext4-1g.tmp",
        ".ext4-1g.img.building",
    ] {
        assert_eq!(ScratchShape::from_base_name(other), None, "{other}");
    }
}

#[test]
fn admission_refuses_a_disk_larger_than_the_volume_the_node_sells() {
    let set = MountSet::new(vec![
        scratch("a", "/a", GIB + 1),
        scratch("b", "/b", 3),
        live("c", "/c", "v", MountAccess::ReadOnly),
    ])
    .unwrap();
    assert_eq!(admit_scratch(&set, 100 * GIB).unwrap(), 3 * GIB);
    let error = admit_scratch(&set, GIB).unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::NodeInfeasible)
    );
}

#[test]
fn a_disk_is_charged_while_it_runs_and_where_a_checkpoint_keeps_it() {
    assert_eq!(charged_bytes(GIB, true, false), GIB);
    assert_eq!(charged_bytes(GIB, false, true), GIB);
    assert_eq!(charged_bytes(GIB, false, false), 0);
}

#[test]
fn a_base_is_built_once_read_only_and_sparse() {
    let dir = tempfile::tempdir().unwrap();
    let formatter = Arc::new(FakeFormatter::default());
    let bases = bases(dir.path(), Arc::clone(&formatter));
    let endpoint = bases.base(shape(2)).unwrap();
    let Endpoint::ScratchBase { path, size_bytes } = &endpoint else {
        panic!("{endpoint:?}");
    };
    assert_eq!(*size_bytes, 2 * GIB);
    let metadata = fs::metadata(path.as_path()).unwrap();
    assert_eq!(metadata.len(), 2 * GIB);
    assert_eq!(metadata.permissions().mode() & 0o777, 0o444);
    assert!(
        std::os::unix::fs::MetadataExt::blocks(&metadata) * 512 < 2 * GIB,
        "the base is sparse"
    );
    assert_eq!(bases.base(shape(2)).unwrap(), endpoint);
    assert_eq!(formatter.calls.load(Ordering::SeqCst), 1, "built once");
    bases.base(shape(1)).unwrap();
    assert_eq!(formatter.calls.load(Ordering::SeqCst), 2);
}

#[test]
fn a_stale_base_is_built_again() {
    let dir = tempfile::tempdir().unwrap();
    let formatter = Arc::new(FakeFormatter::default());
    let bases = bases(dir.path(), Arc::clone(&formatter));
    let path = bases.path(shape(1)).unwrap();
    fs::create_dir_all(bases.dir().as_path()).unwrap();
    fs::write(path.as_path(), b"short").unwrap();
    bases.base(shape(1)).unwrap();
    assert_eq!(fs::metadata(path.as_path()).unwrap().len(), GIB);
    assert_eq!(formatter.calls.load(Ordering::SeqCst), 1);
}

#[test]
fn a_failed_build_fails_the_start_with_the_formatters_reason() {
    let dir = tempfile::tempdir().unwrap();
    let formatter = Arc::new(FakeFormatter {
        fail: true,
        ..FakeFormatter::default()
    });
    let bases = bases(dir.path(), formatter);
    let error = bases.base(shape(1)).unwrap_err();
    assert!(error.to_string().contains("mkfs: no space"), "{error}");
    assert!(!bases.path(shape(1)).unwrap().as_path().exists());
    let leftovers: Vec<_> = fs::read_dir(bases.dir().as_path()).unwrap().collect();
    assert!(leftovers.is_empty(), "no partial file stays");
}

#[test]
fn the_mkfs_command_leaves_ext4_tables_unwritten() {
    let formatter = MkfsFormatter::default();
    let (program, args) = formatter.command(ScratchFs::Ext4, Path::new("/b/f.img"));
    assert_eq!(program, PathBuf::from("/sbin/mkfs.ext4"));
    assert!(args.windows(2).any(|w| w == ["-b", "4096"]));
    assert!(args.iter().any(|a| a.contains("lazy_itable_init=1")));
    assert_eq!(args.last().map(String::as_str), Some("/b/f.img"));
    let (program, args) = formatter.command(ScratchFs::Xfs, Path::new("/b/f.img"));
    assert_eq!(program, PathBuf::from("/sbin/mkfs.xfs"));
    assert!(args.iter().any(|a| a == "size=4096"));
}

#[test]
fn the_mkfs_formatter_runs_the_program_and_reports_its_failure() {
    let dir = tempfile::tempdir().unwrap();
    let ok = dir.path().join("mkfs-ok");
    crate::test_support::write_program(
        &ok,
        "#!/bin/sh\nfor last; do :; done\nprintf fs > \"$last\"\n",
    );
    let bad = dir.path().join("mkfs-bad");
    crate::test_support::write_program(
        &bad,
        "#!/bin/sh\necho 'cannot format: device busy' >&2\nexit 3\n",
    );
    let file = dir.path().join("f.img");
    fs::write(&file, b"").unwrap();
    let formatter = MkfsFormatter {
        mkfs_ext4: ok,
        mkfs_xfs: bad,
    };
    formatter.format(ScratchFs::Ext4, &file).unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"fs");
    let reason = formatter.format(ScratchFs::Xfs, &file).unwrap_err();
    assert!(reason.contains("cannot format: device busy"), "{reason}");
    let missing = MkfsFormatter {
        mkfs_ext4: dir.path().join("absent"),
        ..MkfsFormatter::default()
    };
    assert!(
        missing
            .format(ScratchFs::Ext4, &file)
            .unwrap_err()
            .contains("cannot run")
    );
}

#[test]
fn eviction_spares_bases_in_use_or_handed_out_lately() {
    let dir = tempfile::tempdir().unwrap();
    let bases = bases(dir.path(), Arc::new(FakeFormatter::default()));
    bases.base(shape(1)).unwrap();
    bases.base(shape(2)).unwrap();
    let now = Instant::now();
    assert!(
        bases
            .evict_unused(&|_| false, now)
            .unwrap()
            .bases
            .is_empty(),
        "within the grace"
    );
    let later = now + BASE_EVICTION_GRACE + Duration::from_secs(1);
    // The versions of a disk stand on it by a link of their own.
    let link = dir.path().join("versions-base");
    fs::hard_link(bases.path(shape(1)).unwrap().as_path(), &link).unwrap();
    let kept = bases.evict_unused(&|s| s == shape(2), later).unwrap();
    assert_eq!(kept, EvictedBases::default());
    fs::remove_file(link).unwrap();
    let evicted = bases.evict_unused(&|s| s == shape(2), later).unwrap();
    assert_eq!(evicted.bases, vec![shape(1)]);
    assert!(!bases.path(shape(1)).unwrap().as_path().exists());
    assert!(bases.path(shape(2)).unwrap().as_path().exists());
    let empty = tempfile::tempdir().unwrap();
    let none = ScratchBases::new(
        HostPath::from_path(&empty.path().join("absent")).unwrap(),
        Arc::new(FakeFormatter::default()),
    );
    let none = none.evict_unused(&|_| false, later).unwrap();
    assert_eq!(none, EvictedBases::default());
}

#[test]
fn the_bases_answer_the_provider_verbs() {
    let dir = tempfile::tempdir().unwrap();
    let bases = bases(dir.path(), Arc::new(FakeFormatter::default()));
    let identity = SessionIdentity::ScratchBase { shape: shape(1) };
    let session = SessionRecord::acquiring(identity, OperationId::new_create(), 0);
    assert_eq!(
        bases.disposition(&session).unwrap(),
        AcquireDisposition::NotApplied
    );
    assert_eq!(bases.probe(&session).unwrap(), Health::Missing);
    let request = AcquireRequest {
        session: &session,
        operation: session.operation,
        credential: None,
        inner: None,
        deadline: Instant::now() + Duration::from_secs(5),
    };
    let endpoint = bases.acquire(&request).unwrap();
    assert_eq!(
        bases.disposition(&session).unwrap(),
        AcquireDisposition::Applied(endpoint.clone())
    );
    assert_eq!(bases.probe(&session).unwrap(), Health::Healthy);
    assert_eq!(
        bases.release(&session, request.deadline).unwrap(),
        Release::Done
    );
    assert!(
        endpoint.path().unwrap().as_path().exists(),
        "no teardown deletes a base"
    );
    let path = endpoint.path().unwrap().as_path().to_path_buf();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert_eq!(bases.probe(&session).unwrap(), Health::Stale);
    assert_eq!(bases.reacquire(&request).unwrap(), endpoint);
}

#[test]
fn sparse_deltas_are_made_fresh_and_removed_once() {
    let dir = tempfile::tempdir().unwrap();
    let delta = HostPath::from_path(&dir.path().join("sb/data.delta")).unwrap();
    let base = HostPath::new("/unused/base.img").unwrap();
    SparseDeltas.create(&base, GIB, &delta).unwrap();
    fs::write(delta.as_path(), b"written").unwrap();
    SparseDeltas.create(&base, GIB, &delta).unwrap();
    let metadata = fs::metadata(delta.as_path()).unwrap();
    assert_eq!(metadata.len(), GIB);
    let mut head = [0u8; 7];
    std::io::Read::read_exact(&mut fs::File::open(delta.as_path()).unwrap(), &mut head).unwrap();
    assert_eq!(head, [0u8; 7], "a replayed start finds a fresh delta");
    SparseDeltas.remove(&delta).unwrap();
    SparseDeltas.remove(&delta).unwrap();
    assert!(!delta.as_path().exists());
}

#[test]
fn the_drive_of_a_scratch_disk_is_writable_scratch_of_4096_byte_blocks() {
    let delta = HostPath::new("/d/sb/data.delta").unwrap();
    let disk = scratch_data_disk(&delta, shape(3), false);
    assert_eq!(disk.path, delta);
    assert_eq!(disk.size_bytes, 3 * GIB);
    assert!(!disk.read_only);
    assert!(disk.scratch);
    assert_eq!(disk.block_size, BlockSize::B4096);
}

#[test]
fn each_capture_has_its_fate_for_the_disks() {
    let local = ScratchCapture::LocalMemoryPause.fate();
    assert!(local.kept);
    assert_eq!(local.guest, ScratchGuestStep::HoldMounted);
    let moved = ScratchCapture::ArchivedPauseOrMove.fate();
    assert!(!moved.kept);
    assert_eq!(moved.guest, ScratchGuestStep::UnmountBeforeStop);
    assert_eq!(
        ScratchCapture::DiskOnlyPause.fate().guest,
        ScratchGuestStep::UnmountBeforeFreeze
    );
    assert_eq!(
        ScratchCapture::ForkSource.fate().guest,
        ScratchGuestStep::UnmountAndRemount
    );
    let with_scratch = MountSet::new(vec![scratch("tmp", "/scratch", 1)]).unwrap();
    assert!(check_template_from_memory(&with_scratch).is_err());
    assert!(check_template_from_memory(&MountSet::default()).is_ok());
}
