#![allow(clippy::unwrap_used)]

use super::*;

/// A look `at` seconds, of processes of a PID, a name, ticks and the sleeps of two threads.
fn look(at: f64, processes: &[(u32, &str, u64, u64)]) -> String {
    let mut text = format!("{at}\n");
    for (pid, name, ticks, _) in processes {
        text += &format!("{pid} ({name}) S 1 1 1 0 -1 4194560 1 0 0 0 {ticks} 0 0 0 20 0 1 0 5\n");
    }
    for (pid, _, _, sleeps) in processes {
        text += &format!("/proc/{pid}/task/{pid}/status:voluntary_ctxt_switches:\t{sleeps}\n");
        text += &format!("/proc/{pid}/task/9{pid}/status:voluntary_ctxt_switches:\t1\n");
    }
    text
}

#[test]
fn a_program_uses_what_its_processes_did_between_the_looks() {
    let first = look(
        10.0,
        &[
            (7, "auto (cut) sel", 100, 50),
            (8, "auto (cut) sel", 0, 0),
            (9, "gone", 5, 5),
        ],
    );
    let second = look(
        40.0,
        &[
            (7, "auto (cut) sel", 130, 350),
            (8, "auto (cut) sel", 30, 300),
            (12, "cat", 9, 9),
        ],
    );
    let programs = between(&format!("{first}==\n{second}")).unwrap();
    // 60 ticks of 10 ms in 30 s are 20 thousandths of a CPU.
    let used = programs["auto (cut) sel"];
    assert!(
        (used.0 - 20.0).abs() < 1e-6 && (used.1 - 20.0).abs() < 1e-6,
        "{used:?}"
    );
    assert_eq!(
        programs.len(),
        1,
        "one look alone tells nothing: {programs:?}"
    );
    assert_eq!(between(&first), None);
}

#[test]
fn the_programs_that_use_most_come_first_as_the_mean_of_a_guest() {
    let guest = |busy: f64| {
        BTreeMap::from([
            ("busy".to_owned(), (busy, 1.0)),
            ("wakes".to_owned(), (0.0, 40.0)),
            ("rests".to_owned(), (0.0, 0.0)),
        ])
    };
    let restless = Restless::of(&[guest(10.0), guest(20.0)]);
    let names: Vec<&str> = (restless.programs.iter())
        .map(|program| program.name.as_str())
        .collect();
    assert_eq!(names, ["busy", "wakes", "rests"]);
    assert_eq!(restless.programs[0].millicores, 15.0);
    assert_eq!(restless.millicores.unwrap().max, 20);
    assert_eq!(restless.wakes_a_second.unwrap().p50, 41);
    assert_eq!(Restless::of(&[]), Restless::default());
}
