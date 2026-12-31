use super::*;

/// Whether the calling thread is in the raised class.
fn raised() -> bool {
    system::qos_class_self() == USER_INTERACTIVE
}

#[test]
fn a_thread_that_asked_is_raised_and_no_thread_of_its_own() {
    let beside = std::thread::spawn(raised);
    let (asked, child) = std::thread::spawn(|| {
        raise();
        let child = std::thread::spawn(raised).join();
        (raised(), child.unwrap_or(true))
    })
    .join()
    .unwrap();
    assert!(asked);
    assert!(!child, "a start's thread is not above the guest's programs");
    assert!(!beside.join().unwrap());
}
