use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use super::{BackgroundPermits, StartActivity};

#[test]
fn starts_hold_back_background_work_until_quiet() {
    let activity = Arc::new(StartActivity::default());
    assert!(activity.quiet_for(Duration::from_millis(100), Instant::now()));
    let start = activity.begin();
    assert_eq!(activity.running(), 1);
    assert!(!activity.quiet_for(Duration::ZERO, Instant::now()));
    drop(start);
    assert_eq!(activity.running(), 0);
    assert!(!activity.quiet_for(Duration::from_secs(60), Instant::now()));
    assert!(activity.quiet_for(
        Duration::from_millis(100),
        Instant::now() + Duration::from_millis(150)
    ));
}

#[test]
fn background_permits_serve_in_the_order_asked() {
    let permits = Arc::new(BackgroundPermits::new(1));
    let held = permits.acquire();
    let order = Arc::new(Mutex::new(Vec::new()));
    let mut threads = Vec::new();
    for waiter in 0..6u64 {
        let permits_of_waiter = Arc::clone(&permits);
        let order = Arc::clone(&order);
        threads.push(std::thread::spawn(move || {
            let permit = permits_of_waiter.acquire();
            order.lock().push(waiter);
            drop(permit);
        }));
        // The next waiter asks only once this one holds its ticket.
        while permits.state.lock().next_ticket < waiter + 2 {
            std::thread::yield_now();
        }
    }
    drop(held);
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(*order.lock(), vec![0, 1, 2, 3, 4, 5]);
    assert_eq!(permits.available(), 1);
}

#[test]
fn background_permits_bound_their_holders() {
    let permits = Arc::new(BackgroundPermits::new(2));
    let peak = Arc::new(AtomicUsize::new(0));
    let holding = Arc::new(AtomicUsize::new(0));
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let permits = Arc::clone(&permits);
            let peak = Arc::clone(&peak);
            let holding = Arc::clone(&holding);
            std::thread::spawn(move || {
                for _ in 0..20 {
                    let permit = permits.acquire();
                    let now = holding.fetch_add(1, Ordering::SeqCst) + 1;
                    peak.fetch_max(now, Ordering::SeqCst);
                    std::thread::yield_now();
                    holding.fetch_sub(1, Ordering::SeqCst);
                    drop(permit);
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert!(peak.load(Ordering::SeqCst) <= 2);
    assert!(peak.load(Ordering::SeqCst) >= 1);
    assert_eq!(permits.available(), 2);
}
