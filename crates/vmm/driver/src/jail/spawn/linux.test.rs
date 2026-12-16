use super::*;

#[test]
fn the_ruleset_attribute_grows_with_the_abi() {
    assert_eq!(attr_size(3), 8);
    assert_eq!(attr_size(4), 16);
    assert_eq!(attr_size(5), 16);
    assert_eq!(attr_size(6), 24);
    assert_eq!(attr_size(7), 24);
    assert_eq!(std::mem::size_of::<RulesetAttr>(), 24);
    assert_eq!(std::mem::size_of::<PathBeneath>(), 12);
}

#[test]
fn every_step_of_the_child_has_a_name() {
    for step in STEP_MASK..=STEP_EXEC {
        assert_ne!(step_name(step), "an unknown step", "{step}");
    }
    assert_eq!(step_name(0), "an unknown step");
}
