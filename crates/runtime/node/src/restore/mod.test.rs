use super::memory_map;

#[test]
fn a_restore_s_line_names_how_its_memory_is_mapped() {
    // image, filled part, part device, device, layers
    assert_eq!(
        memory_map(true, true, false, false, false).text(),
        "image+part"
    );
    assert_eq!(
        memory_map(true, false, true, true, false).text(),
        "image+part-device"
    );
    assert_eq!(memory_map(true, false, false, false, false).text(), "image");
    assert_eq!(
        memory_map(false, false, true, true, false).text(),
        "part-device"
    );
    assert_eq!(
        memory_map(false, false, false, true, true).text(),
        "layers+device"
    );
    assert_eq!(
        memory_map(false, false, false, true, false).text(),
        "device"
    );
    assert_eq!(
        memory_map(false, false, false, false, true).text(),
        "layers"
    );
    assert_eq!(memory_map(false, false, false, false, false).text(), "file");
}

#[test]
fn a_hook_s_time_leaves_the_guest_time_to_answer_within_the_start() {
    use std::time::{Duration, Instant};
    let most = Duration::from_secs(60);
    let of = |left: Duration| super::hook_wait(most, Instant::now() + left);
    assert_eq!(of(Duration::from_secs(600)), Some(most));
    let wait = of(Duration::from_secs(40)).unwrap();
    let ten = crate::settings::HOOK_ANSWER_MARGIN;
    assert!(
        wait <= Duration::from_secs(40) - ten && wait > Duration::from_secs(29),
        "{wait:?}"
    );
    // A short start halves what it has.
    let wait = of(Duration::from_secs(4)).unwrap();
    assert!(
        wait <= Duration::from_secs(2) && wait > Duration::from_secs(1),
        "{wait:?}"
    );
    assert_eq!(of(Duration::from_millis(100)), None);
    assert_eq!(of(Duration::ZERO), None);
}
