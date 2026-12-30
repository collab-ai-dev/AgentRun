use super::*;

#[test]
fn a_path_used_lately_or_since_is_kept_and_another_is_taken_once() {
    let now = Instant::now();
    let path = Path::new("/image-uses-test/decoded/lately.img");
    assert_eq!(unless_used(path, now, || 1), Some(1), "nobody used it");

    uses(path);
    let used = last_use(path).unwrap();
    assert_eq!(unless_used(path, used, || 1), None, "used at that moment");
    // Used after the taker read what names the path.
    let before = used.checked_sub(Duration::from_secs(1)).unwrap();
    assert_eq!(unless_used(path, before, || 1), None);
    let within = used + KEEP_USED - Duration::from_secs(1);
    assert_eq!(unless_used(path, within, || 1), None);

    assert_eq!(unless_used(path, used + KEEP_USED, || 2), Some(2));
    assert_eq!(last_use(path), None, "a path that went is forgotten");
}

#[test]
fn a_look_waits_for_a_removal_and_finds_what_it_left() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("image");
    std::fs::write(&path, b"image").unwrap();
    let (taking, taken) = std::sync::mpsc::channel();
    let looker = std::thread::spawn({
        let path = path.clone();
        move || {
            taken.recv().unwrap();
            uses(&path);
            path.exists()
        }
    });
    unless_used(&path, Instant::now(), || {
        taking.send(()).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        std::fs::remove_file(&path).unwrap();
    })
    .unwrap();
    assert!(!looker.join().unwrap(), "the look came before the removal");
}
