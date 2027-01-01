use super::*;

/// What the session of this machine is depends on who uses it: the list is read, and is a list.
#[test]
fn the_sessions_are_read_without_a_grant() {
    if let Some(sessions) = sessions() {
        assert!(any_locked(&sessions).is_some());
    }
    let _ = on_screen_is_locked();
}
