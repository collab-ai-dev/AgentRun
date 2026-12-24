#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Templates: what a read of a name costs beside many versions and many names, whose version a
//! reader is answered, and the mark that a write leaves for those who keep a read.

mod support;

use agentrun_cp_store::backend::{Cond, Row, Select, Value as Cell};
use agentrun_cp_store::logic::{templates, tenants};
use agentrun_cp_store::schema::Table;
use agentrun_internal_api::feed::FeedMark;
use agentrun_internal_api::models::{StoreTemplateRecord, WarmTemplateKind};
use serde_json::{Value, json};
use support::*;

const LATEST: WarmTemplateKind = WarmTemplateKind::Latest;
const READY: WarmTemplateKind = WarmTemplateKind::ReadySnapshot;

async fn registered(h: &Harness, body: Value) -> u64 {
    let reply = h.post("/internal/v1/templates", API, body).await;
    reply.expect(201)["version"].as_u64().unwrap()
}

async fn prepared(h: &Harness, owner: &str, template: &str, n: u128) -> String {
    let checkpoint = ready_startup(h, owner, n).await;
    let body = startup_record(owner, template, &checkpoint);
    h.post("/internal/v1/templates:startup", ADMIN, body)
        .await
        .expect(200);
    checkpoint
}

fn mark(reply: &Reply) -> Option<i64> {
    let header = reply.headers.get("agentrun-template-mark")?;
    Some(header.to_str().unwrap().parse().unwrap())
}

/// Copies the one version of `name` to the numbers `2..=last`, as its registrations would have
/// left them, and makes the last the latest.
fn grow(h: &Harness, owner: &str, name: &str, last: i64) {
    h.write(|tx| {
        let key = [Cell::text(owner), Cell::text(name)];
        let of = |v: i64| [key[0].clone(), key[1].clone(), Cell::Int(v)];
        let lock = agentrun_cp_store::backend::Lock::None;
        let first = tx.get(Table::Templates, &of(1), lock)?.unwrap();
        let mut body: Value = serde_json::from_str(first.text("body")?).unwrap();
        let mut rows = Vec::new();
        for v in 2..=last {
            let artifact = format!("{}-{name}-{v}", template_artifact(owner, 0));
            body["record"]["version"] = json!(v);
            body["record"]["artifact_id"] = json!(artifact);
            let mut row = first.clone();
            row.set("version", v)?;
            row.set("artifact_id", artifact)?;
            row.set("content_key", format!("{name}-{v}"))?;
            row.set("body", body.to_string())?;
            rows.push(row);
        }
        tx.insert_all(Table::Templates, &rows)?;
        let mut named = tx.get(Table::TemplateNames, &key, lock)?.unwrap();
        named.set("last_version", last)?;
        named.set("latest", rows.last().unwrap().text("artifact_id")?)?;
        tx.update(&named)
    })
    .unwrap();
}

#[tokio::test]
async fn a_read_of_a_name_costs_the_same_however_many_versions_it_has() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    for (name, n) in [("few", 1), ("many", 2)] {
        registered(&h, registration(&t, name, &template_artifact(&t, n), "o1")).await;
        prepared(&h, &t, &template_artifact(&t, n), 40 + n).await;
    }
    grow(&h, &t, "few", 2);
    grow(&h, &t, "many", 5_000);
    for kind in [LATEST, READY] {
        let read = |name: &'static str| {
            let t = &t;
            counted(&h, move |tx| {
                templates::read(tx, Some(t), t, name, None, kind)
            })
        };
        let (few, small) = read("few");
        let (many, large) = read("many");
        assert_eq!(few.version, if kind == LATEST { 2 } else { 1 });
        assert_eq!(many.version, if kind == LATEST { 5_000 } else { 1 });
        assert_eq!(large.rows["templates"], 1, "one version is opened");
        assert_eq!(large.rows, small.rows);
        assert_eq!(large.statements, small.statements);
        assert!(large.statements <= 4, "{}", large.statements);
    }
    // So does the next registration.
    let next = registration(&t, "many", &template_artifact(&t, 3), "o3");
    assert_eq!(registered(&h, next).await, 5_001);
}

#[tokio::test]
async fn a_page_of_names_reads_its_own_names_and_no_others() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    registered(&h, registration(&t, "n", &template_artifact(&t, 1), "o1")).await;
    // Two owners' names beside each other, all at the one version there is.
    h.write(|tx| {
        let all = Select::from(Table::TemplateNames);
        let first = tx.select(&all)?.remove(0);
        let mut rows = Vec::new();
        for owner in ["aa", "zz"] {
            for n in 0..2_000 {
                let mut row = first.clone();
                row.set("owner", owner)?;
                row.set("name", format!("n{n:04}"))?;
                rows.push(row);
            }
        }
        tx.insert_all(Table::TemplateNames, &rows)
    })
    .unwrap();
    let mut after: Option<String> = None;
    let mut seen = Vec::new();
    let mut statements = 0;
    loop {
        let (page, reads) = counted(&h, |tx| templates::catalog(tx, after.as_deref(), 256));
        assert!(reads.rows["template_names"] <= 257, "{:?}", reads.rows);
        statements = statements.max(reads.statements);
        seen.extend(
            page.entries
                .iter()
                .map(|e| (e.owner.clone(), e.name.clone())),
        );
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    assert_eq!(seen.len(), 4_001);
    assert!(seen.windows(2).all(|w| w[0] < w[1]), "in order, each once");
    assert!(statements <= 6, "{statements} statements a page");
}

#[tokio::test]
async fn a_reader_is_answered_the_newest_version_it_may_read() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let reader = tenant(&h, "reader").await;
    let stranger = tenant(&h, "stranger").await;
    let policy = tenant_policy(&t, "publish");
    h.post("/internal/v1/tenants/policies", API, policy)
        .await
        .expect(200);
    let published = template_artifact(&t, 1).replacen("art1-", "art1-pub-", 1);
    let open = registration(&t, "base", &published, "o1");
    let mut granted = registration(&t, "base", &template_artifact(&t, 2), "o2");
    granted["grants"] = json!([reader]);
    let own = registration(&t, "base", &template_artifact(&t, 3), "o3");
    for (n, body) in [open, granted, own].into_iter().enumerate() {
        assert_eq!(registered(&h, body).await, n as u64 + 1);
    }
    let read = |who: &str, kind| -> Option<u64> {
        h.read(|tx| templates::warm_read(tx, who, &format!("{t}/base"), kind))
            .unwrap()
            .map(|r: StoreTemplateRecord| r.version)
    };
    assert_eq!(read(&t, LATEST), Some(3));
    assert_eq!(read(&reader, LATEST), Some(2));
    assert_eq!(read(&stranger, LATEST), Some(1));
    assert_eq!(read(&t, READY), None);
    // The same with a checkpoint: each reader's own newest that has one.
    prepared(&h, &t, &published, 61).await;
    assert_eq!(read(&reader, READY), Some(1));
    prepared(&h, &t, &template_artifact(&t, 2), 62).await;
    prepared(&h, &t, &template_artifact(&t, 3), 63).await;
    assert_eq!(read(&t, READY), Some(3));
    assert_eq!(read(&reader, READY), Some(2));
    assert_eq!(read(&stranger, READY), Some(1));
    // The page of versions answers each reader its own.
    let page = async |who: &str| -> Vec<u64> {
        let path = format!("/internal/v1/templates/{t}/base/versions?reader={who}");
        let reply = h.get(&path, API).await;
        let page = reply.expect(200)["templates"].as_array().unwrap().clone();
        page.iter()
            .map(|v| v["version"].as_u64().unwrap())
            .collect()
    };
    assert_eq!(page(&t).await, [1, 2, 3]);
    assert_eq!(page(&reader).await, [1, 2]);
    assert_eq!(page(&stranger).await, [1]);
    // A published version that is deleted is no reader's any more.
    h.delete(&format!("/internal/v1/templates/{t}/base?version=1"), API)
        .await
        .expect(200);
    assert_eq!(read(&stranger, LATEST), None);
    assert_eq!(read(&stranger, READY), None);
    assert_eq!(read(&reader, LATEST), Some(2));
}

#[tokio::test]
async fn a_deleted_version_is_not_answered_again_by_a_registration_of_its_content() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let mut first = registration(&t, "base", &template_artifact(&t, 1), "o1");
    assert_eq!(registered(&h, first.clone()).await, 1);
    let second = registration(&t, "base", &template_artifact(&t, 2), "o1");
    assert_eq!(registered(&h, second).await, 2);
    let path = format!("/internal/v1/templates/{t}/base?version=1");
    h.delete(&path, API).await.expect(200);
    // The delete is the same call again: it answers as it did.
    assert_eq!(h.delete(&path, API).await.expect(200)["version"], 1);
    first["artifact_id"] = json!(template_artifact(&t, 3));
    assert_eq!(registered(&h, first).await, 3, "the content is read again");
    let read = format!("/internal/v1/templates/{t}/base?reader={t}");
    assert_eq!(h.get(&read, API).await.expect(200)["version"], 3);
}

/// Three tenants that may share as they like, and one that nobody shares with.
async fn sharers(h: &Harness) -> [String; 4] {
    let mut tenants = Vec::new();
    for name in ["maker", "given", "also-given", "stranger"] {
        let t = tenant(h, name).await;
        let policy = tenant_policy(&t, "publish");
        h.post("/internal/v1/tenants/policies", API, policy)
            .await
            .expect(200);
        tenants.push(t);
    }
    tenants.try_into().unwrap()
}

/// Registers a version of `owner` that its sandbox of `source` became.
async fn publish(
    h: &Harness,
    owner: &str,
    source: Option<&str>,
    n: u128,
    (published, grants): (bool, &[&String]),
) -> Result<String, String> {
    let id = template_artifact(owner, n);
    let id = if published {
        id.replace("art1-", "art1-pub-")
    } else {
        id
    };
    let mut body = registration(owner, &format!("n{n}"), &id, "o1");
    if !grants.is_empty() {
        body["grants"] = json!(grants);
    }
    if let Some(source) = source {
        body["source_artifact_id"] = json!(source);
    }
    let reply = h.post("/internal/v1/templates", ADMIN, body).await;
    match reply.status.as_u16() {
        201 => Ok(id),
        _ => Err(reply.body["code"].as_str().unwrap().to_owned()),
    }
}

#[tokio::test]
async fn a_version_made_of_another_tenant_s_is_read_by_no_more_than_that_one() {
    let h = Harness::new();
    let [maker, given, also, stranger] = sharers(&h).await;
    let own = (false, &[][..]);
    let open = publish(&h, &maker, None, 1, (true, &[])).await.unwrap();
    let to = [&given, &also];
    let shared = publish(&h, &maker, None, 2, (false, &to)).await.unwrap();
    let mine = publish(&h, &given, None, 3, own).await.unwrap();
    // What the tenant made of the shared one, for itself: it hides nothing.
    let made = publish(&h, &given, Some(&shared), 4, own).await.unwrap();
    let again = publish(&h, &given, Some(&made), 5, own).await.unwrap();

    let audiences: [(bool, Vec<&String>); 5] = [
        (false, vec![]),
        (false, vec![&maker]),
        (false, vec![&also]),
        (false, vec![&also, &stranger]),
        (true, vec![]),
    ];
    let anything = [true; 5];
    let narrower = [true, true, true, false, false];
    let cases = [
        ("everybody's", &given, &open, anything),
        ("a shared one", &given, &shared, narrower),
        ("its own", &given, &mine, anything),
        ("its own of a shared one", &given, &made, narrower),
        ("its own of that", &given, &again, narrower),
        ("a shared one, by its owner", &maker, &shared, anything),
        ("one that it may not read", &stranger, &shared, [false; 5]),
    ];
    let mut n = 100;
    for (case, publisher, source, allowed) in cases {
        for ((published, grants), allowed) in audiences.iter().zip(allowed) {
            // An owner is not in its own grants.
            let grants: Vec<&String> = grants.iter().copied().filter(|g| *g != publisher).collect();
            n += 1;
            let answer = publish(&h, publisher, Some(source), n, (*published, &grants)).await;
            let case = format!("{case}: published {published}, grants {}", grants.len());
            match answer {
                Ok(_) => assert!(allowed, "{case}"),
                Err(code) => {
                    assert!(!allowed, "{case}: {code}");
                    assert_eq!(code, "forbidden", "{case}");
                }
            }
        }
    }
}

#[tokio::test]
async fn a_version_that_its_owner_took_back_is_handed_on_by_nobody() {
    let h = Harness::new();
    let [maker, given, also, _] = sharers(&h).await;
    let to = [&given, &also];
    let own = (false, &[][..]);
    let shared = publish(&h, &maker, None, 1, (false, &to)).await.unwrap();
    let made = publish(&h, &given, Some(&shared), 2, own).await.unwrap();
    // The latest version of a name is not deleted: a newer one takes its place first.
    let newer = registration(&maker, "n1", &template_artifact(&maker, 9), "o9");
    assert_eq!(registered(&h, newer).await, 2);
    let path = format!("/internal/v1/templates/{maker}/n1?version=1");
    h.delete(&path, API).await.expect(200);
    // The build ran meanwhile: its registration is refused, for the tenant itself too.
    let late = publish(&h, &given, Some(&shared), 3, own).await;
    assert_eq!(late.unwrap_err(), "forbidden");
    // What the tenant made in time it keeps, for itself.
    publish(&h, &given, Some(&made), 4, own).await.unwrap();
    let handed = publish(&h, &given, Some(&made), 5, (false, &[&also])).await;
    assert_eq!(handed.unwrap_err(), "forbidden");
}

#[tokio::test]
async fn a_version_is_found_by_its_artifact_in_one_read() {
    let h = Harness::new();
    let [maker, given, _, stranger] = sharers(&h).await;
    let shared = publish(&h, &maker, None, 1, (false, &[&given]))
        .await
        .unwrap();
    let path = |reader: &str| format!("/internal/v1/template-versions/{shared}?reader={reader}");
    for reader in [&maker, &given] {
        let found = h.get(&path(reader), API).await.expect(200).clone();
        assert_eq!(found["artifact_id"], json!(shared));
        assert_eq!(found["name"], "n1");
    }
    let hidden = h.get(&path(&stranger), API).await;
    assert_eq!(hidden.expect(404)["code"], "not_found");
    let (_, cost) = counted(&h, |tx| templates::by_artifact(tx, &given, &shared));
    assert_eq!(cost.rows["templates"], 1);
}

#[tokio::test]
async fn a_version_keeps_its_mount_slots_and_none_that_do_not_hold_together() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let mut body = registration(&t, "base", &template_artifact(&t, 1), "o1");
    let slot = json!({"name": "data", "provider": "nas", "access": "read_only",
        "guest_path": "/data"});
    body["mount_slots"] = json!([slot, slot]);
    h.post("/internal/v1/templates", API, body.clone())
        .await
        .expect(400);
    let read = format!("/internal/v1/templates/{t}/base?reader={t}");
    h.get(&read, API).await.expect(404);
    body["mount_slots"] = json!([slot]);
    assert_eq!(registered(&h, body).await, 1);
    let reply = h.get(&read, API).await;
    let kept = reply.expect(200);
    assert_eq!(kept["mount_slots"][0]["name"], "data");
}

#[tokio::test]
async fn a_deleted_checkpoint_moves_the_revision_of_the_profile_that_names_its_version() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let (v1, v2) = (template_artifact(&t, 1), template_artifact(&t, 2));
    registered(&h, registration(&t, "base", &v1, "o1")).await;
    let old = prepared(&h, &t, &v1, 71).await;
    registered(&h, registration(&t, "base", &v2, "o2")).await;
    prepared(&h, &t, &v2, 72).await;
    let pinned = json!({"source": {"kind": "restore", "template": format!("{t}/base@1")}, "count": 1, "budget": 1});
    h.put(
        &format!("/internal/v1/tenants/{t}/warm-profiles/p"),
        API,
        pinned,
    )
    .await
    .expect(200);
    let before = h.read(tenants::snapshot).unwrap();
    let view = before.warm_templates[0].record.as_ref().unwrap();
    assert_eq!(view.startups[0].artifact_id, old);
    // A snapshot no template names changes nothing a feed answers, and says so.
    let other = ready_startup(&h, &t, 73).await;
    let path = |id: &str| format!("/internal/v1/artifacts/{id}?tenant_id={t}");
    let reply = h.delete(&path(&other), API).await;
    reply.expect(200);
    assert_eq!(mark(&reply), None);
    assert_eq!(
        h.read(tenants::revision).unwrap().0.revision,
        before.revision
    );
    let reply = h.delete(&path(&old), API).await;
    reply.expect(200);
    let after = h.read(tenants::snapshot).unwrap();
    assert!(after.revision > before.revision, "the poll reads again");
    assert_eq!(mark(&reply), Some(after.revision as i64));
    assert!(after.warm_templates[0].record.is_none());
    let since = FeedMark::new(before.epoch.clone(), before.template_generation);
    let changed = h.read(|tx| templates::changes(tx, &since)).unwrap();
    assert_eq!(changed.entries.len(), 1);
    let rows = |of: &str| {
        let of = Cond::Eq("artifact_id", Cell::text(of));
        h.read(|tx| tx.count(Table::TemplateStartups, std::slice::from_ref(&of)))
            .unwrap()
    };
    assert_eq!(rows(&old), 0, "the version starts from it no more");
}

#[tokio::test]
async fn a_write_of_a_template_names_the_generation_that_carries_it() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let body = registration(&t, "base", &template_artifact(&t, 1), "o1");
    let generation = |h: &Harness| h.read(|tx| templates::catalog(tx, None, 1)).unwrap();
    let first = h.post("/internal/v1/templates", API, body.clone()).await;
    let first_mark = mark(&first).unwrap();
    assert_eq!(generation(&h).generation as i64, first_mark);
    let two = registration(&t, "base", &template_artifact(&t, 2), "o2");
    let second = mark(&h.post("/internal/v1/templates", API, two).await).unwrap();
    assert!(second > first_mark);
    // A registration that finds its content names the write that made the name as it is.
    let again = h.post("/internal/v1/templates", API, body).await;
    again.expect(200);
    assert_eq!(mark(&again), Some(second));
    let level =
        json!({"reader": t, "distribution": "disk", "flat_disk": false, "flat_memory": false});
    let path = format!("/internal/v1/templates/{t}/base/distribution");
    let set = mark(&h.put(&path, API, level).await).unwrap();
    assert!(set > second);
    let checkpoint = ready_startup(&h, &t, 81).await;
    let record = startup_record(&t, &template_artifact(&t, 2), &checkpoint);
    let prepared = h
        .post("/internal/v1/templates:startup", ADMIN, record)
        .await;
    prepared.expect(200);
    assert!(mark(&prepared).unwrap() > set);
    let path = format!("/internal/v1/templates/{t}/base?version=1");
    let deleted = mark(&h.delete(&path, API).await).unwrap();
    assert_eq!(generation(&h).generation as i64, deleted);
}

#[tokio::test]
async fn a_read_answers_the_kind_and_the_part_it_is_asked_for() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let (v1, v2) = (template_artifact(&t, 1), template_artifact(&t, 2));
    registered(&h, registration(&t, "base", &v1, "o1")).await;
    registered(&h, registration(&t, "base", &v2, "o2")).await;
    let read = async |query: &str| {
        let path = format!("/internal/v1/templates/{t}/base?reader={t}{query}");
        h.get(&path, API).await
    };
    read("&kind=ready_snapshot").await.refused(404, "not_found");
    let checkpoint = prepared(&h, &t, &v1, 91).await;
    assert_eq!(read("").await.expect(200)["version"], 2);
    let ready = read("&kind=ready_snapshot").await;
    assert_eq!(ready.expect(200)["version"], 1);
    assert_eq!(ready.body["startups"][0]["artifact_id"], checkpoint);
    let pinned = "&kind=ready_snapshot&version=2";
    read(pinned).await.refused(404, "not_found");
    read("&kind=newest").await.refused(400, "invalid_request");
    // A record without its contents: everything a restore looks at but the objects.
    let path = format!("/internal/v1/artifacts/{checkpoint}?reader={t}");
    let whole = h.get(&path, API).await.expect(200).clone();
    let part = h.get(&format!("{path}&contents=false"), API).await;
    let part = part.expect(200);
    assert_eq!(whole["object_digests"].as_array().unwrap().len(), 2);
    assert!(part["object_digests"].as_array().unwrap().is_empty());
    assert!(part["manifest"].is_null());
    for field in ["state", "manifest_digest", "durable_locations", "grants"] {
        assert_eq!(part[field], whole[field], "{field}");
    }
    let stranger = tenant(&h, "stranger").await;
    let path = format!("/internal/v1/artifacts/{checkpoint}?reader={stranger}&contents=false");
    h.get(&path, API).await.refused(404, "not_found");
}

/// A checkpoint is recorded for a version while its owner deletes it: whichever comes first, no
/// version starts from a checkpoint that is going, and none that is held goes.
#[tokio::test(flavor = "multi_thread")]
async fn a_checkpoint_is_recorded_or_deleted_never_both() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let v1 = template_artifact(&t, 1);
    registered(&h, registration(&t, "base", &v1, "o1")).await;
    for round in 0..20 {
        let checkpoint = ready_startup(&h, &t, 100 + round).await;
        let record = serde_json::from_value(startup_record(&t, &v1, &checkpoint)).unwrap();
        h.race(2, |racer, tx| match racer {
            0 => templates::record_startup(tx, &record).map(drop),
            _ => agentrun_cp_store::logic::artifacts::delete(tx, &checkpoint, &t).map(drop),
        });
        let started: Vec<Row> = h
            .read(|tx| tx.select(&Select::from(Table::TemplateStartups)))
            .unwrap();
        let path = format!("/internal/v1/artifacts/{checkpoint}");
        let state = h.get(&path, ADMIN).await.expect(200)["state"].clone();
        let from = started
            .iter()
            .any(|row| row.text("artifact_id").unwrap() == checkpoint);
        assert_eq!(from, state == "ready", "round {round}: {state}");
    }
}

/// Whoever names an object reads its bytes. A registration that names one only another tenant
/// holds is asked to show its own copy of it, and no answer says who holds what.
#[tokio::test]
async fn an_object_of_another_tenant_is_named_by_who_shows_its_bytes() {
    const TEMPLATES: &str = "/internal/v1/templates";
    let h = Harness::new();
    let holder = tenant(&h, "first").await;
    let other = tenant(&h, "second").await;
    let of = |owner: &str, n: u128| {
        let mut body = registration(owner, "base", &template_artifact(owner, n), "o1");
        // One conversion of one image: the same bytes for whoever runs it.
        let names = [digest("image-chain"), digest("image-layer")];
        let copies = names.iter().enumerate().map(|(i, name)| {
            let copy = format!("0190f000aaaa7bbb8ccc{:012x}", n * 16 + i as u128);
            json!({"name": name, "copy": copy, "new": true})
        });
        body["copies"] = copies.collect();
        body["durable_location"] = json!(format!(
            "origin://o1/objects/{}.{}",
            names[0],
            body["copies"][0]["copy"].as_str().unwrap()
        ));
        body["object_digests"] = json!(names);
        body
    };
    let held = of(&holder, 1);
    h.post(TEMPLATES, API, held.clone()).await.expect(201);
    let mut asked = of(&other, 2);
    let proofs = h.post(TEMPLATES, API, asked.clone()).await;
    let mut names = asked["object_digests"].as_array().unwrap().clone();
    names.sort_by_key(ToString::to_string);
    assert_eq!(proofs.expect(202)["objects"], json!(names));
    let path = format!("{TEMPLATES}/{other}/base?reader={other}");
    h.get(&path, API).await.refused(404, "not_found");
    // A part of the proofs leaves the rest to show; the admin worker states none.
    asked["verified"] = json!([names[0]]);
    let rest = h.post(TEMPLATES, API, asked.clone()).await;
    assert_eq!(rest.expect(202)["objects"], json!([names[1]]));
    asked["verified"] = json!(names);
    h.post(TEMPLATES, ADMIN, asked.clone())
        .await
        .refused(403, "forbidden");
    // The holder's own copy shows nothing, whatever is stated of it.
    let mut borrowed = asked.clone();
    for field in ["copies", "durable_location"] {
        borrowed[field] = held[field].clone();
    }
    h.post(TEMPLATES, API, borrowed)
        .await
        .refused(403, "forbidden");
    let made = h.post(TEMPLATES, API, asked).await;
    assert_eq!(made.expect(201)["version"], 1);
    // Now that the tenant holds the objects, its next version of them shows nothing again.
    let mut next = of(&other, 3);
    next["mount_slots"] = json!([]);
    next["virtual_size"] = json!(2048);
    next["manifest_digest"] = json!(digest("second"));
    let made = h.post(TEMPLATES, API, next).await;
    assert_eq!(made.expect(201)["version"], 2);
}

/// The properties called `name` in both contracts, each with the lines that follow it.
fn properties(name: &str) -> Vec<Vec<&'static str>> {
    let mut found = Vec::new();
    for contract in [
        include_str!("../../../../specs/openapi/internal.yaml"),
        include_str!("../../../../specs/openapi/public.yaml"),
    ] {
        let lines: Vec<&str> = contract.lines().collect();
        let of = |at: usize| lines[at..].iter().take(4).copied().collect();
        let named = |at: &usize| lines[*at].trim_end() == format!("        {name}:");
        found.extend((0..lines.len()).filter(named).map(of));
    }
    found
}

/// A list that a contract cuts shorter than the store keeps it is an answer nobody can read.
#[test]
fn every_list_of_startup_checkpoints_has_the_store_s_bound() {
    let bound = format!("          maxItems: {}", templates::STARTUPS_MAX);
    for (name, places) in [("startups", 3), ("startup_artifacts", 1)] {
        let lists = properties(name);
        assert_eq!(lists.len(), places, "{name}");
        for list in lists {
            assert!(list.contains(&bound.as_str()), "{list:?}");
        }
    }
}

/// The policy snapshot answers each profile with what its tenant may read, or with nothing.
#[tokio::test]
async fn a_profile_s_row_has_a_whole_record_or_none() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let other = tenant(&h, "other").await;
    let first = template_artifact(&t, 1);
    registered(&h, registration(&t, "base", &first, "o1")).await;
    registered(
        &h,
        registration(&t, "base", &template_artifact(&t, 2), "o2"),
    )
    .await;
    let checkpoint = prepared(&h, &t, &first, 71).await;
    let theirs = template_artifact(&other, 3);
    registered(&h, registration(&other, "hidden", &theirs, "o3")).await;
    prepared(&h, &other, &theirs, 72).await;
    for (id, source) in [
        (
            "a",
            json!({"kind": "boot", "template": format!("{t}/base@2")}),
        ),
        (
            "b",
            json!({"kind": "restore", "template": format!("{t}/base")}),
        ),
        (
            "c",
            json!({"kind": "restore", "template": format!("{other}/hidden")}),
        ),
    ] {
        let body = json!({"source": source, "count": 1, "budget": 1_000});
        h.put(
            &format!("/internal/v1/tenants/{t}/warm-profiles/{id}"),
            API,
            body,
        )
        .await
        .expect(200);
    }
    let snapshot = h.get("/internal/v1/tenants/policies/snapshot", API).await;
    let rows = snapshot.expect(200)["warm_templates"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let row = |template: String| rows.iter().find(|r| r["template"] == template).unwrap();

    let boot = row(format!("{t}/base@2"));
    assert_eq!(boot["kind"], "latest");
    assert_eq!(boot["record"]["version"], 2);
    let restore = row(format!("{t}/base"));
    assert_eq!(restore["kind"], "ready_snapshot");
    assert_eq!(restore["record"]["version"], 1);
    let startups = restore["record"]["startups"].as_array().unwrap();
    let artifacts = restore["record"]["startup_artifacts"].as_array().unwrap();
    assert_eq!((startups.len(), artifacts.len()), (1, 1));
    assert_eq!(startups[0]["artifact_id"], checkpoint);
    assert_eq!(artifacts[0]["artifact_id"], checkpoint);
    let hidden = row(format!("{other}/hidden"));
    assert!(hidden["record"].is_null(), "{hidden}");
}
