//! Deficit round robin: a fixed number of places shared evenly among keys with work.
//!
//! Each visit of a key adds the quantum to its deficit; the key spends its deficit on the cost of
//! its items in order, while places remain and its class (a kind of call) is under its cap. The
//! next share resumes after the key served last, so no key is favoured by its position. A key
//! that has no work left loses its deficit. The share is a pure function of the state and the
//! demands: the same inputs give the same places.

use std::collections::BTreeMap;
use std::ops::Bound;

use crate::error::{Result, invalid};

/// One item of work a key wants a place for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DrrItem<C> {
    /// The class of the item: places of a class may be capped.
    pub class: C,
    /// What the item spends of its key's deficit: at least 1.
    pub cost: u32,
}

/// A place given to one item: its key and its index in the key's demand.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Served<K> {
    /// The key served.
    pub key: K,
    /// The index of the item in the key's demand.
    pub item: usize,
}

/// Deficit round robin over keys of type `K`.
#[derive(Clone, Debug)]
pub struct DeficitRoundRobin<K> {
    quantum: u32,
    deficits: BTreeMap<K, u64>,
    last_served: Option<K>,
}

impl<K> Default for DeficitRoundRobin<K> {
    /// A round robin with a quantum of 1: with items of cost 1, one place a turn.
    fn default() -> Self {
        DeficitRoundRobin {
            quantum: 1,
            deficits: BTreeMap::new(),
            last_served: None,
        }
    }
}

impl<K: Ord + Clone> DeficitRoundRobin<K> {
    /// A round robin that adds `quantum` (at least 1) at each visit.
    pub fn new(quantum: u32) -> Result<Self> {
        if quantum == 0 {
            return invalid("deficit round robin", "a quantum of zero");
        }
        Ok(DeficitRoundRobin {
            quantum,
            deficits: BTreeMap::new(),
            last_served: None,
        })
    }

    /// The key served last, where the next share resumes after.
    pub fn last_served(&self) -> Option<&K> {
        self.last_served.as_ref()
    }

    /// Shares `places` among `demands` (each key's items, in the order the key wants them), with
    /// at most `caps[class]` places for a capped class. Answers the places in the order given.
    pub fn share<C: Ord + Copy>(
        &mut self,
        places: usize,
        demands: &BTreeMap<K, Vec<DrrItem<C>>>,
        caps: &BTreeMap<C, usize>,
    ) -> Result<Vec<Served<K>>> {
        if demands.values().flatten().any(|item| item.cost == 0) {
            return invalid("deficit round robin", "an item of cost zero");
        }
        // A key with no work loses its deficit.
        self.deficits
            .retain(|key, _| demands.get(key).is_some_and(|items| !items.is_empty()));
        let mut served = Vec::new();
        let mut next_item: BTreeMap<&K, usize> = BTreeMap::new();
        let mut used: BTreeMap<C, usize> = BTreeMap::new();
        let order = self.visit_order(demands);
        if order.is_empty() {
            return Ok(served);
        }
        loop {
            let mut progressed = false;
            for key in &order {
                if served.len() >= places {
                    return Ok(served);
                }
                let Some(items) = demands.get(*key) else {
                    continue;
                };
                let index = next_item.get(key).copied().unwrap_or(0);
                if index >= items.len() {
                    continue;
                }
                let deficit = self.deficits.entry((*key).clone()).or_insert(0);
                *deficit = deficit.saturating_add(u64::from(self.quantum));
                let mut index = index;
                while let Some(item) = items.get(index) {
                    if served.len() >= places || u64::from(item.cost) > *deficit {
                        break;
                    }
                    let capped = caps
                        .get(&item.class)
                        .is_some_and(|cap| used.get(&item.class).copied().unwrap_or(0) >= *cap);
                    if capped {
                        // This item waits for a later share; the key's later items wait behind it.
                        break;
                    }
                    *deficit -= u64::from(item.cost);
                    *used.entry(item.class).or_insert(0) += 1;
                    served.push(Served {
                        key: (*key).clone(),
                        item: index,
                    });
                    self.last_served = Some((*key).clone());
                    index += 1;
                    progressed = true;
                }
                next_item.insert(key, index);
                if index >= items.len() {
                    self.deficits.remove(*key);
                }
            }
            // Stop once a whole pass gives nothing and no deficit can still grow into a cost.
            if !progressed && !self.can_progress(demands, &next_item, caps, &used) {
                return Ok(served);
            }
        }
    }

    /// The keys with work, starting after the key served last.
    fn visit_order<'a, C>(&self, demands: &'a BTreeMap<K, Vec<DrrItem<C>>>) -> Vec<&'a K> {
        let with_work =
            |(key, items): (&'a K, &'a Vec<DrrItem<C>>)| (!items.is_empty()).then_some(key);
        match &self.last_served {
            None => demands.iter().filter_map(with_work).collect(),
            Some(last) => demands
                .range((Bound::Excluded(last.clone()), Bound::Unbounded))
                .chain(demands.range(..=last.clone()))
                .filter_map(with_work)
                .collect(),
        }
    }

    fn can_progress<C: Ord + Copy>(
        &self,
        demands: &BTreeMap<K, Vec<DrrItem<C>>>,
        next_item: &BTreeMap<&K, usize>,
        caps: &BTreeMap<C, usize>,
        used: &BTreeMap<C, usize>,
    ) -> bool {
        demands.iter().any(|(key, items)| {
            let index = next_item.get(key).copied().unwrap_or(0);
            items.get(index).is_some_and(|item| {
                caps.get(&item.class)
                    .is_none_or(|cap| used.get(&item.class).copied().unwrap_or(0) < *cap)
            })
        })
    }
}

#[cfg(test)]
#[path = "drr.test.rs"]
mod tests;
