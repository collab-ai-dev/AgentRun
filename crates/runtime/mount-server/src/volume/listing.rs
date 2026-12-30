//! Which directories of a volume are listed, and when. Nothing is listed before a client asks for
//! it, so a mount costs the same whatever the store holds.
//!
//! - **The first use of a directory** asks for the keys below it. Where one page has them all,
//!   the directory and everything below it are known by that request. Else its own entries are
//!   listed alone, and each directory in it at its own first use.
//! - **A directory with very many entries** is not waited for by a client that looks a name up:
//!   that name is asked for by itself. A client that lists the directory, or looks up name after
//!   name, has it listed whole.
//! - **A client that goes from directory to directory** has the ones beside them listed ahead of
//!   it, page by page, as far as it went so far. So a walk through many small directories costs
//!   little more requests than a listing of them all.
//! - **What was listed** is listed again while clients ask for it ([`super::refresh`]). One that
//!   nobody asked for in a while is listed again before a client is answered from it, unless the
//!   store is slow or away.
//!
//! A listing is a task of its own, as a fetch is: every call that needs it waits for the same one.

use std::time::{Duration, Instant};

use tokio::sync::watch;

use super::fetch::Lack;
use super::refresh::Listed;
use super::state::{State, is_servable};
use super::{Answer, ROOT, Status, Time, Volume};
use crate::error::{InvalidSnafu, Result};
use crate::store::{Page, Store, StoredObject};

/// The keys of one page of a listing.
pub(super) const PAGE_KEYS: u32 = 1_000;

/// The pages of a directory's entries that a client which looks up a name waits for.
pub(super) const NAMES_PAGES: usize = 8;

/// The names of a wide directory that are asked for by themselves before it is listed.
const PROBES: u32 = 16;

/// How long a listing holds without another one, for a directory that nobody asked for.
const HOLDS: Duration = Duration::from_secs(60);

/// How long a call waits for the listing that is to replace such a one, and how long the store is
/// not asked for another after it failed or was late.
const LATE: Duration = Duration::from_secs(2);
const AWAY: Duration = Duration::from_secs(10);

/// How long a call waits for a first listing before the guest is told to ask again.
const WAIT: Duration = Duration::from_secs(20);

/// The small directories of one directory that are listed for clients before the ones beside them
/// are listed ahead, and the pages that each of them stands for.
const WALKED: u32 = 4;
const AHEAD_PAGES: u32 = 4;

/// The largest directory that is listed ahead: another one has a listing of its own.
const AHEAD_KEYS: usize = 8_000;

/// How often a call starts over where directories are renamed meanwhile.
pub(super) const TRIES: usize = 4;

/// What a volume knows of the entries of a directory.
#[derive(Debug)]
pub(super) struct Listing {
    /// When the store was asked for all of them, and in which turn; none where some may lack.
    pub(super) at: Option<Instant>,
    pub(super) turn: u64,
    /// When a client asked for the directory, or something in it, last.
    pub(super) asked: Option<Instant>,
    /// A look-up does not wait for all of them, and how many asked for a name by itself.
    pub(super) is_wide: bool,
    pub(super) probes: u32,
    /// They are more than a volume takes.
    pub(super) is_too_large: bool,
    /// A client waits for all of them.
    wants_all: bool,
    /// The small directories in it that were listed for clients, and how far the others are listed
    /// ahead.
    walked: u32,
    ahead: Ahead,
    /// A client has its handle.
    pub(super) handed: bool,
    /// The nodes below it, and the directories of them, itself counted, that are not listed.
    pub(super) below: i32,
    pub(super) unlisted: i32,
}

impl Default for Listing {
    fn default() -> Self {
        Listing {
            at: None,
            turn: 0,
            asked: None,
            is_wide: false,
            probes: 0,
            is_too_large: false,
            wants_all: false,
            walked: 0,
            ahead: Ahead::default(),
            handed: false,
            below: 0,
            unlisted: 1,
        }
    }
}

/// How far everything below a directory is listed ahead of its clients.
#[derive(Debug, Default)]
struct Ahead {
    began: Option<Instant>,
    /// The page to go on with.
    token: Option<String>,
    pages: u32,
    is_running: bool,
    is_done: bool,
}

/// How a listing ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ended {
    Listed,
    /// The directory has more entries than a look-up waits for.
    Wide,
}

/// A listing on its way, and how it ended.
pub(super) type Coming = watch::Receiver<Option<Result<Ended, Lack>>>;

/// What a call needs of a directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Want {
    /// One name of it.
    Name,
    /// Every entry.
    All,
}

/// A request for a listing under way. What changes here from its begin on is newer than what the
/// store answers.
pub(super) struct Running<'a> {
    volume: &'a Volume,
    pub(super) turn: u64,
    pub(super) began: Instant,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        let mut state = self.volume.state.lock();
        state.running.remove(&self.turn);
        if state.running.is_empty() {
            state.touched.clear();
        }
    }
}

/// A listing that calls wait for. The volume forgets it once this goes.
struct Lister {
    volume: Volume,
    dir: u64,
    end: watch::Sender<Option<Result<Ended, Lack>>>,
}

impl Drop for Lister {
    fn drop(&mut self) {
        let own = self.end.subscribe();
        let mut state = self.volume.state.lock();
        let coming = state.listings.get(&self.dir);
        if coming.is_some_and(|coming| coming.same_channel(&own)) {
            state.listings.remove(&self.dir);
        }
    }
}

impl Lister {
    async fn run(self) {
        let done = self.volume.list_now(self.dir).await;
        {
            let mut state = self.volume.state.lock();
            state.listings.remove(&self.dir);
            state.away = done.is_err().then(|| Instant::now() + AWAY);
        }
        self.end.send_replace(Some(done));
    }
}

/// A run of [`Volume::list_ahead`]. The directory may be listed ahead again once this goes.
struct Going {
    volume: Volume,
    dir: u64,
}

impl Drop for Going {
    fn drop(&mut self) {
        let mut state = self.volume.state.lock();
        if let Some(list) = state.list_of(self.dir) {
            list.ahead.is_running = false;
        }
    }
}

/// The keys of one directory, while the pages that have them come.
struct Group {
    name: String,
    objects: Vec<StoredObject>,
    /// The page they begin on, and when it was asked for.
    from: Option<String>,
    began: Instant,
    /// It is too large to be listed ahead.
    is_left: bool,
}

impl State {
    /// Whether `page` has a key to be served that stays in the store: one of a file that was
    /// moved or removed is there until the write-back deletes it.
    pub(super) fn keeps_one_of(&self, page: &Page) -> bool {
        let stays = |object: &StoredObject| {
            is_servable(&object.key) && !self.deletes.contains_key(&object.key)
        };
        page.objects.iter().any(stays)
    }

    pub(super) fn list_of(&mut self, dir: u64) -> Option<&mut Listing> {
        self.nodes.get_mut(&dir)?.list.as_deref_mut()
    }

    /// The listing that shows directory `dir` again with one request: the largest directory that
    /// it is in of which one page has everything.
    fn widened(&self, dir: u64) -> Option<u64> {
        let fits = |id: u64| {
            let list = self.nodes.get(&id).and_then(|node| node.list.as_ref());
            list.is_some_and(|list| list.unlisted == 0 && list.below < PAGE_KEYS as i32 * 9 / 10)
        };
        let mut at = Some(dir).filter(|dir| fits(*dir))?;
        while at != ROOT {
            match self.nodes.get(&at).map(|node| node.parent) {
                Some(parent) if fits(parent) => at = parent,
                _ => break,
            }
        }
        Some(at)
    }
}

impl Volume {
    /// Begins a request for a listing.
    pub(super) fn begin(&self) -> Running<'_> {
        let mut state = self.state.lock();
        state.turn += 1;
        let turn = state.turn;
        state.running.insert(turn);
        Running {
            volume: self,
            turn,
            began: Instant::now(),
        }
    }

    /// Whether what a listing of `at` says still holds without another one.
    pub(super) fn holds(&self, at: Instant, away: Option<Instant>) -> bool {
        self.exclusive || at.elapsed() < HOLDS || away.is_some_and(|until| Instant::now() < until)
    }

    /// Has this server know the entries of directory `dir`; `false` where it does not know them
    /// all, and names of it are to be asked for by themselves.
    pub(super) async fn list(&self, dir: u64, want: Want) -> Answer<bool> {
        for _ in 0..TRIES {
            let (mut coming, is_known) = {
                let mut state = self.state.lock();
                let away = state.away;
                let coming = state.listings.get(&dir).cloned();
                if !state.nodes.contains_key(&dir) {
                    return Err(Status::Stale);
                }
                let list = state.list_of(dir).ok_or(Status::NotDir)?;
                list.asked = Some(Instant::now());
                match (list.at, want) {
                    (Some(at), _) if self.holds(at, away) => return Ok(true),
                    (Some(_), _) => {}
                    (None, Want::Name) if list.is_wide => return Ok(false),
                    (None, Want::Name) => {}
                    (None, Want::All) if list.is_too_large => return Err(Status::Io),
                    (None, Want::All) => list.wants_all = true,
                }
                let is_known = list.at.is_some();
                let coming = coming.unwrap_or_else(|| self.start_listing(&mut state, dir));
                (coming, is_known)
            };
            let wait = if is_known { LATE } else { WAIT };
            let ended = coming.wait_for(Option::is_some);
            let ended = tokio::time::timeout(wait, ended).await;
            let ended = ended.map(|end| end.ok().and_then(|end| *end));
            if is_known {
                // What was known before serves on where the store does not answer.
                if ended.is_err() {
                    self.state.lock().away = Some(Instant::now() + AWAY);
                }
                return Ok(true);
            }
            match ended {
                Err(_) => return Err(Status::Jukebox),
                Ok(Some(Err(lack))) => return Err(lack.status),
                Ok(Some(Ok(Ended::Wide))) if want == Want::Name => return Ok(false),
                Ok(_) => {}
            }
        }
        Err(Status::Jukebox)
    }

    fn start_listing(&self, state: &mut State, dir: u64) -> Coming {
        let (end, coming) = watch::channel(None);
        state.listings.insert(dir, coming.clone());
        let lister = Lister {
            volume: self.clone(),
            dir,
            end,
        };
        tokio::spawn(lister.run());
        coming
    }

    async fn list_now(&self, dir: u64) -> Result<Ended, Lack> {
        let listed = self.list_dir(dir).await;
        listed.map_err(|error| {
            tracing::warn!(session = %self.session, error = %error.chain(), "a directory of the store was not listed");
            Lack::of(&error)
        })
    }

    async fn list_dir(&self, dir: u64) -> Result<Ended> {
        let store = self.store();
        for _ in 0..TRIES {
            let running = self.begin();
            // Everything below it is asked for, unless it is known to be more than a page.
            let (at, path) = {
                let state = self.state.lock();
                let Some(node) = state.nodes.get(&dir) else {
                    return Ok(Ended::Listed);
                };
                let is_new = !node.is_listed() && !node.list.as_ref().is_some_and(|l| l.is_wide);
                let at = is_new.then_some(dir).or_else(|| state.widened(dir));
                (at, at.and_then(|at| state.key_of(at)))
            };
            if let (Some(at), Some(path)) = (at, path) {
                let page = store.page(&path, false, None).await?;
                if page.next.is_none() {
                    let listed = Listed::new(at, path, true, &running, page);
                    if self.merge(listed).await?.is_none() {
                        continue;
                    }
                    self.walked(at);
                    return Ok(Ended::Listed);
                }
            }
            let Some(path) = self.state.lock().key_of(dir) else {
                return Ok(Ended::Listed);
            };
            let Some(page) = self.entries(&store, dir, &path).await? else {
                return Ok(Ended::Wide);
            };
            let listed = Listed::new(dir, path, false, &running, page);
            if self.merge(listed).await?.is_some() {
                return Ok(Ended::Listed);
            }
        }
        Ok(Ended::Listed)
    }

    /// The entries of `dir`, which has the key `path`; `None` where they are many and no call
    /// waits for all of them.
    pub(super) async fn entries(
        &self,
        store: &Store,
        dir: u64,
        path: &str,
    ) -> Result<Option<Page>> {
        let mut all = store.page(path, true, None).await?;
        let mut pages = 1;
        while let Some(token) = all.next.take() {
            {
                let mut state = self.state.lock();
                let Some(list) = state.list_of(dir) else {
                    return Ok(None);
                };
                let is_too_large = all.objects.len() + all.directories.len() > self.sizes.nodes;
                if is_too_large
                    || (pages >= self.sizes.names && !list.wants_all && list.at.is_none())
                {
                    list.is_wide = true;
                    list.is_too_large = is_too_large;
                }
                if is_too_large {
                    return self.too_large();
                }
                if list.is_wide && !list.wants_all && list.at.is_none() {
                    return Ok(None);
                }
            }
            let page = store.page(path, true, Some(&token)).await?;
            all.objects.extend(page.objects);
            all.directories.extend(page.directories);
            all.next = page.next;
            pages += 1;
        }
        Ok(Some(all))
    }

    /// Everything below the key `path`.
    pub(super) async fn everything(&self, store: &Store, path: &str) -> Result<Page> {
        let mut all = store.page(path, false, None).await?;
        while let Some(token) = all.next.take() {
            if all.objects.len() > self.sizes.nodes {
                return self.too_large();
            }
            let page = store.page(path, false, Some(&token)).await?;
            all.objects.extend(page.objects);
            all.next = page.next;
        }
        Ok(all)
    }

    fn too_large<T>(&self) -> Result<T> {
        InvalidSnafu {
            what: "a directory of a live mount",
            reason: format!("it holds more than {} entries", self.sizes.nodes),
        }
        .fail()
    }

    /// Has this server know everything below directory `dir`.
    pub(super) async fn list_below(&self, dir: u64) -> Answer<()> {
        for _ in 0..TRIES {
            let running = self.begin();
            let path = {
                let state = self.state.lock();
                let node = state.nodes.get(&dir).ok_or(Status::Stale)?;
                let list = node.list.as_ref().ok_or(Status::NotDir)?;
                let is_known = |at: Instant| list.unlisted == 0 && self.holds(at, state.away);
                if list.at.is_some_and(is_known) {
                    return Ok(());
                }
                state.key_of(dir).ok_or(Status::Stale)?
            };
            let listed = async {
                let page = self.everything(&self.store(), &path).await?;
                let listed = Listed::new(dir, path, true, &running, page);
                self.merge(listed).await
            };
            listed.await.map_err(|error| {
                tracing::warn!(session = %self.session, error = %error.chain(), "what is below a directory was not listed");
                match error.is_transient() {
                    true => Status::Jukebox,
                    // A program that moves something does it by a copy then.
                    false => Status::XDev,
                }
            })?;
        }
        Err(Status::Jukebox)
    }

    /// The node `name` in directory `dir`, or `None` where there is none.
    pub(super) async fn know(&self, dir: u64, name: &str) -> Answer<Option<u64>> {
        for _ in 0..TRIES {
            {
                let mut state = self.state.lock();
                let away = state.away;
                let node = state.nodes.get_mut(&dir).ok_or(Status::Stale)?;
                let child = node.children.get(name).copied();
                let list = node.list.as_mut().ok_or(Status::NotDir)?;
                list.asked = Some(Instant::now());
                match list.at {
                    Some(at) if self.holds(at, away) => return Ok(child),
                    None if child.is_some() => return Ok(child),
                    _ => {}
                }
            }
            if self.list(dir, Want::Name).await? {
                let state = self.state.lock();
                let node = state.nodes.get(&dir).ok_or(Status::Stale)?;
                if node.is_listed() {
                    return Ok(node.children.get(name).copied());
                }
            } else if let Some(found) = self.probe(dir, name).await? {
                return Ok(found);
            }
        }
        Err(Status::Jukebox)
    }

    /// Asks the store for `name` of directory `dir` alone; `None` where that changed meanwhile.
    pub(super) async fn probe(&self, dir: u64, name: &str) -> Answer<Option<Option<u64>>> {
        let key_in = |state: &State| state.key_of(dir).map(|key| format!("{key}{name}"));
        let store = self.store();
        let running = self.begin();
        let key = {
            let mut state = self.state.lock();
            let list = state.list_of(dir).ok_or(Status::Stale)?;
            list.probes += 1;
            if list.probes >= PROBES && !list.is_too_large && !list.wants_all {
                list.wants_all = true;
                if !state.listings.contains_key(&dir) {
                    self.start_listing(&mut state, dir);
                }
            }
            key_in(&state).ok_or(Status::Stale)?
        };
        let below = format!("{key}/");
        if !is_servable(&key) || !store.takes(&below) {
            return Ok(Some(None));
        }
        let (file, page) = tokio::join!(store.head(&key), self.first_that_stays(&store, &below));
        let found = file.and_then(|file| Ok((file, page?)));
        let (file, (page, is_whole)) = found.map_err(|error| {
            tracing::warn!(session = %self.session, error = %error.chain(), "a look for a name in the store failed");
            Lack::of(&error).status
        })?;
        let id = {
            let mut state = self.state.lock();
            if key_in(&state).as_ref() != Some(&key) {
                return Ok(None);
            }
            let children = state.nodes.get(&dir).map(|dir| &dir.children);
            if let Some(id) = children.and_then(|children| children.get(name)) {
                return Ok(Some(Some(*id)));
            }
            if state.is_newer(&key, running.turn) || state.is_touched_below(&below, running.turn) {
                return Ok(None);
            }
            let file = file.filter(|_| !state.deletes.contains_key(&key));
            let is_dir = state.keeps_one_of(&page);
            let id = if let Some((object, metadata)) = file {
                state.add_listed(&object);
                let id = state.find(&key).ok_or(Status::Stale)?;
                let modified = object.modified.map(Time::of);
                state.learn(id, &metadata, modified);
                id
            } else if is_dir {
                let now = state.now();
                state.insert_dir(dir, name, now)
            } else {
                return Ok(Some(None));
            };
            // A client that has the directory's entries lacks this one.
            if state.nodes.get(&dir).is_some_and(super::Node::is_listed) {
                let now = state.now();
                state.touch_dir(dir, now);
            }
            // Another listing under way may have begun before it was there.
            let turn = state.turn;
            state.touched.insert(key, turn);
            self.save(&mut state)?;
            state.nodes.get(&id).map(|node| (id, node.is_dir()))
        };
        if let Some((id, true)) = id
            && is_whole
        {
            let merged = self.merge(Listed::new(id, below, true, &running, page));
            merged.await.map_err(|error| Lack::of(&error).status)?;
        }
        Ok(Some(id.map(|(id, _)| id)))
    }

    /// The first page of what is below the key `below` that has a key which stays, or the last
    /// one where every key waits to be deleted; and whether that is all there is.
    pub(super) async fn first_that_stays(
        &self,
        store: &Store,
        below: &str,
    ) -> Result<(Page, bool)> {
        let mut page = store.page(below, false, None).await?;
        let is_whole = page.next.is_none();
        while let Some(token) = page.next.take()
            && !self.state.lock().keeps_one_of(&page)
        {
            page = store.page(below, false, Some(&token)).await?;
        }
        Ok((page, is_whole))
    }

    /// Has this server know whether directory `dir` is empty once an entry of it goes.
    pub(super) async fn know_last(&self, dir: u64) -> Answer<()> {
        let is_known = {
            let state = self.state.lock();
            let node = state.nodes.get(&dir).ok_or(Status::Stale)?;
            node.is_listed() || node.children.len() > 1
        };
        if !is_known {
            self.list(dir, Want::Name).await?;
        }
        Ok(())
    }

    // ---- ahead of a client

    /// Records that the small directory `dir` was listed for a client: one that goes from directory
    /// to directory has the ones beside them listed ahead of it.
    fn walked(&self, dir: u64) {
        let mut state = self.state.lock();
        let Some(parent) = state.nodes.get(&dir).map(|node| node.parent) else {
            return;
        };
        let holds = |at: Instant| self.holds(at, None);
        let Some(list) = state.list_of(parent).filter(|_| dir != ROOT) else {
            return;
        };
        if list.ahead.began.is_some_and(|at| !holds(at)) && !list.ahead.is_running {
            list.ahead = Ahead::default();
            list.walked = 0;
        }
        list.walked += 1;
        let ahead = &mut list.ahead;
        let is_due = list.walked >= WALKED && ahead.pages < list.walked * AHEAD_PAGES;
        if !is_due || list.at.is_none() || ahead.is_running || ahead.is_done {
            return;
        }
        ahead.is_running = true;
        ahead.began.get_or_insert_with(Instant::now);
        let going = Going {
            volume: self.clone(),
            dir: parent,
        };
        tokio::spawn(going.run());
    }

    /// Takes in the keys of one directory in `dir`, unless a client had it listed since.
    async fn listed_ahead(&self, dir: u64, turn: u64, group: Option<Group>) -> Result<()> {
        let Some(group) = group.filter(|group| !group.is_left) else {
            return Ok(());
        };
        let listed = {
            let state = self.state.lock();
            let id = state.nodes.get(&dir);
            let id = id.and_then(|dir| dir.children.get(&group.name)).copied();
            let list = id.and_then(|id| state.nodes.get(&id)?.list.as_ref());
            let is_known = list.is_none_or(|list| list.at.is_some_and(|at| at >= group.began));
            let path = id.and_then(|id| state.key_of(id));
            path.filter(|_| !is_known).zip(id)
        };
        if let Some((path, id)) = listed {
            let page = Page {
                objects: group.objects,
                ..Page::default()
            };
            let listed = Listed::whole(id, path, turn, group.began, page);
            self.merge(listed).await?;
        }
        Ok(())
    }

    /// Lists everything below `dir`, page by page, as far as the clients went.
    async fn list_ahead(&self, dir: u64) -> Result<()> {
        let running = self.begin();
        let store = self.store();
        let (path, mut token) = {
            let mut state = self.state.lock();
            let path = state.key_of(dir);
            let token = state.list_of(dir).and_then(|list| list.ahead.token.clone());
            (path, token)
        };
        let Some(path) = path else { return Ok(()) };
        let mut group: Option<Group> = None;
        loop {
            {
                let mut state = self.state.lock();
                let is_there = state.key_of(dir).as_ref() == Some(&path);
                let Some(list) = state.list_of(dir).filter(|_| is_there) else {
                    return Ok(());
                };
                if list.ahead.pages >= list.walked * AHEAD_PAGES {
                    return Ok(());
                }
                list.ahead.pages += 1;
            }
            let began = Instant::now();
            let page = store.page(&path, false, token.as_deref()).await?;
            for object in page.objects {
                let below = object.key.get(path.len()..).unwrap_or_default();
                let name = below.split_once('/').map(|(name, _)| name);
                if group.as_ref().map(|group| group.name.as_str()) != name {
                    self.listed_ahead(dir, running.turn, group.take()).await?;
                    group = name.map(|name| Group {
                        name: name.to_owned(),
                        objects: Vec::new(),
                        from: token.clone(),
                        began,
                        is_left: false,
                    });
                }
                if let Some(group) = group.as_mut().filter(|group| !group.is_left) {
                    group.objects.push(object);
                    if group.objects.len() > AHEAD_KEYS {
                        group.objects = Vec::new();
                        group.is_left = true;
                    }
                }
            }
            if page.next.is_none() {
                self.listed_ahead(dir, running.turn, group.take()).await?;
            }
            token = page.next;
            let mut state = self.state.lock();
            let Some(list) = state.list_of(dir) else {
                return Ok(());
            };
            // One of which the rest did not come yet is asked for again from where it begins.
            let begun = group.as_ref().filter(|group| !group.is_left);
            list.ahead.token = begun.map_or_else(|| token.clone(), |group| group.from.clone());
            if token.is_none() {
                list.ahead.is_done = true;
                return Ok(());
            }
        }
    }
}

impl Going {
    async fn run(self) {
        if let Err(error) = self.volume.list_ahead(self.dir).await {
            tracing::warn!(session = %self.volume.session, error = %error.chain(), "directories were not listed ahead");
        }
    }
}

#[cfg(test)]
#[path = "listing.test.rs"]
pub(super) mod tests;
