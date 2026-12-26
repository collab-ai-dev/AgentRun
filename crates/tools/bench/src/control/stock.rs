//! `stock`: patterns of takes against two rules that refill a key's warm stock: the product's own,
//! which keeps a count, and one that keeps what the arrival rate of the last minutes asks for.
//!
//! The product refills in two places. The API server that served a take builds its replacement at
//! once, 64 at a time; the warm controller creates a shortfall that stood for a round. A replica
//! that fails its refill leaves it to the controller: `--failed-refills` says one in how many.
//!
//! Time is counted in seconds and nothing is random but the patterns, which a seed fixes: two runs
//! answer the same numbers on any host. A miss is a create that found no stock and boots; an idle
//! unit-second is one stocked sandbox that waits for one second.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;

use agentrun_bench::head::{Figures, Metrics};
use agentrun_cp_admin::warm::plan::{Backoff, KeyInputs, Rules, plan_key};
use serde::Serialize;
use snafu::ResultExt as _;

use crate::error::{IoSnafu, Result, refuse};

/// How long the takes of a generated pattern go on.
const HOURS: u64 = 4;

#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Args {
    /// The count of the profile: what the count rule keeps, and the most the rate rule may.
    #[arg(long, value_delimiter = ',', default_values_t = [4u64, 16])]
    counts: Vec<u64>,
    /// The seconds between two rounds of the controller.
    #[arg(long, default_value_t = 10)]
    interval_secs: u64,
    /// The seconds from a create of the controller to stock that can be taken.
    #[arg(long, default_value_t = 4)]
    build_secs: u64,
    /// One in so many refills after a take fails, and the controller catches it; 0 is none.
    #[arg(long, default_value_t = 0)]
    failed_refills: u64,
    /// How far back the rate rule looks.
    #[arg(long, default_value_t = 300)]
    window_secs: u64,
    /// A recorded pattern instead of the generated ones: the second of one take on each line.
    #[arg(long, value_name = "FILE")]
    takes: Option<PathBuf>,
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// One count alone. Every run is judged, for its numbers are the same on any host.
    #[arg(long)]
    check: bool,
    /// The count rule creates nothing: the run must call itself unsound.
    #[arg(long, hide = true)]
    broken: bool,
}

/// What a rule made of a pattern.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Outcome {
    pattern: String,
    rule: &'static str,
    count: u64,
    takes: u64,
    misses: u64,
    idle_unit_seconds: u64,
    created: u64,
    /// Stock that the rule ended because it was above its target.
    ended: u64,
    /// Stock that was there or being built when the pattern ended.
    left: u64,
    most_held: u64,
}

#[derive(Debug, Serialize)]
pub(crate) struct Report {
    interval_secs: u64,
    build_secs: u64,
    window_secs: u64,
    outcomes: Vec<Outcome>,
    pub(crate) unsound: Vec<String>,
}

impl Figures for Report {
    fn figures(&self, metrics: &mut Metrics) {
        for of in &self.outcomes {
            let name = |figure: &str| format!("{}/{}/{}/{figure}", of.pattern, of.count, of.rule);
            metrics.lower(name("misses"), Some(of.misses as f64), "takes");
            metrics.lower(
                name("idle"),
                Some(of.idle_unit_seconds as f64),
                "unit-seconds",
            );
        }
    }
}

impl Report {
    pub(crate) fn text(&self) -> String {
        let mut text =
            "pattern     count  rule      takes   misses   miss %   idle unit-s   created   ended"
                .to_owned();
        for of in &self.outcomes {
            let share = 100.0 * of.misses as f64 / of.takes.max(1) as f64;
            text += &format!(
                "\n{:<12}{:>5}  {:<7}{:>8}{:>9}{share:>9.1}{:>14}{:>10}{:>8}",
                of.pattern,
                of.count,
                of.rule,
                of.takes,
                of.misses,
                of.idle_unit_seconds,
                of.created,
                of.ended
            );
        }
        text
    }
}

/// Numbers that only the seed decides (SplitMix64).
struct Draws(u64);

impl Draws {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Whether something that happens once in `seconds` happens in this one.
    fn once_in(&mut self, seconds: f64) -> bool {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64 * seconds < 1.0
    }
}

/// The takes of each second, by the pattern's name.
fn patterns(seed: u64) -> Vec<(String, Vec<u64>)> {
    let seconds = HOURS * 3600;
    let mut draws = Draws(seed);
    let mut made = |name: &str, takes: &mut dyn FnMut(u64, &mut Draws) -> u64| {
        let each = (0..seconds)
            .map(|second| takes(second, &mut draws))
            .collect();
        (name.to_owned(), each)
    };
    vec![
        // One user now and then.
        made("quiet", &mut |_, draws| u64::from(draws.once_in(600.0))),
        made("steady", &mut |_, draws| u64::from(draws.once_in(5.0))),
        // An evaluation that starts 12 at once every ten minutes.
        made("bursts", &mut |second, _| {
            if second % 600 == 300 { 12 } else { 0 }
        }),
        // A morning: from a take in two minutes to one in two seconds.
        made("ramp", &mut |second, draws| {
            let share = second as f64 / seconds as f64;
            u64::from(draws.once_in(120.0 * (2.0 / 120.0_f64).powf(share)))
        }),
        // Every client comes back at once after an hour of nothing.
        made("storm", &mut |second, draws| match second {
            0..3600 => 0,
            3600..3660 => 1,
            _ => u64::from(draws.once_in(30.0)),
        }),
    ]
}

/// The recorded takes of a file, as takes of each second.
fn recorded(path: &std::path::Path) -> Result<Vec<u64>> {
    let text = std::fs::read_to_string(path).context(IoSnafu {
        what: "reading the recorded takes",
    })?;
    let mut by_second: BTreeMap<u64, u64> = BTreeMap::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        match line.parse::<f64>() {
            Ok(at) if (0.0..=31_536_000.0).contains(&at) => {
                *by_second.entry(at as u64).or_default() += 1
            }
            _ => return refuse(format!("a recorded take is no second of a year: {line:?}")),
        }
    }
    let Some(last) = by_second.keys().last() else {
        return refuse("the file records no take");
    };
    Ok((0..=*last)
        .map(|second| by_second.get(&second).copied().unwrap_or(0))
        .collect())
}

/// A rule: what it wants created and ended in a round.
trait Rule {
    fn name(&self) -> &'static str;
    fn round(&mut self, now: u64, held: Held) -> (u64, u64);
    /// A create took stock; `held` is what is left of it. Whether its replacement is built at once.
    fn taken(&mut self, held: Held) -> bool;
    /// A create came at `now`, whether it found stock or not.
    fn came(&mut self, _now: u64) {}
}

#[derive(Clone, Copy, Debug)]
struct Held {
    ready: u64,
    building: u64,
}

/// The refills one replica builds at once.
const REFILLS_AT_ONCE: u64 = 64;

/// The product's rule. The controller's half is production's own code.
struct Count {
    count: u64,
    interval_secs: u64,
    failed_refills: u64,
    short_at: Option<u64>,
    refills: u64,
    creates: bool,
}

impl Rule for Count {
    fn name(&self) -> &'static str {
        "count"
    }

    fn round(&mut self, now: u64, held: Held) -> (u64, u64) {
        let total = held.ready + held.building;
        let inputs = KeyInputs {
            count: self.count,
            floor: self.count,
            ready: held.ready,
            creating: held.building,
            is_standing: self.short_at == Some(total),
            backoff: Backoff::default(),
            ..KeyInputs::default()
        };
        let plan = plan_key(
            inputs,
            &Rules {
                now_ms: i64::try_from(now * 1_000).unwrap_or(i64::MAX),
                max_idle_age_secs: 0,
                renewal_secs: 2 * self.interval_secs,
            },
        );
        self.short_at = (total < self.count).then_some(total);
        (if self.creates { plan.create } else { 0 }, plan.surplus)
    }

    fn taken(&mut self, held: Held) -> bool {
        if !self.creates
            || held.ready + held.building >= self.count
            || held.building >= REFILLS_AT_ONCE
        {
            return false;
        }
        self.refills += 1;
        self.failed_refills == 0 || !self.refills.is_multiple_of(self.failed_refills)
    }
}

/// Keeps what arrives while a refill runs, by the rate of the last window, and three times its
/// spread, up to the profile's count.
struct Rate {
    count: u64,
    lead_secs: u64,
    window_secs: u64,
    taken: VecDeque<u64>,
}

impl Rule for Rate {
    fn name(&self) -> &'static str {
        "rate"
    }

    fn round(&mut self, now: u64, held: Held) -> (u64, u64) {
        while self
            .taken
            .front()
            .is_some_and(|at| at + self.window_secs <= now)
        {
            self.taken.pop_front();
        }
        let arrive = self.taken.len() as f64 * self.lead_secs as f64 / self.window_secs as f64;
        let target = ((arrive + 3.0 * arrive.sqrt()).ceil() as u64).min(self.count);
        let total = held.ready + held.building;
        (
            target.saturating_sub(total),
            held.ready.saturating_sub(target),
        )
    }

    fn taken(&mut self, _: Held) -> bool {
        false
    }

    fn came(&mut self, now: u64) {
        self.taken.push_back(now);
    }
}

/// Plays a pattern against a rule. The stock is full when it begins, as a profile's is.
fn play(pattern: &str, takes: &[u64], count: u64, rule: &mut dyn Rule, args: &Args) -> Outcome {
    let mut of = Outcome {
        pattern: pattern.to_owned(),
        rule: rule.name(),
        count,
        ..Outcome::default()
    };
    let mut ready = count;
    of.created = count;
    let mut building: VecDeque<u64> = VecDeque::new();
    for (now, wanted) in (0u64..).zip(takes) {
        while building.front().is_some_and(|at| *at <= now) {
            building.pop_front();
            ready += 1;
        }
        for _ in 0..*wanted {
            of.takes += 1;
            rule.came(now);
            if ready == 0 {
                of.misses += 1;
                continue;
            }
            ready -= 1;
            let held = Held {
                ready,
                building: building.len() as u64,
            };
            if rule.taken(held) {
                building.push_back(now + args.build_secs);
                of.created += 1;
            }
        }
        if now % args.interval_secs == 0 {
            let held = Held {
                ready,
                building: building.len() as u64,
            };
            let (create, end) = rule.round(now, held);
            building.extend(std::iter::repeat_n(now + args.build_secs, create as usize));
            of.created += create;
            let end = end.min(ready);
            ready -= end;
            of.ended += end;
        }
        of.idle_unit_seconds += ready;
        of.most_held = of.most_held.max(ready + building.len() as u64);
    }
    of.left = ready + building.len() as u64;
    of
}

pub(crate) fn run(args: &Args) -> Result<Report> {
    let mut args = args.clone();
    if args.check {
        args.counts.truncate(1);
    }
    let args = &args;
    if args.interval_secs == 0
        || args.window_secs == 0
        || args.counts.contains(&0)
        || args.counts.is_empty()
    {
        return refuse("--counts, --interval-secs and --window-secs are above 0");
    }
    let played = match &args.takes {
        Some(path) => vec![("recorded".to_owned(), recorded(path)?)],
        None => patterns(args.seed),
    };
    let mut report = Report {
        interval_secs: args.interval_secs,
        build_secs: args.build_secs,
        window_secs: args.window_secs,
        outcomes: Vec::new(),
        unsound: Vec::new(),
    };
    for (pattern, takes) in &played {
        for count in &args.counts {
            let mut by_count = Count {
                count: *count,
                interval_secs: args.interval_secs,
                failed_refills: args.failed_refills,
                short_at: None,
                refills: 0,
                creates: !args.broken,
            };
            let mut by_rate = Rate {
                count: *count,
                lead_secs: args.interval_secs + args.build_secs,
                window_secs: args.window_secs,
                taken: VecDeque::new(),
            };
            let rules: [&mut dyn Rule; 2] = [&mut by_count, &mut by_rate];
            for rule in rules {
                report
                    .outcomes
                    .push(play(pattern, takes, *count, rule, args));
            }
        }
    }
    for of in &report.outcomes {
        report.unsound.extend(
            wrong(of)
                .into_iter()
                .map(|what| format!("{} against {} of {}: {what}", of.pattern, of.rule, of.count)),
        );
    }
    Ok(report)
}

/// What no sound run answers.
fn wrong(of: &Outcome) -> Vec<String> {
    let mut wrong = Vec::new();
    let served = of.takes - of.misses;
    if of.created != served + of.ended + of.left {
        wrong.push(format!(
            "{} units were created, and {} are accounted for",
            of.created,
            served + of.ended + of.left
        ));
    }
    if of.most_held > of.count {
        wrong.push(format!("{} units were held at once", of.most_held));
    }
    if of.rule == "count" && of.takes > of.count && of.created == of.count {
        wrong.push("nothing was refilled".to_owned());
    }
    wrong
}

#[cfg(test)]
#[path = "stock.test.rs"]
mod tests;
