use super::*;

fn process(proc_dir: &Path, pid: i32, name: &str, state: char, group: i32, session: i32) {
    let dir = proc_dir.join(pid.to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let stat = format!("{pid} ({name}) {state} 1 {group} {session} 34816 77 4194304 0 0");
    std::fs::write(dir.join("stat"), stat).unwrap();
}

#[test]
fn a_process_s_session_is_read_past_any_name() {
    assert_eq!(
        session_of("7 (sh) S 1 7 7 34816 7 4194304"),
        Some(('S', 7, 7))
    );
    assert_eq!(session_of("8 (a) R 1 2 3) R 1 8 7 0"), Some(('R', 8, 7)));
    assert_eq!(session_of("8 (sh) S 1 8"), None);
    assert_eq!(session_of(""), None);
}

#[test]
fn every_process_of_the_session_is_ended_with_those_born_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let proc_dir = dir.path();
    std::fs::create_dir(proc_dir.join("self")).unwrap();
    process(proc_dir, 7, "sh", 'S', 7, 7);
    process(proc_dir, 8, "a job", 'S', 8, 7);
    process(proc_dir, 9, "ended", 'Z', 9, 7);
    process(proc_dir, 10, "another's", 'S', 10, 10);
    let mut order = Vec::new();
    let ended = end_members(proc_dir, 7, |pid| {
        if order.is_empty() {
            process(proc_dir, 11, "late", 'R', 8, 7);
        }
        order.push(pid);
        true
    });
    order.sort_unstable();
    assert_eq!(order, [7, 8, 11]);
    assert_eq!(ended, 3);
    // One that cannot be ended is not looked at for ever.
    assert_eq!(end_members(proc_dir, 10, |_| false), 0);
    assert_eq!(end_members(&proc_dir.join("none"), 7, |_| true), 0);
}

#[test]
fn what_a_command_left_in_its_group_is_found_and_a_number_that_was_given_again_is_seen() {
    let dir = tempfile::tempdir().unwrap();
    let proc_dir = dir.path();
    // The leader 20 is gone; its group lies in the agent's session.
    process(proc_dir, 21, "server", 'S', 20, 1);
    process(proc_dir, 22, "beside", 'S', 22, 1);
    assert!(is_free(proc_dir, 20));
    let mut order = Vec::new();
    end_members(proc_dir, 20, |pid| {
        order.push(pid);
        true
    });
    assert_eq!(order, [21]);
    process(proc_dir, 20, "another", 'S', 20, 1);
    assert!(!is_free(proc_dir, 20));
}
