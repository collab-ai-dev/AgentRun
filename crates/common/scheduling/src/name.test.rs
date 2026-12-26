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

/// A text met while the table was full is owned, and the same text may be kept elsewhere: the two are
/// one name, or a vector would hold a resource twice.
#[test]
fn a_kept_name_and_an_owned_one_of_the_same_text_are_one_name() {
    static NAMES: Names = Names::new(&MET);
    let hash = |name: &Name| {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        name.hash(&mut hasher);
        hasher.finish()
    };
    let (kept, own) = (NAMES.name("disk"), Name::Own("disk".into()));
    assert!(matches!(kept, Name::Kept(_)));
    assert!(kept == own && own == kept);
    assert!(kept.cmp(&own).is_eq() && own.partial_cmp(&kept).unwrap().is_eq());
    assert_eq!(hash(&kept), hash(&own));
    let other = Name::Own("memory".into());
    assert!(kept != other && kept < other);
}
