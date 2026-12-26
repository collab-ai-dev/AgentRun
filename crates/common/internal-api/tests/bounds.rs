#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The bounds that the documents state are the ones of the code that checks them again.

use agentrun_domain::TTL_SECS_MAX;
use serde_json::json;

#[test]
fn a_life_is_at_most_a_week_in_both_documents() {
    assert_eq!(TTL_SECS_MAX, 7 * 24 * 3_600);
    let taken = |ttl: u64| {
        let life = json!({ "ttl_secs": ttl });
        let asked = agentrun_api::validate::validate("LifecycleRequest", &life).unwrap();
        let answered = agentrun_api::validate::validate("LifecyclePolicy", &life).unwrap();
        let internal = agentrun_internal_api::validate::validate("LifecyclePolicy", &life).unwrap();
        [asked.is_ok(), answered.is_ok(), internal.is_ok()]
    };
    assert_eq!(taken(TTL_SECS_MAX), [true; 3]);
    assert_eq!(taken(TTL_SECS_MAX + 1), [false; 3]);
}
