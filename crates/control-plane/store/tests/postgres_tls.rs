#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The `tls` transport against a real PostgreSQL server: the test starts a server of its own that
//! takes only TLS connections with SCRAM passwords, its certificate issued by a CA the test makes.
//! It runs only where `AGENTRUN_TEST_POSTGRES_BIN` names the directory of `initdb` and `pg_ctl`;
//! elsewhere it reports that it did not run.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;

use agentrun_cp_store::backend::postgres::{PostgresDatabase, PostgresSettings, Transport};
use agentrun_cp_store::backend::{Access, Database};
use agentrun_cp_store::{CallBounds, Store, StoreError};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, SanType,
};

const BIN_VARIABLE: &str = "AGENTRUN_TEST_POSTGRES_BIN";
const PASSWORD: &str = "store-tls-password";

/// A CA's PEM and the certificate and key of a server it issued, for `localhost` and 127.0.0.1.
/// The CA's key is P-384, so the server's certificate is signed with SHA-384: the channel binding
/// is taken with the hash the signature names, not always SHA-256.
fn pki(name: &str) -> (String, String, String) {
    let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
    params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    params.distinguished_name.push(DnType::CommonName, name);
    params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
    let ca_key = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P384_SHA384).unwrap();
    let ca_pem = params.self_signed(&ca_key).unwrap().pem();
    let issuer = Issuer::new(params, ca_key);

    let mut params = CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
    params
        .subject_alt_names
        .push(SanType::IpAddress("127.0.0.1".parse().unwrap()));
    params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let key = KeyPair::generate().unwrap();
    let certificate = params.signed_by(&key, &issuer).unwrap();
    (ca_pem, certificate.pem(), key.serialize_pem())
}

fn run(command: &mut Command) -> String {
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{command:?}: {}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// A PostgreSQL server of the test's own, stopped when dropped.
struct Server {
    bin: PathBuf,
    data: PathBuf,
    port: u16,
    major: u32,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = Command::new(self.bin.join("pg_ctl"))
            .args(["-D"])
            .arg(&self.data)
            .args(["-m", "immediate", "-w", "stop"])
            .output();
    }
}

fn start(bin: &Path, dir: &Path, certificate: &str, key: &str) -> Server {
    let data = dir.join("data");
    let password_file = dir.join("password");
    std::fs::write(&password_file, PASSWORD).unwrap();
    run(Command::new(bin.join("initdb"))
        .arg("-D")
        .arg(&data)
        .args(["-U", "agentrun", "--pwfile"])
        .arg(&password_file)
        .args([
            "--auth-local=trust",
            "--auth-host=scram-sha-256",
            "-E",
            "UTF8",
            "--locale=C",
            "--no-sync",
        ]));
    // Only TLS connections are taken: a session that reaches the server is a TLS session.
    std::fs::write(
        data.join("pg_hba.conf"),
        "hostssl all all 127.0.0.1/32 scram-sha-256\n",
    )
    .unwrap();
    let certificate_file = data.join("server.crt");
    let key_file = data.join("server.key");
    std::fs::write(&certificate_file, certificate).unwrap();
    std::fs::write(&key_file, key).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&key_file, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let version = run(Command::new(bin.join("pg_ctl")).arg("--version"));
    let major = version
        .split_whitespace()
        .last()
        .and_then(|v| v.split('.').next())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let options = format!(
        "-p {port} -k '' -c listen_addresses=127.0.0.1 -c ssl=on -c ssl_cert_file={} -c ssl_key_file={} -c fsync=off -c synchronous_commit=off",
        certificate_file.display(),
        key_file.display()
    );
    run(Command::new(bin.join("pg_ctl"))
        .arg("-D")
        .arg(&data)
        .arg("-l")
        .arg(dir.join("server.log"))
        .args(["-o", &options, "-w", "start"]));
    Server {
        bin: bin.to_path_buf(),
        data,
        port,
        major,
    }
}

fn settings(url: String, transport: Transport) -> PostgresSettings {
    PostgresSettings {
        url,
        transport,
        schema: "agentrun_tls".to_owned(),
        call_threads: 2,
        replicas: 1,
        reserve_connections: 0,
    }
}

fn tls(ca_file: &Path) -> Transport {
    Transport::Tls {
        ca_file: ca_file.to_path_buf(),
    }
}

/// Opens the database and runs one read call and one fresh connection's worth of calls over it.
fn reach(url: String, ca_file: &Path) {
    let db = PostgresDatabase::open(settings(url, tls(ca_file))).unwrap();
    let store = Store::new(
        Database::Postgres(Box::new(db)),
        CallBounds {
            call_threads: 2,
            call_queue: 4,
        },
    );
    let now = store
        .call_blocking(Access::Read, &|tx| tx.now_ms())
        .unwrap();
    assert!(now > 0);
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                store
                    .call_blocking(Access::Write, &|tx| {
                        std::thread::sleep(std::time::Duration::from_millis(50));
                        tx.stamp()
                    })
                    .unwrap();
            });
        }
    });
}

fn refused(url: String, transport: Transport) -> StoreError {
    match PostgresDatabase::open(settings(url, transport)) {
        Ok(_) => panic!("opened"),
        Err(error) => error,
    }
}

#[test]
fn the_tls_transport_reaches_a_server_its_ca_file_vouches_for_and_no_other() {
    let test = "the_tls_transport";
    let Some(bin) = std::env::var_os(BIN_VARIABLE).map(PathBuf::from) else {
        eprintln!("{test}: not run: {BIN_VARIABLE} is not set, so it names no PostgreSQL database");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let (ca_pem, certificate, key) = pki("store test ca");
    let ca_file = dir.path().join("ca.pem");
    std::fs::write(&ca_file, ca_pem).unwrap();
    let (other_ca_pem, _, _) = pki("another ca");
    let other_ca_file = dir.path().join("other-ca.pem");
    std::fs::write(&other_ca_file, other_ca_pem).unwrap();
    let server = start(&bin, dir.path(), &certificate, &key);
    let port = server.port;
    let at = |host: &str, query: &str| {
        let url = format!("postgresql://agentrun:{PASSWORD}@{host}:{port}/postgres");
        if query.is_empty() {
            url
        } else {
            format!("{url}?{query}")
        }
    };

    // By name and by address, the SCRAM exchange bound to the server's certificate.
    reach(at("localhost", "channel_binding=require"), &ca_file);
    reach(at("127.0.0.1", "channel_binding=require"), &ca_file);
    // TLS from the first byte, where the server negotiates it so (ALPN `postgresql`).
    if server.major >= 17 {
        reach(
            at("localhost", "sslnegotiation=direct&channel_binding=require"),
            &ca_file,
        );
    }

    // A server another CA vouches for is not reached.
    // (By address: a name that resolves to an address the server does not listen on would end
    // with that address's error.)
    let other = refused(at("127.0.0.1", ""), tls(&other_ca_file));
    assert!(matches!(other, StoreError::Unavailable { .. }), "{other}");
    assert!(other.to_string().contains("certificate"), "{other}");

    // A host name the certificate does not carry is not reached, even at the right address.
    let renamed = refused(
        format!(
            "host=db.example hostaddr=127.0.0.1 port={port} user=agentrun password={PASSWORD} dbname=postgres"
        ),
        tls(&ca_file),
    );
    assert!(renamed.to_string().contains("certificate"), "{renamed}");

    // The server takes no cleartext session, so the sessions above were TLS sessions.
    let cleartext = refused(at("127.0.0.1", ""), Transport::LoopbackCleartext);
    assert!(cleartext.to_string().contains("pg_hba.conf"), "{cleartext}");
}
