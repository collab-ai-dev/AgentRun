use super::*;

#[test]
fn the_initial_size_prefers_the_options_then_the_terminal() {
    assert_eq!(initial_size(None, None, None), (24, 80));
    assert_eq!(initial_size(None, None, Some((50, 200))), (50, 200));
    assert_eq!(initial_size(Some(30), None, Some((50, 200))), (30, 200));
    assert_eq!(initial_size(Some(30), Some(90), Some((50, 200))), (30, 90));
    assert_eq!(initial_size(Some(0), Some(0), None), (24, 80));
}

#[test]
fn raw_mode_leaves_a_non_terminal_alone() {
    // Under the test harness standard input is not a terminal; where it is, raw mode is entered
    // and restored when the guard drops.
    let guard = RawMode::enable().unwrap();
    if std::io::stdin().is_terminal() {
        assert!(guard.is_some());
    } else {
        assert!(guard.is_none());
    }
    if let Some((rows, cols)) = size() {
        assert!(rows > 0 && cols > 0);
    }
}
