use agentrun_metrics::{Registry, TextEncoder};

use super::*;

static FAMILIES: PlacementMetrics = PlacementMetrics::new();
static REGISTRY: Registry = Registry::new();

#[test]
fn an_extreme_is_kept_until_a_scrape_and_then_starts_at_the_value_now() {
    REGISTRY.register_collection(&FAMILIES);
    let line = |name: &str| {
        let text = TextEncoder::encode_to_string(&REGISTRY);
        text.lines()
            .find(|line| line.starts_with(name))
            .map(str::to_owned)
            .unwrap_or_else(|| panic!("no {name} in {text}"))
    };
    // The first scrape starts both at the value now.
    FAMILIES.live_nodes_lowest.record(50);
    FAMILIES.result_backlog_largest.record(3);
    let _ = TextEncoder::encode_to_string(&REGISTRY);
    for live in [48, 2, 47] {
        FAMILIES.live_nodes_lowest.record(live);
        FAMILIES.result_backlog_largest.record(100 - live);
    }
    let text = TextEncoder::encode_to_string(&REGISTRY);
    assert!(
        text.contains("agentrun_placement_live_nodes_lowest 2\n"),
        "{text}"
    );
    assert!(text.contains("agentrun_placement_result_backlog_largest 98\n"));
    // Both are back: the next scrape shows the value now.
    assert_eq!(
        line("agentrun_placement_live_nodes_lowest"),
        "agentrun_placement_live_nodes_lowest 47"
    );
}
