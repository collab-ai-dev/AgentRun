//! Warm profiles and the policy snapshot: which settings a tenant may keep, which writes are news
//! to those who hold the snapshot, and which version each profile's source is.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_cp_store::Refusal;
use agentrun_cp_store::logic::tenants;
use agentrun_internal_api::boundary;
use axum::http::Method;
use serde_json::{Value, json};
use support::*;

const POLICIES: &str = "/internal/v1/tenants/policies";
const TEMPLATES: &str = "/internal/v1/templates";

/// A cell with a tenant `a` whose profiles are set.
struct Setting {
    h: Harness,
    a: String,
}

impl Setting {
    async fn new() -> Self {
        let h = Harness::new();
        let a = tenant(&h, "acme").await;
        Setting { h, a }
    }

    /// Sets a profile of `tenant`.
    async fn put(&self, tenant: &str, id: &str, source: Value, count: u32, budget: u32) -> Reply {
        let body = json!({"source": source, "count": count, "budget": budget});
        self.put_body(tenant, id, body).await
    }

    async fn put_body(&self, tenant: &str, id: &str, body: Value) -> Reply {
        let path = format!("/internal/v1/tenants/{tenant}/warm-profiles/{id}");
        self.h.put(&path, API, body).await
    }

    async fn fail(&self, id: &str, reason: &str) -> Reply {
        let path = format!("/internal/v1/tenants/{}/warm-profiles/{id}/failure", self.a);
        let failure = json!({"reason": reason, "message": "no room", "at": self.h.clock_ms()});
        self.h.put(&path, ADMIN, json!({"failure": failure})).await
    }

    async fn remove(&self, tenant: &str, id: &str) -> Reply {
        let path = format!("/internal/v1/tenants/{tenant}/warm-profiles/{id}");
        self.h.delete(&path, API).await
    }

    async fn snapshot(&self) -> Value {
        let snapshot = self.h.get(&format!("{POLICIES}/snapshot"), API).await;
        snapshot.expect(200).clone()
    }

    async fn revision(&self) -> u64 {
        self.snapshot().await["revision"].as_u64().unwrap()
    }

    /// Registers content `n` of `name`; answers the version's artifact.
    async fn version(&self, name: &str, n: u128) -> String {
        let id = template_artifact(&self.a, n);
        let body = registration(&self.a, name, &id, "o1");
        self.h.post(TEMPLATES, API, body).await.expect(201);
        id
    }

    /// Records a checkpoint on a version.
    async fn prepare(&self, template: &str, n: u128) {
        let startup = ready_startup(&self.h, &self.a, n).await;
        let body = startup_record(&self.a, template, &startup);
        let path = "/internal/v1/templates:startup";
        self.h.post(path, ADMIN, body).await.expect(200);
    }

    async fn delete_version(&self, name: &str, version: u64) {
        let path = format!("{TEMPLATES}/{}/{name}?version={version}", self.a);
        self.h.delete(&path, API).await.expect(200);
    }

    /// The source that boots `template` of `a`.
    fn boot(&self, template: &str) -> Value {
        json!({"kind": "boot", "template": format!("{}/{template}", self.a)})
    }

    /// The source that restores `template` of `a`.
    fn restore(&self, template: &str) -> Value {
        json!({"kind": "restore", "template": format!("{}/{template}", self.a)})
    }
}

/// The profiles of a snapshot, as their tenant, their ID and their count.
fn listed(snapshot: &Value) -> Vec<(String, String, u64)> {
    let of = |p: &Value| {
        let text = |field: &str| p[field].as_str().unwrap().to_owned();
        (text("tenant_id"), text("id"), p["count"].as_u64().unwrap())
    };
    let profiles = snapshot["warm_profiles"].as_array().unwrap();
    profiles.iter().map(of).collect()
}

/// The views of a snapshot: whose, of what, and the version, none where there is no record.
fn views(snapshot: &Value) -> Vec<(String, String, String, Option<u64>)> {
    let of = |v: &Value| {
        let text = |field: &str| v[field].as_str().unwrap().to_owned();
        let version = v["record"]["version"].as_u64();
        (text("tenant_id"), text("template"), text("kind"), version)
    };
    let mut views: Vec<_> = snapshot["warm_templates"]
        .as_array()
        .unwrap()
        .iter()
        .map(of)
        .collect();
    views.sort();
    views
}

// ---- which writes are news

#[tokio::test]
async fn a_profile_set_again_as_it_is_changes_nothing() {
    let s = Setting::new().await;
    let web = async |count| s.put(&s.a, "web", s.boot("base"), count, 100).await;
    let made = web(3).await.expect(200).clone();
    assert_eq!(made["created_at"], START_MS);
    assert_eq!(made["updated_at"], START_MS);
    let revision = s.revision().await;
    s.h.clock.advance(100);
    assert_eq!(web(3).await.expect(200), &made);
    assert_eq!(s.revision().await, revision);
    s.h.clock.advance(100);
    let changed = web(5).await.expect(200).clone();
    assert_eq!(changed["created_at"], START_MS);
    assert_eq!(changed["updated_at"], START_MS + 200);
    assert!(s.revision().await > revision);
}

#[tokio::test]
async fn a_profile_s_network_is_one_of_its_settings() {
    let s = Setting::new().await;
    let with = |network: Value| {
        let mut body = json!({"source": s.boot("base"), "count": 1, "budget": 10});
        if !network.is_null() {
            body["network"] = network;
        }
        body
    };
    let native = json!({
        "egress_mode": "native", "adapter_profile_version": 1, "inspection": "packet",
        "policy": {"restrictions": [{"policy_id": "base", "version": "v1"}]}
    });
    let mut resolving = native.clone();
    resolving["dns"] = json!({"servers": [{"address": "10.0.0.53", "port": 53}]});
    let mut before = s.revision().await;
    for (network, is_news) in [
        (&native, true),
        (&native, false),
        (&resolving, true),
        (&Value::Null, true),
        (&Value::Null, false),
    ] {
        let answer = s.put_body(&s.a, "web", with(network.clone())).await;
        let kept = answer.expect(200)["network"].clone();
        let snapshot = s.snapshot().await;
        assert_eq!(snapshot["warm_profiles"][0]["network"], kept);
        for field in ["egress_mode", "policy", "dns"] {
            assert_eq!(kept[field], network[field], "{field}: {kept:#}");
        }
        let revision = snapshot["revision"].as_u64().unwrap();
        assert_eq!(revision > before, is_news, "{network}");
        before = revision;
    }
}

#[tokio::test]
async fn a_removed_profile_leaves_the_snapshot_and_nothing_is_removed_twice() {
    let s = Setting::new().await;
    let other = tenant(&s.h, "globex").await;
    let nothing = s.revision().await;
    assert!(views(&s.snapshot().await).is_empty());
    let web = s.put(&s.a, "web", s.boot("base"), 1, 10).await;
    let set = s.snapshot().await;
    let with = set["revision"].as_u64().unwrap();
    assert!(with > nothing);
    assert_eq!(views(&set).len(), 1);
    let not_theirs = s.remove(&other, "web").await;
    not_theirs.refused(404, "not_found");
    assert_eq!(s.revision().await, with);
    assert_eq!(s.remove(&s.a, "web").await.expect(200), web.expect(200));
    let gone = s.snapshot().await;
    let without = gone["revision"].as_u64().unwrap();
    assert!(without > with);
    assert!(listed(&gone).is_empty());
    assert!(views(&gone).is_empty());
    s.remove(&s.a, "web").await.refused(404, "not_found");
    assert_eq!(s.revision().await, without);
}

#[tokio::test]
async fn a_profile_s_failure_is_told_while_its_settings_stand() {
    let s = Setting::new().await;
    s.put(&s.a, "web", s.boot("base"), 1, 10).await.expect(200);
    let unknown = s.fail("api", "quota_exhausted").await;
    unknown.refused(404, "not_found");
    let mut before = s.revision().await;
    for (reason, is_news) in [
        ("quota_exhausted", true),
        ("quota_exhausted", false),
        ("snapshot_not_ready", true),
    ] {
        s.h.clock.advance(1_000);
        let told = s.fail("web", reason).await;
        assert_eq!(told.expect(200)["last_failure"]["reason"], reason);
        let revision = s.revision().await;
        assert_eq!(revision > before, is_news, "{reason}");
        before = revision;
    }
    let same = s.put(&s.a, "web", s.boot("base"), 1, 10).await;
    let kept = &same.expect(200)["last_failure"]["reason"];
    assert_eq!(kept, "snapshot_not_ready");
    let more = s.put(&s.a, "web", s.boot("base"), 2, 10).await;
    assert_eq!(more.expect(200)["last_failure"], Value::Null);
}

/// Every replica reads the snapshot again when the revision moves, so it moves for what the
/// snapshot shows and for nothing else.
#[tokio::test]
async fn the_revision_moves_with_each_write_of_a_template_that_a_profile_names() {
    let s = Setting::new().await;
    s.put(&s.a, "web", s.boot("base"), 1, 10).await.expect(200);
    let mut before = s.revision().await;
    let mut moved = async |what: &str, news: bool| {
        let read = s.snapshot().await;
        for _ in 0..3 {
            assert_eq!(s.snapshot().await, read, "{what}");
        }
        let revision = read["revision"].as_u64().unwrap();
        assert_eq!(revision > before, news, "{what}");
        before = revision;
    };
    let one = s.version("base", 1).await;
    moved("a first version", true).await;
    s.prepare(&one, 11).await;
    moved("a checkpoint", true).await;
    let two = s.version("base", 2).await;
    moved("a newer version", true).await;
    let level = json!({
        "reader": s.a, "distribution": "full", "flat_disk": false, "flat_memory": false
    });
    let path = format!("{TEMPLATES}/{}/base/distribution", s.a);
    s.h.put(&path, API, level).await.expect(200);
    moved("a distribution level", true).await;
    s.prepare(&two, 12).await;
    moved("the newer one's checkpoint", true).await;
    s.delete_version("base", 1).await;
    moved("the delete of the older one", true).await;

    let again = registration(&s.a, "base", &two, "o1");
    s.h.post(TEMPLATES, API, again).await.expect(200);
    moved("a registration sent again", false).await;
    ready_startup(&s.h, &s.a, 13).await;
    moved("a checkpoint that no template names", false).await;
    let generation = async || {
        let snapshot = s.snapshot().await;
        snapshot["template_generation"].as_u64().unwrap()
    };
    let at = generation().await;
    s.version("other", 3).await;
    assert!(generation().await > at);
    moved("another template", false).await;
}

#[tokio::test]
async fn a_restart_moves_no_revision_and_hides_no_write_that_nobody_had_read() {
    let mut s = Setting::new().await;
    let one = s.version("base", 1).await;
    s.prepare(&one, 11).await;
    let web = s.put(&s.a, "web", s.restore("base"), 1, 100).await;
    web.expect(200);
    let before = s.snapshot().await;
    assert_eq!(views(&before)[0].3, Some(1));
    s.h = s.h.restarted();
    assert_eq!(s.snapshot().await, before);

    let two = s.version("base", 2).await;
    s.prepare(&two, 12).await;
    s.h = s.h.restarted();
    let after = s.snapshot().await;
    assert!(after["revision"].as_u64() > before["revision"].as_u64());
    assert_eq!(views(&after)[0].3, Some(2));
}

// ---- what a tenant may keep

#[tokio::test]
async fn the_snapshot_lists_every_tenant_s_profiles_in_one_order() {
    let s = Setting::new().await;
    let other = tenant(&s.h, "globex").await;
    let (first, second) = if s.a < other {
        (&s.a, &other)
    } else {
        (&other, &s.a)
    };
    for tenant in [first, second] {
        let policy = tenant_policy(tenant, "none");
        s.h.post(POLICIES, API, policy).await.expect(200);
    }
    for (tenant, id) in [(second, "b"), (first, "z"), (first, "a")] {
        let source = json!({"kind": "boot", "template": format!("{tenant}/{id}")});
        s.put(tenant, id, source, 1, 10).await.expect(200);
    }
    let snapshot = s.snapshot().await;
    let expected = [(first, "a"), (first, "z"), (second, "b")];
    let expected = expected.map(|(tenant, id)| (tenant.clone(), id.to_owned(), 1));
    assert_eq!(listed(&snapshot), expected);
    let policies = snapshot["policies"].as_array().unwrap().iter();
    let of: Vec<&Value> = policies.map(|p| &p["tenant_id"]).collect();
    assert_eq!(of, [&json!(first), &json!(second)]);
}

#[tokio::test]
async fn another_kind_of_start_and_another_size_are_other_sources() {
    let s = Setting::new().await;
    let other = tenant(&s.h, "globex").await;
    let restore = s.restore("t");
    s.put(&s.a, "one", restore.clone(), 1, 100)
        .await
        .expect(200);
    let revision = s.revision().await;
    let twice = s.put(&s.a, "two", restore.clone(), 1, 100).await;
    twice.refused(409, "lifecycle_conflict");
    assert_eq!(s.revision().await, revision);
    for (id, vcpus) in [("small", 2), ("large", 4)] {
        let mut source = s.boot("t");
        source["vcpus"] = json!(vcpus);
        s.put(&s.a, id, source, 1, 100).await.expect(200);
    }
    s.put(&other, "one", restore.clone(), 1, 100)
        .await
        .expect(200);
    let moved = s.put(&s.a, "one", s.restore("u"), 1, 100).await;
    moved.expect(200);
    let freed = s.put(&s.a, "two", restore, 1, 100).await;
    freed.expect(200);
}

#[tokio::test]
async fn a_tenant_with_eight_profiles_changes_one_or_removes_one() {
    let s = Setting::new().await;
    let other = tenant(&s.h, "globex").await;
    let set = async |id: usize, count: u32| {
        let source = s.boot(&format!("t{id}"));
        s.put(&s.a, &format!("p{id}"), source, count, 100).await
    };
    for id in 1..=8 {
        set(id, 1).await.expect(200);
    }
    set(9, 1).await.refused(429, "quota_exceeded");
    set(1, 2).await.expect(200);
    s.put(&other, "p1", s.boot("t9"), 1, 100).await.expect(200);
    s.remove(&s.a, "p8").await.expect(200);
    set(9, 1).await.expect(200);
    set(8, 1).await.refused(429, "quota_exceeded");
}

#[tokio::test]
async fn the_budget_counts_the_other_profiles_and_the_new_count() {
    let s = Setting::new().await;
    let other = tenant(&s.h, "globex").await;
    let set =
        async |id: &str, count: u32, budget: u32| s.put(&s.a, id, s.boot(id), count, budget).await;
    set("web", 3, 5).await.expect(200);
    let before = s.snapshot().await;
    set("api", 3, 5).await.refused(429, "quota_exceeded");
    set("web", 6, 5).await.refused(429, "quota_exceeded");
    assert_eq!(s.snapshot().await, before, "a refusal keeps nothing");
    set("api", 2, 5).await.expect(200);
    set("web", 4, 5).await.refused(429, "quota_exceeded");
    let theirs = s.put(&other, "web", s.boot("web"), 5, 5).await;
    theirs.expect(200);

    // The budget is lowered below what is kept: the profiles may come down to it, and no other
    // way leads there.
    set("web", 4, 10).await.expect(200);
    set("api", 4, 10).await.expect(200);
    set("web", 3, 4).await.expect(200);
    set("web", 4, 4).await.refused(429, "quota_exceeded");
    set("new", 1, 4).await.refused(429, "quota_exceeded");
    set("web", 1, 4).await.expect(200);
    set("api", 2, 4).await.expect(200);
    set("new", 1, 4).await.expect(200);
    let counts: Vec<_> = listed(&s.snapshot().await)
        .into_iter()
        .filter(|(tenant, ..)| *tenant == s.a)
        .map(|(_, id, count)| (id, count))
        .collect();
    let expected = [("api", 2), ("new", 1), ("web", 1)];
    assert_eq!(counts, expected.map(|(id, count)| (id.to_owned(), count)));
}

/// Each caller alone is within the budget. The second has to see what the first one kept.
#[tokio::test(flavor = "multi_thread")]
async fn two_profiles_set_at_once_do_not_pass_one_budget() {
    let s = Setting::new().await;
    for round in 0..16u32 {
        let t = tenant(&s.h, &format!("t{round}")).await;
        let answers = s.h.race(2, |i, tx| {
            let body = json!({
                "source": {"kind": "boot", "template": format!("{t}/p{i}")},
                "count": 3, "budget": 5
            });
            tenants::put_profile(
                tx,
                &t,
                &format!("p{i}"),
                &boundary::from_value(body).unwrap(),
            )
        });
        let kept = answers.iter().filter(|a| a.is_ok()).count();
        assert_eq!(kept, 1, "{answers:?}");
        for refused in answers.into_iter().filter_map(std::result::Result::err) {
            assert_eq!(refused.refusal(), Some(Refusal::QuotaExceeded));
        }
        let snapshot = s.snapshot().await;
        let own = listed(&snapshot).into_iter().filter(|(of, ..)| *of == t);
        assert_eq!(own.map(|(.., count)| count).sum::<u64>(), 3);
    }
}

/// The snapshot is one document for every replica: a name in it that the contract does not take
/// would keep all of them from reading any of it.
#[tokio::test]
async fn a_malformed_profile_is_refused_and_not_kept() {
    let s = Setting::new().await;
    let good = || s.boot("base");
    let long = "w".repeat(64);
    for id in ["Web", "-web", "web%20space", "%C3%A9", long.as_str()] {
        let answer = s.put(&s.a, id, good(), 1, 10).await;
        assert_eq!(answer.status.as_u16(), 400, "{id}: {:#}", answer.body);
    }
    let mut no_cpu = good();
    no_cpu["vcpus"] = json!(0);
    let of = |template: &str| json!({"kind": "boot", "template": template});
    for (what, source, count) in [
        ("no stock", good(), 0),
        ("no template", of(""), 1),
        ("no owner", of("base"), 1),
        (
            "no version after the @",
            of(&format!("{}/base@one", s.a)),
            1,
        ),
        ("no vCPU", no_cpu, 1),
    ] {
        let answer = s.put(&s.a, "web", source, count, 10).await;
        assert_eq!(answer.status.as_u16(), 400, "{what}: {:#}", answer.body);
    }
    let stranger = s.put("zzzzzzzz", "web", good(), 1, 10).await;
    stranger.refused(404, "not_found");
    assert!(listed(&s.snapshot().await).is_empty());
    let longest = "w".repeat(63);
    s.put(&s.a, &longest, good(), 1, 10).await.expect(200);
}

// ---- which version a source is

#[tokio::test]
async fn each_source_is_the_version_that_its_start_would_take() {
    let s = Setting::new().await;
    let one = s.version("base", 1).await;
    s.prepare(&one, 11).await;
    s.version("base", 2).await;
    for (id, source) in [
        ("p1", s.restore("base")),
        ("p2", s.restore("base@2")),
        ("p3", s.boot("base")),
        ("p4", s.boot("base@1")),
        ("p5", s.boot("base@9")),
        ("p6", s.boot("unheard")),
    ] {
        s.put(&s.a, id, source, 1, 100).await.expect(200);
    }
    let of = |name: &str| format!("{}/{name}", s.a);
    let view =
        |template: &str, kind: &str, version| (s.a.clone(), of(template), kind.to_owned(), version);
    let mut expected = vec![
        view("base", "ready_snapshot", Some(1)),
        // It has no checkpoint: the profile is not ready, and no other version stands in.
        view("base@2", "ready_snapshot", None),
        view("base", "latest", Some(2)),
        view("base@1", "latest", Some(1)),
        view("base@9", "latest", None),
        view("unheard", "latest", None),
    ];
    expected.sort();
    assert_eq!(views(&s.snapshot().await), expected);
}

#[tokio::test]
async fn a_template_has_one_view_for_each_tenant_and_kind_of_start() {
    let s = Setting::new().await;
    let other = tenant(&s.h, "globex").await;
    let mut sizes = [2, 4].map(|vcpus| {
        let mut source = s.boot("web");
        source["vcpus"] = json!(vcpus);
        source
    });
    let [small, large] = &mut sizes;
    for (tenant, id, source) in [
        (&s.a, "p1", s.restore("web")),
        (&s.a, "p2", small.take()),
        (&s.a, "p3", large.take()),
        (&s.a, "p4", s.restore("web@2")),
        (&other, "p1", s.restore("web")),
    ] {
        s.put(tenant, id, source, 1, 100).await.expect(200);
    }
    // What names no version of an owner has no stock, and is told so when it is set.
    for template in ["base", "web@0"] {
        let source = json!({"kind": "restore", "template": template});
        let answer = s.put(&s.a, "p9", source, 1, 100).await;
        answer.refused(400, "invalid_request");
    }
    let snapshot = s.snapshot().await;
    let (web, second) = (format!("{}/web", s.a), format!("{}/web@2", s.a));
    let view = |tenant: &str, template: &str, kind: &str| {
        let text = |text: &str| text.to_owned();
        (text(tenant), text(template), text(kind), None)
    };
    let mut expected = vec![
        view(&s.a, &web, "latest"),
        view(&s.a, &web, "ready_snapshot"),
        view(&s.a, &second, "ready_snapshot"),
        view(&other, &web, "ready_snapshot"),
    ];
    expected.sort();
    assert_eq!(views(&snapshot), expected);
}

#[tokio::test]
async fn a_source_that_names_a_deleted_version_is_none() {
    let s = Setting::new().await;
    for n in [1, 2] {
        let version = s.version("base", n).await;
        s.prepare(&version, 10 + n).await;
    }
    s.put(&s.a, "web", s.boot("base@1"), 1, 10)
        .await
        .expect(200);
    let version = async || {
        let snapshot = s.snapshot().await;
        let revision = snapshot["revision"].as_u64().unwrap();
        (views(&snapshot)[0].3, revision)
    };
    let (held, before) = version().await;
    assert_eq!(held, Some(1));
    s.delete_version("base", 1).await;
    let (gone, after) = version().await;
    assert_eq!(gone, None);
    assert!(after > before);
}

// ---- the policies beside them

/// A field that the row lost would be read as "no limit".
#[tokio::test]
async fn a_policy_is_read_back_as_it_was_written() {
    let s = Setting::new().await;
    let version = format!(
        "/internal/v1/tenants/{}/network-policies/egress/versions/v1",
        s.a
    );
    let ceiling = s.h.put(&version, API, policy_document("10.0.0.0/8"));
    ceiling.await.expect(200);
    let mut policy = tenant_policy(&s.a, "grants");
    policy["network_ceiling"] = json!({"policy_id": "egress", "version": "v1"});
    policy["auth_epoch"] = json!(7);
    policy["quota_mode"] = json!("off");
    policy["quota_limit"] = json!(41);
    policy["quota_margin"] = json!(3);
    policy["replica_period_secs"] = json!(300);
    policy["config_revision"] = json!(12);
    policy["virt"] = json!("hardware");
    let set = s.h.post(POLICIES, API, policy.clone()).await;
    set.expect(200);
    policy["updated_at"] = json!(START_MS);
    assert_eq!(s.snapshot().await["policies"], json!([policy]));

    let before = s.revision().await;
    for field in ["auth_epoch", "quota_limit", "max_class", "artifact_sharing"] {
        let mut short = policy.clone();
        short.as_object_mut().unwrap().remove(field);
        short["config_revision"] = json!(13);
        let answer = s.h.post(POLICIES, API, short).await;
        answer.refused(400, "invalid_request");
    }
    assert_eq!(s.revision().await, before);
}

/// A poll is answered by the snapshot it holds, and only to somebody who may read it.
#[tokio::test]
async fn a_poll_that_holds_the_snapshot_is_sent_none_and_a_stranger_nothing() {
    let s = Setting::new().await;
    let path = format!("{POLICIES}/snapshot");
    let poll = async |token: Option<&str>, tag: &str| {
        let held = [("if-none-match", tag)];
        s.h.call_with(Method::GET, &path, token, None, &held).await
    };
    let held = s.h.get(&path, API).await;
    let held = held.headers["etag"].to_str().unwrap().to_owned();
    for tag in [held.clone(), format!("W/{held}")] {
        let answer = poll(Some(API), &tag).await;
        assert_eq!(answer.expect(304), &Value::Null, "{tag}");
        assert_eq!(answer.headers["etag"], held.as_str(), "{tag}");
        poll(None, &tag).await.refused(401, "unauthenticated");
    }
    // A caller that holds every snapshot there may be holds none that it could name.
    poll(Some(API), "*").await.expect(200);
    s.put(&s.a, "web", s.boot("base"), 1, 10).await.expect(200);
    let changed = poll(Some(API), &held).await;
    changed.expect(200);
    assert_ne!(changed.headers["etag"], held.as_str());
}
