#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_error::BoxError;

use super::{DerivedTable, ENTRY_BYTES, LayerPlace, MOST_BYTES, RunTables};

fn file(inode: u64) -> Vec<LayerPlace> {
    vec![LayerPlace::File {
        device: 1,
        inode,
        length: 4096,
        modified: (1, 0),
    }]
}

fn table(bytes: usize) -> DerivedTable {
    DerivedTable {
        encoded: vec![7; bytes],
        size: 1 << 20,
    }
}

#[test]
fn the_restores_of_one_moment_derive_a_table_once() {
    let tables = RunTables::default();
    let derived = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                let found = tables.table(file(1), || {
                    derived.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    Ok(table(64))
                });
                assert_eq!(*found.unwrap(), table(64));
            });
        }
    });
    assert_eq!(derived.load(Ordering::SeqCst), 1);
    tables.table(file(2), || Ok(table(32))).unwrap();
    assert_eq!(
        tables.derived(),
        2,
        "other layers have a table of their own"
    );
}

#[test]
fn a_derivation_that_failed_is_made_again() {
    let tables = RunTables::default();
    let failed = || Err(BoxError::new(crate::EngineError::invalid("a torn layer")));
    tables.table(file(1), failed).unwrap_err();
    assert!(tables.known.lock().tables.is_empty());
    assert_eq!(*tables.table(file(1), || Ok(table(8))).unwrap(), table(8));
}

#[test]
fn what_is_kept_has_a_bound() {
    let tables = RunTables::default();
    let large = MOST_BYTES / 2 - ENTRY_BYTES;
    for inode in 0..5 {
        tables.table(file(inode), || Ok(table(large))).unwrap();
        let known = tables.known.lock();
        assert!(known.bytes <= MOST_BYTES && known.tables.len() <= 2);
        assert!(known.tables.contains_key(&file(inode)), "the newest stays");
    }
    // One larger than the bound is answered and not kept.
    let whole = tables.table(file(9), || Ok(table(MOST_BYTES))).unwrap();
    assert_eq!(whole.encoded.len(), MOST_BYTES);
    assert!(tables.known.lock().tables.is_empty());
}

/// What a restore's run table takes for a guest of 1 GiB: derived from the layers, as every restore
/// did; found among those kept; and written into the VM's directory, as each still does.
#[test]
#[ignore = "a measurement: run it alone, with --release --ignored --nocapture"]
fn the_run_table_of_a_guest_of_one_gib() {
    use std::time::Instant;

    use agentrun_chains::cut::Drive;
    use agentrun_chains::{BaseSource, VmDir, WriterOptions};
    use agentrun_cow::delta::{BLOCK, ParentKind};
    use agentrun_cow::engine::{CowEngine, EngineOptions};

    const SIZE: u64 = 1 << 30;
    const TIMES: u32 = 32;
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("memory.base");
    (std::fs::File::create(&base).unwrap())
        .set_len(SIZE)
        .unwrap();
    let vm = dir.path().join("vm");
    std::fs::create_dir(&vm).unwrap();
    let vm = VmDir::at(&vm);
    let drive = Drive::new(vm.clone(), 1, &vm.file("d1"));
    (drive.create(BaseSource::File(&base), SIZE, WriterOptions::default())).unwrap();
    for layers in 1..=4u64 {
        // A run of four pages in every 128, elsewhere in each layer.
        let mut engine = CowEngine::open(drive.link(), EngineOptions::default()).unwrap();
        for run in 0..SIZE / (128 * BLOCK) {
            let first = run * 128 + layers * 24 + run % 16;
            (engine.write(first * BLOCK, &[7; 4 * BLOCK as usize])).unwrap();
        }
        drop(engine);
        let head = format!("sealed-{layers}.cow");
        let writer = drive.seal_unheld().unwrap();
        std::fs::rename(vm.file(&writer), vm.file(&head)).unwrap();
        let chain = agentrun_chains::DiskChain::from_head(vm.path(), &head).unwrap();
        agentrun_chains::index::ensure_index(&chain).unwrap();
        let options = WriterOptions::default();
        (drive.create_over(ParentKind::SealedDelta, &head, SIZE, options)).unwrap();

        let derive = || {
            let (table, _, chain) = super::super::runs::of_chain(vm.path(), &head, None).unwrap();
            let encoded = table.encode().unwrap();
            let size = chain.size();
            Ok(DerivedTable { encoded, size })
        };
        let tables = RunTables::default();
        let places = || vec![LayerPlace::of_file(&vm.file(&head)).unwrap()];
        let each = |step: &dyn Fn()| {
            let begun = Instant::now();
            (0..TIMES).for_each(|_| step());
            begun.elapsed() / TIMES
        };
        let derived = each(&|| drop(derive()));
        let table = tables.table(places(), derive).unwrap();
        let found = each(&|| drop(tables.table(places(), derive).unwrap()));
        let written = each(&|| std::fs::write(vm.file("runs"), &table.encoded).unwrap());
        println!(
            "{layers} layers, a table of {} KiB: derived in {derived:?}, found in {found:?}, \
             written in {written:?}",
            table.encoded.len() >> 10
        );
        assert_eq!(tables.derived(), 1);
    }
}
