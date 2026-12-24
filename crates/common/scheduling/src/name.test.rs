use super::*;

thread_local! {
    static MET: Met = const { RefCell::new(BTreeSet::new()) };
}

#[test]
fn a_name_is_kept_once_for_all_threads_and_a_name_past_the_bound_owns_its_text() {
    static NAMES: Names = Names::new(&MET);
    let here = NAMES.name("memory");
    let there = std::thread::spawn(|| NAMES.name("memory")).join().unwrap();
    let (Name::Kept(left), Name::Kept(right)) = (&here, &there) else {
        panic!("{:?} is not kept", here.as_str());
    };
    assert!(std::ptr::eq(*left, *right));
    for n in 1..MOST_NAMES {
        assert!(matches!(NAMES.name(&format!("n{n}")), Name::Kept(_)));
    }
    let (past, again) = (NAMES.name("one_more"), NAMES.name("one_more"));
    assert!(matches!((&past, &again), (Name::Own(_), Name::Own(_))));
    assert!(past == again && past.cmp(&again).is_eq() && past != here);
    // The names met before stay as they are.
    assert!(matches!(NAMES.name("memory"), Name::Kept(_)));
}

#[test]
fn names_order_by_their_text_whenever_they_were_met() {
    static NAMES: Names = Names::new(&MET);
    let met = ["vcpu", "disk", "memory", "sandbox"].map(|text| NAMES.name(text));
    let mut sorted = met.to_vec();
    sorted.push(Name::Own("network".into()));
    sorted.sort();
    let texts: Vec<_> = sorted.iter().map(Name::as_str).collect();
    assert_eq!(texts, ["disk", "memory", "network", "sandbox", "vcpu"]);
}
