use super::*;

#[test]
fn a_value_is_one_segment_whatever_it_holds() {
    let path = InternalPath::new("/internal/v1/artifacts")
        .segment("art1-aaaaaaaa-00?reader=bbbbbbbb&x")
        .query("tenant_id", "cccccccc");
    assert_eq!(
        path.as_str(),
        "/internal/v1/artifacts/art1-aaaaaaaa-00%3Freader%3Dbbbbbbbb%26x?tenant_id=cccccccc"
    );
    for text in [
        "a#b", "a/../b", "a%2Fb", "a\nb", "a\0b", "a b", "é", ":seal",
    ] {
        let path = InternalPath::new("/x").segment(text).query("t", "1");
        assert!(path.is_whole(), "{text:?} gives {path}");
        let (before, query) = path.as_str().split_once('?').unwrap();
        assert_eq!(query, "t=1", "{text:?}");
        assert_eq!(before.matches('/').count(), 2, "{text:?} gives {before}");
    }
}

#[test]
fn dots_alone_do_not_name_another_place() {
    assert_eq!(InternalPath::new("/x").segment("..").as_str(), "/x/%2E%2E");
    assert_eq!(InternalPath::new("/x").segment(".").as_str(), "/x/%2E");
    assert_eq!(InternalPath::new("/x").segment("a..b").as_str(), "/x/a..b");
}

#[test]
fn segments_verbs_and_pairs_stand_in_their_places() {
    let path = InternalPath::new("/internal/v1/tenants")
        .segment("aaaaaaaa")
        .fixed("warm-profiles")
        .segment("p1")
        .verb("seal")
        .query("limit", 256)
        .query_opt("after", None::<&str>)
        .query_opt("after", Some("a/b"));
    assert_eq!(
        path.as_str(),
        "/internal/v1/tenants/aaaaaaaa/warm-profiles/p1:seal?limit=256&after=a%2Fb"
    );
    assert_eq!(
        path.at("http://127.0.0.1:80/").as_str(),
        "http://127.0.0.1:80/internal/v1/tenants/aaaaaaaa/warm-profiles/p1:seal?limit=256&after=a%2Fb"
    );
}

#[test]
fn a_fixed_part_that_breaks_the_path_is_found() {
    assert!(
        InternalPath::new("/x")
            .query("a", 1)
            .query("b", 2)
            .is_whole()
    );
    assert!(!InternalPath::new("/x?a=1").is_whole());
    assert!(
        !InternalPath::new("/x")
            .fixed("y?z")
            .query("b", 2)
            .is_whole()
    );
    assert!(!InternalPath::new("/x#y").is_whole());
    assert!(!InternalPath::new("x").is_whole());
}
