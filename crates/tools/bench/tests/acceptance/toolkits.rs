//! r2.toolkits: images published from an HTTPS server of the run, as a tenant publishes them.
//! A boot mounts one writable and one read-only and runs a program of it, two more are exported
//! while the guest runs and show in a listing that the guest had read before, all of it stands
//! after a pause with files open, and a take of warm stock serves the same. After each step the
//! guest's kernel says nothing against its mounts. The times are printed, and prove nothing.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_sdk::{Client, SandboxId};
use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::cell::{Cell, CellSetup, STORE_ADMIN_TOKEN};
use crate::ensure;
use crate::further::{pause_resume, sh};
use crate::mountruns::put;
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model};

/// A tar archive, compressed, of `files`: a path, its bytes and its mode.
fn archive(files: &[(&str, Vec<u8>, u32)]) -> Result<Vec<u8>, String> {
    let mut archive = tar::Builder::new(Vec::new());
    for (path, bytes, mode) in files {
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(*mode);
        header.set_cksum();
        archive
            .append_data(&mut header, path, bytes.as_slice())
            .ctx("a file of the archive")?;
    }
    archive.into_inner().ctx("the archive")
}

/// Bytes that no two blocks of which are equal.
fn bytes(len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len + 32);
    let mut at = 0u64;
    while out.len() < len {
        let _ = write!(out, "{:016x}", at.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        at += 1;
    }
    out.truncate(len);
    out
}

/// Serves `files` over TLS at `host` under the identity of the cell's CA; answers where.
async fn serve(
    host: &str,
    files: BTreeMap<&'static str, Vec<u8>>,
    identity: &agentrun_tls::IdentityFiles,
) -> Result<SocketAddr, String> {
    let chain = CertificateDer::pem_file_iter(&identity.certificate)
        .ctx("the certificate")?
        .collect::<Result<Vec<_>, _>>()
        .ctx("the certificate")?;
    let key = PrivateKeyDer::from_pem_file(&identity.key).ctx("the key")?;
    let config = rustls::ServerConfig::builder()
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .ctx("the server's TLS")?;
    let tls = tokio_rustls::TlsAcceptor::from(Arc::new(config));
    let listener = tokio::net::TcpListener::bind((host, 0))
        .await
        .ctx("the source's listener")?;
    let address = listener.local_addr().ctx("the source's address")?;
    let files = Arc::new(files);
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (tls, files) = (tls.clone(), Arc::clone(&files));
            tokio::spawn(async move {
                let Ok(mut stream) = tls.accept(stream).await else {
                    return;
                };
                let mut asked = Vec::new();
                while !asked.ends_with(b"\r\n\r\n") {
                    match stream.read_u8().await {
                        Ok(byte) if asked.len() < 16_384 => asked.push(byte),
                        _ => return,
                    }
                }
                let asked = String::from_utf8_lossy(&asked).into_owned();
                let path = asked.split_whitespace().nth(1).unwrap_or_default();
                let (status, body) = match files.get(path.trim_start_matches('/')) {
                    Some(body) => ("200 OK", body.as_slice()),
                    None => ("404 Not Found", &b""[..]),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(body).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    Ok(address)
}

/// Publishes the source at `url` and waits until its image is ready; answers its ID. The API
/// server reads the operator's list of hosts on a period, and refuses every source before.
async fn publish(client: &Client, url: &str, format: &str) -> Result<String, String> {
    let request = json!({
        "source": {"url": url}, "format": format, "owner": {"uid": 1000, "gid": 1000}
    });
    let asked = Instant::now();
    let accepted = loop {
        match client.create_toolkit(&model(request.clone())?).await {
            Ok(accepted) => break accepted,
            Err(error) if asked.elapsed() > Duration::from_secs(40) => {
                return Err(format!("{url} is not taken: {error}"));
            }
            Err(_) => tokio::time::sleep(Duration::from_secs(1)).await,
        }
    };
    let id = accepted.toolkit.toolkit_id.to_string();
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let read = client.get_toolkit(&id).await.ctx("read a toolkit")?;
        let read = serde_json::to_value(read).ctx("a toolkit")?;
        match read["state"].as_str() {
            Some("ready") => return Ok(id),
            Some("building") if Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            _ => return Err(format!("{url} ends as {read}")),
        }
    }
}

/// Runs `script` in the guest, which must answer 0, and says what it printed.
async fn run(client: &Client, id: &SandboxId, script: &str) -> Result<String, String> {
    let (code, said) = sh(client, id, script).await?;
    ensure!(code == 0, "`{script}` answers {code}: {said}");
    Ok(said)
}

/// What the guest's kernel says against its NFS mounts must be nothing.
async fn kernel_is_quiet(client: &Client, id: &SandboxId, after: &str) -> Outcome {
    let said = run(
        client,
        id,
        "dmesg | grep -iE 'fileid changed|stale file handle|not responding|nfs: server' ; true",
    )
    .await?;
    ensure!(
        said.is_empty(),
        "after {after} the guest's kernel says: {said}"
    );
    Ok(())
}

async fn export(client: &Client, id: &SandboxId, toolkit: &str, name: &str) -> Outcome {
    let request = json!({"toolkit": toolkit, "as": name});
    client
        .create_export(id, &model(request)?)
        .await
        .map(drop)
        .ctx("an export")
}

/// Holds files of each mount open and mapped, and reads them again when it is told to.
const HOLDER: &str = r#"
import hashlib, mmap, os, time
paths = ["/opt/kit/big.bin", "/opt/model/model.bin", "/mnt/exports/model/model.bin"]
files = [open(p, "rb") for p in paths]
maps = [mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) for f in files]
sums = [hashlib.sha256(m[:]).hexdigest() for m in maps]
os.chdir("/opt/kit/many")
listed = len(os.listdir("."))
open("/tmp/held", "w").close()
while not os.path.exists("/tmp/again"):
    time.sleep(0.1)
os.system("echo 3 > /proc/sys/vm/drop_caches")
same = [hashlib.sha256(m[:]).hexdigest() for m in maps] == sums
for f, s in zip(files, sums):
    f.seek(0)
    same = same and hashlib.sha256(f.read()).hexdigest() == s
with open("/tmp/answer.tmp", "w") as out:
    out.write("same" if same and len(os.listdir(".")) == listed else "changed")
os.rename("/tmp/answer.tmp", "/tmp/answer")
"#;

/// Reads every file below a toolkit's path twice, the second time from the guest's own memory. For
/// each it says the time, and for the first the calls and the mean time of each.
const FIRST_LOAD: &str = r#"
import os, sys, time
def calls():
    seen, mine = {}, False
    for line in open("/proc/self/mountstats"):
        fields = line.split()
        if line.startswith("device "):
            mine = " /run/agentrun-storage/toolkits " in line
        elif mine and len(fields) > 8 and fields[0].endswith(":") and fields[0][:-1].isupper():
            seen[fields[0][:-1]] = (int(fields[1]), int(fields[7]))
    return seen
def load():
    begun, files = time.monotonic(), 0
    for at, _, names in os.walk(sys.argv[1]):
        for name in names:
            with open(os.path.join(at, name), "rb") as f:
                f.read()
            files += 1
    return files, (time.monotonic() - begun) * 1000
before = calls()
files, first = load()
after = calls()
_, again = load()
said = [f"{files} files in {first:.1f} ms, again in {again:.1f} ms"]
for name, (count, spent) in after.items():
    was = before.get(name, (0, 0))
    if count > was[0]:
        said.append(f"{count - was[0]} {name} of {(spent - was[1]) / (count - was[0]):.3f} ms")
memory = dict(l.split(":") for l in open("/proc/meminfo"))
said.append("Cached" + memory["Cached"].rstrip())
print(", ".join(said))
"#;

/// The create that mounts `kit` writable and `model` read-only and may export more.
fn request(template: &str, kit: &str, model: &str) -> Value {
    json!({
        "source": {"kind": "boot", "template": template},
        "toolkits": [
            {"toolkit": kit, "path": "/opt/kit", "mode": "rw"},
            {"toolkit": model, "path": "/opt/model"}
        ],
        "exports": "/mnt/exports"
    })
}

/// What every start with [`request`] gives its guest.
async fn mounted(client: &Client, id: &SandboxId) -> Outcome {
    let said = run(
        client,
        id,
        "/opt/kit/bin/tool && stat -c %u:%g /opt/kit/bin/tool && wc -c < /opt/model/model.bin \
         && awk '$2 == \"/opt/kit\" || $2 == \"/run/agentrun-storage/toolkits\" {print $3}' /proc/mounts | sort -u | tr '\\n' ' ' \
         && { touch /opt/model/x 2>/dev/null && echo taken || echo refused; } \
         && echo changed > /opt/kit/lib/data.txt && cat /opt/kit/lib/data.txt && ls /mnt/exports | wc -l",
    )
    .await?;
    let wanted = format!("the tool ran\n1000:1000\n{MODEL}\nnfs overlay refused\nchanged\n0\n");
    ensure!(said == wanted, "the guest reads {said:?}, not {wanted:?}");
    Ok(())
}

const MODEL: usize = 2 << 20;

pub fn toolkits() -> Outcome {
    crate::real::needs_real("a toolkit is an NFS mount that a real guest makes")?;
    crate::real::refused_on(
        &[crate::real::Backend::CloudHypervisor],
        "a toolkit's guest transport is Firecracker's",
    )?;
    let cell = Cell::new(&CellSetup {
        nodes: 1,
        replicas: 1,
        own_sources: true,
        admin_flags: [
            "--warm-interval-secs",
            "2",
            "--warm-resolve-spread-secs",
            "1",
        ]
        .map(str::to_owned)
        .to_vec(),
        ..CellSetup::default()
    })?;
    let mut kit = vec![
        (
            "bin/tool",
            b"#!/bin/sh\necho the tool ran\n".to_vec(),
            0o755,
        ),
        ("lib/data.txt", b"of the image\n".to_vec(), 0o644),
        ("big.bin", bytes(3 << 20), 0o644),
    ];
    let many: Vec<String> = (0..300).map(|at| format!("many/file-{at:03}")).collect();
    kit.extend(
        many.iter()
            .map(|path| (path.as_str(), path.clone().into_bytes(), 0o644)),
    );
    let mut sources = BTreeMap::from([("kit.tar", archive(&kit)?), ("model.bin", bytes(MODEL))]);
    sources.insert(
        "late.tar",
        archive(&[("late.txt", b"late\n".to_vec(), 0o644)])?,
    );
    // A node reads no source from its loopback or from a private address.
    let host = crate::isolation::own_address();
    let _link = crate::isolation::OwnLink::add(&host)?;
    let identity = cell.identity_for("sources", &[host.as_str()])?;
    let address = cell.block_on(serve(&host, sources, &identity))?;
    let hosts = crate::raw::call(
        cell.store.address,
        "PUT",
        "/internal/v1/toolkits/hosts",
        STORE_ADMIN_TOKEN,
        &[],
        Some(&json!({"hosts": [host]})),
    )?;
    ensure!(
        hosts.status == 200,
        "the list of hosts answers {}",
        hosts.status
    );
    let client = cell.client(0)?;
    let base = cell.registered_base()?;
    cell.block_on(async {
        let url = |name: &str| format!("https://{address}/{name}");
        let kit = publish(&client, &url("kit.tar"), "tar").await?;
        let model_id = publish(&client, &url("model.bin"), "file").await?;
        let late = publish(&client, &url("late.tar"), "tar").await?;

        let asked = Instant::now();
        let created = client
            .create_sandbox(&model(request(&base, &kit, &model_id))?)
            .await
            .ctx("a boot with toolkits")?;
        println!("a boot with two toolkits took {:?}", asked.elapsed());
        let id = id_of(&created)?;
        mounted(&client, &id).await?;
        kernel_is_quiet(&client, &id, "the boot").await?;
        put(&client, &id, "/tmp/load.py", FIRST_LOAD).await?;
        let said = run(&client, &id, "python3 /tmp/load.py /opt/kit").await?;
        println!("the first load of a toolkit: {said}");

        // The guest has read the empty listing: each export shows in the next one, at once.
        for (toolkit, name, listing) in [
            (&model_id, "model", "model\n"),
            (&late, "late", "late\nmodel\n"),
        ] {
            let asked = Instant::now();
            export(&client, &id, toolkit, name).await?;
            println!("the export of `{name}` took {:?}", asked.elapsed());
            let deadline = Instant::now() + Duration::from_secs(1);
            loop {
                let listed = run(&client, &id, "ls /mnt/exports").await?;
                if listed == listing {
                    break;
                }
                ensure!(Instant::now() < deadline, "after `{name}` the guest lists {listed:?}");
            }
            kernel_is_quiet(&client, &id, "an export").await?;
        }
        let read = run(&client, &id, "cat /mnt/exports/late/late.txt; cmp /mnt/exports/model/model.bin /opt/model/model.bin && echo equal").await?;
        ensure!(read == "late\nequal\n", "the exports read {read:?}");
        let view = serde_json::to_value(client.get_sandbox(&id).await.ctx("the view")?).ctx("view")?;
        ensure!(
            view["exports"] == "/mnt/exports" && view["toolkits"].as_array().is_some_and(|t| t.len() == 2),
            "the sandbox's view names toolkits {} and exports {}",
            view["toolkits"],
            view["exports"]
        );

        // Files open and mapped over a pause.
        put(&client, &id, "/tmp/holder.py", HOLDER).await?;
        run(
            &client,
            &id,
            "nohup python3 /tmp/holder.py > /tmp/holder.log 2>&1 < /dev/null & \
             i=0; while [ ! -e /tmp/held ] && [ $i -lt 100 ]; do sleep 0.1; i=$((i+1)); done; [ -e /tmp/held ] || cat /tmp/holder.log",
        )
        .await?;
        let asked = Instant::now();
        pause_resume(&client, &id, json!({})).await?;
        println!("a pause and a resume with toolkits took {:?}", asked.elapsed());
        let after = run(
            &client,
            &id,
            "touch /tmp/again; i=0; while [ ! -e /tmp/answer ] && [ $i -lt 100 ]; do sleep 0.1; i=$((i+1)); done; \
             cat /tmp/answer /tmp/holder.log; echo; cat /opt/kit/lib/data.txt; ls /mnt/exports",
        )
        .await?;
        ensure!(after == "same\nchanged\nlate\nmodel\n", "after the pause the guest reads {after:?}");
        kernel_is_quiet(&client, &id, "the resume").await?;
        client.delete_sandbox(&id).await.ctx("the kill")?;

        // Stock that knows no toolkit serves a take that asks for some.
        let profile = model(json!({"source": {"kind": "boot", "template": base}, "count": 1}))?;
        client
            .set_warm_profile("toolkits-pool", &profile)
            .await
            .ctx("set a warm profile")?;
        for with_toolkits in [false, true, false, true] {
            let deadline = Instant::now() + Duration::from_secs(90);
            loop {
                let read = client.get_warm_profile("toolkits-pool").await.ctx("the profile")?;
                let read = serde_json::to_value(read).ctx("profile")?;
                if read["ready"].as_u64().unwrap_or(0) >= 1 {
                    break;
                }
                ensure!(Instant::now() < deadline, "the profile holds no ready stock: {read}");
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            let mut take = if with_toolkits {
                request(&base, &kit, &model_id)
            } else {
                json!({"source": {"kind": "boot", "template": base}})
            };
            take["delivery"] = json!({"warm": "prefer"});
            let before = cell.nodes[0].metrics()?;
            let asked = Instant::now();
            let taken = client
                .create_sandbox(&model(take)?)
                .await
                .ctx("a take of warm stock")?;
            println!("a take (toolkits: {with_toolkits}) took {:?}", asked.elapsed());
            println!("  in ms: {}", cell.nodes[0].metrics()?.phases_since(&before));
            let served = serde_json::to_value(taken.served_from).ctx("served_from")?;
            ensure!(served == json!("warm"), "the take was served from {served}");
            let id = id_of(&taken)?;
            if with_toolkits {
                mounted(&client, &id).await?;
                kernel_is_quiet(&client, &id, "the take").await?;
            }
            client.delete_sandbox(&id).await.ctx("the kill")?;
        }
        client
            .delete_warm_profile("toolkits-pool")
            .await
            .ctx("end the profile")?;
        for toolkit in [&kit, &model_id, &late] {
            client.delete_toolkit(toolkit).await.ctx("the toolkit's deletion")?;
        }
        Ok(())
    })
}
