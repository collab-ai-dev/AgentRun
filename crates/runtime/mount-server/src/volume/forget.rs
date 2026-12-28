//! What a volume forgets of its namespace, and how it finds it again.
//!
//! The nodes of every volume are in the memory of one process, so a volume that has very many
//! forgets the directories that nobody asked for lately: their files that nothing here needs go,
//! and they are listed again at their next use. A file of which the cache has something goes only
//! where that is not enough, and its bytes go with it.
//!
//! A client may hold a handle of such a file still, or one that an earlier server of the session
//! gave it. The handle says in which directory the file got its ID, and the log of the nodes
//! ([`crate::nodes`]) where each directory is that a client has a handle of. So the server lists
//! the directories on the way to the file, and has it again.

use std::time::{Duration, Instant};

use super::listing::Want;
use super::state::State;
use super::{Answer, HANDLE_BYTES, ROOT, Status, Volume};

/// The nodes that a volume keeps in memory where the session names no number.
pub const KEPT_NODES: usize = 400_000;

/// A directory that a client asked for within this is not forgotten.
const LATELY: Duration = Duration::from_secs(5);

/// The directories on the way to a file that are listed for its handle.
const WAY: usize = 512;

impl State {
    /// Whether nothing here needs node `id`: the store has all of it, and a listing tells of it.
    /// One of which the cache has something too is needed unless `cached_too`.
    fn is_idle(&self, id: u64, cached_too: bool) -> bool {
        let Some(node) = self.nodes.get(&id).filter(|_| id != ROOT) else {
            return false;
        };
        // A listing under way may be older than what changed, and does not tell of it then.
        let is_touched = |key: String| self.touched.contains_key(&key);
        let is_used = self.looks.contains_key(&id)
            || !self.touched.is_empty() && self.key_of(id).is_some_and(is_touched)
            || self.listings.contains_key(&id)
            || self.is_unlogged(id)
            || !node.set.is_empty();
        if is_used {
            return false;
        }
        if node.is_dir() {
            let is_owed = |key: String| self.markers.contains_key(&key);
            let asked = node.list.as_ref().and_then(|list| list.asked);
            return !node.is_listed()
                && asked.is_none_or(|asked| asked.elapsed() >= LATELY)
                && node.children.is_empty()
                && node.base.is_none()
                && !self.key_of(id).is_some_and(is_owed);
        }
        let lies_there = node.base.as_ref().is_some_and(|base| base.key.is_none());
        node.owed == 0
            && node.pins == 0
            && node
                .cached
                .as_ref()
                .is_none_or(|cached| cached_too && cached.coming.is_empty())
            && node.stored
            && lies_there
            && !node.doubt
            && !node.moved
            && node.after.is_none()
    }

    /// Forgets the directories that clients asked for last the longest ago, until at most `most`
    /// nodes are left, or only what is in use.
    pub(super) fn forget(&mut self, most: usize) {
        let mut dirs: Vec<(Option<Instant>, u64)> = self
            .nodes
            .iter()
            .filter(|(_, node)| !node.children.is_empty() || node.is_listed())
            .filter_map(|(id, node)| Some((node.list.as_ref()?.asked, *id)))
            .filter(|(asked, _)| asked.is_none_or(|asked| asked.elapsed() >= LATELY))
            .collect();
        dirs.sort_unstable();
        for cached_too in [false, true] {
            for (_, dir) in &dirs {
                if self.nodes.len() <= most {
                    return;
                }
                self.forget_dir(*dir, cached_too);
            }
        }
    }

    fn forget_dir(&mut self, dir: u64, cached_too: bool) {
        let Some(node) = self.nodes.get(&dir) else {
            return;
        };
        let children = node.children.values().copied();
        let idle: Vec<u64> = children
            .filter(|id| self.is_idle(*id, cached_too))
            .collect();
        for id in idle {
            self.drop_blob(id);
            self.forget_node(id);
        }
        self.set_listed(dir, None);
        // The one it is in may be forgotten already, but for it.
        let mut at = dir;
        while let Some(parent) = self.nodes.get(&at).map(|node| node.parent)
            && self.is_idle(at, cached_too)
            && self.nodes.get(&parent).is_some_and(|dir| !dir.is_listed())
        {
            self.forget_node(at);
            at = parent;
        }
    }

    /// The directory to list next on the way to node `id`, which got its ID in directory `home`,
    /// and the name to look for in it where that is known.
    fn way_to(&self, id: u64, home: u64) -> Option<(u64, Option<String>)> {
        let (mut at, mut home) = (id, home);
        for _ in 0..WAY {
            let (dir, name) = match self.absent.get(&at) {
                Some((dir, name)) => (*dir, Some(name.clone())),
                None if home != 0 => (home, None),
                None => return None,
            };
            home = 0;
            if let Some(node) = self.nodes.get(&dir) {
                let is_unread = node.is_dir() && !node.is_listed();
                return is_unread.then_some((dir, name));
            }
            at = dir;
        }
        None
    }
}

impl Volume {
    /// Has the volume forget what nobody asked for lately where `more` nodes would be too many.
    pub(super) fn make_room(&self, state: &mut State, more: usize) {
        if state.nodes.len() + more <= state.forget_at {
            return;
        }
        let most = self.kept_nodes;
        state.forget((most - most / 5).saturating_sub(more));
        // Where little could go, it is not tried again at every listing.
        state.forget_at = most.max(state.nodes.len() + more + most / 5);
    }

    /// The node a handle names, found again where this server does not have it in memory:
    /// `BADHANDLE` where the handle is not one of this server's shape, `STALE` where it is another
    /// session's or its node is gone.
    pub async fn resolve(&self, handle: &[u8]) -> Answer<u64> {
        let (id, home) = self.read_handle(handle)?;
        for _ in 0..WAY {
            let (dir, name) = {
                let mut state = self.state.lock();
                if let Some(node) = state.nodes.get(&id) {
                    let dir = if node.is_dir() { id } else { node.parent };
                    // It is not forgotten before the call has it.
                    if let Some(list) = state.list_of(dir) {
                        list.asked = Some(Instant::now());
                    }
                    return Ok(id);
                }
                state.way_to(id, home).ok_or(Status::Stale)?
            };
            match name {
                Some(name) => {
                    self.know(dir, &name).await?.ok_or(Status::Stale)?;
                }
                None => {
                    let listed = self.list(dir, Want::All).await;
                    // One with more entries than a volume takes tells no name: the client looks its
                    // path up again.
                    if self.is_too_large(dir) {
                        return Err(Status::Stale);
                    }
                    listed?;
                }
            }
        }
        Err(Status::Stale)
    }

    fn is_too_large(&self, dir: u64) -> bool {
        let mut state = self.state.lock();
        state.list_of(dir).is_some_and(|list| list.is_too_large)
    }

    /// The ID in a handle, and the directory in which the node got it.
    pub(super) fn read_handle(&self, handle: &[u8]) -> Answer<(u64, u64)> {
        let handle = <[u8; HANDLE_BYTES]>::try_from(handle).map_err(|_| Status::BadHandle)?;
        let number = |at: usize| {
            let mut bytes = [0u8; 8];
            bytes.copy_from_slice(&handle[at..at + 8]);
            u64::from_be_bytes(bytes)
        };
        if number(0) != self.cookie {
            return Err(Status::Stale);
        }
        Ok((number(8), number(16)))
    }
}

#[cfg(test)]
#[path = "forget.test.rs"]
mod tests;
