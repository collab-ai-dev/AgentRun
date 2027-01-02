use std::sync::Arc;

use super::*;
use crate::entry::disk_versions::AmendVersion;
use crate::entry::disk_versions::tests::{guest_writes, take, versioned, wait_for_compactions};
use crate::testing::{FakeNode, live_mounts, mounted, mutation, sandbox};
use crate::versions::testing::{ListRow, ListsCell};

/// A node of a cell, and a running sandbox whose disk keeps versions.
struct Bed {
    _dir: tempfile::TempDir,
    node: FakeNode,
    cell: Arc<ListsCell>,
    reporter: Reporter,
    now: Instant,
    id: SandboxId,
}

impl Bed {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let adapter = live_mounts(dir.path(), 4);
        adapter.plane().reconcile(&|_| false).unwrap();
        let mut node = FakeNode::local_with_mounts(adapter as _);
        let cell = Arc::new(ListsCell::default());
        node.lists = Some(Arc::clone(&cell));
        node.restart();
        node.engine().core.reports.open();
        let id = sandbox();
        node.engine()
            .create_with_options(node.boot_request(id), mounted(vec![versioned("work")]))
            .unwrap();
        Bed {
            _dir: dir,
            node,
            cell,
            reporter: Reporter::default(),
            now: Instant::now(),
            id,
        }
    }

    fn engine(&self) -> &Engine<crate::testing::FakeDriver> {
        self.node.engine()
    }

    fn take(&self, byte: u8) -> VersionView {
        guest_writes(&self.node, self.id, u64::from(byte), byte);
        let taken = self.engine().take_disk_version(self.id, take(mutation()));
        taken.unwrap()
    }

    /// Turns a minute later; what the cell has of the sandbox then.
    fn told(&mut self) -> ListRow {
        for _ in 0..3 {
            self.now += Duration::from_secs(60);
            let engine = self.node.engine();
            engine.tell_versions(&mut self.reporter, self.now);
        }
        assert_eq!(self.engine().core.reports.waiting(), 0);
        self.cell.row(self.id)
    }

    fn restart(&mut self) {
        self.node.restart();
        self.engine().core.reports.open();
        self.reporter = Reporter::default();
    }
}

fn ids(row: &ListRow) -> Vec<String> {
    row.versions.keys().map(ToString::to_string).collect()
}

#[test]
fn every_call_that_changes_the_list_is_told_and_a_restart_tells_nothing_again() {
    let mut bed = Bed::new();
    let first = bed.take(1);
    let second = bed.take(2);
    let row = bed.told();
    let mut both = vec![first.id.to_string(), second.id.to_string()];
    both.sort();
    assert_eq!(ids(&row), both);

    let amend = AmendVersion {
        mutation: mutation(),
        labels: [("a".to_owned(), "b".to_owned())].into(),
        keep: Some(true),
        durable: None,
        expires_after_secs: None,
    };
    bed.engine()
        .amend_disk_version(bed.id, first.id, amend)
        .unwrap();
    let row = bed.told();
    assert_eq!(row.versions[&first.id].labels["a"], "b");

    // A node that starts again has the same digest: the space of its versions is what it was,
    // though nobody has read their maps in this process.
    bed.cell.calls();
    bed.restart();
    bed.told();
    assert_eq!(bed.cell.calls(), ["roster 1"]);

    // A delete is an end, and so is an end time that passed; a compaction that drops nothing
    // changes what the versions take at the most.
    bed.engine()
        .delete_disk_version(bed.id, second.id, mutation())
        .unwrap();
    let row = bed.told();
    assert_eq!(ids(&row), [first.id.to_string()]);
    assert!(row.ended.contains_key(&second.id));
    assert_eq!(row.dropped, 0);

    let mut timed = take(mutation());
    timed.expires_after_secs = Some(60);
    let timed = bed.engine().take_disk_version(bed.id, timed).unwrap();
    bed.told();
    bed.node.clock.advance(61_000);
    bed.engine().sweep_disk_versions();
    let row = bed.told();
    assert_eq!(row.ended[&timed.id], timed.expires_at_ms.unwrap());

    // The end of the sandbox is told, whoever finds that its store is gone.
    bed.engine().kill(bed.id, mutation()).unwrap();
    wait_for_compactions(&bed.node);
    bed.engine().sweep_disk_versions();
    assert!(!bed.told().open);
    bed.restart();
    bed.cell.calls();
    bed.told();
    assert_eq!(bed.cell.calls(), ["roster 0"]);
}

#[test]
fn a_node_without_a_cell_keeps_nothing_for_one() {
    let mut bed = Bed::new();
    bed.node.lists = None;
    bed.node.restart();
    bed.take(1);
    assert_eq!(bed.engine().core.reports.waiting(), 0);
    assert!(!bed.engine().core.version_index.available());
    // The thread of such a node would end at once.
    bed.engine().serve_version_index();
}
