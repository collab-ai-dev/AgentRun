//! The stocks a level reads: the warm stock it builds and waits for through the warm profile's
//! route, the warm stock no level may run beside, and the node's own stocks it records at the
//! start from the metrics. No level waits for a full process pool: the reference does not.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::levels::error::{NodeSnafu, Result, TimeoutSnafu};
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

/// The warm profiles of `stock` (each profile's name and the stock it holds or builds) that hold
/// or build stock, but `own`, the run's own profile.
pub fn held_elsewhere<'s>(stock: &'s [(String, u64)], own: Option<&str>) -> Vec<&'s (String, u64)> {
    stock
        .iter()
        .filter(|(name, held)| *held > 0 && Some(name.as_str()) != own)
        .collect()
}

/// Fails the run where warm stock other than `own` is held or being built: a level runs beside
/// no stock it does not take, whose builds would run beside its samples.
pub async fn require_no_stock(node: &Node, own: Option<&str>) -> Result<()> {
    let stock = node.warm_stock().await?;
    let held = held_elsewhere(&stock, own);
    if held.is_empty() {
        return Ok(());
    }
    NodeSnafu {
        what: "the no-stock check before the level",
        reason: format!(
            "warm stock is held or being built beside the level: {}",
            held.iter()
                .map(|(name, count)| format!("{name} ({count})"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
    .fail()
}

/// The ready processes of the node's process pool, every jail summed; `None` where the scrape
/// holds no pool series.
pub fn pool_available(scrape: &Scrape) -> Option<f64> {
    scrape
        .keys()
        .any(|series| metrics::family(series) == metrics::POOL_AVAILABLE)
        .then(|| metrics::total(scrape, metrics::POOL_AVAILABLE))
}

#[cfg(test)]
#[path = "stock.test.rs"]
mod tests;
