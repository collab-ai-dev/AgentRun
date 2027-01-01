use super::*;

fn readers(markers: &Markers, key: &str) -> Vec<String> {
    markers.readers_of(key).map(str::to_owned).collect()
}

#[test]
fn a_key_is_read_from_until_each_of_its_readers_was_read() {
    let mut markers = Markers::default();
    markers.owe("b/", 1, Some("a/".to_owned()));
    markers.owe("c/", 2, Some("a/".to_owned()));
    markers.owe("a/", 3, None);
    assert_eq!(readers(&markers, "a/"), ["b/", "c/"]);
    assert!(
        !markers.is_read_from("a"),
        "another key with the same start"
    );
    markers.was_read("b/");
    assert_eq!(markers.get("b/").and_then(Marker::from), None);
    assert_eq!(readers(&markers, "a/"), ["c/"]);
    markers.was_read("c/");
    assert!(!markers.is_read_from("a/"));
    assert_eq!(markers.len(), 3);
}

#[test]
fn a_marker_that_is_owed_again_keeps_what_it_is_read_from() {
    let mut markers = Markers::default();
    markers.owe("b/", 1, Some("a/".to_owned()));
    markers.owe("b/", 2, None);
    let marker = markers.get("b/").unwrap();
    assert_eq!((marker.from(), marker.turn), (Some("a/"), 2));
    markers.owe("b/", 3, Some("c/".to_owned()));
    assert!(!markers.is_read_from("a/"));
    assert_eq!(readers(&markers, "c/"), ["b/"]);
}

#[test]
fn a_marker_that_goes_reads_nothing() {
    let mut markers = Markers::default();
    markers.owe("b/", 1, Some("a/".to_owned()));
    let marker = markers.remove("b/").unwrap();
    assert_eq!(marker.from(), Some("a/"));
    assert!(!markers.is_read_from("a/") && !markers.contains_key("b/"));
    assert!(markers.remove("b/").is_none());
}
