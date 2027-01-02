use std::collections::HashSet;

use clap::Parser;

use super::*;

#[derive(Parser)]
struct Flags {
    #[command(flatten)]
    plan: Plan,
}

fn plan(flags: &[&str]) -> Plan {
    Flags::parse_from([&["bench"], flags].concat()).plan
}

#[test]
fn all_loads_play_unless_some_are_named() {
    let all = plan(&[]).loads();
    assert_eq!(all.len(), 16);
    assert_eq!(all.iter().collect::<HashSet<_>>().len(), all.len());
    let named = plan(&["--loads", "burst,host-ends"]).loads();
    assert_eq!(named, [Load::Burst, Load::HostEnds]);
}

#[test]
fn a_message_that_took_too_long_is_wrong() {
    let did = |millis: &[u64]| {
        let each = millis.iter().map(|one| Duration::from_millis(*one));
        Did::moved(1, 0, each.collect()).within(500).wrong
    };
    assert!(did(&[]).is_empty());
    assert!(did(&[1, 500]).is_empty());
    assert_eq!(did(&[1, 501, 2]).len(), 1);
}

#[test]
fn a_rate_is_told_of_the_loads_that_move_bytes_alone() {
    let told = |load| {
        let mut metrics = Metrics::default();
        Told {
            load,
            streams: 4,
            bytes: 256 << 20,
            millis: 500.0,
            micros: None,
            received_interrupts: 3,
            sent_interrupts: 4,
            descriptors_before: 50,
            descriptors_most: 54,
            wrong: Vec::new(),
        }
        .figures(&mut metrics);
        metrics
    };
    let up = told(Load::UpFour);
    assert_eq!(up.get("up-four/mib_per_s").unwrap().value, 512.0);
    assert_eq!(up.get("up-four/interrupts").unwrap().value, 7.0);
    assert!(up.get("up-four/p50").is_none());
    assert!(told(Load::Burst).get("burst/mib_per_s").is_none());
}

/// A guest that gives back what it gets, without a device between.
#[test]
fn a_round_hears_each_message_back_and_refuses_another() {
    let (ours, mut theirs) = UnixStream::pair().unwrap();
    let echo = std::thread::spawn(move || {
        let mut message = [0; MESSAGE];
        theirs.read_exact(&mut message).unwrap();
        theirs.write_all(&message).unwrap();
        theirs.read_exact(&mut message).unwrap();
        theirs.write_all(&[0; MESSAGE]).unwrap();
    });
    let mut streams = [ours];
    round(&mut streams).unwrap();
    assert!(round(&mut streams).is_err());
    echo.join().unwrap();
}

#[test]
fn bytes_that_did_not_come_are_an_error() {
    assert_eq!(all(5, 5).unwrap(), 5);
    assert!(all(4, 5).unwrap_err().to_string().contains("4 of 5 bytes"));
}
