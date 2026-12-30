use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use agentrun_error::HttpStatus;
use agentrun_mounts::Declaration;

use super::*;
use crate::entry::disk_versions::VersionView;
use crate::entry::disk_versions::tests::{
    from_version, guest_writes, holds_and_runs, take, version_reads, versioned,
};
use crate::testing::{FakeNode, live_mounts, mounted, mutation, sandbox};
use crate::versions::testing::Far;

const BLOCK: u64 = 4096;
const ORIGIN: &str = "origin-a";

fn node(far: &Arc<Far>, data_dirs: &[PathBuf]) -> (tempfile::TempDir, FakeNode) {
    let dir = tempfile::tempdir().unwrap();
    let adapter = live_mounts(dir.path(), 4);
    adapter.plane().reconcile(&|_| false).unwrap();
    let mut node = FakeNode::local_with_mounts_tuned(adapter as _, |settings| {
        settings.durable_origin = Some(ORIGIN.to_owned());
        settings.data_dirs = data_dirs.to_vec();
    });
    node.far = Some(Arc::clone(far));
    node.restart();
    (dir, node)
}

/// A node whose sandbox made a version durable, and another node that reads the same origin and
/// has no file of it.
pub(crate) struct Bed {
    _dirs: Vec<tempfile::TempDir>,
    pub(crate) source: FakeNode,
    pub(crate) id: SandboxId,
    pub(crate) far: Arc<Far>,
    pub(crate) here: FakeNode,
}

impl Bed {
    pub(crate) fn new() -> Self {
        let far = Arc::new(Far::default());
        let (first, source) = node(&far, &[]);
        let id = sandbox();
        source
            .engine()
            .create_with_options(source.boot_request(id), mounted(vec![versioned("work")]))
            .unwrap();
        source.clock.advance(300_000);
        let (second, here) = node(&far, &[]);
        here.clock.advance(300_000);
        Bed {
            _dirs: vec![first, second],
            source,
            id,
            far,
            here,
        }
    }

    pub(crate) fn durable(&self) -> VersionView {
        make_durable(&self.source, self.id)
    }

    /// What the control store answers of `version`; the other node's origin has its objects.
    pub(crate) fn record(&self, version: &VersionView) -> DurableVersion {
        let recorded = self.far.records.lock()[&version.id].clone();
        let objects = self.far.objects.lock();
        let place = self.here.dir.path().join("origin");
        std::fs::create_dir_all(&place).unwrap();
        let listed = recorded.copies.iter().map(|(name, copy)| {
            let key = format!("objects/{name}.{copy}");
            let bytes = &objects[&key];
            let file = place.join(copy.to_string());
            std::fs::write(&file, bytes).unwrap();
            self.here.remote.objects.lock().insert(key, file);
            DurableObject {
                name: name.clone(),
                bytes: bytes.len() as u64,
                copy: Some(*copy),
            }
        });
        DurableVersion {
            version: version.id,
            size_bytes: 1 << 30,
            origin: ORIGIN.to_owned(),
            document: recorded.document.to_string(),
            objects: listed.collect(),
        }
    }

    pub(crate) fn fetches(&self) -> u64 {
        self.here.remote.fetches.load(Ordering::SeqCst)
    }

    /// Nothing of an import or of a fetch is left on the other node.
    fn is_clean(&self) {
        let root = self.here.engine().core.shards.first();
        let names = |dir: PathBuf| {
            std::fs::read_dir(dir).map_or(Vec::new(), |names| {
                names.flatten().map(|name| name.file_name()).collect()
            })
        };
        assert_eq!(names(root.merging()), Vec::<std::ffi::OsString>::new());
        let imports = root.path().join(agentrun_chains::versions::IMPORTS_DIR);
        assert_eq!(names(imports), Vec::<std::ffi::OsString>::new());
    }
}

/// A durable version of what the guest of `id` has written.
pub(crate) fn make_durable(node: &FakeNode, id: SandboxId) -> VersionView {
    let mut asked = take(mutation());
    asked.durable = true;
    let version = node.engine().take_disk_version(id, asked).unwrap();
    for _ in 0..3 {
        node.engine().upload_due();
        node.clock.advance(23_000);
    }
    let page = node.engine().disk_versions(id, None, 100).unwrap();
    let durable = page.versions.iter().find(|v| v.id == version.id).unwrap();
    assert_eq!(durable.durability, "durable");
    durable.clone()
}

fn options(disk: Declaration, durable: Option<DurableVersion>) -> StartOptions {
    StartOptions {
        durable_version: durable,
        ..mounted(vec![disk])
    }
}

/// Starts a sandbox from `version` as a placed start does: it asks what it lacks first, and
/// waits for that.
pub(crate) fn start(
    node: &FakeNode,
    version: DiskVersionId,
    durable: Option<DurableVersion>,
) -> Result<SandboxId> {
    start_of(node, crate::testing::TEMPLATE, version, durable)
}

fn start_of(
    node: &FakeNode,
    template: &str,
    version: DiskVersionId,
    durable: Option<DurableVersion>,
) -> Result<SandboxId> {
    let engine = node.engine();
    let id = sandbox();
    let mut request = node.boot_request(id);
    request.source = StartSource::Template {
        reference: template.to_owned(),
    };
    let options = options(from_version(version, 1), durable);
    if let Some(import) = engine.lacks_version(&request, &options)? {
        engine.import_version(&import)?;
        assert_eq!(engine.lacks_version(&request, &options).unwrap(), None);
    }
    engine.create_with_options(request, options)?;
    Ok(id)
}

#[test]
fn a_version_starts_on_a_node_that_has_nothing_of_it() {
    let bed = Bed::new();
    guest_writes(&bed.source, bed.id, 3, 7);
    bed.durable();
    guest_writes(&bed.source, bed.id, 4, 8);
    let version = bed.durable();
    let record = bed.record(&version);
    let engine = bed.here.engine();

    let before = holds_and_runs(&bed.here).0;
    let first = start(&bed.here, version.id, Some(record.clone())).unwrap();
    assert_eq!(holds_and_runs(&bed.here).0, before);
    // One read of the document and one of the layers.
    assert_eq!(bed.fetches(), 2);
    let taken = engine.take_disk_version(first, take(mutation())).unwrap();
    assert_eq!(version_reads(&bed.here, &taken, 3), 7);
    assert_eq!(version_reads(&bed.here, &taken, 4), 8);
    assert_eq!(version_reads(&bed.here, &taken, 5), 0);

    // The source ends, and the origin loses all of it: starts go on with what is here.
    bed.here.remote.objects.lock().clear();
    let second = start(&bed.here, version.id, Some(record.clone())).unwrap();
    assert_eq!(bed.fetches(), 2);
    assert_eq!(engine.core.imports.count(), 1);

    // What each writes is its own, however many versions it takes, and no fold copies what came
    // from the origin: the clone's store has the very file.
    for turn in 0..10u8 {
        guest_writes(&bed.here, second, 10 + u64::from(turn), turn + 1);
        engine.take_disk_version(second, take(mutation())).unwrap();
        engine.compact_store(second).unwrap();
    }
    let head = crate::versions::imports::origin_head(&record.document);
    let store = engine.core.store_root(second).unwrap().path().to_path_buf();
    let store = store.join("versions").join(second.to_string());
    let links = |path: PathBuf| {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).unwrap().nlink()
    };
    assert!(links(store.join(&head)) >= 4);

    // A clone of the clone, from its own files, and a durable version of it that is whole.
    let page = engine.disk_versions(second, None, 100).unwrap();
    let newest = page.versions.last().unwrap().clone();
    let third = start(&bed.here, newest.id, None).unwrap();
    guest_writes(&bed.here, third, 3, 99);
    let own = make_durable(&bed.here, third);
    assert_eq!(bed.far.read_at(own.id, 3 * BLOCK, Some(1)), [99]);
    assert_eq!(bed.far.read_at(own.id, 4 * BLOCK, Some(1)), [8]);
    assert_eq!(bed.far.read_at(own.id, 19 * BLOCK, Some(1)), [10]);
    assert_eq!(version_reads(&bed.here, &newest, 3), 7);
}

#[test]
fn a_node_that_has_the_version_reads_nothing_of_the_origin() {
    let bed = Bed::new();
    guest_writes(&bed.source, bed.id, 3, 7);
    let version = bed.durable();
    let record = bed.record(&version);
    let id = start(&bed.source, version.id, Some(record)).unwrap();
    assert_eq!(bed.source.remote.fetches.load(Ordering::SeqCst), 0);
    assert_eq!(bed.source.engine().core.imports.count(), 0);
    let taken = bed.source.engine();
    let taken = taken.take_disk_version(id, take(mutation())).unwrap();
    assert_eq!(version_reads(&bed.source, &taken, 3), 7);
}

#[test]
fn an_import_that_fails_leaves_nothing_and_the_next_one_works() {
    let bed = Bed::new();
    guest_writes(&bed.source, bed.id, 3, 7);
    let version = bed.durable();
    let record = bed.record(&version);
    let refused = |change: &dyn Fn(&mut DurableVersion)| {
        let mut changed = record.clone();
        change(&mut changed);
        let error = start(&bed.here, version.id, Some(changed)).unwrap_err();
        bed.is_clean();
        error
    };

    let error = refused(&|record| record.origin = "origin-b".to_owned());
    assert_eq!(error.http_status(), HttpStatus::SERVICE_UNAVAILABLE);
    assert!(error.to_string().contains("origin origin-b"), "{error}");
    // Half the size: the answer names the right one, and nothing is read.
    let error = refused(&|record| record.size_bytes = 1 << 29);
    assert_eq!(error.http_status(), HttpStatus::BAD_REQUEST, "{error}");
    assert_eq!(bed.fetches(), 0);
    // A document of another length, or of another content than its name says.
    let of = |record: &DurableVersion| {
        let mut objects = record.objects.iter();
        objects
            .position(|object| object.name == record.document)
            .unwrap()
    };
    let error = refused(&|record| {
        let at = of(record);
        record.objects[at].bytes += 1;
    });
    assert!(error.to_string().contains("its document"), "{error}");
    let document = of(&record);
    let key = |at: usize| {
        let object = &record.objects[at];
        format!("objects/{}.{}", object.name, object.copy.unwrap())
    };
    let file = bed.here.remote.objects.lock()[&key(document)].clone();
    let whole = std::fs::read(&file).unwrap();
    let mut other = whole.clone();
    other[whole.len() / 2] ^= 1;
    std::fs::write(&file, &other).unwrap();
    let error = refused(&|_| {});
    assert!(error.to_string().contains("its document"), "{error}");
    std::fs::write(&file, &whole).unwrap();
    // An object that the origin lost for good.
    let error = refused(&|record| record.objects[0].copy = None);
    assert!(error.to_string().contains("was lost there"), "{error}");
    // A layer that is not there, and then is.
    let layer = (document + 1) % record.objects.len();
    let away = bed.here.remote.objects.lock().remove(&key(layer)).unwrap();
    refused(&|_| {});
    bed.here.remote.objects.lock().insert(key(layer), away);
    start(&bed.here, version.id, Some(record.clone())).unwrap();

    // A start that did not wait is told to come again.
    let engine = bed.here.engine();
    bed.here.clock.advance(601_000);
    engine.sweep();
    bed.is_clean();
    let options = options(from_version(version.id, 1), Some(record));
    let error = engine
        .create_with_options(bed.here.boot_request(sandbox()), options)
        .unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::SERVICE_UNAVAILABLE);
    // Without a record the version is not here, as before.
    let error = start(&bed.here, version.id, None).unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::NOT_FOUND, "{error}");
}

#[test]
fn no_import_outlives_its_process_and_none_is_a_sandbox_s() {
    let mut bed = Bed::new();
    guest_writes(&bed.source, bed.id, 3, 7);
    let version = bed.durable();
    let record = bed.record(&version);
    start(&bed.here, version.id, Some(record.clone())).unwrap();
    // The sweep of the ended sandboxes' stores, and the claims, pass it by.
    bed.here.engine().sweep_disk_versions();
    assert_eq!(bed.here.engine().core.imports.count(), 1);

    bed.here.restart();
    assert_eq!(bed.here.engine().core.imports.count(), 0);
    let until = Instant::now() + Duration::from_secs(10);
    let root = bed.here.engine().core.shards.first().path().to_path_buf();
    let imports = root.join(agentrun_chains::versions::IMPORTS_DIR);
    while std::fs::read_dir(&imports).unwrap().next().is_some() {
        assert!(Instant::now() < until, "the old import stays");
        std::thread::sleep(Duration::from_millis(5));
    }
    start(&bed.here, version.id, Some(record)).unwrap();
}

#[test]
fn an_import_that_no_start_uses_goes_sooner_from_a_short_disk() {
    let bed = Bed::new();
    guest_writes(&bed.source, bed.id, 3, 7);
    let version = bed.durable();
    let record = bed.record(&version);
    let sweep = |bed: &Bed, used_ppm: u64, after_ms: i64| {
        bed.here.clock.advance(after_ms);
        let core = &bed.here.engine().core;
        core.pressure.lock().observe_disk(used_ppm);
        core.sweep_imports();
        core.imports.count()
    };
    start(&bed.here, version.id, Some(record.clone())).unwrap();
    assert_eq!(sweep(&bed, 500_000, 61_000), 1);
    start(&bed.here, version.id, Some(record.clone())).unwrap();
    assert_eq!(sweep(&bed, 930_000, 59_000), 1, "a start may still take it");
    assert_eq!(sweep(&bed, 930_000, 2_000), 0);
    // With room on the disk again it stays its ten minutes.
    start(&bed.here, version.id, Some(record)).unwrap();
    assert_eq!(sweep(&bed, 500_000, 599_000), 1);
    assert_eq!(sweep(&bed, 500_000, 2_000), 0);
}

#[test]
fn an_import_has_ten_minutes_or_more_where_it_is_large() {
    let version = DiskVersionId::new(sandbox(), Uuid::now_v7());
    let durable = |bytes: u64| VersionImport {
        key: ImportKey {
            from: ImportedFrom::Origin("sha256:ab".to_owned()),
            root: PathBuf::from("/data/delta"),
        },
        size_bytes: 1 << 40,
        tenant: version.sandbox().tenant(),
        from: Source::Origin(DurableVersion {
            version,
            size_bytes: 1 << 40,
            origin: ORIGIN.to_owned(),
            document: "sha256:ab".to_owned(),
            objects: vec![DurableObject {
                name: "sha256:ab".to_owned(),
                bytes,
                copy: None,
            }],
        }),
    };
    assert_eq!(durable(1).budget(), Duration::from_secs(600));
    assert_eq!(durable(100 << 30).budget(), Duration::from_secs(1_000));
    assert_eq!(durable(1).origin(), Some(ORIGIN));
}

#[test]
fn a_version_in_another_data_directory_is_copied_once_to_where_the_root_ties_the_vm() {
    let far = Arc::new(Far::default());
    let disks = tempfile::tempdir().unwrap();
    let dirs = [disks.path().join("a"), disks.path().join("b")];
    let (_dir, node) = node(&far, &dirs);
    let engine = node.engine();
    // A template for each data directory, whose root lies over an image there.
    let template = |at: usize| format!("tied-{at}");
    for (at, dir) in dirs.iter().enumerate() {
        let decoded = dir.join("decoded");
        std::fs::create_dir_all(&decoded).unwrap();
        let image = decoded.join("root.img");
        std::fs::write(&image, vec![1u8; 1 << 20]).unwrap();
        let assembly = node.local.as_ref().unwrap();
        let record = assembly.template(crate::testing::TEMPLATE).unwrap();
        let mut record = (*record).clone();
        let size = agentrun_vmm_ir::VmDescription::new(record.spec.clone())
            .unwrap()
            .layout()
            .drive(agentrun_vmm_ir::DriveRole::TemplateDisk)
            .unwrap()
            .size_bytes;
        (std::fs::File::options().write(true).open(&image).unwrap())
            .set_len(size)
            .unwrap();
        record.reference = template(at);
        record.disk_base = Some(image);
        assembly.install_template(record).unwrap();
    }
    let mut request = node.boot_request(sandbox());
    let id = request.sandbox_id;
    request.source = StartSource::Template {
        reference: template(0),
    };
    engine
        .create_with_options(request, mounted(vec![versioned("work")]))
        .unwrap();
    guest_writes(&node, id, 3, 7);
    let version = engine.take_disk_version(id, take(mutation())).unwrap();

    // Beside it: from its own files.
    start_of(&node, &template(0), version.id, None).unwrap();
    assert_eq!(engine.core.imports.count(), 0);
    // In the other directory: one copy, for the first start and the next.
    for turn in 0..2u8 {
        let clone = start_of(&node, &template(1), version.id, None).unwrap();
        assert_eq!(engine.core.imports.count(), 1);
        guest_writes(&node, clone, 4, turn);
        let taken = engine.take_disk_version(clone, take(mutation())).unwrap();
        assert_eq!(version_reads(&node, &taken, 3), 7);
        let root = engine.core.store_root(clone).unwrap();
        assert!(root.path().starts_with(&dirs[1]));
    }
    // A version that was deleted starts nothing, though a copy of it is here yet.
    engine
        .delete_disk_version(id, version.id, mutation())
        .unwrap();
    let error = start_of(&node, &template(1), version.id, None).unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::NOT_FOUND, "{error}");
}
