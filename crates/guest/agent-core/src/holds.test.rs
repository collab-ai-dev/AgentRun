use super::*;

#[test]
fn a_failed_check_tells_something_only_where_nothing_held_it() {
    let freeze = HoldCount::default();
    let before = freeze.now();
    assert!(before.tells(freeze.now()));
    // One that stands, one that came and went meanwhile, and one that stood as the check began.
    freeze.begin();
    let during = freeze.now();
    assert!(during.held && !before.tells(during));
    freeze.end();
    let after = freeze.now();
    assert!(!before.tells(after) && !during.tells(after));
    assert!(after.tells(freeze.now()));
    // Two sources count together: either holds the checks.
    let hook = HoldCount::default();
    let both = || freeze.now().and(hook.now());
    let before = both();
    hook.begin();
    assert!(both().held);
    hook.end();
    assert!(!both().held && !before.tells(both()));
}
