//! further.11-overlay-templates: EROFS overlay roots of one and two layers, mounted by the guest
//! kernel and mapped directly, the first boots over served devices; a changed sandbox published as
//! its template's next version: a new layer and metadata image over the source's layers, with none
//! of the deleted bytes.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_artifact_format::{DiskChainDocument, Manifest, ObjectName, RootRole};
use agentrun_sdk::{Client, SandboxId};
use serde_json::{Value, json};

use crate::cell::{Cell, CellSetup};
use crate::ensure;
use crate::further::{pause_resume, sh};
use crate::images::{Layer, Layout, encode, produce};
use crate::runner::Outcome;
use crate::steps::{Ctx, id_of, model};

const DIRECT: &str = "/srv:0:0:755";

/// The layers and metadata images the overlay document under `manifest` names.
fn overlay_of(manifest: &Path) -> Result<(Vec<String>, Option<String>), String> {
    let dir = manifest.parent().ok_or("the manifest is in no directory")?;
    let upper = Manifest::decode(&std::fs::read(manifest).ctx("read the upper")?)
        .map_err(|e| format!("{}: {e}", manifest.display()))?;
    let chain = upper
        .blobs
        .iter()
        .find(|blob| blob.name == "chain")
        .map(|blob| ObjectName::Content(blob.digest).to_string())
        .ok_or("the upper names no disk chain document")?;
    let document =
        DiskChainDocument::decode(&std::fs::read(dir.join(&chain)).ctx("read the chain")?)
            .map_err(|e| format!("the chain document: {e}"))?;
    overlay_roles(&document)
}

fn overlay_roles(document: &DiskChainDocument) -> Result<(Vec<String>, Option<String>), String> {
    match &document.root {
        RootRole::OverlayUpper {
            layers, metadata, ..
        } => Ok((
            layers.iter().map(ToString::to_string).collect(),
            metadata.as_ref().map(ToString::to_string),
        )),
        other => Err(format!("the root is no overlay upper: {other:?}")),
    }
}

/// The overlay documents among the origin's objects.
fn documents(objects: &Path) -> BTreeSet<(Vec<String>, Option<String>)> {
    std::fs::read_dir(objects)
        .map(|dir| {
            dir.flatten()
                .filter_map(|entry| {
                    let bytes = std::fs::read(entry.path()).ok()?;
                    let document = DiskChainDocument::decode(&bytes).ok()?;
                    overlay_roles(&document).ok()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The fields of the `/proc/mounts` line of `path`: source, type and options.
async fn mount_of(
    client: &Client,
    id: &SandboxId,
    path: &str,
) -> Result<(String, String, String), String> {
    let (_, line) = sh(
        client,
        id,
        &format!("grep ' {path} ' /proc/mounts | tail -1"),
    )
    .await?;
    let fields: Vec<&str> = line.split_whitespace().collect();
    ensure!(fields.len() >= 4, "nothing is mounted at {path}");
    Ok((
        fields[0].to_owned(),
        fields[2].to_owned(),
        fields[3].to_owned(),
    ))
}

/// The guest's root is the overlay of `layers` layers it should be.
async fn check_root(client: &Client, id: &SandboxId, layers: usize) -> Outcome {
    let (_, kind, root_options) = mount_of(client, id, "/").await?;
    ensure!(kind == "overlay", "/ is `{kind}`, not overlay");
    let (source, kind, options) = mount_of(client, id, "/run/agentrun-storage/lower").await?;
    ensure!(
        kind == "erofs" && source.starts_with("/dev/pmem") && options.contains("dax=always"),
        "the lower is {source} {kind} {options}, not an erofs on a pmem mapped directly"
    );
    let (_, devices) = sh(
        client,
        id,
        "tr ' ' '\\n' < /proc/cmdline | sed -n 's/^agentrun_lower_devices=//p'",
    )
    .await?;
    // The node names images 1..n-1 joined by `,`: the list is counted.
    let devices = devices
        .trim()
        .split(',')
        .filter(|device| !device.is_empty())
        .count();
    let wanted = if layers > 1 { layers } else { 0 };
    ensure!(
        devices == wanted,
        "the kernel names {devices} lower devices for {layers} layers"
    );
    let (root_source, _, root_disk) = mount_of(client, id, "/run/agentrun-storage/root").await?;
    let (srv_source, srv_kind, srv_options) = mount_of(client, id, "/srv").await?;
    ensure!(
        srv_kind == "ext4" && srv_source == root_source,
        "/srv is {srv_source} {srv_kind}, not the root disk {root_source}"
    );
    for (what, options) in [
        ("/", &root_options),
        ("the root disk", &root_disk),
        ("/srv", &srv_options),
    ] {
        ensure!(
            options.contains("noatime"),
            "{what} is mounted {options}, without noatime"
        );
    }
    Ok(())
}

async fn layered_view(client: &Client, id: &SandboxId) -> Result<String, String> {
    let (_, view) = sh(
        client,
        id,
        "{ [ -e /opt/agentrun-layered/hello ] && printf layered || printf no-layer; } ; printf ' '; \
         { [ -e /etc/alpine-release ] && echo present || echo absent; }",
    )
    .await?;
    Ok(view.trim().to_owned())
}

/// The lines of the root disk holding `word`.
async fn secret_on_disk(client: &Client, id: &SandboxId, word: &str) -> Result<u64, String> {
    let (source, _, _) = mount_of(client, id, "/run/agentrun-storage/root").await?;
    let (_, count) = sh(
        client,
        id,
        &format!("sync; echo 3 > /proc/sys/vm/drop_caches; tr -cs 'a-z0-9-' '\\n' < {source} | grep -c {word}; true"),
    )
    .await?;
    Ok(count.trim().parse().unwrap_or(0))
}

/// A boot of the registered template `template` (`<tenant>/<name>`, `@N` for a version: a name
/// with no tenant is a node-local template).
pub(crate) async fn boot(client: &Client, template: &str) -> Result<SandboxId, String> {
    id_of(
        &client
            .create_sandbox(&model(
                json!({"source": {"kind": "boot", "template": template}}),
            )?)
            .await
            .ctx("a boot of an overlay template")?,
    )
}

/// Publishes the sandbox `id` as the next version of `name`, without its memory; answers the
/// version it registered.
pub(crate) async fn publish_version(
    client: &Client,
    id: &SandboxId,
    name: &str,
) -> Result<Value, String> {
    publish_version_with(client, id, name, "none").await
}

/// Whether the run's nodes take the disk of a guest that runs on, which a version is published from.
/// Nodes of Cloud Hypervisor do not: there, a publication of `id` as the next version of `name` has
/// to be refused as unsupported, and the guest to run on.
pub(crate) async fn publishes(client: &Client, id: &SandboxId, name: &str) -> Result<bool, String> {
    if crate::real::backend() != crate::real::Backend::CloudHypervisor {
        return Ok(true);
    }
    let request = model(json!({"name": name, "origin": "origin-a", "memory": "none"}))?;
    match client.publish_sandbox_template(id, &request).await {
        Err(error)
            if error.status() == Some(400)
                && crate::steps::code_of(&error) == "unsupported_combination" => {}
        answer => return Err(format!("a publication on this VMM answers {answer:?}")),
    }
    let (code, said) = sh(client, id, "echo runs").await?;
    ensure!(
        code == 0 && said.trim() == "runs",
        "after the refusal a command ends {code} with `{said}`"
    );
    println!("  this VMM's nodes refuse a publication of a guest that runs on");
    Ok(false)
}

/// Publishes the sandbox `id` as the next version of `name` with the memory that `memory` says;
/// answers the version it registered.
pub(crate) async fn publish_version_with(
    client: &Client,
    id: &SandboxId,
    name: &str,
    memory: &str,
) -> Result<Value, String> {
    let request = model(json!({"name": name, "origin": "origin-a", "memory": memory}))?;
    let operation = client
        .publish_sandbox_template(id, &request)
        .await
        .ctx("publish the next version")?;
    let operation = serde_json::to_value(&operation).ctx("operation")?;
    let operation_id = operation["operation_id"]
        .as_str()
        .ok_or("the publication names no operation")?;
    let waited = client
        .wait_operation(
            operation_id,
            Duration::from_secs(2),
            Duration::from_secs(1200),
        )
        .await;
    let done = match waited {
        Ok(done) => done,
        Err(e) => {
            // The operation's last view (its phase and artifact progress) says which step
            // of the publication it stopped at.
            let last = match client.get_operation(operation_id).await {
                Ok(view) => serde_json::to_string(&view).unwrap_or_default(),
                Err(error) => format!("unread: {error}"),
            };
            return Err(format!(
                "the publication never ended: {e}; the operation's last view: {last}"
            ));
        }
    };
    let done = serde_json::to_value(&done).ctx("operation")?;
    ensure!(
        done["state"] == json!("succeeded"),
        "the publication ends {}: {}",
        done["state"],
        done["error"]
    );
    Ok(done["result"]["template"].clone())
}

pub fn overlay_templates() -> Outcome {
    crate::real::needs_real("an overlay root is mounted by a real guest kernel")?;
    let cell = Cell::new(&CellSetup {
        nodes: 1,
        replicas: 1,
        ..CellSetup::default()
    })?;
    let tenant = cell.tenant.ok_or("no tenant")?;
    let dir = crate::node::short_dir("ov")?;
    let layout = Layout::save("alpine:3.20", &dir.path().join("layout"))?;
    layout.tag("single")?;
    let layer = Layer::default()
        .file("opt/agentrun-layered/hello", "hello\n", 0o644)
        .whiteout("etc/alpine-release");
    layout.derive(Some("single"), "layered", &layer, |_| {})?;
    let single = produce(
        &layout,
        "single",
        None,
        "1G",
        Some(DIRECT),
        &dir.path().join("root-single"),
    )?;
    ensure!(
        single.layers().len() == 1 && single.metadata().is_none(),
        "the single root holds {} layers and metadata {:?}",
        single.layers().len(),
        single.metadata()
    );
    let base = single.report["manifest_digest"]
        .as_str()
        .ok_or("the single root names no image")?
        .to_owned();
    let layered = produce(
        &layout,
        "layered",
        Some(&base),
        "1G",
        Some(DIRECT),
        &dir.path().join("root-layered"),
    )?;
    ensure!(
        layered.layers().len() == 2 && layered.metadata().is_some(),
        "the layered root holds {} layers and metadata {:?}",
        layered.layers().len(),
        layered.metadata()
    );
    let mut manifests: Vec<(&str, PathBuf)> = Vec::new();
    for (name, produced) in [("single", &single), ("layered", &layered)] {
        produced.check_padding()?;
        let encoded = encode(
            produced,
            Some("/srv"),
            &dir.path().join(format!("origin-{name}")),
            tenant.as_str(),
        )?;
        // The image has no shell that the SDK's commands run in.
        let start = crate::cell::plain_start();
        cell.register_root_template(name, &encoded.manifest(), Some(start))?;
        manifests.push((name, encoded.manifest()));
    }
    let (source_layers, _) = overlay_of(&manifests[1].1)?;
    ensure!(
        source_layers.len() == 2,
        "the layered root's document names {} layers",
        source_layers.len()
    );
    let client = cell.client(0)?;
    let objects = cell.root.join("origin").join("objects");
    let before = documents(&objects);
    let secret = format!("agentrun-deleted-{}", agentrun_identity::CopyId::new_v7());
    let id = cell.block_on(async {
        // A registered template is the tenant's: a bare name is a node-local template.
        let single = boot(&client, &format!("{tenant}/single")).await?;
        check_root(&client, &single, 1).await?;
        let view = layered_view(&client, &single).await?;
        ensure!(view == "no-layer present", "the single root shows `{view}`");
        let _ = client.delete_sandbox(&single).await;
        let id = boot(&client, &format!("{tenant}/layered")).await?;
        check_root(&client, &id, 2).await?;
        let view = layered_view(&client, &id).await?;
        ensure!(view == "layered absent", "the layered root shows `{view}`");
        // Deleted bytes, a marker, a removed tree and a row in the direct subtree.
        let (code, _) = sh(
            &client,
            &id,
            &format!(
                "yes {secret} | head -c 4194304 > /root/secret && sync && rm /root/secret && sync; \
                 echo published > /root/marker && rm -rf /etc/apk && echo row > /srv/rows && sync"
            ),
        )
        .await?;
        ensure!(code == 0, "the changes answered {code}");
        let lines = secret_on_disk(&client, &id, &secret).await?;
        ensure!(lines > 0, "the deleted secret never reached the root disk");
        pause_resume(&client, &id, json!({})).await?;
        Ok::<_, String>(id)
    })?;
    // The node held neither template whole: the first boot of each stood on served devices, its
    // pause and resume too.
    let served = cell.nodes[0].metrics()?.sum("agentrun_served_boots_total");
    ensure!(
        served >= 1.0,
        "no boot of a template that the node did not hold stood on served devices"
    );
    if !cell.block_on(publishes(&client, &id, "layered"))? {
        return Ok(());
    }
    let version = cell.block_on(publish_version(&client, &id, "layered"))?;
    ensure!(
        version["version"] == json!(2),
        "the publication registered {}, not version 2",
        version
    );
    let added: Vec<_> = documents(&objects).difference(&before).cloned().collect();
    ensure!(
        added.len() == 1,
        "the publication added {} overlay documents",
        added.len()
    );
    let (layers, metadata) = &added[0];
    ensure!(
        layers.len() == 3 && layers[..2] == source_layers[..] && metadata.is_some(),
        "the published document names layers {layers:?} and metadata {metadata:?} over the source's {source_layers:?}"
    );
    cell.block_on(async {
        let next = boot(&client, &format!("{tenant}/layered@2")).await?;
        check_root(&client, &next, 3).await?;
        let (_, state) = sh(
            &client,
            &next,
            "cat /root/marker; [ -e /etc/apk ] && echo apk || echo no-apk; cat /srv/rows",
        )
        .await?;
        ensure!(
            state.split_whitespace().collect::<Vec<_>>() == ["published", "no-apk", "row"],
            "the next version reads {state:?}"
        );
        let view = layered_view(&client, &next).await?;
        ensure!(view == "layered absent", "the next version shows `{view}`");
        let lines = secret_on_disk(&client, &next, &secret).await?;
        ensure!(lines == 0, "the next version's disk holds {lines} lines of the deleted secret");
        let _ = client.delete_sandbox(&next).await;
        let restored = client
            .create_sandbox(&model(json!({
                "source": {"kind": "restore", "from": {"kind": "startup"}, "template": format!("{tenant}/layered@2")}
            }))?)
            .await
            .ctx("a startup restore of the next version")?;
        let restored = id_of(&restored)?;
        let (_, marker) = sh(&client, &restored, "cat /root/marker").await?;
        ensure!(marker.trim() == "published", "the startup restore reads `{}`", marker.trim());
        Ok(())
    })
}
