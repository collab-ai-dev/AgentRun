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
    let response = assets.serve("/", &HeaderMap::new());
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
    // The whole of it, so that a change of the policy is seen.
    assert_eq!(
        headers[CONTENT_SECURITY_POLICY],
        "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; \
         style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self'; \
         connect-src 'self' wss://desktop.example.com; base-uri 'none'; form-action 'none'; \
         frame-ancestors 'none'"
    );

    let wasm = assets.serve("/pkg/client_bg.wasm", &HeaderMap::new());
    assert_eq!(wasm.headers()[CONTENT_TYPE], "application/wasm");
    let js = assets.serve("/pkg/client.js", &HeaderMap::new());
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
    let first = assets.serve("/index.html", &HeaderMap::new());
    let etag = first.headers()[ETAG].clone();
    let mut headers = HeaderMap::new();
    headers.insert(IF_NONE_MATCH, etag);
    let again = assets.serve("/index.html", &headers);
    assert_eq!(again.status(), StatusCode::NOT_MODIFIED);
    for missing in ["/nothing", "/../etc/passwd", "/pkg", "/index.html/"] {
        let answer = assets.serve(missing, &HeaderMap::new());
        assert_eq!(answer.status(), StatusCode::NOT_FOUND, "{missing}");
    }
}

fn asked(name: HeaderName, value: &str) -> HeaderMap {
    HeaderMap::from_iter([(name, HeaderValue::from_str(value).unwrap())])
}

/// A proxy in front that compresses an answer makes its tag weak, and a client may name several.
#[test]
fn a_tag_is_compared_as_the_weak_one_and_in_a_list() {
    let dir = page();
    let assets = Assets::load(dir.path(), SOCKET).unwrap();
    let first = assets.serve("/index.html", &HeaderMap::new());
    let tag = first.headers()[ETAG].to_str().unwrap().to_owned();
    for (names, status) in [
        (tag.clone(), 304),
        (format!("W/{tag}"), 304),
        (format!("\"other\", W/{tag}"), 304),
        ("*".to_owned(), 304),
        ("\"other\"".to_owned(), 200),
    ] {
        let answer = assets.serve("/index.html", &asked(IF_NONE_MATCH, &names));
        assert_eq!(answer.status(), status, "{names}");
    }
}

#[tokio::test]
async fn a_file_is_served_in_the_best_form_that_its_client_takes() {
    let dir = page();
    fs::write(dir.path().join("pkg/client.js.br"), "brotli").unwrap();
    fs::write(dir.path().join("pkg/client.js.gz"), "gzip").unwrap();
    let assets = Assets::load(dir.path(), SOCKET).unwrap();
    // The forms are no files of their own.
    assert_eq!(assets.len(), 3);
    assert_eq!(
        assets
            .serve("/pkg/client.js.br", &HeaderMap::new())
            .status(),
        404
    );
    let mut tags = std::collections::HashSet::new();
    for (accepts, encoding, body) in [
        ("br, gzip", Some("br"), "brotli"),
        ("gzip, deflate", Some("gzip"), "gzip"),
        ("br;q=0, gzip;q=0.5", Some("gzip"), "gzip"),
        ("identity", None, "export {}"),
    ] {
        let answer = assets.serve("/pkg/client.js", &asked(ACCEPT_ENCODING, accepts));
        let headers = answer.headers();
        let found = headers
            .get(CONTENT_ENCODING)
            .map(|name| name.to_str().unwrap());
        assert_eq!(found, encoding, "{accepts}");
        assert_eq!(headers[VARY], "accept-encoding");
        assert_eq!(headers[CONTENT_TYPE], "text/javascript; charset=utf-8");
        tags.insert(headers[ETAG].clone());
        let bytes = axum::body::to_bytes(answer.into_body(), 64).await.unwrap();
        assert_eq!(bytes, body, "{accepts}");
    }
    assert_eq!(tags.len(), 3);

    fs::write(dir.path().join("pkg/gone.js.br"), "").unwrap();
    assert!(Assets::load(dir.path(), SOCKET).is_err());
}

#[test]
fn a_file_that_is_named_by_its_digest_is_asked_for_once() {
    let dir = page();
    let digest = hex(&Sha256::digest(b"body {}"));
    let (right, wrong) = (&digest[..12], "0123456789ab");
    for name in [right, wrong] {
        let path = dir.path().join(format!("pkg/style-{name}.css"));
        fs::write(path, "body {}").unwrap();
    }
    let assets = Assets::load(dir.path(), SOCKET).unwrap();
    let cached = |path: &str| {
        let answer = assets.serve(path, &HeaderMap::new());
        answer.headers()[CACHE_CONTROL].to_str().unwrap().to_owned()
    };
    assert_eq!(
        cached(&format!("/pkg/style-{right}.css")),
        "public, max-age=31536000, immutable"
    );
    // A name that only looks like a digest promises nothing.
    assert_eq!(cached(&format!("/pkg/style-{wrong}.css")), "no-cache");
    assert_eq!(cached("/"), "no-cache");
    assert_eq!(cached("/nothing"), "no-cache");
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
