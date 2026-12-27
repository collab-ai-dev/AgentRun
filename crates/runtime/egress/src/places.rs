//! The places of a worker, which its sandboxes share: of its flows, and of its UDP tuples. Half of
//! them are split into one part for each sandbox the worker may serve, which nobody else takes,
//! there or not: what one sandbox holds never refuses another its part. The other half goes to
//! whoever asks first.

use std::sync::Arc;

use agentrun_metrics::Gauge;
use parking_lot::Mutex;

use crate::metrics::METRICS;

/// Which bound refused a flow, a tuple or a query.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FlowRefusal {
    /// The sandbox holds as many flows as one may.
    SandboxFlows,
    /// The sandbox holds its part, and the places every sandbox may take are taken.
    WorkerFlows,
    /// The sandbox holds as many UDP tuples, open or cooling, as one may.
    SandboxTuples,
    /// The sandbox holds its part of the UDP tuples, and the common ones are taken.
    WorkerTuples,
    /// Every source port the sandbox may take to the destination is open or cools.
    UdpPorts,
    /// As many DNS queries of the sandbox wait for an answer as one may have.
    SandboxQueries,
    /// The sandbox pings as many destinations as one may at once.
    SandboxEchoes,
}

impl FlowRefusal {
    /// The bound's name in logs, metrics and the audit.
    pub const fn as_str(self) -> &'static str {
        match self {
            FlowRefusal::SandboxFlows => "sandbox_flows",
            FlowRefusal::WorkerFlows => "worker_flows",
            FlowRefusal::SandboxTuples => "sandbox_udp_tuples",
            FlowRefusal::WorkerTuples => "worker_udp_tuples",
            FlowRefusal::UdpPorts => "udp_ports",
            FlowRefusal::SandboxQueries => "sandbox_dns_queries",
            FlowRefusal::SandboxEchoes => "sandbox_echoes",
        }
    }
}

/// What the places of a worker are of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Counted {
    /// Flows open.
    Flows,
    /// UDP tuples (a source port and the address and port it sends to), open or cooling.
    Tuples,
}

impl Counted {
    fn gauge(self) -> &'static Gauge {
        match self {
            Counted::Flows => &METRICS.flows_open,
            Counted::Tuples => &METRICS.udp_tuples,
        }
    }

    fn refused_by_sandbox(self) -> FlowRefusal {
        match self {
            Counted::Flows => FlowRefusal::SandboxFlows,
            Counted::Tuples => FlowRefusal::SandboxTuples,
        }
    }

    fn refused_by_worker(self) -> FlowRefusal {
        match self {
            Counted::Flows => FlowRefusal::WorkerFlows,
            Counted::Tuples => FlowRefusal::WorkerTuples,
        }
    }
}

/// What of a worker's places nobody holds.
#[derive(Debug)]
struct Free {
    /// The places past the parts.
    common: u32,
    /// The parts no sandbox has.
    parts: u32,
}

/// The places of a worker.
#[derive(Debug)]
pub struct WorkerPlaces {
    counted: Counted,
    part: u32,
    free: Mutex<Free>,
}

impl WorkerPlaces {
    /// The `total` places of a worker that serves at most `sandboxes` sandboxes.
    pub fn new(counted: Counted, total: u32, sandboxes: u32) -> Arc<Self> {
        let part = total / 2 / sandboxes.max(1);
        Arc::new(WorkerPlaces {
            counted,
            part,
            free: Mutex::new(Free {
                common: total - part * sandboxes,
                parts: sandboxes,
            }),
        })
    }

    /// The places of one sandbox, at most `max`.
    pub fn sandbox(self: &Arc<Self>, max: u32) -> Arc<SandboxPlaces> {
        Arc::new(SandboxPlaces {
            worker: Arc::clone(self),
            max,
            held: Mutex::new(Held::default()),
        })
    }
}

/// What a sandbox holds of its worker's places.
#[derive(Debug, Default)]
struct Held {
    taken: u32,
    /// Those of `taken` that are common places.
    common: u32,
    /// Whether it has a part. One that was admitted while the places of an earlier sandbox were
    /// still held gets its part at the first place it takes after them.
    part: bool,
    /// The sandbox is gone: what it holds is let go one by one.
    left: bool,
}

/// The places of one sandbox: a bound checked before anything is spent on a flow.
#[derive(Debug)]
pub struct SandboxPlaces {
    worker: Arc<WorkerPlaces>,
    max: u32,
    held: Mutex<Held>,
}

impl SandboxPlaces {
    /// The places held.
    pub fn taken(&self) -> u32 {
        self.held.lock().taken
    }

    /// Takes a place, of the sandbox's part first, or says which bound it is at.
    pub fn take(self: &Arc<Self>) -> Result<Place, FlowRefusal> {
        let counted = self.worker.counted;
        let mut held = self.held.lock();
        if held.taken >= self.max {
            return Err(counted.refused_by_sandbox());
        }
        let mut free = self.worker.free.lock();
        if !held.part && !held.left && free.parts > 0 {
            free.parts -= 1;
            held.part = true;
            // What it held until now counts in its part.
            let back = held.common.min(self.worker.part);
            held.common -= back;
            free.common += back;
        }
        let part = if held.part { self.worker.part } else { 0 };
        let of_part = held.taken - held.common < part;
        if !of_part {
            if free.common == 0 {
                return Err(counted.refused_by_worker());
            }
            free.common -= 1;
            held.common += 1;
        }
        held.taken += 1;
        counted.gauge().inc();
        Ok(Place {
            of: Arc::clone(self),
            of_part,
        })
    }

    /// The sandbox is gone. What it still holds of its part counts among the common places as
    /// soon as they have room, so its part is free for the next sandbox and the total holds.
    pub fn leave(&self) {
        let mut held = self.held.lock();
        held.left = true;
        self.give_part_back(&mut held, &mut self.worker.free.lock());
    }

    fn give_part_back(&self, held: &mut Held, free: &mut Free) {
        let of_part = held.taken - held.common;
        if held.left && held.part && of_part <= free.common {
            free.common -= of_part;
            held.common += of_part;
            held.part = false;
            free.parts += 1;
        }
    }
}

impl Drop for SandboxPlaces {
    fn drop(&mut self) {
        // Every place holds the sandbox's, so none is held by now.
        if self.held.get_mut().part {
            self.worker.free.lock().parts += 1;
        }
    }
}

/// One place that a sandbox holds, until it is dropped.
#[derive(Debug)]
pub struct Place {
    of: Arc<SandboxPlaces>,
    of_part: bool,
}

impl Place {
    /// Whether it was one of the sandbox's part as it was taken.
    pub fn of_part(&self) -> bool {
        self.of_part
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let worker = &self.of.worker;
        let mut held = self.of.held.lock();
        let mut free = worker.free.lock();
        held.taken -= 1;
        if held.common > 0 {
            held.common -= 1;
            free.common += 1;
        }
        self.of.give_part_back(&mut held, &mut free);
        worker.counted.gauge().dec();
    }
}

#[cfg(test)]
#[path = "places.test.rs"]
mod tests;
