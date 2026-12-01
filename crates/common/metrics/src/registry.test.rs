use super::Registry;
use crate::counter::Counter;
use crate::descriptor::Descriptor;
use crate::family::{Collection, MetricFamily};
use crate::gauge::Gauge;
use crate::histogram::Histogram;

const EDGES: [f64; 1] = [1.0];

static ALPHA: Counter = Counter::new(Descriptor::new("agentrun_test_alpha_total", "Alpha."));
static ALPHA_AGAIN: Gauge = Gauge::new(Descriptor::new("agentrun_test_alpha_total", "Alpha."));
static OMEGA: Gauge = Gauge::new(Descriptor::new("agentrun_test_omega", "Omega."));
static LATENCY: Histogram<1> =
    Histogram::new(Descriptor::new("agentrun_test_latency", "Latency."), &EDGES);
static LATENCY_COUNT: Counter = Counter::new(Descriptor::new(
    "agentrun_test_latency_count",
    "A counter that collides with the histogram's count.",
));
static AARDVARK: Counter = Counter::new(Descriptor::new("agentrun_aardvark_total", "First."));
static OWN_NAME: Counter = Counter::new(Descriptor::new(
    "agentrun_metrics_name_conflicts_total",
    "The registry's own name.",
));

fn names(registry: &Registry) -> Vec<&'static str> {
    let mut out = Vec::new();
    registry.visit(&mut |family| out.push(family.descriptor().name()));
    out
}

#[test]
fn families_are_kept_in_the_order_of_their_names() {
    let registry = Registry::new();
    assert!(registry.is_empty());
    assert!(registry.register(&OMEGA));
    assert!(registry.register(&LATENCY));
    assert!(registry.register(&ALPHA));
    assert!(registry.register(&AARDVARK));
    assert_eq!(registry.len(), 4);
    assert_eq!(
        names(&registry),
        vec![
            "agentrun_aardvark_total",
            "agentrun_metrics_name_conflicts_total",
            "agentrun_test_alpha_total",
            "agentrun_test_latency",
            "agentrun_test_omega",
        ]
    );
}

#[test]
fn a_name_conflict_is_counted_and_not_registered() {
    let registry = Registry::new();
    assert!(registry.register(&ALPHA));
    assert!(registry.register(&LATENCY));
    assert!(!registry.register(&ALPHA_AGAIN));
    assert!(!registry.register(&LATENCY_COUNT));
    assert!(!registry.register(&OWN_NAME));
    assert_eq!(registry.name_conflicts(), 3);
    assert_eq!(registry.len(), 2);
}

#[test]
fn registering_a_family_twice_is_not_a_conflict() {
    let registry = Registry::new();
    assert!(registry.register(&OMEGA));
    assert!(!registry.register(&OMEGA));
    assert_eq!(registry.name_conflicts(), 0);
    assert_eq!(registry.len(), 1);
}

#[test]
fn a_histogram_conflicts_with_a_family_named_like_its_samples() {
    let registry = Registry::new();
    assert!(registry.register(&LATENCY_COUNT));
    assert!(!registry.register(&LATENCY));
    assert_eq!(registry.name_conflicts(), 1);
}

struct Pair {
    first: &'static Counter,
    second: &'static Gauge,
}

impl Collection for Pair {
    fn visit<'a>(&'a self, visitor: &mut dyn FnMut(&'a dyn MetricFamily)) {
        visitor(self.first);
        visitor(self.second);
    }
}

static PAIR: Pair = Pair {
    first: &ALPHA,
    second: &ALPHA_AGAIN,
};

#[test]
fn a_collection_registers_each_family() {
    let registry = Registry::new();
    assert_eq!(registry.register_collection(&PAIR), 1);
    assert_eq!(registry.name_conflicts(), 1);
    assert!(format!("{registry:?}").contains("name_conflicts: 1"));
}
