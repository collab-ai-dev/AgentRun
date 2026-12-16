//! The stocks a level reads: the warm stock it builds and waits for through the warm profile's
//! route, and the node's own stocks it records at the start from the metrics. Unlike main's
//! approximation, no level waits for a full process pool: the reference does not.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::levels::error::{Result, TimeoutSnafu};
use crate::levels::metrics::{self, Scrape};
use crate::levels::node::Node;

/// How often a wait reads the warm profile.
const POLL: Duration = Duration::from_millis(50);

/// Waits until warm profile `name` holds at least `at_least` ready guests; answers how long the
/// build took. Past `bound` the run aborts.
pub async fn wait_warm(
    node: &Node,
    name: &str,
    at_least: u64,
    bound: Duration,
) -> Result<Duration> {
    let start = Instant::now();
    while node.warm_ready(name).await < at_least {
        if start.elapsed() > bound {
            return TimeoutSnafu {
                what: format!("a warm stock of {at_least}"),
                secs: bound.as_secs(),
            }
            .fail();
        }
        tokio::time::sleep(POLL).await;
    }
    Ok(start.elapsed())
}

/// The node's stock series of a scrape: its process pool and cgroup leaves, its network slots and
/// its ublk devices, as the run found them.
pub fn stocks(scrape: &Scrape) -> BTreeMap<String, f64> {
    scrape
        .iter()
        .filter(|(series, _)| {
            let family = metrics::family(series);
            !family.ends_with("_total")
                && (family.contains("pool")
                    || family.contains("stock")
                    || family.contains("leaves"))
        })
        .map(|(series, value)| (series.clone(), *value))
        .collect()
}
