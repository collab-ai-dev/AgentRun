use std::collections::HashSet;
use std::sync::Arc;

use super::{Authorization, Member, MemberView, Verdict};

#[test]
fn membership_admits_the_exact_incarnation_and_waits_for_the_rest() {
    let view = MemberView::new();
    view.replace(
        [
            (
                "a".to_string(),
                Member {
                    node_instance: "n1/i1".into(),
                    expires_at: 1_100,
                },
            ),
            (
                "b".to_string(),
                Member {
                    node_instance: "n2/i1".into(),
                    expires_at: 1_050,
                },
            ),
        ],
        1_000,
    );
    let authorization = Authorization::Membership(Arc::clone(&view));
    assert_eq!(authorization.judge("a", "n1/i1", 1_000), Verdict::Admit);
    assert_eq!(
        authorization.judge("a", "n1/i2", 1_000),
        Verdict::Busy,
        "the node started again, or an old incarnation of it still asks"
    );
    assert_eq!(authorization.judge("a", "n2/i1", 1_000), Verdict::Refuse);
    assert_eq!(authorization.judge("c", "n3/i1", 1_000), Verdict::Busy);
    assert_eq!(
        authorization.judge("b", "n2/i1", 1_050),
        Verdict::Busy,
        "a lapsed entry"
    );
}

#[test]
fn an_entry_expires_at_most_125_seconds_ahead() {
    let view = MemberView::new();
    view.replace(
        [(
            "a".to_string(),
            Member {
                node_instance: "n/i".into(),
                expires_at: 99_999,
            },
        )],
        1_000,
    );
    assert_eq!(view.get("a").unwrap().expires_at, 1_125);
}

#[test]
fn the_members_record_loads_and_a_broken_one_keeps_the_view() {
    let view = MemberView::new();
    assert!(view.load_record(
        br#"{"node_instance":"me/1","members":[{"endpoint":"a","node_instance":"n/i","expires_at":1}]}"#
    ));
    assert!(view.get("a").is_some());
    assert!(!view.load_record(b"{broken"));
    assert!(view.get("a").is_some());
}

#[test]
fn an_allow_list_admits_its_keys_only() {
    let allowed: HashSet<String> = ["a".to_string()].into_iter().collect();
    let authorization = Authorization::AllowList(Arc::new(allowed));
    assert_eq!(authorization.judge("a", "anything", 0), Verdict::Admit);
    assert_eq!(authorization.judge("b", "anything", 0), Verdict::Refuse);
}
