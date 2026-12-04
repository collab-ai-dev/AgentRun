use std::fs;

use super::*;

const SOCKET: &str = "wss://desktop.example.com";

fn page() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("index.html"), "<!doctype html>").unwrap();
    fs::create_dir(dir.path().join("pkg")).unwrap();
    fs::write(dir.path().join("pkg/client_bg.wasm"), b"\0asm").unwrap();
    fs::write(dir.path().join("pkg/client.js"), "export {}").unwrap();
    dir
}

#[test]
fn the_page_is_served_with_headers_that_keep_it_to_itself() {
    let dir = page();
    let assets = Assets::load(dir.path(), SOCKET).unwrap();
    assert_eq!(assets.len(), 3);
    assert!(!assets.is_empty());
    let response = assets.serve(&Method::GET, "/", &HeaderMap::new());
    assert_eq!(response.status(), StatusCode::OK);
    let headers = response.headers();
    assert_eq!(headers[CONTENT_TYPE], "text/html; charset=utf-8");
    assert_eq!(headers[REFERRER_POLICY], "no-referrer");
    assert_eq!(headers[X_CONTENT_TYPE_OPTIONS], "nosniff");
    let policy = headers["permissions-policy"].to_str().unwrap();
    for denied in [
        "camera=()",
        "microphone=()",
        "clipboard-read=()",
        "clipboard-write=()",
    ] {
        assert!(policy.contains(denied), "{policy}");
    }
    let csp = headers[CONTENT_SECURITY_POLICY].to_str().unwrap();
    assert!(
        csp.contains("connect-src 'self' wss://desktop.example.com"),
        "{csp}"
    );
    assert!(csp.contains("default-src 'none'"));

    let wasm = assets.serve(&Method::GET, "/pkg/client_bg.wasm", &HeaderMap::new());
    assert_eq!(wasm.headers()[CONTENT_TYPE], "application/wasm");
    let js = assets.serve(&Method::HEAD, "/pkg/client.js", &HeaderMap::new());
    assert_eq!(js.status(), StatusCode::OK);
    assert!(
        js.headers()[CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/javascript")
    );
}

#[test]
fn an_unchanged_asset_answers_304_and_a_missing_one_404() {
    let dir = page();
    let assets = Assets::load(dir.path(), SOCKET).unwrap();
    let first = assets.serve(&Method::GET, "/index.html", &HeaderMap::new());
    let etag = first.headers()[ETAG].clone();
    let mut headers = HeaderMap::new();
    headers.insert(IF_NONE_MATCH, etag);
    let again = assets.serve(&Method::GET, "/index.html", &headers);
    assert_eq!(again.status(), StatusCode::NOT_MODIFIED);
    for missing in ["/nothing", "/../etc/passwd", "/pkg", "/index.html/"] {
        let answer = assets.serve(&Method::GET, missing, &HeaderMap::new());
        assert_eq!(answer.status(), StatusCode::NOT_FOUND, "{missing}");
    }
}

#[test]
fn a_directory_without_a_page_or_with_a_foreign_file_is_refused() {
    let empty = tempfile::tempdir().unwrap();
    assert!(Assets::load(empty.path(), SOCKET).is_err());

    let unknown = page();
    fs::write(unknown.path().join("run.sh"), "#!/bin/sh").unwrap();
    assert!(Assets::load(unknown.path(), SOCKET).is_err());

    let hidden = page();
    fs::write(hidden.path().join(".env"), "SECRET=1").unwrap();
    assert!(Assets::load(hidden.path(), SOCKET).is_err());

    let spaced = page();
    fs::write(spaced.path().join("my page.html"), "").unwrap();
    assert!(Assets::load(spaced.path(), SOCKET).is_err());

    assert!(Assets::load(Path::new("/nonexistent/agentrun/assets"), SOCKET).is_err());
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_is_refused() {
    let linked = page();
    std::os::unix::fs::symlink("/etc/hosts", linked.path().join("hosts.txt")).unwrap();
    assert!(Assets::load(linked.path(), SOCKET).is_err());
}
