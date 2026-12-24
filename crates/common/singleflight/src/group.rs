//! The flight group, its leaders and its followers.

use std::fmt;
use std::future::Future;
use std::hash::Hash;
use std::mem;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use ahash::AHashMap;
use parking_lot::{Condvar, Mutex};

/// The questions in flight, one per key.
///
/// A group is cheap to clone: clones share the flights. Leaders and followers own what they
/// need of the group, so either can move into a task of its own.
pub struct FlightGroup<K, V> {
    inner: Arc<Group<K, V>>,
}

struct Group<K, V> {
    flights: Mutex<AHashMap<K, Arc<Shared<V>>>>,
}

/// What a caller of [`FlightGroup::join`] is for its key.
#[must_use = "a leader that is dropped abandons its flight"]
pub enum Flight<K: Hash + Eq, V> {
    /// Nobody was asking: this caller asks, and answers its followers.
    Leader(Leader<K, V>),
    /// A leader is asking: this caller waits for its answer.
    Follower(Follower<V>),
}

/// The caller that asks the question of a flight.
///
/// [`Leader::complete`] answers every follower. A leader dropped without completing abandons the
/// flight: its followers wake with no answer.
#[must_use = "a leader that is dropped abandons its flight"]
pub struct Leader<K: Hash + Eq, V> {
    group: Arc<Group<K, V>>,
    /// The key, until the flight leaves the group.
    key: Option<K>,
    shared: Arc<Shared<V>>,
}

/// A caller that waits for the answer of a flight's leader.
///
/// Wait as a future (its output is the answer, or `None` when the leader abandoned the flight),
/// or on the thread with [`Follower::wait`] or [`Follower::wait_timeout`]. A follower dropped
/// while waiting leaves the flight.
#[must_use = "a follower is waited for"]
pub struct Follower<V> {
    shared: Arc<Shared<V>>,
    /// The waker slot of this follower, while it waits as a future.
    slot: Option<usize>,
    /// Whether this follower has read the outcome and left the flight's count.
    done: bool,
}

/// What a flight's leader and followers share.
struct Shared<V> {
    state: Mutex<State<V>>,
    settled: Condvar,
}

struct State<V> {
    outcome: Outcome<V>,
    /// Followers that have not read the outcome yet and are not dropped.
    followers: usize,
    /// The wakers of followers waiting as futures; a slot is `None` when free.
    wakers: Vec<Option<Waker>>,
    free: Vec<usize>,
}

enum Outcome<V> {
    /// The leader is asking.
    Pending,
    /// The leader's answer, for the followers that have not read it.
    Answered(V),
    /// The leader went without answering, or the last follower took the answer.
    Abandoned,
}

/// A follower of a flight that is in its group, whose lock the caller holds: its leader has not
/// settled it, and reads the count when it does, under the same order of locks (group, then
/// flight).
fn follow<V>(shared: &Arc<Shared<V>>) -> Follower<V> {
    shared.state.lock().followers += 1;
    Follower {
        shared: Arc::clone(shared),
        slot: None,
        done: false,
    }
}

impl<K, V> FlightGroup<K, V>
where
    K: Hash + Eq + Clone,
{
    /// An empty group.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Group {
                flights: Mutex::new(AHashMap::new()),
            }),
        }
    }

    /// Joins the flight of `key`: the caller leads it when nobody is asking, and follows the
    /// leader otherwise.
    pub fn join(&self, key: K) -> Flight<K, V> {
        let mut flights = self.inner.flights.lock();
        match flights.get(&key) {
            Some(shared) => Flight::Follower(follow(shared)),
            None => Flight::Leader(self.lead(&mut flights, key)),
        }
    }

    /// Follows the flight of `key`. Where nobody is asking, the caller gets the leader of a new
    /// flight too, to hand to whoever asks: work that outlives its callers is led by a task of its
    /// own, and all who wait for it, the first one too, are followers.
    pub fn attend(&self, key: K) -> (Follower<V>, Option<Leader<K, V>>) {
        let mut flights = self.inner.flights.lock();
        if let Some(shared) = flights.get(&key) {
            return (follow(shared), None);
        }
        let leader = self.lead(&mut flights, key);
        (follow(&leader.shared), Some(leader))
    }

    /// The leader of a new flight of `key`, which no flight of `flights` has.
    fn lead(&self, flights: &mut AHashMap<K, Arc<Shared<V>>>, key: K) -> Leader<K, V> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                outcome: Outcome::Pending,
                followers: 0,
                wakers: Vec::new(),
                free: Vec::new(),
            }),
            settled: Condvar::new(),
        });
        flights.insert(key.clone(), Arc::clone(&shared));
        Leader {
            group: Arc::clone(&self.inner),
            key: Some(key),
            shared,
        }
    }

    /// The number of keys in flight.
    pub fn in_flight(&self) -> usize {
        self.inner.flights.lock().len()
    }

    /// The followers waiting on the flight of `key`, or `None` when the key is not in flight.
    pub fn followers(&self, key: &K) -> Option<usize> {
        let flights = self.inner.flights.lock();
        flights.get(key).map(|shared| shared.state.lock().followers)
    }
}

impl<K, V> FlightGroup<K, V>
where
    K: Hash + Eq + Clone,
    V: Clone,
{
    /// Asks the question of `key` once for every caller in flight: the leader calls `ask` and
    /// shares its answer; a follower waits for it. When a leader abandons its flight, its
    /// followers join again, and one of them asks.
    ///
    /// When this future is dropped while it leads, its flight is abandoned and its followers
    /// ask again; when it is dropped while it follows, it leaves the flight.
    pub async fn run<F, Fut>(&self, key: K, ask: F) -> V
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = V>,
    {
        let leader = loop {
            match self.join(key.clone()) {
                Flight::Leader(leader) => break leader,
                Flight::Follower(follower) => {
                    if let Some(answer) = follower.await {
                        return answer;
                    }
                }
            }
        };
        let answer = ask().await;
        leader.complete(answer)
    }

    /// [`FlightGroup::run`] on the caller's thread: the leader calls `ask`; a follower blocks
    /// until the answer. A leader whose `ask` panics abandons its flight, and its followers ask
    /// again.
    pub fn run_blocking<F>(&self, key: K, ask: F) -> V
    where
        F: FnOnce() -> V,
    {
        let leader = loop {
            match self.join(key.clone()) {
                Flight::Leader(leader) => break leader,
                Flight::Follower(follower) => {
                    if let Some(answer) = follower.wait() {
                        return answer;
                    }
                }
            }
        };
        let answer = ask();
        leader.complete(answer)
    }
}

impl<K, V> Default for FlightGroup<K, V>
where
    K: Hash + Eq + Clone,
{
    fn default() -> Self {
        Self::new()
    }
}

impl<K, V> Clone for FlightGroup<K, V> {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

impl<K, V> fmt::Debug for FlightGroup<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FlightGroup")
            .field("in_flight", &self.inner.flights.lock().len())
            .finish()
    }
}

impl<K: Hash + Eq, V> Leader<K, V> {
    /// The key this leader asks about.
    pub fn key(&self) -> Option<&K> {
        self.key.as_ref()
    }

    /// The followers waiting for this leader's answer now.
    pub fn followers(&self) -> usize {
        self.shared.state.lock().followers
    }

    /// Answers every follower and takes the flight out of the group, so the next caller asks
    /// again. Returns the answer. The answer is cloned only when a follower waits for it.
    pub fn complete(mut self, answer: V) -> V
    where
        V: Clone,
    {
        self.retire();
        let wakers = {
            let mut state = self.shared.state.lock();
            if state.followers > 0 {
                state.outcome = Outcome::Answered(answer.clone());
            } else {
                // No follower waits and none can join a flight out of the group.
                state.outcome = Outcome::Abandoned;
            }
            take_wakers(&mut state)
        };
        self.shared.settled.notify_all();
        wake(wakers);
        answer
    }

    /// Takes the flight out of the group, once. Later callers of the key lead a new flight.
    fn retire(&mut self) {
        let Some(key) = self.key.take() else {
            return;
        };
        let mut flights = self.group.flights.lock();
        if flights
            .get(&key)
            .is_some_and(|shared| Arc::ptr_eq(shared, &self.shared))
        {
            flights.remove(&key);
        }
    }
}

impl<K: Hash + Eq, V> Drop for Leader<K, V> {
    fn drop(&mut self) {
        if self.key.is_none() {
            // Completed.
            return;
        }
        self.retire();
        let wakers = {
            let mut state = self.shared.state.lock();
            state.outcome = Outcome::Abandoned;
            take_wakers(&mut state)
        };
        self.shared.settled.notify_all();
        wake(wakers);
    }
}

impl<K: Hash + Eq + fmt::Debug, V> fmt::Debug for Leader<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Leader")
            .field("key", &self.key)
            .field("followers", &self.followers())
            .finish()
    }
}

impl<V: Clone> Follower<V> {
    /// Waits on this thread for the leader's answer. `None` when the leader abandoned the
    /// flight.
    pub fn wait(mut self) -> Option<V> {
        let shared = Arc::clone(&self.shared);
        let mut state = shared.state.lock();
        while matches!(state.outcome, Outcome::Pending) {
            shared.settled.wait(&mut state);
        }
        let answer = self.read(&mut state);
        drop(state);
        answer
    }

    /// Waits on this thread for the leader's answer, at most `timeout`. `Ok(None)` when the
    /// leader abandoned the flight; `Err` gives the follower back when the time ran out, still
    /// in the flight.
    pub fn wait_timeout(mut self, timeout: Duration) -> Result<Option<V>, Self> {
        let deadline = Instant::now().checked_add(timeout);
        let shared = Arc::clone(&self.shared);
        let mut state = shared.state.lock();
        while matches!(state.outcome, Outcome::Pending) {
            let Some(deadline) = deadline else {
                shared.settled.wait(&mut state);
                continue;
            };
            if shared.settled.wait_until(&mut state, deadline).timed_out()
                && matches!(state.outcome, Outcome::Pending)
            {
                drop(state);
                return Err(self);
            }
        }
        let answer = self.read(&mut state);
        drop(state);
        Ok(answer)
    }

    /// Whether the flight is settled: answered or abandoned.
    pub fn is_settled(&self) -> bool {
        !matches!(self.shared.state.lock().outcome, Outcome::Pending)
    }

    /// Reads the settled outcome and leaves the flight's count; the last follower to read takes
    /// the answer instead of cloning it.
    fn read(&mut self, state: &mut State<V>) -> Option<V> {
        if self.done {
            return None;
        }
        self.done = true;
        state.followers = state.followers.saturating_sub(1);
        self.free_slot(state);
        if state.followers == 0 {
            match mem::replace(&mut state.outcome, Outcome::Abandoned) {
                Outcome::Answered(answer) => Some(answer),
                Outcome::Pending | Outcome::Abandoned => None,
            }
        } else {
            match &state.outcome {
                Outcome::Answered(answer) => Some(answer.clone()),
                Outcome::Pending | Outcome::Abandoned => None,
            }
        }
    }
}

impl<V> Follower<V> {
    fn free_slot(&mut self, state: &mut State<V>) {
        if let Some(slot) = self.slot.take()
            && let Some(waker) = state.wakers.get_mut(slot)
        {
            *waker = None;
            state.free.push(slot);
        }
    }
}

impl<V: Clone> Future for Follower<V> {
    type Output = Option<V>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        if this.done {
            // Polled after it finished: there is nothing more to read.
            return Poll::Ready(None);
        }
        let shared = Arc::clone(&this.shared);
        let mut state = shared.state.lock();
        if !matches!(state.outcome, Outcome::Pending) {
            return Poll::Ready(this.read(&mut state));
        }
        match this.slot {
            Some(slot) => {
                if let Some(entry) = state.wakers.get_mut(slot) {
                    match entry {
                        Some(waker) if waker.will_wake(cx.waker()) => {}
                        _ => *entry = Some(cx.waker().clone()),
                    }
                }
            }
            None => {
                let waker = Some(cx.waker().clone());
                let slot = match state.free.pop() {
                    Some(slot) => {
                        if let Some(entry) = state.wakers.get_mut(slot) {
                            *entry = waker;
                        }
                        slot
                    }
                    None => {
                        state.wakers.push(waker);
                        state.wakers.len() - 1
                    }
                };
                this.slot = Some(slot);
            }
        }
        Poll::Pending
    }
}

impl<V> Drop for Follower<V> {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        let shared = Arc::clone(&self.shared);
        let mut state = shared.state.lock();
        state.followers = state.followers.saturating_sub(1);
        self.free_slot(&mut state);
        if state.followers == 0 && matches!(state.outcome, Outcome::Answered(_)) {
            // Nobody else reads the answer: let it go now rather than with the last handle.
            state.outcome = Outcome::Abandoned;
        }
    }
}

impl<V> fmt::Debug for Follower<V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let settled = !matches!(self.shared.state.lock().outcome, Outcome::Pending);
        f.debug_struct("Follower")
            .field("settled", &settled)
            .field("done", &self.done)
            .finish()
    }
}

impl<K: Hash + Eq + fmt::Debug, V> fmt::Debug for Flight<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Flight::Leader(leader) => f.debug_tuple("Leader").field(leader).finish(),
            Flight::Follower(follower) => f.debug_tuple("Follower").field(follower).finish(),
        }
    }
}

fn take_wakers<V>(state: &mut State<V>) -> Vec<Waker> {
    state.free.clear();
    state.wakers.drain(..).flatten().collect()
}

fn wake(wakers: Vec<Waker>) {
    for waker in wakers {
        waker.wake();
    }
}

#[cfg(test)]
#[path = "group.test.rs"]
mod tests;
