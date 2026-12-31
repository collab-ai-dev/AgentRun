use serde_json::json;

use super::*;

fn recording() -> Arc<Recording> {
    let step = |gap_ms, recorded_ms, command: &str| Step {
        gap_ms,
        recorded_ms,
        kind: "look".to_owned(),
        command: command.to_owned(),
    };
    Arc::new(Recording {
        name: "set/task/attempt_1".to_owned(),
        steps: vec![
            step(1_000, 500, "ls"),
            step(4_000, 2_500, "make"),
            step(5_000, 2_000, "cat"),
        ],
    })
}

fn due(player: &Player) -> f64 {
    player.upcoming().unwrap().2.as_secs_f64()
}

#[test]
fn a_sandbox_plays_its_calls_in_order_at_the_recorded_pauses() {
    let mut player = Player::begin(recording(), None, 0.0, ms(10_000));
    assert_eq!(due(&player), 11.0);
    // The call took 0.1 s and was recorded with 0.5: the pause counts from the later end.
    player.made(ms(11_000), ms(11_100));
    let (number, step, at) = player.upcoming().unwrap();
    assert_eq!((number, step.command.as_str()), (1, "make"));
    assert_eq!(at, ms(15_500));
    // One that takes longer than recorded moves what follows it.
    player.made(ms(15_500), ms(20_000));
    assert_eq!(due(&player), 25.0);
    player.made(ms(25_000), ms(27_000));
    assert_eq!(player.upcoming(), None);
}

#[test]
fn a_life_stretches_the_pauses_and_not_the_calls() {
    // 10 s of pauses and 5 s of calls in a life of 25 s: each pause is twice as long.
    let mut player = Player::begin(recording(), Some(25.0), 0.0, Duration::ZERO);
    assert_eq!(due(&player), 2.0);
    player.made(ms(2_000), ms(2_500));
    assert_eq!(due(&player), 10.5);
    // A life that is shorter than the calls leaves no pause.
    let short = Player::begin(recording(), Some(1.0), 0.5, Duration::ZERO);
    assert_eq!(due(&short), 2.5);
}

#[test]
fn sandboxes_created_together_start_at_parts_of_their_own() {
    let half = Player::begin(recording(), None, 0.5, Duration::ZERO);
    assert_eq!(due(&half), 7.5 + 1.0);
}

#[test]
fn the_time_between_two_windows_is_no_part_of_the_replay() {
    let mut player = Player::begin(recording(), None, 0.0, Duration::ZERO);
    player.stand(ms(600));
    player.resume(ms(60_600));
    assert_eq!(due(&player), 61.0);
    // It stood once: a second opening moves nothing.
    player.resume(ms(70_000));
    assert_eq!(due(&player), 61.0);
}

#[test]
fn recordings_are_read_for_each_template_and_an_empty_one_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let step = json!({"gap_ms": 1, "recorded_ms": 2, "kind": "test", "command": "true"});
    let write = |id: &str, body: serde_json::Value| {
        std::fs::write(dir.path().join(format!("{id}.json")), body.to_string()).unwrap();
    };
    let named = |name: &str| json!({"name": name, "steps": [step]});
    write("17", json!([named("a"), named("b")]));
    write("18", json!([]));
    write("19", json!([{"name": "a", "steps": []}]));
    write("20", json!([{"name": "a", "steps": [step], "note": 1}]));
    let read = Recordings::read(dir.path(), ["17"].into_iter()).unwrap();
    let turns: Vec<String> = (0..3)
        .map(|turn| read.of_turn("17", turn).unwrap().name.clone())
        .collect();
    assert_eq!(turns, ["a", "b", "a"]);
    assert_eq!(read.of_turn("18", 0), None);
    for bad in ["18", "19", "20", "21"] {
        assert!(
            Recordings::read(dir.path(), [bad].into_iter()).is_err(),
            "{bad}"
        );
    }
}
