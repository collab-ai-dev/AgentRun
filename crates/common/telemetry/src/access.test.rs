use std::os::unix::fs::OpenOptionsExt;

use std::io::Write;

use agentrun_metrics::Registry;
use http::HeaderValue;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;
use crate::{MetricsAddress, MetricsListener, health_router};

const FIRST: &str = "scraper-token-the-first";
const SECOND: &str = "scraper-token-the-second";

fn write(path: &Path, text: &str) {
    let beside = path.with_extension("new");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&beside)
        .unwrap();
    file.write_all(text.as_bytes()).unwrap();
    std::fs::rename(&beside, path).unwrap();
}

fn with(value: &str) -> HeaderMap {
    let mut headers = HeaderMap::new();
    headers.insert(AUTHORIZATION, HeaderValue::from_str(value).unwrap());
    headers
}

fn bearer_of(token: &str) -> HeaderMap {
    with(&format!("Bearer {token}"))
}

/// The gate as it is once a scrape may look at the file again.
fn later(gate: &Gate) {
    gate.held.lock().looked = Instant::now()
        .checked_sub(LOOK_EVERY + Duration::from_millis(1))
        .unwrap();
}

#[test]
fn a_listener_that_other_hosts_reach_says_who_may_read_it() {
    let token = |is_open| MetricsAccess {
        token_file: Some(PathBuf::from("/etc/scraper.token")),
        is_open,
    };
    let open = MetricsAccess {
        token_file: None,
        is_open: true,
    };
    for address in ["127.0.0.1:2672", "[::1]:2672"] {
        let address = address.parse().unwrap();
        MetricsAccess::default().check(address).unwrap();
        token(false).check(address).unwrap();
        open.check(address).unwrap();
    }
    for address in ["0.0.0.0:2672", "[::]:2672", "10.0.0.7:2672"] {
        let address = address.parse().unwrap();
        let refused = MetricsAccess::default().check(address).unwrap_err();
        assert!(matches!(refused, Error::Access { .. }), "{refused:?}");
        assert!(refused.to_string().contains("no token file"), "{refused}");
        token(false).check(address).unwrap();
        open.check(address).unwrap();
        let both = token(true).check(address).unwrap_err();
        assert!(both.to_string().contains("said to be open"), "{both}");
    }
}

#[test]
fn a_gate_admits_the_tokens_of_its_file_as_the_file_is_now() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("scraper.token");
    write(&file, &format!("{FIRST}\n"));
    let gate = Gate::read(&file).unwrap();
    assert!(gate.admits(&bearer_of(FIRST)));
    assert!(gate.admits(&with(&format!("bearer  {FIRST}"))));
    for refused in [
        HeaderMap::new(),
        with("Bearer "),
        with(&format!("Basic {FIRST}")),
        with(FIRST),
        bearer_of(SECOND),
        bearer_of(&FIRST[1..]),
        bearer_of(&format!("{FIRST}x")),
    ] {
        assert!(!gate.admits(&refused), "{refused:?}");
    }

    // Both tokens serve while a rotation runs.
    write(&file, &format!("{SECOND}\n\n{FIRST}\n"));
    assert!(
        !gate.admits(&bearer_of(SECOND)),
        "the file is looked at once a second"
    );
    later(&gate);
    assert!(gate.admits(&bearer_of(SECOND)));
    assert!(gate.admits(&bearer_of(FIRST)));

    // A file that is refused leaves the tokens in use.
    for broken in ["", "short"] {
        write(&file, broken);
        later(&gate);
        assert!(gate.admits(&bearer_of(FIRST)), "{broken:?}");
    }
    write(&file, SECOND);
    later(&gate);
    assert!(
        !gate.admits(&bearer_of(FIRST)),
        "a retired token opens nothing"
    );
    assert!(gate.admits(&bearer_of(SECOND)));
}

#[test]
fn a_token_file_is_a_secret_file_of_a_few_tokens() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("scraper.token");
    let access = MetricsAccess {
        token_file: Some(file.clone()),
        is_open: false,
    };
    let refused = access.check_file().unwrap_err();
    assert!(matches!(refused, Error::TokenFile { .. }), "{refused:?}");
    for text in [
        "\n \n".to_owned(),
        format!("{FIRST}\n").repeat(MAX_TOKENS + 1),
    ] {
        write(&file, &text);
        let refused = access.check_file().unwrap_err();
        assert!(matches!(refused, Error::TokenList { .. }), "{refused:?}");
    }
    write(&file, "short");
    let refused = access.check_file().unwrap_err();
    assert!(
        !format!("{refused} {refused:?}").contains("\"short\""),
        "{refused:?}"
    );
    write(&file, FIRST);
    access.check_file().unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o640)).unwrap();
    let refused = access.check_file().unwrap_err();
    assert!(matches!(refused, Error::TokenFile { .. }), "{refused:?}");
    MetricsAccess::default().check_file().unwrap();
}

/// A scrape of a listener that other hosts reach shows a token; the kubelet's probes show none.
#[tokio::test]
async fn an_exposed_listener_asks_a_scrape_and_no_probe_for_the_token() {
    static REGISTRY: Registry = Registry::new();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("scraper.token");
    write(&file, FIRST);
    let access = MetricsAccess {
        token_file: Some(file),
        is_open: false,
    };
    let exposed = MetricsAddress::Tcp("0.0.0.0:0".parse().unwrap());
    let refused = MetricsListener::bind(exposed.clone(), &MetricsAccess::default(), &REGISTRY)
        .await
        .unwrap_err();
    assert!(matches!(refused, Error::Access { .. }), "{refused:?}");
    let kept = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let refused =
        MetricsListener::from_tcp(kept, &MetricsAccess::default(), &REGISTRY).unwrap_err();
    assert!(matches!(refused, Error::Access { .. }), "{refused:?}");

    let listener = MetricsListener::bind(exposed, &access, &REGISTRY)
        .await
        .unwrap()
        .with_routes(health_router(|| Ok(()), || Ok(())));
    let MetricsAddress::Tcp(address) = listener.local_address().clone() else {
        panic!("bound a TCP address");
    };
    let server = tokio::spawn(listener.serve(std::future::pending()));
    let ask = |path: &'static str, authorization: String| async move {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", address.port()))
            .await
            .unwrap();
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: metrics\r\n{authorization}Connection: close\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.unwrap();
        answer
    };
    let answer = ask("/metrics", String::new()).await;
    assert!(answer.starts_with("HTTP/1.1 401"), "{answer}");
    assert!(answer.contains("www-authenticate: Bearer"), "{answer}");
    assert!(!answer.contains("agentrun_"), "{answer}");
    let answer = ask("/metrics", format!("Authorization: Bearer {SECOND}\r\n")).await;
    assert!(answer.starts_with("HTTP/1.1 401"), "{answer}");
    let answer = ask("/metrics", format!("Authorization: Bearer {FIRST}\r\n")).await;
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert!(
        answer.contains("agentrun_metrics_name_conflicts_total"),
        "{answer}"
    );
    for path in ["/livez", "/readyz"] {
        let answer = ask(path, String::new()).await;
        assert!(answer.starts_with("HTTP/1.1 200"), "{path}: {answer}");
    }
    server.abort();
}
