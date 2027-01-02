use super::*;

#[test]
fn a_run_where_nothing_freezes_says_why_of_each_place() {
    // No such directory freezes for anyone, root or not.
    let places = ["/no-such-place", "/nor-this"].map(PathBuf::from);
    let error = run(&places, Duration::from_secs(60), |_| {
        panic!("nothing froze")
    })
    .unwrap_err();
    let text = error.to_string();
    assert!(
        text.contains("/no-such-place") && text.contains("/nor-this"),
        "{text}"
    );
}
