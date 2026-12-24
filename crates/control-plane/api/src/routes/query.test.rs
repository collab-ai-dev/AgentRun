use super::*;

#[test]
fn pairs_keep_repeated_names_and_decode() {
    let pairs = pairs(Some("state=running&label=a%3Db&label=c=d&cursor=x+y&empty")).unwrap();
    assert_eq!(pairs.len(), 5);
    assert_eq!(pairs[1], ("label".to_owned(), "a=b".to_owned()));
    assert_eq!(pairs[2], ("label".to_owned(), "c=d".to_owned()));
    assert_eq!(pairs[3].1, "x y");
    assert_eq!(pairs[4], ("empty".to_owned(), String::new()));
    assert!(super::pairs(None).unwrap().is_empty());
    assert!(super::pairs(Some("a=%zz")).is_err());
}

#[test]
fn single_number_boolean_and_only() {
    let p = pairs(Some("limit=10&consistent=true&x=1&x=2")).unwrap();
    assert_eq!(number(&p, "limit").unwrap(), Some(10));
    assert!(boolean(&p, "consistent").unwrap());
    assert!(!boolean(&p, "absent").unwrap());
    assert!(single(&p, "x").is_err());
    assert!(only(&p, &["limit", "consistent"]).is_err());
    let bad = pairs(Some("limit=-1&consistent=yes")).unwrap();
    assert!(number(&bad, "limit").is_err());
    assert!(boolean(&bad, "consistent").is_err());
}

#[test]
fn a_component_round_trips() {
    let text = "a b/c=d&é";
    assert_eq!(
        decode(&agentrun_internal_api::path::encode_component(text)).unwrap(),
        text
    );
    assert_eq!(
        agentrun_internal_api::path::encode_component("abc-._~"),
        "abc-._~"
    );
}
