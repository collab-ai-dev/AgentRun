use std::collections::BTreeMap;

use proptest::prelude::*;

use super::*;

impl<K, V> SharedMap<K, V> {
    /// The chunks `self` does not share with `other`.
    fn own(&self, other: &Self) -> usize {
        self.chunks
            .iter()
            .filter(|chunk| !other.chunks.iter().any(|held| Arc::ptr_eq(held, chunk)))
            .count()
    }

    fn is_sound(&self) -> bool {
        self.chunks
            .iter()
            .all(|chunk| (1..=CHUNK_MOST).contains(&chunk.len()))
            && self.len == self.chunks.iter().map(|chunk| chunk.len()).sum::<usize>()
    }
}

#[test]
fn a_change_copies_one_chunk_and_a_comparison_looks_into_no_other() {
    let map: SharedMap<u32, u32> = (0..200).map(|key| (key * 2, key)).collect();
    assert_eq!(map.chunks.len(), 9);
    let mut changed = map.clone();
    assert_eq!(changed.insert(101, 7), None);
    assert_eq!(changed.own(&map), 1);
    assert_eq!(
        SharedMap::changes(&map, &changed),
        vec![Change {
            key: &101,
            before: None,
            after: Some(&7)
        }]
    );
    // What is not there is removed for nothing.
    let same = changed.clone();
    assert_eq!(changed.remove(&999), None);
    assert!(Arc::ptr_eq(&changed.chunks, &same.chunks));
}

#[test]
fn a_map_built_in_bulk_keeps_the_last_of_equal_keys() {
    let map: SharedMap<u8, u8> = [(2, 1), (1, 1), (2, 2)].into_iter().collect();
    assert_eq!(map.iter().collect::<Vec<_>>(), vec![(&1, &1), (&2, &2)]);
    assert_eq!(map.len(), 2);
    assert!(SharedMap::<u8, u8>::from_iter([]).is_empty());
}

proptest! {
    #[test]
    fn it_holds_what_a_plain_map_holds(
        steps in proptest::collection::vec((any::<bool>(), 0u8..=120, 0u8..4), 0..400),
        bulk in proptest::collection::vec((0u8..=120, 0u8..4), 0..100),
    ) {
        let mut map: SharedMap<u8, u8> = bulk.iter().copied().collect();
        let mut plain: BTreeMap<u8, u8> = bulk.into_iter().collect();
        let mut kept = vec![(map.clone(), plain.clone())];
        for (index, (adds, key, value)) in steps.into_iter().enumerate() {
            if adds {
                prop_assert_eq!(map.insert(key, value), plain.insert(key, value));
            } else {
                prop_assert_eq!(map.remove(&key), plain.remove(&key));
            }
            prop_assert!(map.is_sound());
            prop_assert_eq!(map.get(&key), plain.get(&key));
            if index % 40 == 0 {
                kept.push((map.clone(), plain.clone()));
            }
        }
        kept.push((map, plain));
        for (map, plain) in &kept {
            // No copy was changed by what was written after it.
            prop_assert!(map.iter().eq(plain.iter()));
            for (other, other_plain) in &kept {
                let changes: Vec<_> = SharedMap::changes(map, other)
                    .into_iter()
                    .map(|change| (*change.key, change.before.copied(), change.after.copied()))
                    .collect();
                let naive: Vec<_> = (0..=120)
                    .map(|key| (key, plain.get(&key).copied(), other_plain.get(&key).copied()))
                    .filter(|(_, before, after)| before != after)
                    .collect();
                prop_assert_eq!(changes, naive);
                prop_assert_eq!(map == other, plain == other_plain);
            }
        }
    }
}
