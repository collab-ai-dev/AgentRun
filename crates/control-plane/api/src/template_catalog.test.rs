use std::sync::Arc;

use agentrun_internal_api::models as internal;
use serde_json::{Value, json};

use super::*;
use crate::testkit::Scripted;

const STORE: &str = "http://store";
const WHOLE: &str = "/internal/v1/template-catalog?limit=256";

fn empty() -> TemplateCatalog {
    TemplateCatalog::new(watch::Sender::new(FeedMark::default()))
}

/// The generation `revision` of the store's one history.
fn at(revision: u64) -> FeedMark {
    FeedMark::new("e", revision)
}

fn tenant(text: &str) -> TenantId {
    TenantId::parse(text).unwrap()
}

fn named(text: &str) -> TemplateName {
    TemplateName::parse(text).unwrap()
}

fn record(name: &str, version: u64) -> StoreTemplateRecord {
    StoreTemplateRecord {
        owner: "tenant01".to_owned(),
        name: name.to_owned(),
        version,
        artifact_id: format!("art1-tenant01-0190f000aaaa7bbb8ccc{version:012x}"),
        manifest_digest: format!("sha256:{}", "b".repeat(64)),
        origin: "s3-main".to_owned(),
        virtual_size: 1 << 30,
        backend: internal::NodeBackend::Simulated,
        ..StoreTemplateRecord::default()
    }
}

fn held(name: &str, version: u64, ready: bool) -> TemplateCatalogVersion {
    TemplateCatalogVersion {
        record: record(name, version),
        published: false,
        grants: Vec::new(),
        ready,
    }
}

/// The entry of `name` at `latest`, prepared at `prepared`.
fn entry(name: &str, latest: u64, prepared: Option<u64>) -> TemplateCatalogEntry {
    TemplateCatalogEntry {
        owner: "tenant01".to_owned(),
        name: name.to_owned(),
        latest: held(name, latest, prepared == Some(latest)),
        ready_snapshot: prepared.map(|version| held(name, version, true)),
    }
}

fn page(generation: u64, entries: &[TemplateCatalogEntry], next: Option<&str>) -> Value {
    json!({"epoch": "e", "generation": generation, "entries": entries, "next": next})
}

fn changes(generation: u64, entries: &[TemplateCatalogEntry], complete: bool) -> Value {
    json!({
        "epoch": "e", "reset": false, "generation": generation, "entries": entries,
        "complete": complete
    })
}

fn since(generation: u64) -> String {
    format!("/internal/v1/template-catalog/changes?epoch=e&generation={generation}")
}

fn store() -> (Arc<StoreClient>, Arc<Scripted>) {
    let scripted = Arc::new(Scripted::default());
    let client = StoreClient::new(scripted.clone(), STORE, Arc::from("store-token-0123456789"));
    (Arc::new(client), scripted)
}

fn latest(catalog: &TemplateCatalog, name: &str) -> Option<u64> {
    catalog
        .resolve(tenant("tenant01"), &named(name), Wanted::Latest)
        .map(|record| record.version)
}

#[test]
fn it_answers_what_the_store_would_and_says_nothing_else() {
    let catalog = empty();
    let mut shared = entry("app", 7, Some(5));
    shared.latest.grants = vec!["tenant02".to_owned()];
    let mut public = entry("open", 2, None);
    public.latest.published = true;
    catalog.install(&at(3), vec![shared, public]);

    let ask = |reader: &str, name: &str, wanted| {
        catalog
            .resolve(tenant(reader), &named(name), wanted)
            .map(|record| record.version)
    };
    let app = "tenant01/app";
    // The owner reads both versions held, by name, by number and by what a restore needs.
    assert_eq!(ask("tenant01", app, Wanted::Latest), Some(7));
    assert_eq!(ask("tenant01", app, Wanted::Ready), Some(5));
    assert_eq!(ask("tenant01", app, Wanted::Version(7)), Some(7));
    assert_eq!(ask("tenant01", app, Wanted::Version(5)), Some(5));
    // A version it does not hold, and a name, are the store's to answer.
    assert_eq!(ask("tenant01", app, Wanted::Version(6)), None);
    assert_eq!(ask("tenant01", "tenant01/none", Wanted::Latest), None);
    // A grant is of one version: a reader the newest is not for may read an older one.
    assert_eq!(ask("tenant02", app, Wanted::Latest), Some(7));
    assert_eq!(ask("tenant02", app, Wanted::Ready), None);
    assert_eq!(ask("tenant03", app, Wanted::Latest), None);
    // A version nobody prepared is as good to boot, and is no answer to a restore.
    assert_eq!(ask("tenant03", "tenant01/open", Wanted::Latest), Some(2));
    assert_eq!(ask("tenant03", "tenant01/open", Wanted::Ready), None);
}

#[tokio::test]
async fn it_reads_the_whole_catalog_once_and_then_what_changed() {
    let (store, scripted) = store();
    let catalog = empty();
    // The catalog moves between the two pages: the first page's generation counts, so what was
    // written meanwhile is read again.
    scripted.answer(
        STORE,
        "GET",
        WHOLE,
        200,
        page(4, &[entry("a", 1, None)], Some("tenant01/a")),
    );
    scripted.answer(
        STORE,
        "GET",
        "/internal/v1/template-catalog?limit=256&after=tenant01%2Fa",
        200,
        page(6, &[entry("b", 1, None)], None),
    );
    catalog.catch_up(&store).await.unwrap();
    assert_eq!(catalog.generation(), Some(at(4)));
    assert_eq!(
        (
            latest(&catalog, "tenant01/a"),
            latest(&catalog, "tenant01/b")
        ),
        (Some(1), Some(1))
    );

    scripted.answer(
        STORE,
        "GET",
        &since(4),
        200,
        changes(6, &[entry("a", 2, None)], true),
    );
    catalog.catch_up(&store).await.unwrap();
    assert_eq!(
        (catalog.generation(), catalog.known()),
        (Some(at(6)), at(6))
    );
    assert_eq!(latest(&catalog, "tenant01/a"), Some(2));
    assert_eq!(scripted.count(STORE, "GET", WHOLE), 1);

    // Too many changes for one answer: none of the cut list is used.
    scripted.answer(
        STORE,
        "GET",
        &since(6),
        200,
        changes(9, &[entry("a", 3, None)], false),
    );
    scripted.answer(
        STORE,
        "GET",
        WHOLE,
        200,
        page(9, &[entry("a", 4, None)], None),
    );
    catalog.catch_up(&store).await.unwrap();
    assert_eq!(catalog.generation(), Some(at(9)));
    assert_eq!(latest(&catalog, "tenant01/a"), Some(4));
    assert_eq!(
        latest(&catalog, "tenant01/b"),
        None,
        "a whole read is all there is"
    );
}

#[test]
fn an_older_read_takes_nothing_back() {
    let catalog = empty();
    catalog.install(&at(4), vec![entry("a", 1, None)]);
    catalog.apply(&at(9), vec![entry("a", 3, None)]);
    // A whole read that began at 7, and changes that were asked for before.
    catalog.install(&at(7), vec![entry("a", 2, None)]);
    catalog.apply(&at(8), vec![entry("a", 2, None)]);
    assert_eq!(catalog.generation(), Some(at(9)));
    assert_eq!(latest(&catalog, "tenant01/a"), Some(3));
    assert!(!catalog.hear(at(8)));
    assert_eq!(catalog.known(), at(9));
}

#[test]
fn a_name_this_replica_wrote_waits_for_its_own_write() {
    let catalog = empty();
    catalog.install(&at(4), vec![entry("a", 1, None), entry("b", 1, None)]);
    catalog.wrote(&named("tenant01/a"), 9);
    assert_eq!(catalog.known(), at(9), "a kept read of before ends too");
    assert_eq!(latest(&catalog, "tenant01/a"), None);
    assert_eq!(latest(&catalog, "tenant01/b"), Some(1));
    // An older transaction still holds the store's generation below the write.
    catalog.apply(&at(8), vec![entry("b", 2, None)]);
    assert_eq!(latest(&catalog, "tenant01/a"), None);
    catalog.apply(&at(9), vec![entry("a", 2, None)]);
    assert_eq!(latest(&catalog, "tenant01/a"), Some(2));
    // A checkpoint of version 2 is deleted here: every name that records it waits.
    let mut prepared = entry("b", 3, Some(3));
    let checkpoint = "art1-tenant01-0190f000aaaa7bbb8cccffffffffffff";
    for held in [
        &mut prepared.latest,
        prepared.ready_snapshot.as_mut().unwrap(),
    ] {
        held.record.startups = vec![internal::TemplateStartup {
            artifact_id: checkpoint.to_owned(),
            ..internal::TemplateStartup::default()
        }];
    }
    catalog.apply(&at(10), vec![prepared]);
    catalog.wrote_artifact(checkpoint, 11);
    assert_eq!(latest(&catalog, "tenant01/b"), None);
    assert_eq!(latest(&catalog, "tenant01/a"), Some(2));
    // One the catalog already holds makes nobody wait.
    catalog.wrote(&named("tenant01/a"), 9);
    assert_eq!(latest(&catalog, "tenant01/a"), Some(2));
}

#[test]
fn a_full_catalog_leaves_names_out_and_never_answers_an_old_state() {
    let catalog = TemplateCatalog::bounded(watch::Sender::new(FeedMark::default()), 2, usize::MAX);
    catalog.install(
        &at(1),
        vec![
            entry("a", 1, None),
            entry("b", 1, None),
            entry("c", 1, None),
        ],
    );
    let answered = |names: [&str; 3]| names.map(|name| latest(&catalog, name));
    let all = ["tenant01/a", "tenant01/b", "tenant01/c"];
    assert_eq!(answered(all), [Some(1), Some(1), None]);
    // A change of a name it holds is taken, and of one it does not is not.
    catalog.apply(&at(2), vec![entry("a", 2, None), entry("c", 2, None)]);
    assert_eq!(answered(all), [Some(2), Some(1), None]);

    let small = TemplateCatalog::bounded(
        watch::Sender::new(FeedMark::default()),
        9,
        Entry::of(entry("a", 1, None)).unwrap().1.bytes,
    );
    small.install(&at(1), vec![entry("a", 1, None)]);
    assert_eq!(latest(&small, "tenant01/a"), Some(1));
    small.apply(&at(2), vec![entry("a", 2, Some(1))]);
    assert_eq!(
        latest(&small, "tenant01/a"),
        None,
        "the grown entry does not fit"
    );
}

/// The task, for `for_ms` of the paused clock.
async fn follows(catalog: &TemplateCatalog, store: &StoreClient, for_ms: u64) {
    let _ = tokio::time::timeout(Duration::from_millis(for_ms), catalog.follow(store)).await;
}

#[tokio::test(start_paused = true)]
async fn the_task_reads_only_when_a_higher_generation_is_heard_of() {
    let (store, scripted) = store();
    let catalog = empty();
    scripted.answer(
        STORE,
        "GET",
        WHOLE,
        200,
        page(4, &[entry("a", 1, None)], None),
    );
    follows(&catalog, &store, 3_600_000).await;
    assert_eq!(scripted.count(STORE, "GET", WHOLE), 1);
    assert_eq!(
        scripted.count(STORE, "GET", &since(4)),
        0,
        "an idle cell costs no read"
    );

    scripted.answer(
        STORE,
        "GET",
        &since(4),
        200,
        changes(5, &[entry("a", 2, None)], true),
    );
    assert!(catalog.hear(at(5)));
    follows(&catalog, &store, 1).await;
    assert_eq!(latest(&catalog, "tenant01/a"), Some(2));
}

#[tokio::test(start_paused = true)]
async fn a_store_that_went_back_is_read_whole_again() {
    let (store, scripted) = store();
    let catalog = empty();
    catalog.install(&at(40), vec![entry("a", 9, None)]);
    catalog.wrote(&named("tenant01/a"), 41);
    // The database was put back: its generation is lower, and it is of another history.
    assert!(raise(&catalog.known, FeedMark::new("f", 7)));
    let mut reset = changes(7, &[], false);
    (reset["epoch"], reset["reset"]) = (json!("f"), json!(true));
    scripted.answer(STORE, "GET", &since(40), 200, reset);
    let mut whole = page(7, &[entry("a", 6, None)], None);
    whole["epoch"] = json!("f");
    scripted.answer(STORE, "GET", WHOLE, 200, whole);
    follows(&catalog, &store, 60_000).await;
    assert_eq!(catalog.generation(), Some(FeedMark::new("f", 7)));
    assert_eq!(latest(&catalog, "tenant01/a"), Some(6));
    assert_eq!(scripted.count(STORE, "GET", WHOLE), 1);
}

#[tokio::test(start_paused = true)]
async fn a_store_that_is_away_costs_no_answer_and_few_calls() {
    let (store, scripted) = store();
    let catalog = empty();
    catalog.install(&at(4), vec![entry("a", 1, None)]);
    assert!(catalog.hear(at(5)));
    follows(&catalog, &store, 600_000).await;
    assert_eq!(latest(&catalog, "tenant01/a"), Some(1));
    let calls = scripted.count(STORE, "GET", &since(4));
    assert!((20..=30).contains(&calls), "{calls} calls in ten minutes");
}

#[tokio::test(start_paused = true)]
async fn a_generation_an_open_transaction_holds_back_is_asked_for_with_pauses() {
    let (store, scripted) = store();
    let catalog = empty();
    catalog.install(&at(4), Vec::new());
    catalog.wrote(&named("tenant01/a"), 5);
    scripted.answer(STORE, "GET", &since(4), 200, changes(4, &[], true));
    follows(&catalog, &store, 10_000).await;
    let calls = scripted.count(STORE, "GET", &since(4));
    assert!((10..=16).contains(&calls), "{calls} calls in ten seconds");
}

#[test]
fn a_file_of_the_catalog_starts_a_replica_and_a_damaged_one_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("boot.json.templates");
    let catalog = empty();
    assert_eq!(catalog.keep(&path, None).unwrap(), None, "nothing is held");
    assert!(!path.exists());
    let mut shared = entry("a", 7, Some(5));
    shared.latest.grants = vec!["tenant02".to_owned()];
    catalog.install(&at(9), vec![shared, entry("b", 1, None)]);
    assert_eq!(catalog.keep(&path, None).unwrap(), Some(at(9)));
    let written = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(
        catalog.keep(&path, Some(at(9))).unwrap(),
        Some(at(9)),
        "unchanged"
    );
    assert!(!path.exists());

    std::fs::write(&path, &written).unwrap();
    set_private(&path);
    let started = empty();
    assert_eq!(started.restore(&path).unwrap(), Some(at(9)));
    assert_eq!(
        (started.generation(), started.known()),
        (Some(at(9)), at(9))
    );
    assert_eq!(latest(&started, "tenant01/a"), Some(7));
    let ready = started.resolve(tenant("tenant01"), &named("tenant01/a"), Wanted::Ready);
    assert_eq!(ready.unwrap().version, 5);
    let granted = started.resolve(tenant("tenant02"), &named("tenant01/a"), Wanted::Latest);
    assert_eq!(granted.unwrap().version, 7);

    let mut cut = written;
    cut.truncate(cut.len() - 5);
    std::fs::write(&path, &cut).unwrap();
    let started = empty();
    assert!(started.restore(&path).is_err());
    assert_eq!(started.generation(), None);
    assert_eq!(started.restore(&dir.path().join("none")).unwrap(), None);
}

fn set_private(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_write_of_one_replica_is_known_to_the_other_at_once() {
    let store = agentrun_cp_derived::MemoryBackend::new(0);
    let shared = || {
        let backend = Arc::new(agentrun_cp_derived::AnyBackend::Memory(store.clone()));
        let config = agentrun_cp_derived::DerivedConfig::api_server("cell".to_owned());
        Derived::new(backend, config).unwrap()
    };
    let (writer, reader) = (empty(), empty());
    let (at_writer, at_reader) = (shared(), shared());
    for catalog in [&writer, &reader] {
        catalog.install(&at(4), vec![entry("a", 1, None)]);
    }
    let lives = async {
        tokio::join!(writer.exchange(&at_writer), reader.exchange(&at_reader));
    };
    let count = |event| REPLICA_METRICS.template_announcements_total.get(event);
    let lost = count(AnnouncementLabel::Lost);
    let (announced, heard) = (
        count(AnnouncementLabel::Announced),
        count(AnnouncementLabel::Heard),
    );
    let story = async {
        tokio::time::sleep(Duration::from_millis(1)).await;
        writer.wrote(&named("tenant01/a"), 9);
        tokio::time::sleep(Duration::from_millis(1)).await;
        assert_eq!(reader.known(), at(9), "no poll of the store was needed");
        assert_eq!(count(AnnouncementLabel::Announced), announced + 1);
        assert_eq!(
            count(AnnouncementLabel::Heard),
            heard + 1,
            "the writer hears nothing new"
        );
        // What the shared store cannot take is lost, and the next write is told again.
        store.fail_next(1);
        writer.wrote(&named("tenant01/a"), 10);
        tokio::time::sleep(Duration::from_millis(1)).await;
        assert_eq!(reader.known(), at(9));
        assert_eq!(count(AnnouncementLabel::Lost), lost + 1);
        writer.wrote(&named("tenant01/a"), 11);
        tokio::time::sleep(Duration::from_millis(1)).await;
        assert_eq!(reader.known(), at(11));
    };
    tokio::select! {
        () = lives => unreachable!("an exchange never ends"),
        () = story => {}
    }
}

#[test]
fn an_announcement_of_another_history_changes_nothing() {
    let catalog = empty();
    assert!(
        catalog.hear(at(3)),
        "before the first word of the store any mark is news"
    );
    assert!(!catalog.hear(FeedMark::new("f", 90)));
    assert_eq!(catalog.known(), at(3));
}
