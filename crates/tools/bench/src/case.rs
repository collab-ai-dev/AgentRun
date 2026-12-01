//! A bench case, and the list of every case the binary carries.

use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::Instant;

use crate::cli::Args;
use crate::codecs::CodecsCrc;
use crate::population::Population;
use crate::report::{CellResult, Failure};
use crate::stats::Summary;

/// One bench of the catalog. A case runs its cells over a population and fills a
/// [`CaseOutcome`]; the run around it records the host, decides the authority and writes the
/// report.
pub(crate) trait BenchCase {
    /// The bench's name in the catalog.
    fn name(&self) -> &'static str;

    /// The ID the command line selects the case by.
    fn id(&self) -> &'static str;

    /// The concurrency of the level the case measures; part of the host key.
    fn concurrency(&self) -> u32 {
        1
    }

    /// Whether the case drives a simulated VMM, whose figures count for nothing.
    fn simulated_vmm(&self) -> bool {
        false
    }

    /// Whether the case runs as a flow check, which decides nothing.
    fn flow_check(&self) -> bool;

    /// Runs every cell of the case.
    fn run(&self, population: &Population, outcome: &mut CaseOutcome);
}

/// What a case produced: its cells, the facts of its run, and its failures.
#[derive(Debug, Default)]
pub(crate) struct CaseOutcome {
    pub(crate) cells: Vec<CellResult>,
    pub(crate) facts: BTreeMap<&'static str, String>,
    pub(crate) failures: Vec<Failure>,
}

impl CaseOutcome {
    /// Records a failure of `case`, in `cell` if one failed, with its log.
    pub(crate) fn fail(
        &mut self,
        case: &'static str,
        cell: Option<String>,
        message: impl Into<String>,
        log: impl Into<String>,
    ) {
        self.failures.push(Failure {
            case,
            cell,
            message: message.into(),
            log: log.into(),
        });
    }
}

/// Every case the binary carries, configured from the command line.
pub(crate) fn all(args: &Args) -> Vec<Box<dyn BenchCase>> {
    vec![Box::new(CodecsCrc::new(args.sizes.clone()))]
}

/// The timing of one cell: the iterations of each sample and each sample's nanoseconds per
/// iteration.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Timing {
    pub(crate) iterations: u32,
    pub(crate) nanos_per_op: Summary,
}

/// The bytes one sample processes at least: small buffers repeat the operation within a sample,
/// so a sample is long enough for the clock.
const MIN_BYTES_PER_SAMPLE: usize = 1 << 20;

/// Times `op` over a buffer of `bytes`: the warmup rounds, then each sample. `None` when the
/// population has no sample.
pub(crate) fn time_cell(
    population: &Population,
    bytes: usize,
    mut op: impl FnMut(),
) -> Option<Timing> {
    let iterations =
        u32::try_from((MIN_BYTES_PER_SAMPLE / bytes.max(1)).max(1)).unwrap_or(u32::MAX);
    for _ in 0..population.warmup {
        for _ in 0..iterations {
            op();
        }
    }
    let mut samples = Vec::with_capacity(population.samples as usize);
    for _ in 0..population.samples {
        let start = Instant::now();
        for _ in 0..iterations {
            op();
        }
        let elapsed = black_box(start.elapsed());
        samples.push(elapsed.as_nanos() as f64 / f64::from(iterations));
    }
    Some(Timing {
        iterations,
        nanos_per_op: Summary::of(&samples)?,
    })
}

#[cfg(test)]
#[path = "case.test.rs"]
mod tests;
