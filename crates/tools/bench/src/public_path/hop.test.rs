use super::*;

fn cells(line: &str) -> Vec<Cell> {
    let flags = Flags::parse_from(["hop"].into_iter().chain(line.split_whitespace()));
    let load = Metered::new("load", 1).unwrap();
    let bench = Bench {
        ingress: Metered::new("ingress", 1).unwrap(),
        owner: Metered::new("owner", 1).unwrap(),
        flags,
    };
    load.runtime.block_on(bench.run()).unwrap()
}

#[test]
fn sessions_that_say_nothing_stand_and_have_their_figures() {
    let cells =
        cells("--cases held --hops tls --sessions 24 --opening 8 --stand-secs 1 --rounds 2");
    let [cell] = &cells[..] else {
        panic!("one hop was named: {cells:?}");
    };
    assert_eq!((cell.hop, cell.at_once, cell.rounds.len()), ("tls", 24, 2));
    let mut metrics = Metrics::default();
    cell.figures(&mut metrics);
    for figure in ["opened", "p50", "p99", "owner cpu", "owner standing"] {
        let name = format!("held tls/24/{figure}");
        assert!(metrics.get(&name).is_some_and(|m| m.value >= 0.0), "{name}");
    }
    let kib = |round: &Round| round.held.unwrap().session_kib;
    assert!(kib(&cell.rounds[0]).is_some() && kib(&cell.rounds[1]).is_none());
}
