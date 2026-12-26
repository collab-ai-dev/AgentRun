use super::*;

#[test]
fn a_mark_reads_back_from_its_text() {
    let mark = FeedMark::new("0193f6c0-0000-7000-8000-000000000001-00000002", 42);
    assert_eq!(FeedMark::parse(&mark.to_string()), Some(mark.clone()));
    assert_eq!(
        mark.etag(),
        "\"0193f6c0-0000-7000-8000-000000000001-00000002.42\""
    );
}

#[test]
fn what_is_no_mark_is_refused() {
    for text in ["", "42", ".42", "ab.", "ab.-1", "ab.x", "\"ab.1", "a b.1"] {
        assert_eq!(FeedMark::parse(text), None, "{text:?}");
    }
}
