#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The collection protocol as a small model, of which every order of events is tried.
//!
//! One object with two physical copies, two nodes of which one registers late, one publication, and
//! two collectors of which one takes over from the other. The steps are the protocol's: what the
//! store writes in one transaction is one step, and so is each message that lands. After each step
//! no guest reads a copy that is gone, and no record names one. A start that was answered may land
//! at any later time, and a released record reaches nothing at once: the hour that the store
//! leaves it is not what keeps a copy. Each rule that keeps it so
//! can be left out, and then the search must find the loss.
//!
//! The random walks beside this drive the real store and the real collector; this one drives
//! nothing, and misses no order.

use std::collections::{BTreeSet, HashMap, VecDeque};

/// The rules a cell keeps; a control leaves one out.
#[derive(Clone, Copy, Debug)]
struct Rules {
    /// A node claims what its guests' devices read, and not the files it holds alone.
    claims_devices: bool,
    /// A node remembers the reads that were under way during its walk.
    remembers_reads: bool,
    /// The walk looks at the runs before the checkpoints they leave behind.
    runs_first: bool,
    /// From its answer on, a node reads no copy the condemnation takes.
    holds_first: bool,
    /// A commit binds only copies that are present.
    checks_copies: bool,
    /// A decision takes the answers of all admitted nodes.
    hears_all: bool,
    /// A node that registers has the condemnation with its registration.
    tells_registered: bool,
    /// Every upload writes a copy of its own.
    own_copies: bool,
}

const RULES: Rules = Rules {
    claims_devices: true,
    remembers_reads: true,
    runs_first: true,
    holds_first: true,
    checks_copies: true,
    hears_all: true,
    tells_registered: true,
    own_copies: true,
};

/// A set of copies, as bits.
type Copies = u8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Row {
    /// The store knows of no such copy.
    #[default]
    None,
    Present,
    Condemned,
    /// Condemned with a row that the condemnation wrote.
    Taken,
    Deleted,
}

/// What a node knows of the condemnation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Hold {
    #[default]
    None,
    /// The walk over the holders has seen this many of the two kinds, and found a claim or not.
    Walking {
        seen: u8,
        claims: bool,
    },
    Answered {
        claims: bool,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Node {
    admitted: bool,
    /// The copy a start on its way to the node names.
    start: Option<u8>,
    /// The copy a start reads, a running guest's device reads, and a kept checkpoint names.
    read: Option<u8>,
    run: Option<u8>,
    kept: Option<u8>,
    hold: Hold,
}

impl Node {
    fn holders(&self) -> impl Iterator<Item = u8> {
        [self.read, self.run, self.kept].into_iter().flatten()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum Phase {
    #[default]
    None,
    Recorded,
    Decided {
        doomed: bool,
    },
    Purged,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Condemnation {
    phase: Phase,
    copies: Copies,
    /// The nodes whose answers the decision took.
    heard: u8,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
struct Collector {
    /// The copies its listing found.
    listed: Copies,
    /// Whether it last read the tenure as its own.
    may_delete: bool,
    /// Its deletes: sent, and landed.
    sent: Copies,
    landed: Copies,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Plan {
    /// The publication has not begun.
    None,
    /// It will name this copy: one the store called present, or one it stored.
    Copy {
        copy: u8,
        new: bool,
    },
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Cell {
    origin: Copies,
    rows: [Row; 2],
    /// The copies that a ready record names.
    named: Copies,
    nodes: [Node; 2],
    plan: Plan,
    condemnation: Condemnation,
    collectors: [Collector; 2],
    /// Who holds the tenure.
    tenure: u8,
}

const COPIES: [u8; 2] = [0, 1];

fn bit(copy: u8) -> Copies {
    1 << copy
}

impl Cell {
    /// One copy that a ready record names, and one node.
    fn new() -> Self {
        let mut nodes = [Node::default(); 2];
        nodes[0].admitted = true;
        Cell {
            origin: bit(0),
            rows: [Row::Present, Row::None],
            named: bit(0),
            nodes,
            plan: Plan::None,
            condemnation: Condemnation::default(),
            collectors: [Collector::default(); 2],
            tenure: 0,
        }
    }

    /// What is lost, if anything is.
    fn loss(&self) -> Option<&'static str> {
        let gone = |copy: u8| self.origin & bit(copy) == 0;
        if self.nodes.iter().any(|node| node.holders().any(gone)) {
            return Some("a node still reads a copy that is gone");
        }
        if self.named & !self.origin != 0 {
            return Some("a record names a copy that is gone");
        }
        None
    }

    fn unfinished(&self) -> bool {
        matches!(
            self.condemnation.phase,
            Phase::Recorded | Phase::Decided { .. }
        )
    }

    /// Whether a node may read this copy: it knows of no condemnation that takes it, or claimed.
    fn trusts(&self, node: &Node, copy: u8) -> bool {
        match node.hold {
            Hold::Answered { claims } => claims || self.condemnation.copies & bit(copy) == 0,
            Hold::None | Hold::Walking { .. } => true,
        }
    }

    /// Every step that can come next, by its name.
    fn steps(&self, rules: Rules) -> Vec<(&'static str, Cell)> {
        let mut out = Vec::new();
        self.records_and_publications(rules, &mut out);
        for n in 0..self.nodes.len() {
            self.node_steps(n, rules, &mut out);
        }
        for c in 0..self.collectors.len() {
            self.collector_steps(c, rules, &mut out);
        }
        out
    }

    fn records_and_publications(self, rules: Rules, out: &mut Vec<(&'static str, Cell)>) {
        for copy in COPIES {
            if self.named & bit(copy) != 0 {
                let mut next = self;
                next.named &= !bit(copy);
                out.push(("a record is released", next));
            }
        }
        let mut next = self;
        match self.plan {
            Plan::None => {
                for copy in COPIES {
                    if self.rows[usize::from(copy)] == Row::Present {
                        next.plan = Plan::Copy { copy, new: false };
                        out.push(("a publication finds a copy present", next));
                    }
                }
                let copy = if rules.own_copies { 1 } else { 0 };
                next.origin |= bit(copy);
                next.plan = Plan::Copy { copy, new: true };
                out.push(("a publication stores a copy", next));
            }
            Plan::Copy { copy, new } => {
                let row = &mut next.rows[usize::from(copy)];
                if new && *row == Row::None {
                    *row = Row::Present;
                }
                if *row == Row::Present || !rules.checks_copies {
                    next.named |= bit(copy);
                    next.plan = Plan::Done;
                    out.push(("a publication commits", next));
                } else {
                    next.plan = Plan::None;
                    out.push(("a publication is told that its copy is taken", next));
                }
            }
            Plan::Done => {}
        }
    }

    fn node_steps(self, n: usize, rules: Rules, out: &mut Vec<(&'static str, Cell)>) {
        let node = self.nodes[n];
        let mut push = |name: &'static str, change: &dyn Fn(&mut Node)| {
            let mut next = self;
            change(&mut next.nodes[n]);
            out.push((name, next));
        };
        if !node.admitted {
            let hold = if self.unfinished() && rules.tells_registered {
                Hold::Answered { claims: false }
            } else {
                Hold::None
            };
            push("a node registers", &|node| {
                node.admitted = true;
                node.hold = hold;
            });
            return;
        }
        if node.start.is_none() && node.holders().next().is_none() {
            for copy in COPIES {
                if self.named & bit(copy) != 0 {
                    push("a start is answered", &|node| node.start = Some(copy));
                }
            }
        }
        if let Some(copy) = node.start {
            if self.origin & bit(copy) == 0 {
                // A guest never ran from it: the caller asks for the current copy.
                push("a start finds its copy gone", &|node| node.start = None);
            } else if self.trusts(&node, copy) || !rules.holds_first {
                push("a node takes a start", &|node| {
                    node.start = None;
                    node.read = Some(copy);
                    if let Hold::Walking { claims, .. } = &mut node.hold {
                        *claims |= rules.remembers_reads && rules.claims_devices;
                    }
                });
            } else {
                push("a node refuses a start", &|node| node.start = None);
            }
        }
        if node.read.is_some() {
            push("a start becomes a run", &|node| node.run = node.read.take());
        }
        if node.run.is_some() {
            push("a run is kept as a checkpoint", &|node| {
                node.kept = node.run.take();
            });
        }
        if node.holders().next().is_some() {
            push("a node lets go", &|node| {
                (node.read, node.run, node.kept) = (None, None, None);
            });
        }
        match node.hold {
            Hold::None if self.unfinished() => {
                let claims = rules.claims_devices && rules.remembers_reads && node.read.is_some();
                let hold = Hold::Walking { seen: 0, claims };
                push("a node begins its walk", &|node| node.hold = hold);
            }
            Hold::Walking { seen, claims } if seen < 2 => {
                let runs = (seen == 0) == rules.runs_first;
                let found = if runs {
                    node.run.is_some() && rules.claims_devices
                } else {
                    node.kept.is_some()
                };
                let claims = claims || found;
                let hold = Hold::Walking {
                    seen: seen + 1,
                    claims,
                };
                push("a node looks at its holders", &|node| node.hold = hold);
            }
            Hold::Walking { claims, .. } => {
                push("a node answers", &|node| {
                    node.hold = Hold::Answered { claims };
                });
            }
            Hold::Answered { .. } if self.condemnation.phase == Phase::Purged => {
                push("a node is told to forget", &|node| node.hold = Hold::None);
            }
            Hold::None | Hold::Answered { .. } => {}
        }
    }

    fn collector_steps(self, c: usize, rules: Rules, out: &mut Vec<(&'static str, Cell)>) {
        let me = self.collectors[c];
        let holds = usize::from(self.tenure) == c;
        // A delete that was sent lands whoever holds the tenure by then.
        for copy in COPIES {
            if me.sent & !me.landed & bit(copy) != 0 {
                let mut next = self;
                next.origin &= !bit(copy);
                next.collectors[c].landed |= bit(copy);
                out.push(("a delete lands", next));
            }
        }
        if me.may_delete
            && let Phase::Decided { doomed: true } = self.condemnation.phase
        {
            for copy in COPIES {
                if self.condemnation.copies & !me.sent & bit(copy) != 0 {
                    let mut next = self;
                    next.collectors[c].sent |= bit(copy);
                    out.push(("a delete is sent", next));
                }
            }
        }
        if !holds {
            if c == 1 {
                let mut next = self;
                next.tenure = 1;
                out.push(("a collector takes over", next));
            }
            if me.may_delete {
                let mut next = self;
                next.collectors[c].may_delete = false;
                out.push(("a collector reads that it lost the tenure", next));
            }
            return;
        }
        let mut next = self;
        match self.condemnation.phase {
            Phase::None if me.listed == 0 => {
                next.collectors[c].listed = self.origin;
                out.push(("a collector lists the origin", next));
            }
            Phase::None => {
                if self.named != 0 {
                    // Something reaches the object: the round takes nothing.
                    next.collectors[c].listed = 0;
                    out.push(("a condemnation finds its object reached", next));
                    return;
                }
                next.condemnation = Condemnation {
                    phase: Phase::Recorded,
                    copies: me.listed,
                    heard: 0,
                };
                for copy in COPIES {
                    if me.listed & bit(copy) != 0 {
                        let row = &mut next.rows[usize::from(copy)];
                        *row = match *row {
                            Row::None => Row::Taken,
                            _ => Row::Condemned,
                        };
                    }
                }
                out.push(("a condemnation is recorded", next));
            }
            Phase::Recorded => {
                let mut claimed = false;
                for (n, node) in self.nodes.iter().enumerate() {
                    match node.hold {
                        Hold::Answered { claims } if node.admitted => {
                            claimed |= claims;
                            next.condemnation.heard |= bit(u8::try_from(n).unwrap());
                        }
                        _ if node.admitted && rules.hears_all => return,
                        _ => {}
                    }
                }
                next.condemnation.phase = Phase::Decided { doomed: !claimed };
                for row in &mut next.rows {
                    *row = match *row {
                        Row::Condemned | Row::Taken if !claimed => Row::Deleted,
                        Row::Condemned => Row::Present,
                        Row::Taken => Row::None,
                        row => row,
                    };
                }
                out.push(("a condemnation is decided", next));
            }
            Phase::Decided { doomed } => {
                // Whoever was admitted since the decision holds the condemnation first.
                let since = self.nodes.iter().enumerate().filter(|(n, node)| {
                    node.admitted && self.condemnation.heard & bit(u8::try_from(*n).unwrap()) == 0
                });
                let mut claimed = false;
                for (_, node) in since {
                    match node.hold {
                        Hold::Answered { claims } => claimed |= claims,
                        _ if rules.hears_all => return,
                        _ => {}
                    }
                }
                let is_sent = me.landed == self.condemnation.copies;
                if !doomed || claimed || is_sent {
                    next.condemnation.phase = Phase::Purged;
                    out.push(("a condemnation is purged", next));
                } else if !me.may_delete {
                    next.collectors[c].may_delete = true;
                    out.push(("a collector reads that it holds the tenure", next));
                }
            }
            Phase::Purged => {}
        }
    }
}

/// What a search found.
struct Search {
    states: usize,
    steps: BTreeSet<&'static str>,
    /// The shortest order of events to a loss, and the loss.
    lost: Option<Vec<&'static str>>,
}

/// Tries every order of events from the first state, the shortest first.
fn search(rules: Rules) -> Search {
    let first = Cell::new();
    let mut seen = HashMap::from([(first, 0usize)]);
    // Each state with the one before it and the step between them.
    let mut states = vec![(first, 0usize, "the start")];
    let mut open = VecDeque::from([0usize]);
    let mut steps = BTreeSet::new();
    while let Some(at) = open.pop_front() {
        for (step, next) in states[at].0.steps(rules) {
            steps.insert(step);
            if seen.contains_key(&next) {
                continue;
            }
            seen.insert(next, states.len());
            states.push((next, at, step));
            if let Some(loss) = next.loss() {
                let mut order = vec![loss];
                let mut back = states.len() - 1;
                while back != 0 {
                    order.push(states[back].2);
                    back = states[back].1;
                }
                order.reverse();
                return Search {
                    states: states.len(),
                    steps,
                    lost: Some(order),
                };
            }
            open.push_back(states.len() - 1);
        }
    }
    Search {
        states: states.len(),
        steps,
        lost: None,
    }
}

#[test]
fn no_order_of_events_loses_a_copy_that_is_read_or_named() {
    let found = search(RULES);
    assert_eq!(found.lost, None);
    println!(
        "{} states, {} kinds of step",
        found.states,
        found.steps.len()
    );
    // A search that a mistake in the model cut short would pass as well.
    assert!(found.states > 10_000, "{}", found.states);
    let all = [
        "a collector lists the origin",
        "a collector reads that it holds the tenure",
        "a collector reads that it lost the tenure",
        "a collector takes over",
        "a condemnation finds its object reached",
        "a condemnation is decided",
        "a condemnation is purged",
        "a condemnation is recorded",
        "a delete is sent",
        "a delete lands",
        "a node answers",
        "a node begins its walk",
        "a node is told to forget",
        "a node lets go",
        "a node looks at its holders",
        "a node refuses a start",
        "a node registers",
        "a node takes a start",
        "a publication commits",
        "a publication finds a copy present",
        "a publication is told that its copy is taken",
        "a publication stores a copy",
        "a record is released",
        "a run is kept as a checkpoint",
        "a start becomes a run",
        "a start finds its copy gone",
        "a start is answered",
    ];
    assert_eq!(found.steps, BTreeSet::from(all));
}

#[test]
fn each_rule_left_out_loses_a_copy() {
    type LeaveOut = fn(&mut Rules);
    let controls: [(&str, LeaveOut); 8] = [
        ("claims_devices", |r| r.claims_devices = false),
        ("remembers_reads", |r| r.remembers_reads = false),
        ("runs_first", |r| r.runs_first = false),
        ("checks_copies", |r| r.checks_copies = false),
        ("holds_first", |r| r.holds_first = false),
        ("hears_all", |r| r.hears_all = false),
        ("tells_registered", |r| r.tells_registered = false),
        ("own_copies", |r| r.own_copies = false),
    ];
    for (name, leave_out) in controls {
        let mut rules = RULES;
        leave_out(&mut rules);
        let found = search(rules);
        let order = found
            .lost
            .unwrap_or_else(|| panic!("without {name} nothing is lost"));
        println!("without {name}: {}", order.join("; "));
    }
}
