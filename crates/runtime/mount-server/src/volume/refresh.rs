//! The refresh of a volume's namespace: what other writers changed in the store.

use std::collections::BTreeSet;

use super::state::{State, is_servable};
use super::{Kind, MAX_NODES, ROOT, Time, Volume};
use crate::error::Result;
use crate::store::StoredObject;

impl Volume {
    /// Lists the store again and takes in what other writers changed: a key that appeared, a
    /// file of another version (its cached bytes dropped), a key that went. Nothing this server
    /// owes the store is touched, nor a file a call works on. Each directory whose entries
    /// changed gets a new time, by which a client that cached a listing or a name's absence sees
    /// it. Answers how many nodes changed.
    ///
    /// The write-back goes on meanwhile. What it settles after the listing began is left as it
    /// is: a file stored since would look removed.
    pub async fn refresh(&self) -> Result<u64> {
        let _one = self.refreshing.lock().await;
        self.state.lock().touched = Some(BTreeSet::new());
        let listed = self.store().list(MAX_NODES).await;
        let mut state = self.state.lock();
        let touched = state.touched.take().unwrap_or_default();
        let listed = listed?;
        let mut changed = 0u64;
        let mut thinned: BTreeSet<u64> = BTreeSet::new();
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for object in listed.iter().filter(|object| is_servable(&object.key)) {
            if state.deletes.contains_key(&object.key) {
                continue;
            }
            seen.insert(&object.key);
            if touched.contains(&object.key) {
                continue;
            }
            if state.find(&object.key).is_some() {
                changed += u64::from(state.take_listed(object));
                continue;
            }
            let dir = state.deepest(&object.key);
            if state.add_listed(object) {
                changed += 1;
                thinned.insert(dir);
            }
        }
        let now = state.now();
        for dir in &thinned {
            state.touch_dir(*dir, now);
        }
        // What went from the store: the clean files it held, and the markers.
        let mut gone = Vec::new();
        let mut unmarked = Vec::new();
        for (id, node) in &state.nodes {
            if *id == ROOT || !node.stored || node.owed != 0 || node.pins > 0 {
                continue;
            }
            if state
                .key_of(*id)
                .is_some_and(|key| !seen.contains(key.as_str()) && !touched.contains(&key))
            {
                match node.kind {
                    Kind::File => gone.push((*id, node.parent)),
                    Kind::Dir => unmarked.push(*id),
                }
            }
        }
        let mut left: Vec<u64> = Vec::new();
        for (id, parent) in gone {
            state.unlink(id);
            state.touch_dir(parent, now);
            left.push(parent);
            changed += 1;
        }
        for id in unmarked {
            if let Some(dir) = state.nodes.get_mut(&id) {
                dir.stored = false;
            }
            left.push(id);
        }
        // Then the directories left with nothing.
        while let Some(id) = left.pop() {
            if let Some(parent) = state.remove_if_gone(id) {
                state.touch_dir(parent, now);
                left.push(parent);
                changed += 1;
            }
        }
        let _ = self.save(&mut state);
        Ok(changed)
    }
}

impl State {
    /// The deepest directory on the way to `key` that is there.
    fn deepest(&self, key: &str) -> u64 {
        let mut at = ROOT;
        for segment in key.split('/') {
            let Some(next) = self
                .nodes
                .get(&at)
                .and_then(|dir| dir.children.get(segment))
            else {
                break;
            };
            at = *next;
        }
        at
    }

    /// Takes in what a listing says of a key the namespace has; whether another writer changed
    /// it.
    fn take_listed(&mut self, object: &StoredObject) -> bool {
        let Some(id) = self.find(&object.key) else {
            return false;
        };
        let now = self.now();
        let marker = object.key.ends_with('/');
        let Some(node) = self.nodes.get_mut(&id) else {
            return false;
        };
        if node.kind == Kind::Dir || marker {
            // An object under a directory's name, and the marker of a file's, are not served.
            node.stored |= node.kind == Kind::Dir && marker;
            return false;
        }
        if node.owed != 0 || node.pins > 0 {
            return false;
        }
        let modified = object.modified.map(Time::of);
        let same = match (&node.etag, &object.etag) {
            (Some(held), Some(listed)) => held == listed,
            _ => {
                node.size == object.size
                    && (node.stored_at.is_none()
                        || modified.is_none()
                        || node.stored_at == modified)
            }
        };
        if same {
            node.etag.clone_from(&object.etag);
            node.stored_at = modified;
            return false;
        }
        node.shows(object, now);
        self.drop_blob(id);
        true
    }
}
