//! The lock-order record, in tests and in the `lock-order` build of a test guest.
//!
//! Each lock taken while another is held adds the edge "held, then taken" to one global graph,
//! keyed by class, with both call sites. Two locks of one class make no edge (the first such pair
//! is kept in the report); a re-take of a held lock is recorded once a class; a new edge whose
//! reverse path exists is a cycle, which panics in a unit test (unless it holds a class of the
//! record's own tests) and is only logged in a test guest. A thread that holds no lock records
//! nothing: one thread-local read.
//!
//! The log's lines, fields separated by tabs: `edge <held> <taken> <held at> <taken at>`,
//! `cycle <classes>` and `retaken <class> <held at> <at>`.

#![allow(clippy::disallowed_types)]

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::panic::Location;
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError};

type Site = &'static Location<'static>;

/// The path that marks a class of the record's own tests.
const OWN_TESTS: &str = "lockorder::tests::";

#[derive(Clone, Copy, Debug)]
struct Held {
    class: &'static str,
    addr: usize,
    site: Site,
}

thread_local! {
    static HELD: RefCell<Vec<Held>> = const { RefCell::new(Vec::new()) };
}

/// One order of two classes, with the sites where it was first seen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub held: &'static str,
    pub taken: &'static str,
    pub held_at: String,
    pub taken_at: String,
}

/// The record's four collections, as a unit test reads them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub edges: Vec<Order>,
    /// Each cycle in one form: rotated to start at its least class name.
    pub cycles: Vec<Vec<&'static str>>,
    /// The first pair of two locks of one class, by class.
    pub same_class: Vec<Order>,
    /// The first re-take of a held lock, by class.
    pub retakes: Vec<Order>,
}

#[derive(Default)]
struct Graph {
    edges: HashMap<(&'static str, &'static str), (Site, Site)>,
    next: HashMap<&'static str, BTreeSet<&'static str>>,
    same_class: HashMap<&'static str, (Site, Site)>,
    retakes: HashMap<&'static str, (Site, Site)>,
    cycles: Vec<Vec<&'static str>>,
}

impl Graph {
    /// A path of classes from `from` to `to`, both included, if one exists.
    fn path(&self, from: &'static str, to: &'static str) -> Option<Vec<&'static str>> {
        let mut back: HashMap<&'static str, &'static str> = HashMap::new();
        let mut queue = VecDeque::from([from]);
        while let Some(class) = queue.pop_front() {
            if class == to {
                let mut path = vec![to];
                let mut at = to;
                while at != from {
                    at = back[at];
                    path.push(at);
                }
                path.reverse();
                return Some(path);
            }
            for &n in self.next.get(class).into_iter().flatten() {
                if n != from && !back.contains_key(n) {
                    back.insert(n, class);
                    queue.push_back(n);
                }
            }
        }
        None
    }
}

static GRAPH: LazyLock<Mutex<Graph>> = LazyLock::new(|| Mutex::new(Graph::default()));
/// Where the record's lines go.
pub type LogSink = Box<dyn Fn(&str) + Send + Sync>;

static SINK: OnceLock<LogSink> = OnceLock::new();

/// Sets where the record's lines go (the binary's file of the lock-order build). Set once.
pub fn set_log(sink: LogSink) {
    let _ = SINK.set(sink);
}

fn log(line: &str) {
    if let Some(sink) = SINK.get() {
        sink(line);
    }
}

fn site(s: Site) -> String {
    format!("{}:{}:{}", s.file(), s.line(), s.column())
}

/// Steps 2 to 5 of a take: the edges, pairs, re-takes and cycles a take makes.
pub(crate) fn before_take(class: &'static str, addr: usize, at: Site) {
    let held = HELD.try_with(|h| h.borrow().clone()).unwrap_or_default();
    if held.is_empty() {
        return;
    }
    let mut lines = Vec::new();
    let mut panics = Vec::new();
    {
        let mut g = GRAPH.lock().unwrap_or_else(PoisonError::into_inner);
        for h in &held {
            if h.addr == addr {
                if !g.retakes.contains_key(class) {
                    g.retakes.insert(class, (h.site, at));
                    lines.push(format!("retaken\t{class}\t{}\t{}", site(h.site), site(at)));
                }
                continue;
            }
            if h.class == class {
                g.same_class.entry(class).or_insert((h.site, at));
                continue;
            }
            if g.edges.contains_key(&(h.class, class)) {
                continue;
            }
            if let Some(path) = g.path(class, h.class) {
                // The new edge closes the path back: held -> taken -> ... -> held.
                let mut cycle: Vec<&'static str> = path;
                cycle.pop();
                cycle.insert(0, h.class);
                cycle.dedup();
                let least = (0..cycle.len()).min_by_key(|&i| cycle[i]).unwrap_or(0);
                cycle.rotate_left(least);
                lines.push(format!("cycle\t{}", cycle.join(" ")));
                let mut orders = Vec::new();
                for pair in cycle.iter().zip(cycle.iter().cycle().skip(1)) {
                    let (a, b) = pair;
                    let sites = if (*a, *b) == (h.class, class) {
                        Some((h.site, at))
                    } else {
                        g.edges.get(&(*a, *b)).copied()
                    };
                    if let Some((ha, ta)) = sites {
                        orders.push(format!(
                            "{a} then {b} (held at {}, taken at {})",
                            site(ha),
                            site(ta)
                        ));
                    }
                }
                if !cycle.iter().any(|c| c.contains(OWN_TESTS)) {
                    panics.push(format!("lock-order cycle: {}", orders.join("; ")));
                }
                g.cycles.push(cycle);
            } else {
                lines.push(format!(
                    "edge\t{}\t{class}\t{}\t{}",
                    h.class,
                    site(h.site),
                    site(at)
                ));
            }
            g.edges.insert((h.class, class), (h.site, at));
            g.next.entry(h.class).or_default().insert(class);
        }
    }
    for line in &lines {
        log(line);
    }
    #[cfg(test)]
    if let Some(message) = panics.into_iter().next() {
        panic!("{message}");
    }
    #[cfg(not(test))]
    drop(panics);
}

/// Step 6: the lock is taken; the thread now holds it.
pub(crate) fn after_take(class: &'static str, addr: usize, at: Site) {
    let _ = HELD.try_with(|h| {
        h.borrow_mut().push(Held {
            class,
            addr,
            site: at,
        })
    });
}

/// A guard's drop: removes the last entry with its address, so guards drop in any order.
pub(crate) fn release(addr: usize) {
    let _ = HELD.try_with(|h| {
        let mut h = h.borrow_mut();
        if let Some(i) = h.iter().rposition(|e| e.addr == addr) {
            h.remove(i);
        }
    });
}

/// The in-process report.
pub fn report() -> Report {
    let g = GRAPH.lock().unwrap_or_else(PoisonError::into_inner);
    let order = |(&(held, taken), &(h, t)): (&(&'static str, &'static str), &(Site, Site))| Order {
        held,
        taken,
        held_at: site(h),
        taken_at: site(t),
    };
    let mut edges: Vec<Order> = g.edges.iter().map(order).collect();
    edges.sort_by(|a, b| (a.held, a.taken).cmp(&(b.held, b.taken)));
    let pairs = |m: &HashMap<&'static str, (Site, Site)>| {
        let mut v: Vec<Order> = m
            .iter()
            .map(|(&c, &(h, t))| Order {
                held: c,
                taken: c,
                held_at: site(h),
                taken_at: site(t),
            })
            .collect();
        v.sort_by(|a, b| a.held.cmp(b.held));
        v
    };
    Report {
        edges,
        cycles: g.cycles.clone(),
        same_class: pairs(&g.same_class),
        retakes: pairs(&g.retakes),
    }
}

/// The classes the calling thread holds now, oldest first.
pub fn held_classes() -> Vec<&'static str> {
    HELD.try_with(|h| h.borrow().iter().map(|e| e.class).collect())
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "lockorder.test.rs"]
mod tests;
