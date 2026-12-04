use std::io::Write;

use super::*;

fn token_file(text: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agentrun-operator-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("token-{}", text.len()));
    let mut f = std::fs::File::create(&path).unwrap();
    f.write_all(text.as_bytes()).unwrap();
    path
}

#[test]
fn the_url_and_token_are_required() {
    assert!(check(&Flags::parse_from(["agentrun-operator"])).is_err());
    let path = token_file("tenant-token\n");
    let flags = Flags::parse_from([
        "agentrun-operator",
        "--api-url=https://api:8443",
        &format!("--token-file={}", path.display()),
    ]);
    assert_eq!(
        check(&flags).unwrap(),
        ("https://api:8443".to_owned(), "tenant-token".to_owned())
    );
}

#[test]
fn an_empty_token_or_a_bad_url_is_refused() {
    let empty = token_file("");
    let flags = Flags::parse_from([
        "agentrun-operator",
        "--api-url=https://api",
        &format!("--token-file={}", empty.display()),
    ]);
    assert!(check(&flags).is_err());
    let flags = Flags::parse_from([
        "agentrun-operator",
        "--api-url=ftp://api",
        "--token-file=/nonexistent",
    ]);
    assert!(check(&flags).is_err());
}
