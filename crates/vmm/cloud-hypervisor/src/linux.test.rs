use super::*;

#[test]
fn cgroup_fields_are_read_by_name() {
    let stat = "usage_usec 1200\nuser_usec 800\nsystem_usec 400\n";
    assert_eq!(field(stat, "usage_usec"), Some(1200));
    assert_eq!(field(stat, "nr_periods"), None);
    let events = "low 0\nhigh 0\nmax 3\noom 1\noom_kill 2\n";
    assert_eq!(field(events, "oom_kill"), Some(2));
}

#[test]
fn the_ruleset_attribute_grows_with_the_abi() {
    assert_eq!(attr_size(3), 8);
    assert_eq!(attr_size(4), 16);
    assert_eq!(attr_size(5), 16);
    assert_eq!(attr_size(6), 24);
    assert_eq!(std::mem::size_of::<RulesetAttr>(), 24);
    assert_eq!(std::mem::size_of::<PathBeneathAttr>(), 12);
}
