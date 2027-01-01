use clap::Parser;

use super::*;

#[derive(Parser)]
struct Flags {
    #[command(flatten)]
    args: Args,
}

fn args(line: &str) -> Args {
    Flags::parse_from(["reads"].into_iter().chain(line.split_whitespace())).args
}

#[test]
fn every_step_reads_what_the_origin_holds_and_counts_its_requests() {
    let args = args(
        "--delay-ms 1 --reads 64 --threads 2 --steps far,row,crowd,held,fill,beside \
         --fills 4 --fill-kib 64 --line-mib 4000 --late-one-in 8 --late-ms 3",
    );
    let cells = run(&args).unwrap();
    let steps: Vec<&str> = cells.iter().map(|cell| cell.step.as_str()).collect();
    assert_eq!(steps, ["far", "row", "crowd", "held", "fill", "beside"]);
    let of = |step: &str| cells.iter().find(|cell| cell.step == step).unwrap();
    assert!(of("far").requests >= Some(64), "each far read is a fetch");
    assert!(
        of("crowd").requests < Some(of("crowd").done as u64),
        "two readers of the same bytes share a fetch"
    );
    assert_eq!(of("fill").bytes, Some(64 << 10));
}

#[test]
fn a_read_whose_answer_is_late_is_asked_again_unless_told_not_to() {
    let late = "--delay-ms 1 --reads 512 --threads 2 --steps far --late-one-in 64 --late-ms 300";
    let asked = |line: &str| run(&args(line)).unwrap()[0].requests.unwrap();
    let again = asked(late);
    assert!(
        again > 512,
        "no late read was asked again: {again} requests"
    );
    assert_eq!(asked(&format!("{late} --no-hedge")), 512);
}

#[test]
fn an_answer_that_stops_is_given_up_and_asked_again() {
    let args = args(
        "--delay-ms 1 --reads 64 --threads 4 --steps far --stop-one-in 32 --no-hedge \
         --body-stall-percent 25",
    );
    let cells = run(&args).unwrap();
    // The 32nd and the 64th answer stop, and each is asked for once more.
    assert_eq!(cells[0].requests, Some(66));
    // A quarter of the 5 s that an attempt has, and not all of them.
    let slowest = cells[0].micros.unwrap().max;
    assert!((1e6..4e6).contains(&slowest), "{slowest} us");
}

#[test]
fn a_line_carries_its_bytes_one_answer_after_another() {
    let line = Line {
        rate: 1e6,
        free: Mutex::new(Instant::now()),
    };
    let begun = Instant::now();
    line.carry(250_000);
    let arrived = line.carry(250_000);
    let took = arrived.duration_since(begun);
    assert!(took >= Duration::from_millis(499), "{took:?}");
}

#[test]
fn a_run_takes_the_settings_it_names_and_the_process_s_own_for_the_others() {
    let chosen = args("--window-kib 1024 --background-budget 64 --no-hedge").chosen;
    let (broker, engine) = (chosen.broker(), chosen.engine());
    assert_eq!((broker.max_window_bytes, broker.hedge), (1 << 20, false));
    assert_eq!(engine.scheduler.background_budget, 64);
    let own = EngineSettings::default();
    assert_eq!(engine.window_budget, own.window_budget);
    assert_eq!(
        engine.scheduler.demand_ceiling,
        own.scheduler.demand_ceiling
    );
}
