use clap::Parser;

use super::*;

#[derive(Debug, Parser)]
struct Cli {
    #[command(flatten)]
    args: Args,
}

fn args(words: &[&str]) -> Args {
    Cli::parse_from([&["bench"], words].concat()).args
}

#[test]
fn a_run_without_samples_is_refused() {
    assert!(args(&[]).check().is_ok());
    assert_eq!(args(&[]).argv, ["/bin/true"]);
    assert!(args(&["--samples", "0"]).check().is_err());
}

#[test]
fn the_confined_kinds_need_a_user_who_is_not_root() {
    assert!(args(&["--user", "nobody", "--confined"]).confined);
    assert!(Cli::try_parse_from(["bench", "--confined"]).is_err());
}

#[test]
fn each_kind_has_its_figures_and_a_refused_one_has_none() {
    let samples = BTreeMap::from([
        ("kept".to_owned(), vec![1.0, 2.0, 3.0]),
        ("new/connect".to_owned(), vec![4.0]),
    ]);
    let refused = vec![Refused {
        kind: "terminal",
        reason: "no terminal".to_owned(),
    }];
    let report = report(&args(&[]), samples, refused);
    let mut metrics = Metrics::default();
    (&report).figures(&mut metrics);
    assert_eq!(metrics.get("kept/p50").map(|m| m.value), Some(2.0));
    assert_eq!(metrics.get("new/connect/p90").map(|m| m.value), Some(4.0));
    assert!(metrics.get("terminal/p50").is_none());
    assert!(report.text().contains("new/connect"));
    assert!(ended_with(0).is_ok());
    assert!(ended_with(1).is_err());
}
