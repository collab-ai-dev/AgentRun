//! What a listing of the store says of a volume's namespace, and the refresh: the directories that
//! clients ask for are listed again for what other writers changed.
//!
//! A listing is as old as its request. What changed here since, and what a later request answered,
//! is left as it is.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use ahash::{AHashMap, AHashSet};
use futures_util::{StreamExt, TryStreamExt, stream};

use super::listing::{PAGE_KEYS, Running, TRIES};
use super::state::{Said, State, is_servable, split_key};
use super::{ROOT, Time, Volume};
use crate::error::{InvalidSnafu, MountServerError, Result};
use crate::store::{Page, StoredObject};

/// The listings of a refresh in flight.
const AT_ONCE: usize = 4;

/// A directory that was listed less than this ago is not listed again yet.
const FRESH: Duration = Duration::from_secs(15);

/// What the store answered of a directory.
pub(super) struct Listed {
    dir: u64,
    /// Its key when the store was asked.
    path: String,
    /// The answer has everything below the directory, and not its own entries alone.
    is_whole: bool,
    turn: u64,
    began: Instant,
    page: Page,
}

impl Listed {
    pub(super) fn new(
        dir: u64,
        path: String,
        is_whole: bool,
        running: &Running<'_>,
        page: Page,
    ) -> Listed {
        Listed {
            dir,
            path,
            is_whole,
            turn: running.turn,
            began: running.began,
            page,
        }
    }

    /// The same answer as one that has everything below the directory, or its own entries alone.
    pub(super) fn of(self, is_whole: bool) -> Listed {
        Listed { is_whole, ..self }
    }

    /// Everything below `dir`, of a request that began at `began`.
    pub(super) fn whole(dir: u64, path: String, turn: u64, began: Instant, page: Page) -> Listed {
        Listed {
            dir,
            path,
            is_whole: true,
            turn,
            began,
            page,
        }
    }
}

/// What a listing changed.
#[derive(Debug, Default)]
struct Merged {
    changed: u64,
    /// Keys that are no paths.
    hidden: u64,
}

/// What was looked up below the directories of which a listing gives the name alone, by their
/// keys: the turn of each look, and the page that ended it.
type Looks = AHashMap<String, (u64, Page)>;

impl Volume {
    /// Lists again the directories that clients asked for since they were listed, or `all` that
    /// are, and takes in what other writers changed: a key that appeared, a file of another version
    /// (its cached bytes dropped), a key that went. Nothing this server owes the store is touched,
    /// nor a file a call works on. Each directory whose entries changed gets a new time, by which
    /// a client that cached a listing or a name's absence sees it. Answers how many nodes changed.
    ///
    /// The write-back goes on meanwhile. What it settles after the listing began is left as it
    /// is: a file stored since would look removed.
    pub async fn refresh(&self, all: bool) -> Result<u64> {
        let _one = self.refreshing.lock().await;
        let plan = {
            let mut state = self.state.lock();
            let due = state.due(all);
            state.plan(&due)
        };
        let listings = plan
            .into_iter()
            .map(|(dir, is_whole)| self.list_again(dir, is_whole));
        let mut listings = stream::iter(listings.collect::<Vec<_>>()).buffer_unordered(AT_ONCE);
        let mut changed = 0;
        let mut failed = None;
        while let Some(listed) = listings.next().await {
            match listed {
                Ok(count) => changed += count,
                Err(error) => failed = Some(error),
            }
        }
        failed.map_or(Ok(changed), Err)
    }

    async fn list_again(&self, dir: u64, is_whole: bool) -> Result<u64> {
        let running = self.begin();
        let Some(path) = self.state.lock().key_of(dir) else {
            return Ok(0);
        };
        let store = self.store();
        let page = if is_whole {
            self.everything(&store, &path).await?
        } else {
            match self.entries(&store, dir, &path).await? {
                Some(page) => page,
                None => return Ok(0),
            }
        };
        let listed = Listed::new(dir, path, is_whole, &running, page);
        Ok(self.merge(listed).await?.unwrap_or(0))
    }

    /// Takes in what the store answered, and answers how many nodes that changed; `None` where the
    /// directory left its name since.
    ///
    /// A listing that names a directory may do so for keys alone that wait to be deleted. Whether
    /// something else is in it is looked up first: from the moment that a directory is listed, a
    /// name that it lacks is no entry of it.
    pub(super) async fn merge(&self, listed: Listed) -> Result<Option<u64>> {
        let store = self.store();
        let mut looks = Looks::default();
        // What changes since a look began is known until the merge.
        let mut running = Vec::new();
        loop {
            let unsure = {
                let mut state = self.state.lock();
                let unsure = state.unsure(&listed, &looks);
                if unsure.is_empty() || running.len() == TRIES {
                    return self.merge_now(&mut state, &listed, &looks);
                }
                unsure
            };
            let now = self.begin();
            let found = unsure.into_iter().map(|key| async {
                let (page, _) = self.first_that_stays(&store, &key).await?;
                Ok::<_, MountServerError>((key, (now.turn, page)))
            });
            let found = stream::iter(found.collect::<Vec<_>>()).buffer_unordered(AT_ONCE);
            looks.extend(found.try_collect::<Vec<_>>().await?);
            running.push(now);
        }
    }

    fn merge_now(&self, state: &mut State, listed: &Listed, looks: &Looks) -> Result<Option<u64>> {
        let count = listed.page.objects.len() + listed.page.directories.len();
        let known = state.list_of(listed.dir).map_or(0, |list| list.below);
        let more = count.saturating_sub(usize::try_from(known).unwrap_or(0));
        self.make_room(state, more);
        let in_use = state.nodes.len();
        let fits = in_use + more <= 2 * self.sizes.nodes;
        let merged = fits.then(|| state.merge(listed, looks)).flatten();
        // What was forgotten to make room is written down also where nothing is taken in.
        let _ = self.save(state);
        if !fits {
            return InvalidSnafu {
                what: "a live mount's volume",
                reason: format!("it has {in_use} nodes in use"),
            }
            .fail();
        }
        let Some(merged) = merged else {
            return Ok(None);
        };
        if merged.hidden > 0 {
            tracing::warn!(session = %self.session, hidden = merged.hidden, "the store holds keys that are no paths: they are not served");
        }
        Ok(Some(merged.changed))
    }
}

impl State {
    // ---- which listings show the volume again

    /// The directories that are to be listed again. A file that is known without its directory's
    /// listing is looked at again at its next use, and a client forgets which names it did not
    /// find beside it.
    fn due(&mut self, all: bool) -> BTreeSet<u64> {
        let mut due = BTreeSet::new();
        let mut alone = Vec::new();
        for (id, node) in &self.nodes {
            let Some(list) = &node.list else { continue };
            let is_asked = |at: Instant| {
                all || (list.asked.is_some_and(|asked| asked > at) && at.elapsed() >= FRESH)
            };
            match list.at {
                Some(at) if is_asked(at) => {
                    due.insert(*id);
                }
                None if all || list.asked.is_some() => alone.push(*id),
                _ => {}
            }
        }
        let now = self.now();
        for dir in alone {
            let Some(node) = self.nodes.get_mut(&dir) else {
                continue;
            };
            if let Some(list) = &mut node.list {
                list.asked = None;
            }
            node.restate(now);
            for id in node.children.values().copied().collect::<Vec<_>>() {
                let file = self.nodes.get_mut(&id).filter(|node| !node.is_dir());
                if let Some(file) = file.filter(|file| file.stored && file.owed == 0) {
                    file.is_old();
                }
            }
        }
        due
    }

    /// The listings with the fewest requests that show each directory of `due`, and of each whether
    /// it is one of everything below the directory.
    fn plan(&self, due: &BTreeSet<u64>) -> Vec<(u64, bool)> {
        let mut ways: BTreeMap<u64, BTreeSet<u64>> = BTreeMap::new();
        for id in due {
            let mut at = *id;
            while at != ROOT {
                let Some(node) = self.nodes.get(&at) else {
                    break;
                };
                if !ways.entry(node.parent).or_default().insert(at) {
                    break;
                }
                at = node.parent;
            }
        }
        let mut plan = Vec::new();
        if !due.is_empty() {
            self.cheapest(ROOT, due, &ways, &mut plan);
        }
        plan
    }

    /// Adds to `plan` the listings that show what is due at and below directory `id`; answers their
    /// requests.
    fn cheapest(
        &self,
        id: u64,
        due: &BTreeSet<u64>,
        ways: &BTreeMap<u64, BTreeSet<u64>>,
        plan: &mut Vec<(u64, bool)>,
    ) -> u64 {
        let pages = |keys: usize| 1 + keys as u64 / u64::from(PAGE_KEYS);
        let Some(node) = self.nodes.get(&id) else {
            return 0;
        };
        let before = plan.len();
        let mut cost = 0;
        if due.contains(&id) {
            cost += pages(node.children.len());
            plan.push((id, false));
        }
        for child in ways.get(&id).into_iter().flatten() {
            cost += self.cheapest(*child, due, ways, plan);
        }
        let list = node.list.as_ref().filter(|list| list.unlisted == 0);
        let whole = list.map(|list| pages(usize::try_from(list.below).unwrap_or(0)));
        match whole.filter(|whole| *whole <= cost) {
            Some(whole) => {
                plan.truncate(before);
                plan.push((id, true));
                whole
            }
            None => cost,
        }
    }

    // ---- what a listing says

    /// Takes in the marker of the volume's root, which is the first object of any listing of it.
    pub(super) fn take_root(&mut self, listed: &Listed) {
        if let Some(root) = listed
            .page
            .objects
            .first()
            .filter(|root| root.key.is_empty())
        {
            self.take_listed(root);
        }
    }

    /// The deepest directory on the way to `key` that is there.
    fn holder(&self, key: &str) -> u64 {
        let dirs = if key.ends_with('/') {
            key
        } else {
            split_key(key).0
        };
        let mut at = ROOT;
        for segment in dirs.split('/').filter(|segment| !segment.is_empty()) {
            let dir = self.nodes.get(&at);
            let next = dir.and_then(|dir| dir.children.get(segment)).copied();
            match next.filter(|id| self.nodes.get(id).is_some_and(super::Node::is_dir)) {
                Some(next) => at = next,
                None => break,
            }
        }
        at
    }

    /// Whether this server knows more of `key` than a listing of `turn` says: it changed since, or
    /// a later listing told of it.
    pub(super) fn is_newer(&self, key: &str, turn: u64) -> bool {
        if self.touched.get(key).is_some_and(|at| *at >= turn) {
            return true;
        }
        let dir = self.nodes.get(&self.holder(key));
        let list = dir.and_then(|dir| dir.list.as_ref());
        list.is_some_and(|list| list.at.is_some() && list.turn > turn)
    }

    /// Whether something below the key `dir` changed since `turn`.
    pub(super) fn is_touched_below(&self, dir: &str, turn: u64) -> bool {
        let touched = self.touched.range(dir.to_owned()..);
        let mut below = touched.take_while(|(key, _)| key.starts_with(dir));
        below.any(|(_, at)| *at >= turn)
    }

    /// Whether something below the key `dir` is to be deleted from the store: a listing that tells
    /// of the directory alone may tell of that.
    fn is_doomed_below(&self, dir: &str) -> bool {
        let doomed = self.deletes.range(dir.to_owned()..).next();
        doomed.is_some_and(|(key, _)| key.starts_with(dir))
    }

    /// The keys of the directories of which `listed` gives the name alone and `looks` do not say
    /// whether something is in them that this server did not remove.
    fn unsure(&self, listed: &Listed, looks: &Looks) -> Vec<String> {
        let keys = listed.page.directories.iter();
        let keys = keys.filter(|key| {
            let key = key.as_str();
            is_servable(key)
                && !self.is_newer(key, listed.turn)
                && self.find(key).is_none()
                && match looks.get(key) {
                    Some((turn, _)) => self.is_touched_below(key, *turn),
                    None => self.is_doomed_below(key) || self.is_touched_below(key, listed.turn),
                }
        });
        keys.cloned().collect()
    }

    fn merge(&mut self, listed: &Listed, looks: &Looks) -> Option<Merged> {
        if self.key_of(listed.dir).as_ref() != Some(&listed.path) {
            return None;
        }
        let now = self.now();
        let mut merged = Merged::default();
        let mut thinned: BTreeSet<u64> = BTreeSet::new();
        let mut seen: AHashSet<&str> = AHashSet::new();
        for object in &listed.page.objects {
            let key = object.key.as_str();
            if !key.is_empty() && !is_servable(key) {
                merged.hidden += 1;
                continue;
            }
            if self.deletes.contains_key(key) {
                continue;
            }
            seen.insert(key);
            if self.is_newer(key, listed.turn) {
                continue;
            }
            if key.is_empty() || self.find(key).is_some() {
                merged.changed += u64::from(self.take_listed(object));
                continue;
            }
            let dir = self.holder(key);
            if self.add_listed(object) {
                merged.changed += 1;
                thinned.insert(dir);
            } else {
                merged.hidden += 1;
            }
        }
        for key in &listed.page.directories {
            seen.insert(key);
            let (_, name) = split_key(key.trim_end_matches('/'));
            if !is_servable(key) {
                merged.hidden += 1;
            } else if self.is_newer(key, listed.turn)
                || self.find(key).is_some()
                || looks
                    .get(key)
                    .is_some_and(|(_, page)| !self.keeps_one_of(page))
            {
            } else {
                // One of which it is still not told is taken to be there: its own listing, at its
                // first use, takes it out where nothing is in it.
                self.insert_dir(listed.dir, name, now);
                merged.changed += 1;
                thinned.insert(listed.dir);
            }
        }
        for dir in thinned {
            // The first listing of a directory is no change of it.
            if self.nodes.get(&dir).is_some_and(super::Node::is_listed) {
                self.touch_dir(dir, now);
            }
        }
        self.take_out(listed, &seen, &mut merged, now);
        Some(merged)
    }

    /// Takes out what a listing does not tell of any more: the clean files, the markers, then the
    /// directories left with nothing. Every directory that the listing covers is listed by now.
    fn take_out(&mut self, listed: &Listed, seen: &AHashSet<&str>, merged: &mut Merged, now: Time) {
        let mut covered = Vec::new();
        let mut gone = Vec::new();
        let mut unmarked = Vec::new();
        let mut left = vec![(listed.dir, listed.path.clone(), listed.is_whole)];
        while let Some((id, key, is_covered)) = left.pop() {
            let Some(node) = self.nodes.get(&id) else {
                continue;
            };
            for (name, child) in &node.children {
                let is_dir = self.nodes.get(child).is_some_and(super::Node::is_dir);
                let child_key = format!("{key}{name}{}", if is_dir { "/" } else { "" });
                // A directory that the listing of the one it is in does not name has nothing.
                let is_lost = || {
                    !seen.contains(child_key.as_str()) && !self.is_newer(&child_key, listed.turn)
                };
                if is_covered || !is_dir || is_lost() {
                    left.push((*child, child_key, true));
                }
            }
            let is_clean = id != ROOT && node.stored && node.owed == 0 && node.pins == 0;
            if is_clean && !seen.contains(key.as_str()) && !self.is_newer(&key, listed.turn) {
                if node.is_dir() {
                    unmarked.push(id);
                } else {
                    gone.push((id, node.parent));
                }
            }
            if node.is_dir() {
                covered.push(id);
            }
        }
        for (id, parent) in gone {
            self.unlink(id);
            self.touch_dir(parent, now);
            merged.changed += 1;
        }
        for id in unmarked {
            if let Some(dir) = self.nodes.get_mut(&id) {
                dir.stored = false;
                dir.said = Said::Known;
            }
        }
        for id in &covered {
            self.cover(*id, listed, now);
        }
        // The ones inside first.
        for id in covered.into_iter().rev() {
            let mut at = id;
            let is_newer = |state: &State, id: u64| {
                let key = state.key_of(id);
                key.is_none_or(|key| state.is_newer(&key, listed.turn))
            };
            while !is_newer(self, at)
                && let Some(parent) = self.remove_if_gone(at)
            {
                self.touch_dir(parent, now);
                merged.changed += 1;
                at = parent;
            }
        }
    }

    /// Records that `listed` told of every entry of directory `id`.
    fn cover(&mut self, id: u64, listed: &Listed, now: Time) {
        let is_owed = self
            .key_of(id)
            .is_some_and(|key| self.markers.contains_key(&key));
        let times = self.nodes.get(&id).map(|node| {
            let files = node.children.values().filter_map(|id| self.nodes.get(id));
            let files = files.filter(|node| !node.is_dir());
            files.map(|file| file.mtime).max()
        });
        let Some(node) = self.nodes.get_mut(&id) else {
            return;
        };
        let has_marker = node.stored || is_owed;
        let Some(list) = &mut node.list else { return };
        if list.at.is_some() && list.turn > listed.turn {
            return;
        }
        let is_first = list.at.is_none();
        list.is_wide = false;
        list.probes = 0;
        if !has_marker {
            node.said = Said::Known;
        }
        if is_first {
            // A client may know it from before this server forgot it, or from an earlier one.
            node.restate(now);
            if let Some(Some(newest)) = times.filter(|_| !has_marker) {
                node.mtime = newest;
            }
        }
        self.set_listed(id, Some((listed.began, listed.turn)));
        if is_first {
            self.leave_absent(id);
        }
    }

    /// Takes in what a listing says of a key the namespace has; whether another writer changed
    /// it.
    fn take_listed(&mut self, object: &StoredObject) -> bool {
        let Some(id) = self.find(&object.key) else {
            return false;
        };
        let now = self.now();
        let (keeps, has_root) = (self.keeps, self.has_root);
        let marker = object.key.ends_with('/') || object.key.is_empty();
        let is_owed = self.markers.contains_key(&object.key);
        let modified = object.modified.map(Time::of);
        let Some(node) = self.nodes.get_mut(&id) else {
            return false;
        };
        // The store took it again since: what it says of the file may be another thing.
        let seconds = |at: Option<Time>| at.map(|at| at.seconds);
        let is_again =
            keeps && node.stored_at.is_some() && seconds(node.stored_at) != seconds(modified);
        if node.is_dir() || marker {
            // An object under a directory's name, and the marker of a file's, are not served.
            if node.is_dir() && marker && (id != ROOT || has_root) {
                let is_new = keeps && (!node.stored || (id == ROOT && node.stored_at.is_none()));
                node.stored = true;
                if is_owed {
                    return false;
                }
                if is_again || is_new {
                    node.is_old();
                }
                node.stored_at = modified;
            }
            return false;
        }
        if node.owed != 0 || node.pins > 0 {
            return false;
        }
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
            node.lies_in(object);
            if is_again {
                node.is_old();
            }
            return false;
        }
        node.shows(object, now);
        if keeps {
            node.is_old();
        }
        self.drop_blob(id);
        true
    }
}

#[cfg(test)]
#[path = "refresh.test.rs"]
mod tests;
