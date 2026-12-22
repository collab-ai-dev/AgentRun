#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

#[test]
fn every_part_runs_on_every_number_of_threads() {
    let report = run(&ThreadsArgs {
        nodes: 40,
        threads: vec![1, 2],
        tenants: 3,
        millis: 20,
    })
    .unwrap();
    let ran: Vec<(&str, usize)> = report
        .raced
        .iter()
        .map(|of| (of.part, of.threads))
        .collect();
    assert_eq!(
        ran,
        [
            ("rank", 1),
            ("rank beside reports", 1),
            ("rank", 2),
            ("rank beside reports", 2),
            ("take", 1),
            ("take beside reports", 1),
            ("take", 2),
            ("take beside reports", 2),
            ("count a key's stock", 1),
            ("report", 1),
            ("report", 2),
        ]
    );
    for of in &report.raced {
        assert!(of.per_second > 0.0 && of.us.max > 0.0, "{of:?}");
        let beside = of.part.contains("beside") || of.part == "report";
        assert_eq!(of.beside_per_second.is_some(), beside);
    }
    let refused = run(&ThreadsArgs {
        nodes: 40,
        threads: vec![0],
        tenants: 3,
        millis: 20,
    });
    assert!(refused.is_err());
}
