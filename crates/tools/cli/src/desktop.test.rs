use std::os::unix::fs::PermissionsExt;

use super::*;

const SANDBOX: &str = "ar1-t0a1b2c3-0000000000000000000000001-n0000001";
const OTHER: &str = "ar1-t0a1b2c3-0000000000000000000000002-n0000001";

fn sandbox(text: &str) -> SandboxId {
    SandboxId::parse(text).unwrap()
}

#[test]
fn a_grant_is_on_disk_for_its_owner_alone_and_used_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("desk.json");
    let first = grant_for(&path, &sandbox(SANDBOX)).unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert_eq!(
        read_grant(&path).unwrap(),
        (first.clone(), sandbox(SANDBOX))
    );
    assert_eq!(grant_for(&path, &sandbox(SANDBOX)).unwrap(), first);

    // The file of another sandbox's desktop is neither used nor replaced.
    let refused = grant_for(&path, &sandbox(OTHER)).unwrap_err();
    assert!(matches!(refused, CliError::Usage { .. }), "{refused}");
    assert_eq!(read_grant(&path).unwrap().0, first);
}

#[test]
fn a_file_that_is_no_grant_is_refused_without_its_content() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("desk.json");
    std::fs::write(
        &path,
        format!(
            r#"{{"sandbox_id":"{SANDBOX}","grant_id":"{}","password":"hunter2"}}"#,
            "0".repeat(32)
        ),
    )
    .unwrap();
    let error = grant_for(&path, &sandbox(SANDBOX)).unwrap_err();
    let shown = format!("{} {error:?}", crate::error::report(&error));
    assert!(shown.contains("desktop grant"), "{shown}");
    assert!(!shown.contains("hunter2"), "{shown}");
    let missing = read_grant(&dir.path().join("none")).unwrap_err();
    assert!(matches!(missing, CliError::ReadFile { .. }), "{missing}");
}

#[test]
fn an_rdp_file_names_the_tunnel_and_shares_nothing_of_this_computer() {
    let text = rdp_text("127.0.0.1:40123".parse().unwrap(), "agentrun-d1");
    assert!(
        text.starts_with("full address:s:127.0.0.1:40123\r\n"),
        "{text}"
    );
    assert!(text.contains("\r\nusername:s:.\\agentrun-d1\r\n"), "{text}");
    for off in ["redirectclipboard:i:0", "drivestoredirect:s:\r\n"] {
        assert!(text.contains(off), "{text}");
    }
    assert!(!text.to_lowercase().contains("password"), "{text}");
}

#[tokio::test]
async fn a_link_never_replaces_a_file() {
    let client = Client::builder("http://127.0.0.1:1").build().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let link = dir.path().join("link");
    std::fs::write(&link, "an older link").unwrap();
    let gateway = BrowserOrigin::parse("https://desktop.example.com").unwrap();
    let nowhere = Path::new("/nonexistent/agentrun/desk.json");
    let refused = browser(&client, nowhere, &gateway, &link, 60).await;
    let refused = refused.unwrap_err();
    assert!(refused.to_string().contains("exists already"), "{refused}");
    assert_eq!(std::fs::read_to_string(&link).unwrap(), "an older link");
}

#[tokio::test]
async fn the_tunnel_listens_on_loopback_only() {
    let client = Client::builder("http://127.0.0.1:1").build().unwrap();
    let nowhere = Path::new("/nonexistent/agentrun/desk.json");
    let refused = connect(&client, nowhere, "0.0.0.0:0".parse().unwrap(), nowhere)
        .await
        .unwrap_err();
    assert!(refused.to_string().contains("loopback"), "{refused}");
}

#[test]
fn what_a_guest_answered_goes_to_a_new_file_of_its_owner_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("screen.png");
    is_new(&path).unwrap();
    save(&path, b"picture").unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    assert!(matches!(is_new(&path), Err(CliError::Usage { .. })));
    assert!(matches!(
        save(&path, b"another"),
        Err(CliError::WriteFile { .. })
    ));
    assert_eq!(std::fs::read(&path).unwrap(), b"picture");
}
