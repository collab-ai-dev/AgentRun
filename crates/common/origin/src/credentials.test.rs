use std::fs::Permissions;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use super::*;

const MIN: Duration = Duration::from_secs(60);

fn wait_until(what: &str, mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "timed out: {what}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn document(key: &str, expiration: Option<&str>) -> String {
    match expiration {
        Some(at) => format!(
            r#"{{"Version":1,"AccessKeyId":"{key}","SecretAccessKey":"s-{key}","SessionToken":"t-{key}","Expiration":"{at}"}}"#
        ),
        None => format!(r#"{{"Version":1,"AccessKeyId":"{key}","SecretAccessKey":"s-{key}"}}"#),
    }
}

/// Writes a secret file.
fn put(path: &Path, text: &str) {
    std::fs::write(path, text).unwrap();
    std::fs::set_permissions(path, Permissions::from_mode(0o600)).unwrap();
}

#[test]
fn refresh_is_due_by_the_lifetime_rule() {
    let t0 = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    // An hour: max(15 min, min(30 min, 45 min)) = 30 min.
    assert_eq!(refresh_due(t0, t0 + 60 * MIN), t0 + 30 * MIN);
    // Twelve hours: max(3 h, min(6 h, 11 h 45 min)) = 6 h.
    assert_eq!(refresh_due(t0, t0 + 720 * MIN), t0 + 360 * MIN);
    // Twenty minutes: max(5 min, min(10 min, 5 min)) = 5 min.
    assert_eq!(refresh_due(t0, t0 + 20 * MIN), t0 + 5 * MIN);
    // Ten minutes: max(150 s, min(5 min, 0)) = 150 s.
    assert_eq!(
        refresh_due(t0, t0 + 10 * MIN),
        t0 + Duration::from_secs(150)
    );
    // Already expired: due at once.
    assert_eq!(refresh_due(t0, t0 - MIN), t0);
}

#[test]
fn a_failing_source_backs_off_from_one_second_to_a_minute() {
    assert_eq!(failure_backoff(1, 0.0), Duration::from_secs(1));
    assert_eq!(failure_backoff(1, 1.0), Duration::from_secs(1));
    assert_eq!(failure_backoff(2, 0.0), Duration::from_secs(1));
    assert_eq!(failure_backoff(2, 1.0), Duration::from_secs(2));
    assert_eq!(failure_backoff(3, 0.5), Duration::from_secs(3));
    assert_eq!(failure_backoff(7, 1.0), Duration::from_secs(60));
    assert_eq!(failure_backoff(40, 0.0), Duration::from_secs(30));
    assert_eq!(failure_backoff(40, 1.0), Duration::from_secs(60));
    for failures in 1..30 {
        let wait = failure_backoff(failures, jitter());
        assert!(wait >= MIN_FETCH_SPACING && wait <= MAX_BACKOFF, "{wait:?}");
    }
}

#[test]
fn the_process_document_parses_and_refuses() {
    let credentials =
        parse_credential_document(document("AK", Some("2030-01-02T03:04:05Z")).as_bytes()).unwrap();
    assert_eq!(credentials.access_key_id(), "AK");
    assert_eq!(credentials.secret_access_key(), "s-AK");
    assert_eq!(credentials.session_token(), Some("t-AK"));
    let expiry = credentials.expiration().unwrap();
    assert_eq!(
        expiry
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap()
            .as_secs(),
        1_893_553_445
    );
    let plain = parse_credential_document(document("B", None).as_bytes()).unwrap();
    assert_eq!(plain.expiration(), None);
    assert!(plain.is_valid_at(SystemTime::now()));
    for bad in [
        r#"{"Version":2,"AccessKeyId":"a","SecretAccessKey":"b"}"#,
        r#"{"Version":1,"AccessKeyId":"","SecretAccessKey":"b"}"#,
        r#"{"Version":1,"AccessKeyId":"a"}"#,
        r#"{"Version":1,"AccessKeyId":"a","SecretAccessKey":"b","Expiration":"tomorrow"}"#,
        "not json",
    ] {
        assert!(parse_credential_document(bad.as_bytes()).is_err(), "{bad}");
    }
}

#[test]
fn debug_never_prints_a_secret() {
    let credentials = Credentials::new("AKID", "very-secret", Some("tok".to_owned()), None);
    let text = format!("{credentials:?}");
    assert!(text.contains("AKID"));
    assert!(
        !text.contains("very-secret") && !text.contains("tok"),
        "{text}"
    );
    let source = CredentialSource::Static {
        access_key_id: "AKID".to_owned(),
        secret_access_key: "very-secret".to_owned(),
    };
    assert!(!format!("{source:?}").contains("very-secret"));
}

#[test]
fn a_static_provider_is_ready_at_once_and_keeps_a_refused_credential() {
    let provider = CredentialsProvider::new(CredentialSource::Static {
        access_key_id: "AK".to_owned(),
        secret_access_key: "SK".to_owned(),
    })
    .unwrap();
    let credentials = provider.current().unwrap();
    assert_eq!(credentials.access_key_id(), "AK");
    assert!(!provider.refused(&credentials, Refusal::Credential));
    assert!(provider.current().is_ok());
}

#[test]
fn an_expired_credential_is_pending() {
    let expired = Credentials::new(
        "AK",
        "SK",
        None,
        Some(SystemTime::now() - Duration::from_secs(1)),
    );
    let provider = CredentialsProvider::fixed(expired);
    let error = provider.current().unwrap_err();
    assert_eq!(error.fault(), crate::Fault::NotReady);
}

#[test]
fn a_file_source_is_warmed_and_read_again_when_it_changes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("credentials.json");
    put(&path, &document("ONE", None));
    let provider = CredentialsProvider::new(CredentialSource::File { path: path.clone() }).unwrap();
    wait_until("the first fetch", || provider.current().is_ok());
    assert_eq!(provider.current().unwrap().access_key_id(), "ONE");
    // A different length is a change the once-a-second stat sees.
    put(&path, &document("TWO-LONGER", None));
    wait_until("the reread", || {
        provider
            .current()
            .is_ok_and(|c| c.access_key_id() == "TWO-LONGER")
    });
}

#[test]
fn a_refused_file_credential_is_withheld_until_refreshed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("credentials.json");
    put(&path, &document("ONE", None));
    let provider = CredentialsProvider::new(CredentialSource::File { path: path.clone() }).unwrap();
    wait_until("the first fetch", || provider.current().is_ok());
    let first = provider.current().unwrap();
    let fetches = provider.fetches();
    assert!(provider.refused(&first, Refusal::Credential));
    // A refusal of a credential that is no longer current changes nothing.
    let gone = Arc::new(Credentials::new("X", "Y", None, None));
    assert!(provider.refused(&gone, Refusal::Credential));
    wait_until("the refresh", || provider.fetches() > fetches);
    let again = provider.current().unwrap();
    assert_eq!(again.access_key_id(), "ONE");
    assert!(!Arc::ptr_eq(&first, &again));
}

#[test]
fn a_missing_file_is_pending_with_its_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("absent.json");
    let provider = CredentialsProvider::new(CredentialSource::File { path: path.clone() }).unwrap();
    wait_until("the failed fetch", || provider.last_error().is_some());
    assert!(provider.current().is_err());
    put(&path, &document("LATE", None));
    wait_until("the late file", || provider.current().is_ok());
    assert_eq!(provider.last_error(), None);
}

#[test]
fn a_process_source_reads_its_command_output() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.json");
    std::fs::write(&path, document("PROC", Some("2099-01-01T00:00:00+00:00"))).unwrap();
    let provider = CredentialsProvider::new(CredentialSource::Process {
        command: vec!["/bin/cat".to_owned(), path.display().to_string()],
    })
    .unwrap();
    wait_until("the command", || provider.current().is_ok());
    let credentials = provider.current().unwrap();
    assert_eq!(credentials.access_key_id(), "PROC");
    assert_eq!(credentials.session_token(), Some("t-PROC"));
}

#[test]
fn a_failing_command_is_pending() {
    let provider = CredentialsProvider::new(CredentialSource::Process {
        command: vec!["/bin/sh".to_owned(), "-c".to_owned(), "exit 3".to_owned()],
    })
    .unwrap();
    wait_until("the failed command", || provider.last_error().is_some());
    assert!(provider.last_error().unwrap().contains("exit"));
    assert!(provider.current().is_err());
}

#[tokio::test]
async fn a_tool_waits_for_its_first_credential() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.json");
    std::fs::write(&out, document("ONCE", None)).unwrap();
    // A command that takes its time: nothing is usable when the provider is made.
    let provider = CredentialsProvider::new(CredentialSource::Process {
        command: vec![
            "/bin/sh".to_owned(),
            "-c".to_owned(),
            format!("sleep 0.2; cat {}", out.display()),
        ],
    })
    .unwrap();
    assert!(provider.current().is_err());
    provider.warmed().await.unwrap();
    assert_eq!(provider.current().unwrap().access_key_id(), "ONCE");
}

#[tokio::test]
async fn a_tool_whose_credential_source_fails_says_why_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("absent.json");
    let provider = CredentialsProvider::new(CredentialSource::File { path: path.clone() }).unwrap();
    let error = provider.warmed().await.unwrap_err();
    assert!(
        error.to_string().contains("absent.json"),
        "the source's own error: {error}"
    );
}

/// A file that others may read, or that holds nothing, is refused at the start, and one that becomes so later is not read:
/// the credential that is held stays.
#[test]
fn a_credential_file_is_a_secret_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("credentials.json");
    put(&path, &document("ONE", None));
    let provider = CredentialsProvider::new(CredentialSource::File { path: path.clone() }).unwrap();
    wait_until("the first fetch", || provider.current().is_ok());
    std::fs::write(&path, document("TWO-LONGER", None)).unwrap();
    std::fs::set_permissions(&path, Permissions::from_mode(0o640)).unwrap();
    wait_until("the refused reread", || provider.last_error().is_some());
    let why = provider.last_error().unwrap();
    assert!(
        why.contains("credentials.json") && !why.contains("TWO"),
        "{why}"
    );
    assert_eq!(provider.current().unwrap().access_key_id(), "ONE");

    let link = dir.path().join("link.json");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    let empty = dir.path().join("empty.json");
    put(&empty, "");
    for refused in [path, link, empty] {
        let source = CredentialSource::File { path: refused };
        let error = source.check().unwrap_err().to_string();
        assert!(error.contains(".json"), "{error}");
        assert!(CredentialsProvider::new(source).is_err());
    }
}

/// A process that serves without its origin too is not refused for it: the file is looked at again,
/// and its credential is there once the file is a secret one.
#[test]
fn a_late_credential_is_read_once_its_file_is_a_secret_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("credentials.json");
    put(&path, &document("ONE", None));
    std::fs::set_permissions(&path, Permissions::from_mode(0o644)).unwrap();
    let source = CredentialSource::File { path: path.clone() };
    let provider = CredentialsProvider::late(source).unwrap();
    wait_until("the refused read", || provider.last_error().is_some());
    assert!(provider.current().is_err());
    std::fs::set_permissions(&path, Permissions::from_mode(0o600)).unwrap();
    wait_until("the credential", || provider.current().is_ok());
}

/// A command that writes a line for each run and prints what `out` holds.
fn counted(dir: &std::path::Path, sleep: &str) -> (CredentialSource, impl Fn() -> usize) {
    let (out, runs) = (dir.join("out.json"), dir.join("runs"));
    let script = format!(
        "echo run >> {}; {sleep} cat {}",
        runs.display(),
        out.display()
    );
    let source = CredentialSource::Process {
        command: vec!["/bin/sh".to_owned(), "-c".to_owned(), script],
    };
    let count = move || std::fs::read_to_string(&runs).map_or(0, |text| text.lines().count());
    (source, count)
}

#[test]
fn a_refused_object_or_a_wrong_clock_leaves_the_credential_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    put(&dir.path().join("out.json"), &document("ONE", None));
    let (source, runs) = counted(dir.path(), "");
    let provider = CredentialsProvider::new(source).unwrap();
    wait_until("the first fetch", || provider.current().is_ok());
    let held = provider.current().unwrap();
    for _ in 0..100 {
        assert!(!provider.refused(&held, Refusal::Object));
        assert!(!provider.refused(&held, Refusal::Clock));
        assert!(provider.current().is_ok());
    }
    // A refusal that does not say is worth one fetch, during which the credential serves on.
    assert!(provider.refused(&held, Refusal::Unknown));
    assert!(provider.current().is_ok());
    wait_until("the fetch it asked for", || provider.fetches() == 2);
    wait_until("its end", || !provider.refused(&held, Refusal::Unknown));
    assert_eq!(runs(), 2);
}

#[test]
fn a_refused_credential_is_withheld_until_its_source_gives_one() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.json");
    put(&out, &document("ONE", None));
    let (source, _) = counted(dir.path(), "sleep 0.1;");
    let provider = CredentialsProvider::new(source).unwrap();
    wait_until("the first fetch", || provider.current().is_ok());
    let first = provider.current().unwrap();
    put(&out, &document("TWO", None));
    assert!(provider.refused(&first, Refusal::Credential));
    assert!(provider.current().is_err());
    wait_until("the fresh one", || provider.current().is_ok());
    let second = provider.current().unwrap();
    assert_eq!(second.access_key_id(), "TWO");
    // A request signed with the one before finds the fresh one at hand.
    assert!(provider.refused(&first, Refusal::Credential));
    assert!(provider.current().is_ok());
    // The source gives the refused one again: it serves on, and its source is not asked each time.
    assert!(provider.refused(&second, Refusal::Credential));
    wait_until("the same one", || provider.current().is_ok());
    let fetches = provider.fetches();
    for _ in 0..50 {
        assert!(provider.refused(&second, Refusal::Credential));
        assert!(provider.current().is_ok());
    }
    assert_eq!(provider.fetches(), fetches);
}

#[test]
fn a_source_that_fails_leaves_the_held_credential_in_use() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.json");
    put(&out, &document("ONE", None));
    let (source, _) = counted(dir.path(), "");
    let provider = CredentialsProvider::new(source).unwrap();
    wait_until("the first fetch", || provider.current().is_ok());
    let held = provider.current().unwrap();
    std::fs::remove_file(&out).unwrap();
    assert!(provider.refused(&held, Refusal::Credential));
    wait_until("the failed fetch", || provider.last_error().is_some());
    assert_eq!(provider.current().unwrap().access_key_id(), "ONE");
}

/// A source of one shell command.
fn shell(command: &str) -> CredentialSource {
    CredentialSource::Process {
        command: ["sh", "-c", command].map(str::to_owned).to_vec(),
    }
}

/// A credential that is over when it arrives is a failed fetch: it says so, and the source is asked
/// again after a backoff.
#[test]
fn a_credential_that_arrives_expired_is_a_failed_fetch() {
    let over = document("AKOVER", Some("2020-01-01T00:00:00Z"));
    let provider = CredentialsProvider::late(shell(&format!("printf '%s' '{over}'"))).unwrap();
    wait_until("the first fetch", || provider.last_error().is_some());
    assert!(provider.current().is_err());
    let error = provider.last_error().unwrap();
    assert!(error.contains("expired at 2020-01-01T00:00:00Z"), "{error}");
}

/// A command that says more than a pipe holds ends all the same, and what it says of its failure is
/// told.
#[test]
fn a_command_that_says_much_is_read_to_its_end() {
    let much = "i=0; while [ $i -lt 3000 ]; do echo 'a line of some fifty bytes, one of very many' \
                >&2; i=$((i+1)); done";
    let good = document("AKPIPE", None);
    let command = shell(&format!("{much}; printf '%s' '{good}'"));
    let credentials = fetch(&command).unwrap();
    assert_eq!(credentials.access_key_id(), "AKPIPE");
    let error = fetch(&shell(&format!("{much} | head -c 200000; exit 3"))).unwrap_err();
    assert!(error.contains("exit status: 3: a line of"), "{error}");
    let error = fetch(&shell("head -c 200000 /dev/zero")).unwrap_err();
    assert!(error.contains("too long"), "{error}");
}
