use std::collections::BTreeMap;
use std::process::Command;

use super::*;
use crate::density::draw::Draws;

const SECOND: Duration = Duration::from_secs(1);

#[test]
fn a_mix_is_of_a_hundred_and_every_kind_is_drawn_at_its_share() {
    for (name, shares) in NAMED {
        assert_eq!(shares.iter().sum::<u32>(), 100, "{name}");
        let mix: Mix = name.parse().unwrap();
        let mut draws = Draws::of(1, 2);
        let mut drawn: BTreeMap<Kind, u32> = BTreeMap::new();
        for _ in 0..100_000 {
            *drawn.entry(mix.pick(draws.percent())).or_default() += 1;
        }
        for (kind, share) in Kind::ALL.into_iter().zip(shares) {
            let seen = drawn.get(&kind).copied().unwrap_or(0);
            assert!(
                seen.abs_diff(share * 1_000) < 700,
                "{name}: {} was drawn {seen} times of 100,000 at a share of {share}",
                kind.as_str()
            );
        }
        assert_eq!(mix.kinds().count(), drawn.len(), "{name}");
    }
}

#[test]
fn a_mix_is_given_by_its_name_or_by_its_shares() {
    let own: Mix = "look=90,write=10".parse().unwrap();
    assert_eq!(own.kinds().collect::<Vec<_>>(), [Kind::Look, Kind::Write]);
    assert_eq!((own.pick(89), own.pick(90)), (Kind::Look, Kind::Write));
    for bad in [
        "",
        "busy",
        "look=90",
        "look=90,sleep=10",
        "look=x",
        "look=101",
    ] {
        assert!(bad.parse::<Mix>().is_err(), "{bad:?}");
    }
}

#[test]
fn every_command_is_whole_bash() {
    for kind in Kind::ALL {
        let checked = Command::new("bash")
            .args(["-n", "-c", &command(kind, 7)])
            .output()
            .unwrap();
        assert!(
            checked.status.success(),
            "{}: {}",
            kind.as_str(),
            String::from_utf8_lossy(&checked.stderr)
        );
    }
}

#[test]
fn a_command_that_ends_its_shell_still_tells_its_time_and_its_status() {
    let ran = Command::new("bash")
        .args(["-c", &timed("cd /; printf 'no newline at the end'; exit 3")])
        .output()
        .unwrap();
    // The shell's clock is one of bash 5.
    if !String::from_utf8_lossy(&ran.stderr).is_empty() {
        return;
    }
    let output = String::from_utf8(ran.stdout).unwrap();
    let (_, exit) = marked(&output, 60 * SECOND).unwrap();
    assert_eq!(exit, 3);
}

#[test]
fn a_command_names_its_session_once_the_sandbox_has_one() {
    let first: Value = serde_json::from_str(&request("true", None)).unwrap();
    assert_eq!(first, json!({"command": "true"}));
    let later: Value = serde_json::from_str(&request("true", Some("s1"))).unwrap();
    assert_eq!(later["session_id"], "s1");
}

fn answer(status: &str, output: &str) -> Vec<u8> {
    json!({"success": true, "data": {
        "session_id": "s1", "status": status, "exit_code": 0, "stdout": output
    }})
    .to_string()
    .into_bytes()
}

#[test]
fn an_answer_is_the_commands_own_time_and_its_session() {
    let body = answer("completed", "@@activity 1 1\nmore\n@@activity 11300 0\r\n");
    assert_eq!(
        answered(&body, SECOND).unwrap(),
        Answered {
            guest_us: 11_300,
            exit: 0,
            session: Some("s1".to_owned()),
        }
    );
    for (body, why) in [
        (answer("completed", "done\n"), "no time"),
        (answer("running", "\n@@activity 5 0\n"), "running"),
        (answer("completed", "\n@@activity five 0\n"), "parse"),
        (answer("completed", "\n@@activity 5\n"), "parse"),
        (b"{\"success\": false}".to_vec(), "no success"),
        (b"{\"success\": true}".to_vec(), "no status"),
        (b"gone".to_vec(), "no JSON"),
    ] {
        let error = answered(&body, SECOND).unwrap_err();
        assert!(error.contains(why), "{error}");
    }
}

#[test]
fn a_time_that_the_call_did_not_take_is_a_clock_that_moved() {
    for (took, holds) in [(1_004_000, true), (1_006_000, false), (-1, false)] {
        let read = marked(&format!("\n@@activity {took} 0\n"), SECOND);
        assert_eq!(read.is_ok(), holds, "{took}: {read:?}");
        if let Err(error) = read {
            assert_eq!(error, "the guest's clock moved");
        }
    }
}

#[test]
fn the_digest_names_the_commands() {
    assert_eq!(digest(), digest());
    assert_eq!(digest().len(), 64);
}
