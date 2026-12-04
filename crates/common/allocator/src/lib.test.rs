use super::NAME;

#[test]
fn the_name_matches_the_platform() {
    if cfg!(target_os = "linux") {
        assert_eq!(NAME, "jemalloc");
    } else {
        assert_eq!(NAME, "system");
    }
}

#[test]
fn the_installed_allocator_serves_allocations_across_threads() {
    let big: Vec<u64> = (0..1_000_000).collect();
    assert_eq!(big.iter().sum::<u64>(), 499_999_500_000);
    let handles: Vec<_> = (0..4)
        .map(|i| {
            std::thread::spawn(move || {
                let mut strings = Vec::new();
                for n in 0..10_000 {
                    strings.push(format!("{i}-{n}"));
                }
                strings.len()
            })
        })
        .collect();
    for handle in handles {
        assert_eq!(handle.join().unwrap(), 10_000);
    }
}
