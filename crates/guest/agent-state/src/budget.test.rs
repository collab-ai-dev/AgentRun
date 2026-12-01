use std::sync::Arc;

use super::*;

#[test]
fn a_take_is_whole_or_nothing() {
    let budget = ByteBudget::new(100);
    assert!(budget.try_take(60));
    assert!(!budget.try_take(41));
    assert_eq!(budget.used(), 60);
    assert!(budget.try_take(40));
    assert_eq!(budget.available(), 0);
    assert!(budget.try_take(0));
    assert!(!budget.try_take(u64::MAX));
}

#[test]
fn a_partial_take_answers_what_it_took() {
    let budget = ByteBudget::new(100);
    assert_eq!(budget.take_up_to(70), 70);
    assert_eq!(budget.take_up_to(70), 30);
    assert_eq!(budget.take_up_to(1), 0);
    budget.give(50);
    assert_eq!(budget.available(), 50);
    assert_eq!(budget.limit(), 100);
}

#[test]
fn giving_back_more_than_taken_never_goes_below_empty() {
    let budget = ByteBudget::new(10);
    budget.give(5);
    assert_eq!(budget.used(), 0);
    assert!(budget.try_take(10));
}

#[test]
fn takers_on_many_threads_never_overdraw() {
    let budget = Arc::new(ByteBudget::new(1000));
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let budget = Arc::clone(&budget);
            std::thread::spawn(move || {
                let mut taken = 0;
                for _ in 0..1000 {
                    if budget.try_take(1) {
                        taken += 1;
                    }
                    taken += budget.take_up_to(1);
                }
                taken
            })
        })
        .collect();
    let total: u64 = threads.into_iter().map(|t| t.join().unwrap()).sum();
    assert_eq!(total, 1000);
    assert_eq!(budget.used(), 1000);
}
