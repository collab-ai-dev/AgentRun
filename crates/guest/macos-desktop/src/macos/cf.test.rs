use super::*;

#[test]
fn a_string_reads_back_bounded_by_characters() {
    let made = string("héllo, wörld").unwrap();
    assert_eq!(text(&made, 512).as_deref(), Some("héllo, wörld"));
    assert_eq!(text(&made, 5).as_deref(), Some("héllo"));
    let wide = string("😀😀😀").unwrap();
    assert_eq!(text(&wide, 2).as_deref(), Some("😀😀"));
    assert_eq!(text(&wide, 0).as_deref(), Some(""));
    assert_eq!(boolean(&made), None);
    assert_eq!(number_text(&made), None);
}

#[test]
fn an_array_holds_and_answers_its_values() {
    let values = vec![string("a").unwrap(), string("b").unwrap()];
    let made = array(&values).unwrap();
    drop(values);
    let read: Vec<String> = items(&made)
        .unwrap()
        .iter()
        .map(|value| text(value, 8).unwrap())
        .collect();
    assert_eq!(read, vec!["a", "b"]);
    assert!(text(&made, 8).is_none());
    let first = items(&made).unwrap().remove(0);
    let copy = first.clone();
    assert!(copy.equals(&first));
    assert!(!copy.equals(&made));
}

#[test]
fn the_true_boolean_reads_true() {
    let yes = true_value().unwrap();
    assert_eq!(boolean(&yes), Some(true));
    assert!(items(&yes).is_none());
}
