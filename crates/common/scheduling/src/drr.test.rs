use proptest::prelude::*;

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Call {
    List,
    Create,
}

fn items(class: Call, n: usize) -> Vec<DrrItem<Call>> {
    vec![DrrItem { class, cost: 1 }; n]
}

fn keys(served: &[Served<&'static str>]) -> Vec<&'static str> {
    served.iter().map(|place| place.key).collect()
}

#[test]
fn places_are_shared_evenly_and_resume_after_the_last_served() {
    let mut drr = DeficitRoundRobin::new(1).unwrap();
    let mut demands = BTreeMap::new();
    demands.insert("a", items(Call::Create, 5));
    demands.insert("b", items(Call::Create, 5));
    demands.insert("c", items(Call::Create, 1));
    let first = drr.share(4, &demands, &BTreeMap::new()).unwrap();
    assert_eq!(keys(&first), vec!["a", "b", "c", "a"]);
    assert_eq!(drr.last_served(), Some(&"a"));
    // The next share starts after "a".
    demands.insert("c", Vec::new());
    let second = drr.share(3, &demands, &BTreeMap::new()).unwrap();
    assert_eq!(keys(&second), vec!["b", "a", "b"]);
}

#[test]
fn a_capped_class_takes_at_most_its_places() {
    let mut drr = DeficitRoundRobin::new(1).unwrap();
    let mut demands = BTreeMap::new();
    demands.insert("a", items(Call::List, 3));
    demands.insert("b", items(Call::List, 3));
    demands.insert("c", items(Call::Create, 3));
    let mut caps = BTreeMap::new();
    caps.insert(Call::List, 2);
    let served = drr.share(8, &demands, &caps).unwrap();
    let lists = served.iter().filter(|place| place.key != "c").count();
    assert_eq!(lists, 2);
    assert_eq!(served.iter().filter(|place| place.key == "c").count(), 3);
}

#[test]
fn a_cost_is_paid_from_the_deficit() {
    let mut drr = DeficitRoundRobin::new(1).unwrap();
    let mut demands = BTreeMap::new();
    demands.insert(
        "a",
        vec![DrrItem {
            class: Call::Create,
            cost: 3,
        }],
    );
    demands.insert("b", items(Call::Create, 4));
    let served = drr.share(10, &demands, &BTreeMap::new()).unwrap();
    // "a" needs three visits for its one item; "b" is served at each.
    assert_eq!(keys(&served), vec!["b", "b", "a", "b", "b"]);
}

#[test]
fn bad_parameters_are_refused() {
    assert!(DeficitRoundRobin::<u8>::new(0).is_err());
    let mut drr = DeficitRoundRobin::new(1).unwrap();
    let mut demands = BTreeMap::new();
    demands.insert(
        1u8,
        vec![DrrItem {
            class: Call::List,
            cost: 0,
        }],
    );
    assert!(drr.share(1, &demands, &BTreeMap::new()).is_err());
}

proptest! {
    #[test]
    fn a_share_is_fair_bounded_and_deterministic(
        lens in proptest::collection::vec(0..6usize, 1..6),
        places in 0..20usize,
    ) {
        let demands: BTreeMap<usize, Vec<DrrItem<Call>>> = lens
            .iter()
            .enumerate()
            .map(|(key, n)| (key, items(Call::Create, *n)))
            .collect();
        let mut first = DeficitRoundRobin::new(1).unwrap();
        let mut second = DeficitRoundRobin::new(1).unwrap();
        let a = first.share(places, &demands, &BTreeMap::new()).unwrap();
        let b = second.share(places, &demands, &BTreeMap::new()).unwrap();
        prop_assert_eq!(&a, &b);
        let total: usize = lens.iter().sum();
        prop_assert_eq!(a.len(), places.min(total));
        // With unit costs, two keys that both still had work differ by at most one place.
        for (key, n) in lens.iter().enumerate() {
            for (other, m) in lens.iter().enumerate() {
                let mine = a.iter().filter(|place| place.key == key).count();
                let theirs = a.iter().filter(|place| place.key == other).count();
                if mine < *n && theirs < *m {
                    prop_assert!(mine.abs_diff(theirs) <= 1);
                }
            }
        }
        // Each key's items are served in order.
        for key in 0..lens.len() {
            let served: Vec<usize> = a.iter().filter(|place| place.key == key).map(|place| place.item).collect();
            prop_assert_eq!(served.clone(), (0..served.len()).collect::<Vec<_>>());
        }
    }
}
