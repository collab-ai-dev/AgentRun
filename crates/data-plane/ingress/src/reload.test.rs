use std::os::unix::fs::PermissionsExt;

use agentrun_ticket::{Access, KeyId, TicketIssuer, now_secs};
use base64::Engine as _;
use rcgen::{BasicConstraints, CertificateParams, IsCa, Issuer, KeyPair};

use super::*;

const SANDBOX: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";

struct Files(tempfile::TempDir);

impl Files {
    fn new() -> Self {
        let files = Files(tempfile::tempdir().unwrap());
        files.write("token", "sixteen-characters-or-so");
        files.write("forwarding", &key_text(1));
        files.write("ingress.toml", &text(&files, &[issuer("a")], ""));
        files
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    /// Replaces a file as a deployment does: by a rename.
    fn write(&self, name: &str, text: &str) {
        let next = self.path("next");
        std::fs::write(&next, text).unwrap();
        std::fs::set_permissions(&next, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::rename(next, self.path(name)).unwrap();
    }

    fn configure(&self, issuers: &[TicketIssuer], more: &str) {
        self.write("ingress.toml", &text(self, issuers, more));
    }

    fn start(&self) -> Reloader {
        let path = self.path("ingress.toml");
        let config = IngressConfig::load(&path).unwrap();
        Reloader::start(path, config, None, Drain::new()).unwrap()
    }
}

fn key_text(byte: u8) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([byte; 32])
}

fn issuer(kid: &str) -> TicketIssuer {
    TicketIssuer::new(KeyId::parse(kid).unwrap(), &[kid.as_bytes()[0]; 32])
}

/// A configuration; `more` stands before the first table.
fn text(files: &Files, issuers: &[TicketIssuer], more: &str) -> String {
    let keys: String = issuers
        .iter()
        .map(|issuer| {
            let key = issuer.issuer_key();
            format!(
                "[[ticket_keys]]\nkid = \"{}\"\npublic_key = \"{}\"\n",
                key.kid(),
                key.public_key_text()
            )
        })
        .collect();
    let dir = files.0.path().display();
    format!(
        "listen = \"127.0.0.1:0\"\nmetadata_key_file = \"{dir}/forwarding\"\n{more}\n{keys}
[control_plane]
endpoints = [\"http://127.0.0.1:9\"]
service_token_file = \"{dir}/token\"
node_table_file = \"{dir}/nodes\"\n"
    )
}

fn takes(reloader: &Reloader, issuer: &TicketIssuer) -> bool {
    let sandbox = agentrun_identity::SandboxId::parse(SANDBOX).unwrap();
    let ticket = issuer.issue_ingress(sandbox, 8080, None, now_secs());
    let ticket = ticket.unwrap().into_token();
    let verifier = &reloader.ingress().live().verifier;
    verifier
        .authorize(
            ticket.as_bytes(),
            now_secs(),
            &sandbox,
            Access::Ingress(8080),
        )
        .is_ok()
}

#[tokio::test]
async fn the_file_is_read_when_asked_and_ticket_keys_come_and_go() {
    let files = Files::new();
    let (a, b) = (issuer("a"), issuer("b"));
    let mut reloader = files.start();
    assert!(takes(&reloader, &a) && !takes(&reloader, &b));

    files.configure(&[issuer("a"), issuer("b")], "client_idle_timeout_secs = 30");
    assert!(reloader.turn(false).is_none(), "nobody asked");
    assert!(!takes(&reloader, &b));
    let before = reloader.ingress().live();
    reloader.turn(true).unwrap().unwrap();
    assert!(takes(&reloader, &a) && takes(&reloader, &b));
    let live = reloader.ingress().live();
    assert_eq!(live.connection.idle, Duration::from_secs(30));
    assert_ne!(before.connection.idle, live.connection.idle);
    assert!(
        Arc::ptr_eq(&before.clients, &live.clients),
        "the connections to owners stay"
    );

    // The ticket of A was remembered, and its key is gone.
    files.configure(&[issuer("b")], "");
    reloader.turn(true).unwrap().unwrap();
    assert!(!takes(&reloader, &a) && takes(&reloader, &b));
}

/// A connection that is open passed the rule of its time: another rule starts with none.
#[tokio::test]
async fn another_rule_for_the_owners_addresses_opens_new_pools_of_connections() {
    let files = Files::new();
    let mut reloader = files.start();
    let first = reloader.ingress().live();
    let table = format!(
        "{}\n[node_addresses]\nallowed_cidrs = [\"10.0.0.0/8\"]\n",
        text(&files, &[issuer("a")], "")
    );
    files.write("ingress.toml", &table);
    reloader.turn(true).unwrap().unwrap();
    let second = reloader.ingress().live();
    assert!(!Arc::ptr_eq(&first.clients, &second.clients));
    reloader.turn(true).unwrap().unwrap();
    assert!(Arc::ptr_eq(
        &second.clients,
        &reloader.ingress().live().clients
    ));
}

#[tokio::test]
async fn what_is_refused_changes_nothing_and_names_the_reason() {
    let files = Files::new();
    let (a, b) = (issuer("a"), [issuer("b")]);
    let mut reloader = files.start();
    files.write("ingress.toml", "listen = ");
    assert!(reloader.turn(true).unwrap().is_err());

    // A key that needs a restart, in a file whose other keys would do.
    files.configure(&b, "max_connections = 7");
    let refused = reloader.turn(true).unwrap().unwrap_err();
    assert!(refused.to_string().contains("max_connections"), "{refused}");

    // A secret that does not read, where the file itself would do.
    files.configure(&b, "");
    files.write("token", "short");
    assert!(reloader.turn(true).unwrap().is_err());
    assert!(takes(&reloader, &a) && !takes(&reloader, &b[0]));

    files.write("token", "sixteen-characters-or-more");
    reloader.turn(true).unwrap().unwrap();
    assert!(!takes(&reloader, &a) && takes(&reloader, &b[0]));
}

#[tokio::test]
async fn a_replaced_secret_is_taken_with_no_signal_and_a_bad_one_refused_once() {
    let files = Files::new();
    let mut reloader = files.start();
    assert!(reloader.turn(false).is_none());
    let sealed = |reloader: &Reloader| {
        let metadata = agentrun_ticket::ForwardedMetadata {
            at: 1,
            client: "192.0.2.1",
            scheme: agentrun_ticket::ForwardedScheme::Https,
            sandbox_id: SANDBOX,
            port: 8080,
            method: "GET",
            path: "/",
            host: "example.com",
            ticket: "ar2.t",
        };
        let live = reloader.ingress().live();
        metadata.sign(&live.forwarding).as_str().to_owned()
    };
    let first = sealed(&reloader);

    files.write("forwarding", "half a key");
    assert!(reloader.turn(false).unwrap().is_err());
    assert!(reloader.turn(false).is_none(), "refused once for a change");
    assert_eq!(sealed(&reloader), first);

    files.write("forwarding", &key_text(2));
    // A file that is not complete yet is nobody's business before it is asked for.
    files.write("ingress.toml", "listen = ");
    reloader.turn(false).unwrap().unwrap();
    assert_ne!(sealed(&reloader), first);
    assert!(reloader.turn(false).is_none());
}

#[tokio::test]
async fn a_renewed_certificate_opens_new_pools_of_connections() {
    let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let key = KeyPair::generate().unwrap();
    let ca = params.self_signed(&key).unwrap().pem();
    let issuing = Issuer::new(params, key);
    let files = Files::new();
    let install = || {
        let key = KeyPair::generate().unwrap();
        let leaf = CertificateParams::new(vec!["ingress.cell".to_owned()]).unwrap();
        files.write("tls.crt", &leaf.signed_by(&key, &issuing).unwrap().pem());
        files.write("tls.key", &key.serialize_pem());
    };
    install();
    files.write("ca.crt", &ca);
    let table = format!(
        "{}\n[tls]\ncertificate = \"{dir}/tls.crt\"\nkey = \"{dir}/tls.key\"\nca = \"{dir}/ca.crt\"\n",
        text(&files, &[issuer("a")], ""),
        dir = files.0.path().display()
    );
    files.write("ingress.toml", &table);
    let mut reloader = files.start();
    let pools = |reloader: &Reloader| Arc::clone(&reloader.ingress().live().clients);
    let first = pools(&reloader);
    reloader.turn(true).unwrap().unwrap();
    assert!(Arc::ptr_eq(&first, &pools(&reloader)), "nothing changed");

    // What the process's keeper does within a minute.
    install();
    reloader.identity.as_ref().unwrap().reload().unwrap();
    // The pools follow at the next reload that is taken, a refused one in between or not.
    files.write("token", "short");
    assert!(reloader.turn(false).unwrap().is_err());
    assert!(Arc::ptr_eq(&first, &pools(&reloader)));
    files.write("token", "sixteen-characters-or-more");
    reloader.turn(false).unwrap().unwrap();
    assert!(!Arc::ptr_eq(&first, &pools(&reloader)));
    assert!(reloader.turn(false).is_none());
}
