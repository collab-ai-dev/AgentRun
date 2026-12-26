use super::*;

#[test]
fn the_load_is_read_from_either_form() {
    assert_eq!(
        loads("0.52 0.58 0.59 1/467 12345\n"),
        Some([0.52, 0.58, 0.59])
    );
    assert_eq!(loads("{ 54.55 32.24 23.75 }"), Some([54.55, 32.24, 23.75]));
    assert_eq!(loads("1.0 2.0"), None);
    assert_eq!(loads("no load at all"), None);
}

#[test]
fn a_figure_that_was_not_measured_is_left_out() {
    let mut metrics = Metrics::default();
    metrics.lower("time", Some(3.5), "ns");
    metrics.higher("rate", Some(7.0), "1/s");
    metrics.lower("never ran", Some(f64::INFINITY), "ns");
    metrics.lower("no sample", None, "ns");
    assert_eq!(
        serde_json::to_value(&metrics).unwrap(),
        serde_json::json!({
            "time": {"value": 3.5, "unit": "ns", "better": "lower"},
            "rate": {"value": 7.0, "unit": "1/s", "better": "higher"},
        })
    );
}

#[test]
fn a_run_that_did_not_end_counts_for_nothing() {
    let mut head = Head::open("a-bench", true);
    assert_eq!(head.authority, Authority::NotAuthoritative);
    assert_eq!(head.authority_reasons, ["the run did not end"]);
    head.close();
    // A test build decides nothing on any host.
    assert_eq!(head.authority, Authority::NotAuthoritative);
    assert!(head.authority_reasons.contains(&"a debug build"));
    assert!(!head.authority_reasons.contains(&"the run did not end"));
    let moments = [Some(&head.start), head.end.as_ref()];
    for moment in moments {
        assert!(moment.unwrap().load.is_some());
    }
}
