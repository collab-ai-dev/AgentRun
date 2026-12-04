use super::*;

#[test]
fn nothing_asks_for_logs_by_default() {
    assert!(style(false, false).unwrap().is_none());
}

#[test]
fn verbose_names_the_debug_filter() {
    let style = style(true, false).unwrap().unwrap();
    assert_eq!(style.filter, VERBOSE_FILTER);
    style.env_filter().unwrap();
}
