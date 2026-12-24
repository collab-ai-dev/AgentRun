//! Each replica's local view of the directory: a tree two levels deep of 256-pointer tables whose
//! leaves are sorted arrays of packed rows, each node behind a reference count. A publish of the
//! view copies the top table, and one table and one leaf for each path it changes. Readers take a
//! snapshot without a lock, and a lookup allocates nothing.

use std::sync::Arc;

use agentrun_identity::SandboxId;
use arc_swap::ArcSwap;
use parking_lot::Mutex;

use crate::directory::{
    Answer, Change, Entry, HintState, Owner, Version, Warm, order_of, publish_over, remove_over,
};
use crate::packed::{Key, OwnerRow, OwnerTable, Owners, Row};

const FANOUT: usize = 256;

#[derive(Clone, Debug)]
struct Table {
    /// Each leaf at its exact size: a change writes a new one in any case.
    leaves: Vec<Option<Arc<[Row]>>>,
}

impl Table {
    fn empty() -> Self {
        Table {
            leaves: vec![None; FANOUT],
        }
    }
}

/// One published state of the view.
#[derive(Clone, Debug)]
pub struct Snapshot {
    tables: Vec<Option<Arc<Table>>>,
    owners: OwnerTable,
    len: usize,
}

/// What a snapshot holds of a sandbox.
#[derive(Clone, Copy, Debug)]
pub struct Held<'a> {
    row: &'a Row,
    owner: &'a OwnerRow,
}

impl<'a> Held<'a> {
    /// The sandbox.
    pub fn sandbox(&self) -> SandboxId {
        self.row.key.sandbox()
    }

    /// The node incarnation that owns the run.
    pub fn owner(&self) -> &'a Owner {
        &self.owner.owner
    }

    /// The owner's data plane address.
    pub fn data_plane_address(&self) -> &'a str {
        &self.owner.data_plane_address
    }

    /// The tenancy of the run.
    pub fn tenancy(&self) -> u64 {
        self.row.tenancy
    }

    /// The sequence of the row.
    pub fn seq(&self) -> u64 {
        self.row.seq
    }

    /// Whether routing may use it: an idle warm sandbox is skipped.
    pub fn routable(&self) -> bool {
        self.row.warm != Some(Warm::Idle)
    }

    /// The entry in its shared form.
    pub fn entry(&self) -> Entry {
        Entry {
            sandbox_id: self.sandbox().to_string(),
            data_plane_address: self.owner.data_plane_address.clone(),
            state: self.row.state,
            warm: self.row.warm,
            version: Version {
                tenancy: self.row.tenancy,
                owner: self.owner.owner.clone(),
                seq: self.row.seq,
            },
        }
    }
}

/// One change as the view takes it: no text but the owner's, which many changes share.
#[derive(Clone, Copy, Debug)]
pub struct Write<'a> {
    /// The sandbox it is of.
    pub sandbox: SandboxId,
    /// The version it carries.
    pub owner: &'a Owner,
    pub tenancy: u64,
    pub seq: u64,
    /// What it publishes; `None` for a removal.
    pub put: Option<Put<'a>>,
}

/// What a publish says of a run.
#[derive(Clone, Copy, Debug)]
pub struct Put<'a> {
    pub data_plane_address: &'a str,
    pub state: HintState,
    pub warm: Option<Warm>,
}

impl<'a> Write<'a> {
    /// The change in its shared form.
    pub fn change(&self) -> Change {
        let sandbox_id = self.sandbox.to_string();
        let version = Version {
            tenancy: self.tenancy,
            owner: self.owner.clone(),
            seq: self.seq,
        };
        match self.put {
            Some(put) => Change::Publish(Entry {
                sandbox_id,
                data_plane_address: put.data_plane_address.to_owned(),
                state: put.state,
                warm: put.warm,
                version,
            }),
            None => Change::Remove {
                sandbox_id,
                version,
            },
        }
    }

    /// The write of a change; `None` where its sandbox ID does not parse.
    fn of(change: &'a Change) -> Option<Self> {
        let version = change.version();
        Some(Write {
            sandbox: SandboxId::parse(change.sandbox_id()).ok()?,
            owner: &version.owner,
            tenancy: version.tenancy,
            seq: version.seq,
            put: match change {
                Change::Publish(entry) => Some(Put {
                    data_plane_address: &entry.data_plane_address,
                    state: entry.state,
                    warm: entry.warm,
                }),
                Change::Remove { .. } => None,
            },
        })
    }
}

impl Snapshot {
    fn empty() -> Self {
        Snapshot {
            tables: vec![None; FANOUT],
            owners: Arc::default(),
            len: 0,
        }
    }

    fn leaf(&self, (a, b): (usize, usize)) -> &[Row] {
        self.tables[a]
            .as_ref()
            .and_then(|table| table.leaves[b].as_deref())
            .unwrap_or_default()
    }

    fn set_leaf(&mut self, (a, b): (usize, usize), rows: Vec<Row>) {
        self.len = self.len + rows.len() - self.leaf((a, b)).len();
        let table = Arc::make_mut(self.tables[a].get_or_insert_with(|| Arc::new(Table::empty())));
        table.leaves[b] = (!rows.is_empty()).then(|| Arc::from(rows));
    }

    fn held<'a>(&'a self, row: &'a Row) -> Held<'a> {
        Held {
            row,
            owner: &self.owners[row.owner as usize],
        }
    }

    /// What the view holds of a sandbox.
    pub fn find(&self, sandbox: &SandboxId) -> Option<Held<'_>> {
        let key = Key::of(sandbox);
        let rows = self.leaf(key.path());
        let at = rows.binary_search_by_key(&key, |row| row.key).ok()?;
        Some(self.held(&rows[at]))
    }

    /// The sandboxes the view holds.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the view holds no sandbox.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Everything the view holds, in no order.
    pub fn rows(&self) -> impl Iterator<Item = Held<'_>> {
        (0..=u8::MAX).flat_map(|table| self.rows_of(table))
    }

    /// What the view holds in one of its 256 tables: a walk of the whole view in steps.
    pub fn rows_of(&self, table: u8) -> impl Iterator<Item = Held<'_>> {
        self.tables[usize::from(table)]
            .iter()
            .flat_map(|table| table.leaves.iter().flatten())
            .flat_map(|leaf| leaf.iter())
            .map(|row| self.held(row))
    }

    /// Whether this snapshot and `other` share the table of `sandbox`'s path.
    pub fn shares_table_with(&self, other: &Snapshot, sandbox: &SandboxId) -> bool {
        let (a, _) = Key::of(sandbox).path();
        match (&self.tables[a], &other.tables[a]) {
            (Some(x), Some(y)) => Arc::ptr_eq(x, y),
            _ => false,
        }
    }
}

/// A replica's local view.
#[derive(Debug)]
pub struct LocalView {
    published: ArcSwap<Snapshot>,
    /// One writer at a time, and what only it needs.
    writer: Mutex<Owners>,
}

impl Default for LocalView {
    fn default() -> Self {
        LocalView::new()
    }
}

/// The rows of one leaf that a batch changes: copied at the first change.
struct Draft<'a> {
    held: &'a [Row],
    rows: Option<Vec<Row>>,
}

impl Draft<'_> {
    fn rows(&self) -> &[Row] {
        self.rows.as_deref().unwrap_or(self.held)
    }

    fn edit(&mut self) -> &mut Vec<Row> {
        self.rows.get_or_insert_with(|| {
            let mut rows = Vec::with_capacity(self.held.len() + 1);
            rows.extend_from_slice(self.held);
            rows
        })
    }
}

impl LocalView {
    /// An empty view.
    pub fn new() -> Self {
        LocalView {
            published: ArcSwap::from_pointee(Snapshot::empty()),
            writer: Mutex::default(),
        }
    }

    /// The current snapshot, taken without a lock.
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.published.load_full()
    }

    /// The entry of a sandbox in the current snapshot.
    pub fn get(&self, sandbox: &SandboxId) -> Option<Entry> {
        self.published.load().find(sandbox).map(|held| held.entry())
    }

    /// The node incarnations that the view's rows name.
    pub fn owners(&self) -> usize {
        self.writer.lock().len()
    }

    /// Applies a batch of changes; one whose sandbox ID does not parse changes nothing.
    pub fn apply(&self, changes: &[Change]) -> Vec<Answer> {
        let mut answers = vec![Answer::Unchanged; changes.len()];
        let (places, writes): (Vec<usize>, Vec<Write<'_>>) = changes
            .iter()
            .enumerate()
            .filter_map(|(at, change)| Some((at, Write::of(change)?)))
            .unzip();
        for (at, answer) in places.into_iter().zip(self.write(&writes)) {
            answers[at] = answer;
        }
        answers
    }

    /// Applies a batch by the directory's ordering rule, two writes of one sandbox in their
    /// order, and publishes the result once. Writes that change nothing copy nothing.
    pub fn write(&self, writes: &[Write<'_>]) -> Vec<Answer> {
        let mut answers = vec![Answer::Unchanged; writes.len()];
        let mut order: Vec<(Key, usize)> = writes
            .iter()
            .enumerate()
            .map(|(at, write)| (Key::of(&write.sandbox), at))
            .collect();
        order.sort_unstable_by_key(|(key, at)| (key.path(), *key, *at));

        let mut owners = self.writer.lock();
        let before = self.published.load_full();
        let mut table = Arc::clone(&before.owners);
        let mut draft: Option<Snapshot> = None;
        let mut left = Vec::new();
        for group in order.chunk_by(|(a, _), (b, _)| a.path() == b.path()) {
            let path = group[0].0.path();
            let mut leaf = Draft {
                held: before.leaf(path),
                rows: None,
            };
            for (key, at) in group {
                let write = &writes[*at];
                let found = leaf.rows().binary_search_by_key(key, |row| row.key);
                let stored = found.ok().map(|i| leaf.rows()[i]);
                let place = owners.place(write.owner);
                let against = stored.map(|row| {
                    order_of(
                        (write.tenancy, write.seq),
                        (row.tenancy, row.seq),
                        place == Some(row.owner),
                    )
                });
                answers[*at] = match write.put {
                    Some(_) => publish_over(against).answer,
                    None => remove_over(against),
                };
                if answers[*at] != Answer::Written {
                    continue;
                }
                let new = write.put.map(|put| Row {
                    key: *key,
                    tenancy: write.tenancy,
                    seq: write.seq,
                    owner: owners.intern(&mut table, write.owner, put.data_plane_address),
                    state: put.state,
                    warm: put.warm,
                });
                if let Some(new) = new {
                    owners.add(new.owner);
                }
                if let Some(old) = stored {
                    owners.sub(old.owner, 1);
                    left.push(old.owner);
                }
                match (found, new) {
                    (Ok(i), Some(new)) => leaf.edit()[i] = new,
                    (Err(i), Some(new)) => leaf.edit().insert(i, new),
                    (Ok(i), None) => {
                        leaf.edit().remove(i);
                    }
                    (Err(_), None) => {}
                }
            }
            if let Some(rows) = leaf.rows {
                draft
                    .get_or_insert_with(|| Snapshot::clone(&before))
                    .set_leaf(path, rows);
            }
        }
        owners.release(&table, left);
        if let Some(mut draft) = draft {
            draft.owners = table;
            self.published.store(Arc::new(draft));
        }
        answers
    }

    /// Removes every row of `owner`, whatever its version: its incarnation has ended. Answers
    /// how many there were.
    pub fn remove_owner(&self, owner: &Owner) -> usize {
        let mut owners = self.writer.lock();
        let Some(place) = owners.place(owner) else {
            return 0;
        };
        let before = self.published.load_full();
        let mut draft = Snapshot::clone(&before);
        for (a, table) in before.tables.iter().enumerate() {
            let Some(table) = table else { continue };
            for (b, leaf) in table.leaves.iter().enumerate() {
                let Some(leaf) = leaf else { continue };
                if leaf.iter().any(|row| row.owner == place) {
                    let kept = leaf.iter().filter(|row| row.owner != place).copied();
                    draft.set_leaf((a, b), kept.collect());
                }
            }
        }
        let removed = before.len - draft.len;
        owners.sub(place, removed);
        owners.release(&before.owners, [place]);
        self.published.store(Arc::new(draft));
        removed
    }
}

#[cfg(test)]
#[path = "local_view.test.rs"]
mod tests;
