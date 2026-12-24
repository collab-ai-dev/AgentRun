use super::*;
use crate::clock::SystemClock;
use crate::testkit::{Scripted, policy, snapshot};

const STORE: &str = "http://store";
const PUT: &str = "/internal/v1/tenants/policies";
const SNAPSHOT: &str = "/internal/v1/tenants/policies/snapshot";
const TENANTS: &str = "/internal/v1/tenants";

struct Pushing {
    transport: Arc<Scripted>,
    policies: Arc<PolicyHolder>,
    push: Arc<PolicyPush>,
}

fn pushing() -> Pushing {
    let transport = Arc::new(Scripted::default());
    let policies = Arc::new(PolicyHolder::new());
    let store = Arc::new(StoreClient::new(
        Arc::clone(&transport) as Arc<dyn crate::transport::PeerTransport>,
        STORE,
        Arc::from("token"),
    ));
    let push = Arc::new(PolicyPush::new(
        store,
        Arc::clone(&policies),
        Arc::new(SystemClock::new()),
    ));
    Pushing {
        transport,
        policies,
        push,
    }
}

fn tenant(name: &str) -> TenantId {
    TenantId::parse(name).unwrap()
}

fn wanted(policies: Vec<TenantPolicy>) -> BTreeMap<TenantId, Wanted> {
    policies
        .into_iter()
        .map(|policy| {
            let wanted = Wanted {
                name: format!("name of {}", policy.tenant_id),
                policy,
            };
            (tenant(&wanted.policy.tenant_id), wanted)
        })
        .collect()
}

fn holds(p: &Pushing, revision: u64, policies: Vec<TenantPolicy>) {
    p.transport.answer(
        STORE,
        "GET",
        SNAPSHOT,
        200,
        serde_json::to_value(snapshot(revision, policies)).unwrap(),
    );
}

#[tokio::test]
async fn only_what_differs_from_the_store_is_written() {
    let p = pushing();
    let mut held = policy("tenant01", 1, false);
    held.updated_at = 77;
    holds(&p, 3, vec![held, policy("tenant02", 1, false)]);
    let mut raised = policy("tenant02", 1, false);
    raised.quota_limit = 5;
    p.transport.answer(
        STORE,
        "POST",
        PUT,
        200,
        serde_json::to_value(&raised).unwrap(),
    );
    p.push
        .want(wanted(vec![policy("tenant01", 1, false), raised.clone()]));
    assert_eq!(p.push.round().await.unwrap(), 0);
    let bodies = p.transport.bodies(STORE, "POST", PUT);
    assert_eq!(
        bodies.len(),
        1,
        "an equal policy is not written: {bodies:?}"
    );
    assert_eq!(bodies[0]["tenant_id"], "tenant02");
    assert_eq!(bodies[0]["quota_limit"], 5);

    // The same configuration again owes nothing, and asks nothing.
    let asked = p.transport.count(STORE, "GET", SNAPSHOT);
    p.push
        .want(wanted(vec![policy("tenant01", 1, false), raised]));
    assert_eq!(p.push.round().await.unwrap(), 0);
    assert_eq!(p.transport.count(STORE, "GET", SNAPSHOT), asked);
}

#[tokio::test]
async fn a_refusal_a_retry_cannot_change_is_not_retried() {
    let p = pushing();
    holds(&p, 3, vec![policy("tenant01", 5, false)]);
    p.transport
        .refuse(STORE, "POST", PUT, 409, "auth_epoch_conflict", false);
    p.push.want(wanted(vec![policy("tenant01", 2, false)]));
    assert_eq!(p.push.round().await.unwrap(), 0);
    assert_eq!(p.push.round().await.unwrap(), 0);
    assert_eq!(p.transport.count(STORE, "POST", PUT), 1);
    assert_eq!(p.push.stale(), 1, "the file is older than the store");
    assert_eq!(p.policies.get(tenant("tenant01")).unwrap().auth_epoch, 5);
}

#[tokio::test(start_paused = true)]
async fn what_the_store_does_not_take_is_sent_until_it_does() {
    let p = pushing();
    p.transport.lose(STORE, "GET", SNAPSHOT);
    p.push.want(wanted(vec![policy("tenant01", 2, false)]));
    let task = tokio::spawn(Arc::clone(&p.push).run());
    tokio::time::sleep(Duration::from_secs(300)).await;
    let asked = p.transport.count(STORE, "GET", SNAPSHOT);
    assert!(
        (10..=16).contains(&asked),
        "1, 2, 4, 8, 16 and then 30 s apart: {asked} calls in 300 s"
    );
    assert_eq!(p.push.unpushed(), vec!["name of tenant01".to_owned()]);
    task.abort();

    // The store answers again, and has never seen the epoch.
    let p2 = pushing();
    p2.transport.lose_once(STORE, "GET", SNAPSHOT);
    holds(&p2, 3, vec![policy("tenant01", 1, false)]);
    p2.transport.answer(
        STORE,
        "POST",
        PUT,
        200,
        serde_json::to_value(policy("tenant01", 2, false)).unwrap(),
    );
    p2.push.want(wanted(vec![policy("tenant01", 2, false)]));
    let task = tokio::spawn(Arc::clone(&p2.push).run());
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(p2.push.unpushed().is_empty());
    assert_eq!(p2.transport.count(STORE, "POST", PUT), 1);
    task.abort();
}

#[tokio::test(start_paused = true)]
async fn a_newer_configuration_wins_over_a_push_in_flight() {
    let p = pushing();
    holds(&p, 3, vec![policy("tenant01", 1, false)]);
    p.transport.answer(
        STORE,
        "POST",
        PUT,
        200,
        serde_json::to_value(policy("tenant01", 2, false)).unwrap(),
    );
    p.transport.delay(Duration::from_millis(100));
    p.push.want(wanted(vec![policy("tenant01", 2, false)]));
    let task = tokio::spawn(Arc::clone(&p.push).run());
    // The first push is on its way.
    tokio::time::sleep(Duration::from_millis(150)).await;
    p.push.want(wanted(vec![policy("tenant01", 3, false)]));
    tokio::time::sleep(Duration::from_secs(5)).await;
    let epochs: Vec<u64> = p
        .transport
        .bodies(STORE, "POST", PUT)
        .iter()
        .map(|body| body["auth_epoch"].as_u64().unwrap())
        .collect();
    assert_eq!(epochs, [2, 3], "the older one once, before the newer");
    task.abort();
}

#[tokio::test]
async fn a_store_that_lost_a_tenant_registers_it_again_under_its_own_id_only() {
    for (id, left, registered) in [("tenant01", 1, 1), ("tenant09", 0, 1)] {
        let p = pushing();
        holds(&p, 3, Vec::new());
        p.transport
            .refuse(STORE, "POST", PUT, 404, "not_found", false);
        p.transport.answer(
            STORE,
            "POST",
            TENANTS,
            200,
            serde_json::json!({"tenant_id": id, "name": "acme", "created_at": 1}),
        );
        p.push.want(wanted(vec![policy("tenant01", 1, false)]));
        assert_eq!(p.push.round().await.unwrap(), left, "{id}");
        assert_eq!(p.transport.count(STORE, "POST", TENANTS), registered);
    }
}

/// A store that was restored from a backup holds the settings of that day.
#[tokio::test]
async fn a_store_of_another_history_is_compared_with_the_file_again() {
    let p = pushing();
    let mut raised = policy("tenant01", 1, false);
    raised.quota_limit = 5;
    let answer = |epoch: &str, revision, held: &TenantPolicy| {
        let mut answer = snapshot(revision, vec![held.clone()]);
        answer.epoch = epoch.to_owned();
        let answer = serde_json::to_value(answer).unwrap();
        p.transport.answer(STORE, "GET", SNAPSHOT, 200, answer);
    };
    answer("e1", 9, &raised);
    p.push.want(wanted(vec![raised.clone()]));
    assert_eq!(p.push.round().await.unwrap(), 0);

    answer("e2", 3, &policy("tenant01", 1, false));
    let taken = serde_json::to_value(&raised).unwrap();
    p.transport.answer(STORE, "POST", PUT, 200, taken);
    assert!(p.push.refresh().await.unwrap());
    assert_eq!(p.push.unpushed(), ["name of tenant01"]);
    assert_eq!(p.push.round().await.unwrap(), 0);
    assert_eq!(p.transport.bodies(STORE, "POST", PUT)[0]["quota_limit"], 5);

    // A newer revision of the same history owes nothing.
    answer("e2", 4, &raised);
    assert!(p.push.refresh().await.unwrap());
    assert_eq!(p.push.unpushed(), [""; 0]);
}

#[test]
fn a_policy_goes_back_by_epoch_authority_and_revision() {
    let held = |change: fn(&mut TenantPolicy)| {
        let mut policy = policy("tenant01", 3, false);
        policy.config_revision = Some(7);
        change(&mut policy);
        policy
    };
    let base = held(|_| {});
    for (wanted, back) in [
        (held(|_| {}), false),
        (held(|p| p.auth_epoch = 2), true),
        (held(|p| p.revoked = true), true),
        (
            held(|p| {
                p.revoked = true;
                p.auth_epoch = 4;
                p.config_revision = None;
            }),
            false,
        ),
        (held(|p| p.config_revision = Some(6)), true),
        (held(|p| p.config_revision = None), true),
        (
            held(|p| {
                p.config_revision = Some(8);
                p.quota_limit = 9;
            }),
            false,
        ),
    ] {
        assert_eq!(goes_back(&base, &wanted).is_some(), back, "{wanted:?}");
    }
}

#[tokio::test]
async fn each_runs_all_of_them_and_only_so_many_at_once() {
    let running = Arc::new(Mutex::new((0_usize, 0_usize)));
    let ended = each((0..50).collect(), 4, |n: usize| {
        let running = Arc::clone(&running);
        async move {
            {
                let mut now = running.lock();
                now.0 += 1;
                now.1 = now.1.max(now.0);
            }
            tokio::task::yield_now().await;
            running.lock().0 -= 1;
            n
        }
    })
    .await;
    let mut sorted = ended.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, (0..50).collect::<Vec<_>>());
    assert!(running.lock().1 <= 4);
}
