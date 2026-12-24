use super::*;

const ONE: &str = "http://10.0.0.1:8443";
const TWO: &str = "http://10.0.0.2:8443";

struct Files {
    dir: tempfile::TempDir,
}

impl Files {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("assets")).unwrap();
        std::fs::write(dir.path().join("assets/index.html"), "<!doctype html>").unwrap();
        // One certificate that the client may take for a CA, so that no test reads the host's.
        let files = Files { dir };
        files.write_ca();
        files
    }

    fn path(&self, name: &str) -> std::path::PathBuf {
        self.dir.path().join(name)
    }

    fn write_ca(&self) {
        let key = rcgen::KeyPair::generate().unwrap();
        let mut params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        let pem = params.self_signed(&key).unwrap().pem();
        std::fs::write(self.path("ca.pem"), pem).unwrap();
    }

    fn write(&self, owners: &str, more: &str) {
        let text = format!(
            "browser_origin = \"https://desktop.example.com\"\nassets_dir = {:?}\n\
             owner_ca_file = {:?}\n{owners}\n{more}\n",
            self.path("assets"),
            self.path("ca.pem"),
        );
        std::fs::write(self.path("gateway.toml"), text).unwrap();
    }

    fn start(&self) -> Reloader {
        let path = self.path("gateway.toml");
        let read = path.clone();
        Reloader::start(Some(path), move || {
            crate::FileSettings::read(&read)?.settle()
        })
        .unwrap()
    }
}

fn allows(reloader: &Reloader, endpoint: &str) -> bool {
    reloader.gateway().owners().now().find(endpoint).is_some()
}

#[test]
fn a_reload_takes_the_owners_and_an_error_takes_nothing() {
    let files = Files::new();
    files.write(&format!("owner_endpoints = [{ONE:?}]"), "");
    let mut reloader = files.start();
    assert!(allows(&reloader, ONE) && !allows(&reloader, TWO));

    files.write(&format!("owner_endpoints = [{ONE:?}, {TWO:?}]"), "");
    reloader.reload().unwrap();
    assert!(allows(&reloader, ONE) && allows(&reloader, TWO));

    files.write(&format!("owner_endpoints = [{TWO:?}]"), "");
    reloader.reload().unwrap();
    assert!(!allows(&reloader, ONE) && allows(&reloader, TWO));

    let both = format!("owner_endpoints = [{ONE:?}, {TWO:?}]");
    files.write(&both, "max_connections = 5000");
    assert!(reloader.reload().is_err(), "out of range");
    files.write(&both, "max_connections = 64");
    let refused = reloader.reload().unwrap_err();
    assert!(matches!(refused, crate::Error::NeedsRestart { .. }));
    files.write(&both, "");
    std::fs::write(files.path("ca.pem"), "-----BEGIN CERTIFICATE-----\n").unwrap();
    assert!(reloader.reload().is_err(), "no CA");
    assert!(!allows(&reloader, ONE), "nothing was taken");

    files.write_ca();
    reloader.reload().unwrap();
    assert!(allows(&reloader, ONE));
}

/// Where nobody can send a signal: the file is a mounted one that somebody replaced.
#[test]
fn a_changed_file_is_read_once() {
    let files = Files::new();
    files.write(&format!("owner_endpoints = [{ONE:?}]"), "");
    let mut reloader = files.start();
    assert!(reloader.look().is_none());
    files.write(&format!("owner_endpoints = [{ONE:?}, {TWO:?}]"), "");
    reloader.look().unwrap().unwrap();
    assert!(allows(&reloader, TWO));
    files.write(
        &format!("owner_endpoints = [{ONE:?}]"),
        "io_timeout_secs = 7",
    );
    assert!(reloader.look().unwrap().is_err());
    assert!(
        reloader.look().is_none(),
        "one line in the log, not one every 10 s"
    );
    assert!(allows(&reloader, TWO));
}

/// The table of the public ingress: replaced by a rename, gone for a moment, broken.
#[test]
fn a_new_node_is_known_without_a_word() {
    let files = Files::new();
    let table = files.path("nodes.json");
    files.write(&format!("owner_table_file = {table:?}"), "");
    let replace = |endpoints: &[&str]| {
        let nodes: Vec<_> = (endpoints.iter().zip(["tagaaaaa", "tagbbbbb"]))
            .map(|(endpoint, tag)| {
                format!("{{\"node_tag\":\"{tag}\",\"data_plane_address\":\"{endpoint}\"}}")
            })
            .collect();
        let staging = files.path("nodes.json.new");
        std::fs::write(&staging, format!("{{\"nodes\":[{}]}}", nodes.join(","))).unwrap();
        std::fs::rename(staging, &table).unwrap();
    };
    let mut reloader = files.start();
    assert!(!allows(&reloader, ONE), "the ingress starts later");
    assert!(reloader.look().is_none());

    replace(&[ONE]);
    reloader.look().unwrap().unwrap();
    assert!(allows(&reloader, ONE));
    assert!(reloader.look().is_none());
    replace(&[ONE, TWO]);
    reloader.look().unwrap().unwrap();
    assert!(allows(&reloader, TWO));

    std::fs::remove_file(&table).unwrap();
    reloader.look().unwrap().unwrap();
    assert!(
        allows(&reloader, TWO),
        "a table that is gone forgets nobody"
    );
    std::fs::write(&table, "{").unwrap();
    assert!(reloader.look().unwrap().is_err());
    assert!(allows(&reloader, TWO));
}
