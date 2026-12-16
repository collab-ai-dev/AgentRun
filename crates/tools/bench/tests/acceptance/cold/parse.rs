//! The text exposition a node's processes serve, read into series: each line's family, labels
//! and value. The cold restores read two scrapes of each node — the control process's and the
//! remote process's — and merge them before they take what moved.

use std::collections::BTreeMap;

/// One series of a scrape.
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub family: String,
    pub labels: BTreeMap<String, String>,
    pub value: f64,
}

/// A scrape: its series, in the order served.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scrape(pub Vec<Series>);

/// The labels of `{a="x",b="y"}`'s inside, with `\"`, `\\` and `\n` unescaped; none where the
/// text is not a label set.
fn labels(text: &str) -> Option<BTreeMap<String, String>> {
    let mut labels = BTreeMap::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let (name, after) = rest.split_once('=')?;
        let after = after.strip_prefix('"')?;
        let mut value = String::new();
        let mut chars = after.char_indices();
        let end = loop {
            let (at, c) = chars.next()?;
            match c {
                '"' => break at,
                '\\' => match chars.next()?.1 {
                    'n' => value.push('\n'),
                    other => value.push(other),
                },
                other => value.push(other),
            }
        };
        labels.insert(name.trim().to_owned(), value);
        rest = after[end + 1..].trim_start();
        rest = rest.strip_prefix(',').unwrap_or(rest).trim_start();
    }
    Some(labels)
}

/// The series of one exposition line; none for a comment, a blank or a line that does not parse.
fn series(line: &str) -> Option<Series> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let (family, labels, rest) = match line.find('{') {
        Some(open) => {
            let close = line[open..].rfind('}')? + open;
            (
                &line[..open],
                labels(&line[open + 1..close])?,
                &line[close + 1..],
            )
        }
        None => {
            let (family, rest) = line.split_once([' ', '\t'])?;
            (family, BTreeMap::new(), rest)
        }
    };
    let value = rest.split_whitespace().next()?;
    let value = match value {
        "+Inf" => f64::INFINITY,
        "-Inf" => f64::NEG_INFINITY,
        other => other.parse().ok()?,
    };
    Some(Series {
        family: family.trim().to_owned(),
        labels,
        value,
    })
}

impl Scrape {
    /// The series of `text`.
    pub fn parse(text: &str) -> Scrape {
        Scrape(text.lines().filter_map(series).collect())
    }

    /// The control process's scrape and the remote process's, as one: the two processes update
    /// disjoint families, and a family both served is summed.
    pub fn merge(mut self, other: Scrape) -> Scrape {
        self.0.extend(other.0);
        self
    }

    /// Whether any series of a family that starts with `prefix` is served.
    pub fn serves(&self, prefix: &str) -> bool {
        self.0
            .iter()
            .any(|series| series.family.starts_with(prefix))
    }

    /// The sum of every series of `family`.
    pub fn sum(&self, family: &str) -> f64 {
        self.0
            .iter()
            .filter(|series| series.family == family)
            .map(|series| series.value)
            .sum()
    }

    /// The sums of `family` by its label `label`; a series without it counts under `""`.
    pub fn by(&self, family: &str, label: &str) -> BTreeMap<String, f64> {
        let mut sums = BTreeMap::new();
        for series in self.0.iter().filter(|series| series.family == family) {
            let key = series.labels.get(label).cloned().unwrap_or_default();
            *sums.entry(key).or_insert(0.0) += series.value;
        }
        sums
    }

    /// What `family` moved by from `before`, by its label `label`, keeping only what moved.
    pub fn moved_by(&self, before: &Scrape, family: &str, label: &str) -> BTreeMap<String, f64> {
        let earlier = before.by(family, label);
        self.by(family, label)
            .into_iter()
            .map(|(key, value)| {
                let moved = value - earlier.get(&key).copied().unwrap_or(0.0);
                (key, moved)
            })
            .filter(|(_, moved)| *moved != 0.0)
            .collect()
    }

    /// What `family` moved by in all from `before`.
    pub fn moved(&self, before: &Scrape, family: &str) -> f64 {
        self.sum(family) - before.sum(family)
    }
}

/// The parse's own check: a scrape of each shape the processes serve reads back as written.
pub fn self_check() -> Result<(), String> {
    let control = Scrape::parse(
        "# HELP agentrun_restores_refused_total Restores refused.\n\
         # TYPE agentrun_restores_refused_total counter\n\
         agentrun_restores_refused_total{reason=\"gate\"} 2\n\
         agentrun_restores_refused_total{reason=\"slots\"} 3\n\
         agentrun_restores_held_peak 17\n",
    );
    let remote = Scrape::parse(
        "agentrun_remote_fetched_bytes_total{kind=\"memory\"} 4096\n\
         agentrun_remote_fetched_bytes_total{kind=\"rootfs\"} 1.5e3\n\
         agentrun_remote_ublk_read_pool_wait_seconds_bucket{le=\"+Inf\"} 9\n\
         agentrun_odd{note=\"a \\\"quoted\\\", comma\"} 1\n\
         not a series\n",
    );
    let merged = control.clone().merge(remote);
    let check = |ok: bool, what: &str| {
        if ok {
            Ok(())
        } else {
            Err(format!("the scrape parse: {what}: {merged:?}"))
        }
    };
    check(merged.0.len() == 7, "seven series")?;
    check(
        merged.sum("agentrun_restores_refused_total") == 5.0,
        "a family's sum",
    )?;
    check(
        merged.by("agentrun_remote_fetched_bytes_total", "kind")
            == BTreeMap::from([("memory".to_owned(), 4096.0), ("rootfs".to_owned(), 1500.0)]),
        "a family by its label",
    )?;
    check(
        merged.0.iter().any(|series| {
            series.family == "agentrun_odd"
                && series.labels.get("note").map(String::as_str) == Some("a \"quoted\", comma")
        }),
        "an escaped label",
    )?;
    check(
        merged.serves("agentrun_remote_"),
        "the remote families are served",
    )?;
    check(
        !control.serves("agentrun_remote_"),
        "the control scrape serves none",
    )?;
    // Only the series the later scrape serves are read: a vanished one is not counted.
    let later = Scrape::parse("agentrun_restores_refused_total{reason=\"gate\"} 4\n");
    check(
        later.moved_by(&control, "agentrun_restores_refused_total", "reason")
            == BTreeMap::from([("gate".to_owned(), 2.0)]),
        "what moved by a label",
    )?;
    Ok(())
}
