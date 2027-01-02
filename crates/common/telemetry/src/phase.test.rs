use std::io;
use std::sync::Arc;

use agentrun_metrics::{Registry, TextEncoder};
use parking_lot::Mutex;
use tracing_subscriber::fmt::MakeWriter;

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
enum Phase {
    Boot,
    Restore,
    Readiness,
    MemoryFence,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
enum Operation {
    VmmCreate,
    VmmRestore,
}

type Metrics = PhaseMetrics<Phase, { Phase::CARDINALITY }, Operation, { Operation::CARDINALITY }>;

fn nanos(duration: Duration) -> u64 {
    u64::try_from(duration.as_nanos()).unwrap()
}

fn pause() {
    std::thread::sleep(Duration::from_millis(2));
}

/// Far more than a busy host keeps a thread from running: a time below it holds no such pause.
const LONG: Duration = Duration::from_millis(200);

#[test]
fn the_edges_run_from_100_us_to_30_s_and_none_is_far_from_the_next() {
    assert_eq!(PHASE_EDGES[0], 0.000_1);
    assert_eq!(PHASE_EDGES[PHASE_EDGES.len() - 1], 30.0);
    // Between 10 ms and 1 s, where the starts of a burst end, two edges are a factor of two apart
    // at the most: a quantile read between them is off by less than that.
    let burst = PHASE_EDGES
        .windows(2)
        .filter(|pair| pair[0] >= 0.01 && pair[1] <= 1.0);
    assert!(burst.clone().count() > 8);
    assert!(burst.clone().all(|pair| pair[1] <= pair[0] * 2.0));
    assert!(PHASE_EDGES.windows(2).all(|pair| pair[0] < pair[1]));
}

#[test]
fn laps_and_phases_add_up_to_the_operation() {
    static METRICS: Metrics = Metrics::new();
    let mut timer = METRICS.start(Operation::VmmRestore);
    pause();
    let boot = timer.lap(Phase::Boot);
    pause();
    let restore = timer.lap(Phase::Restore);
    let start = timer.begin(Phase::Readiness);
    let fence = timer.begin(Phase::MemoryFence);
    pause();
    let nested = timer.end_nested(fence);
    let readiness = timer.end(start);
    pause();
    assert_eq!(timer.attributed(), boot + restore + readiness);
    let total = timer.finish().total;

    assert!(boot >= Duration::from_millis(2));
    assert!(nested <= readiness);
    assert_eq!(METRICS.operation_count(Operation::VmmRestore), 1);
    assert_eq!(METRICS.operation_count(Operation::VmmCreate), 0);
    for phase in [
        Phase::Boot,
        Phase::Restore,
        Phase::Readiness,
        Phase::MemoryFence,
    ] {
        assert_eq!(METRICS.phase_count(phase), 1);
    }
    assert_eq!(METRICS.operation_nanos(Operation::VmmRestore), nanos(total));
    // The nested phase is recorded but claims nothing: the operation is its attributed phases and
    // the time no phase claimed, exactly.
    let attributed = nanos(boot) + nanos(restore) + nanos(readiness);
    assert_eq!(
        METRICS.unattributed_nanos(Operation::VmmRestore),
        nanos(total) - attributed
    );
    assert!(METRICS.unattributed_nanos(Operation::VmmRestore) >= nanos(Duration::from_millis(2)));
}

#[test]
fn a_failed_operation_is_counted_apart_from_those_that_succeeded() {
    static METRICS: Metrics = Metrics::new();
    {
        let mut timer = METRICS.start(Operation::VmmCreate);
        timer.record(Phase::Boot, Duration::from_millis(3));
        timer.record_nested(Phase::MemoryFence, Duration::from_millis(1));
        assert_eq!(timer.attributed(), Duration::from_millis(3));
        // The operation fails here: the timer drops without finishing.
    }
    assert_eq!(METRICS.failed_count(Operation::VmmCreate), 1);
    assert_eq!(METRICS.operation_count(Operation::VmmCreate), 0);
    assert_eq!(METRICS.unattributed_nanos(Operation::VmmCreate), 0);
    assert_eq!(METRICS.phase_nanos(Phase::Boot), 3_000_000);
    assert_eq!(METRICS.phase_nanos(Phase::MemoryFence), 1_000_000);

    let timer = METRICS.start(Operation::VmmCreate);
    timer.finish();
    assert_eq!(METRICS.operation_count(Operation::VmmCreate), 1);
    METRICS.start(Operation::VmmCreate).fail();
    assert_eq!(METRICS.failed_count(Operation::VmmCreate), 2);
    assert_eq!(METRICS.operation_count(Operation::VmmCreate), 1);

    // What was no operation counts as neither.
    let mut timer = METRICS.start(Operation::VmmCreate);
    timer.lap(Phase::Boot);
    assert!(timer.reached(Phase::Boot));
    assert!(!timer.reached(Phase::Restore));
    assert_eq!(timer.discard().parts.len(), 1);
    assert_eq!(METRICS.failed_count(Operation::VmmCreate), 2);
    assert_eq!(METRICS.operation_count(Operation::VmmCreate), 1);
}

#[test]
fn what_an_operation_waited_for_before_its_first_line_is_a_part_of_it() {
    static METRICS: Metrics = Metrics::new();
    let received = Instant::now();
    std::thread::sleep(LONG);
    let submitted = Instant::now();
    std::thread::sleep(LONG);
    let mut timer = METRICS.start_at(Operation::VmmRestore, received);
    let queued = timer.lap_until(Phase::Boot, submitted);
    assert_eq!(queued, submitted - received);
    // An end before the last mark takes no time and leaves the mark where it is.
    assert_eq!(timer.lap_until(Phase::Readiness, received), Duration::ZERO);
    let waited = timer.lap(Phase::Restore);
    timer.say("memory", "flat");
    timer.say("process", "stocked");
    let timed = timer.finish();
    assert!(timed.total >= queued + waited);
    assert!(timed.unattributed < LONG, "{timed:?}");
    assert_eq!(
        timed.facts_text().to_string(),
        "memory=flat process=stocked"
    );
    assert!(timed.parts_text().to_string().starts_with("boot="));
}

#[test]
fn a_lap_after_a_measured_phase_starts_at_its_end() {
    static METRICS: Metrics = Metrics::new();
    let mut timer = METRICS.start(Operation::VmmCreate);
    let measured = timer.measure(Phase::Boot, || {
        std::thread::sleep(LONG);
        7
    });
    assert_eq!(measured, 7);
    let lap = timer.lap(Phase::Restore);
    assert!(lap < LONG, "{lap:?}");
    assert!(timer.elapsed() >= timer.attributed());
    assert!(format!("{timer:?}").contains("vmm_create"));
}

#[tokio::test]
async fn an_awaited_phase_is_measured() {
    static METRICS: Metrics = Metrics::new();
    let mut timer = METRICS.start(Operation::VmmCreate);
    let value = timer
        .measure_async(Phase::Readiness, async {
            tokio::time::sleep(Duration::from_millis(2)).await;
            5
        })
        .await;
    assert_eq!(value, 5);
    assert!(timer.attributed() >= Duration::from_millis(2));
    drop(timer);
    assert_eq!(METRICS.phase_count(Phase::Readiness), 1);
}

#[test]
fn the_families_render_with_their_labels() {
    static METRICS: Metrics = Metrics::new();
    static REGISTRY: Registry = Registry::new();
    assert_eq!(REGISTRY.register_collection(&METRICS), 4);
    METRICS.start(Operation::VmmRestore).finish();
    let text = TextEncoder::encode_to_string(&REGISTRY);
    assert!(text.contains("# TYPE agentrun_phase_duration_seconds histogram\n"));
    assert!(
        text.contains("agentrun_operation_duration_seconds_count{operation=\"vmm_restore\"} 1\n"),
        "{text}"
    );
    assert!(text.contains("agentrun_operation_unattributed_seconds{operation=\"vmm_create\"} 0\n"));
    assert!(
        text.contains(
            "agentrun_phase_duration_seconds_bucket{phase=\"memory_fence\",le=\"10\"} 0\n"
        )
    );
}

#[derive(Clone, Default)]
struct Capture(Arc<Mutex<Vec<u8>>>);

struct CaptureLine(Arc<Mutex<Vec<u8>>>);

impl io::Write for CaptureLine {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Capture {
    type Writer = CaptureLine;

    fn make_writer(&'a self) -> Self::Writer {
        CaptureLine(Arc::clone(&self.0))
    }
}

#[test]
fn perf_debug_logs_one_line_of_timed_parts() {
    static METRICS: Metrics = Metrics::new();
    let capture = Capture::default();
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter("perf=debug")
        .with_writer(capture.clone())
        .with_ansi(false)
        .finish();
    tracing::subscriber::with_default(subscriber, || {
        let mut timer = METRICS.start(Operation::VmmRestore);
        timer.record(Phase::Boot, Duration::from_micros(1_500));
        timer.record(Phase::Restore, Duration::from_micros(250));
        timer.finish();
    });
    let text = String::from_utf8(capture.0.lock().clone()).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 1, "{text}");
    assert!(lines[0].contains("timed parts"), "{text}");
    assert!(lines[0].contains("boot=1500us restore=250us"), "{text}");
    assert!(lines[0].contains("vmm_restore"), "{text}");

    // Without perf=debug nothing is logged.
    let capture = Capture::default();
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter("info")
        .with_writer(capture.clone())
        .finish();
    tracing::subscriber::with_default(subscriber, || {
        let mut timer = METRICS.start(Operation::VmmRestore);
        timer.record(Phase::Boot, Duration::from_micros(1));
    });
    assert!(capture.0.lock().is_empty());
}

#[test]
fn an_observed_phase_reaches_its_histogram_alone() {
    static METRICS: Metrics = Metrics::new();
    METRICS.observe(Phase::Readiness, Duration::from_micros(250));
    METRICS.observe(Phase::Readiness, Duration::from_micros(750));
    assert_eq!(METRICS.phase_count(Phase::Readiness), 2);
    assert_eq!(METRICS.phase_nanos(Phase::Readiness), 1_000_000);
    assert_eq!(METRICS.phase_count(Phase::Boot), 0);
    assert_eq!(METRICS.operation_count(Operation::VmmCreate), 0);
    assert_eq!(METRICS.operation_count(Operation::VmmRestore), 0);
    assert_eq!(METRICS.unattributed_nanos(Operation::VmmCreate), 0);
}
