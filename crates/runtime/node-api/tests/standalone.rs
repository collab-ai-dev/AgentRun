#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The standalone product over the node's interfaces: a template registered from a manifest file
//! and booted, warm profiles that build stock and a create served from it, the warm kill, and a
//! placed workload that builds stock.

mod support;

use std::fs;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use agentrun_api::models as public;
use agentrun_api::validate::Validated;
use agentrun_artifact_format::{AgentVersion, FilesystemProfile, RootRole};
use agentrun_domain::Size;
use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest};
use agentrun_image_builder::{EncodeOptions, RemoteImage};
use agentrun_node::GuestKit;
use agentrun_node_store::NodeState;
use agentrun_vmm_ir::{DiskAtime, GuestArch, GuestRuntime, HostPath, ImageFile, ToolsDrive};
use http::StatusCode;
use serde_json::{Value, json};
use support::{ADMIN, CONTROL, OTHER_TOKEN, TENANT_TOKEN, TestNode, call, tenant};

const MIB: u64 = 1 << 20;

fn valid<T: Validated>(body: &Value) {
    if let Err(violation) = T::validate(body) {
        panic!("{} breaks its schema: {violation}\n{body:#}", T::NAME);
    }
}

fn key() -> String {
    format!("key-{}", agentrun_identity::Uuid::now_v7())
}

/// Writes an image of `size` bytes holding `fill` in its first block.
fn image(path: &Path, size: u64, fill: u8) {
    let file = fs::File::create(path).unwrap();
    file.set_len(size).unwrap();
    file.write_all_at(&[fill; 4096], 0).unwrap();
}

/// Encodes `image` as `role` into `out`, its manifest stored under its digest.
fn encode(
    out: &Path,
    image: &Path,
    role: RootRole,
    filesystem: FilesystemProfile,
) -> ContentDigest {
    let encoded = RemoteImage::encode(
        image,
        role,
        filesystem,
        None,
        ArtifactId::new_v7(false, tenant()),
        out,
        &EncodeOptions::default(),
    )
    .unwrap();
    let digest = encoded.manifest.digest();
    fs::write(out.join(digest.to_string()), encoded.manifest.bytes()).unwrap();
    digest
}

/// An overlay root of one layer, encoded into `out` as `encode-overlay` writes it: the upper's
/// manifest path.
fn overlay_root(work: &Path, out: &Path, fill: u8) -> PathBuf {
    fs::create_dir_all(out).unwrap();
    let layer = work.join(format!("layer-{fill}.erofs"));
    image(&layer, 2 * MIB, fill ^ 0x55);
    let lower = encode(
        out,
        &layer,
        RootRole::OverlayLower,
        FilesystemProfile::Erofs {
            block_size: 4096,
            inline_data: false,
            incompat_features: 0,
            extra_devices: 0,
        },
    );
    let upper = work.join(format!("upper-{fill}.ext4"));
    image(&upper, 4 * MIB, fill);
    let root = encode(
        out,
        &upper,
        RootRole::OverlayUpper {
            layers: vec![lower],
            metadata: None,
            direct: Vec::new(),
            runtime: None,
        },
        FilesystemProfile::Ext4 {
            block_size: 4096,
            incompat_features: 0x2c2,
            ro_compat_features: 0,
        },
    );
    out.join(root.to_string())
}

/// A standalone node with a guest kit, so it registers templates.
fn node() -> TestNode {
    TestNode::build(
        |settings, _| {
            settings.guest = Some(GuestKit {
                runtime: GuestRuntime::linux(GuestArch::X86_64),
                root_runtime: None,
                tools: ToolsDrive {
                    image: ImageFile {
                        path: HostPath::new(format!(
                            "{}/tools.erofs",
                            settings.system_dir.display()
                        ))
                        .unwrap(),
                        digest: ObjectDigest::from_bytes([9; 32]),
                        size_bytes: 2 * MIB,
                    },
                    agent_wire: AgentVersion { major: 1, minor: 3 },
                    envd: None,
                },
                sdk: None,
                kernel: None,
                boot_args: "console=off".to_owned(),
                kernel_features: agentrun_vmm_driver::KernelFeatures::default(),
                default_size: Size::new(1, 512).unwrap(),
                disk_atime: DiskAtime::Noatime,
                free_page_hinting: true,
                network_adapter_profile_version: 1,
                sentry_revision: None,
                switcher_revision: None,
            });
        },
        true,
    )
}

/// Registers `name` over a fresh root filled with `fill`; answers the registration's answer.
async fn register(node: &TestNode, name: &str, fill: u8) -> support::Answer {
    let work = node.dir.path().join(format!("work-{fill}"));
    fs::create_dir_all(&work).unwrap();
    let manifest = overlay_root(&work, &work.join("origin"), fill);
    call(
        &node.router(),
        "PUT",
        &format!("/v1/templates/{name}"),
        Some(ADMIN),
        &[],
        Some(json!({
            "backend": "simulated",
            "rootfs": {"path": manifest.display().to_string()},
            "mounts": []
        })),
    )
    .await
}

async fn create(node: &TestNode, body: Value) -> support::Answer {
    call(
        &node.router(),
        "POST",
        "/v1/sandboxes",
        Some(TENANT_TOKEN),
        &[],
        Some(body),
    )
    .await
}

async fn put_profile(node: &TestNode, id: &str, body: Value) -> support::Answer {
    call(
        &node.router(),
        "PUT",
        &format!("/v1/warm-profiles/{id}"),
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        Some(body),
    )
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn a_template_registered_from_its_manifest_boots() {
    let node = node();
    let first = register(&node, "py", 0x41).await;
    assert_eq!(first.status, StatusCode::CREATED, "{:#}", first.body);
    assert_eq!(first.body["template"], "py");
    assert_eq!(first.body["backend"], "simulated");
    let again = call(
        &node.router(),
        "PUT",
        "/v1/templates/py",
        Some(ADMIN),
        &[],
        Some(json!({
            "backend": "simulated",
            "rootfs": {"path": node.dir.path().join("work-65/origin").join(first.body["root"].as_str().unwrap()).display().to_string()},
        })),
    )
    .await;
    assert_eq!(again.status, StatusCode::OK, "{:#}", again.body);
    let other = register(&node, "py", 0x42).await;
    assert_eq!(other.status, StatusCode::CONFLICT, "{:#}", other.body);
    assert_eq!(other.code(), "lifecycle_conflict");
    let tenant_bearer = call(
        &node.router(),
        "PUT",
        "/v1/templates/py",
        Some(TENANT_TOKEN),
        &[],
        Some(json!({"backend": "simulated", "rootfs": {"path": "/x"}})),
    )
    .await;
    assert_eq!(tenant_bearer.status, StatusCode::UNAUTHORIZED);

    let created = create(&node, json!({"source": {"kind": "boot", "template": "py"}})).await;
    assert_eq!(created.status, StatusCode::CREATED, "{:#}", created.body);
    valid::<public::Sandbox>(&created.body);
    assert_eq!(created.body["state"], "running");
    assert_eq!(created.body["served_from"], "template");
    assert_eq!(created.body["vcpus"], 1, "the kit's default size");
    // A boot that names one dimension takes the other from its template.
    let wider = create(
        &node,
        json!({"source": {"kind": "boot", "template": "py", "vcpus": 2}}),
    )
    .await;
    assert_eq!(wider.status, StatusCode::CREATED, "{:#}", wider.body);
    assert_eq!(wider.body["vcpus"], 2);
    assert_eq!(wider.body["mem_mib"], 512, "the template's memory");
    let larger = create(
        &node,
        json!({"source": {"kind": "boot", "template": "py", "mem_mib": 1024}}),
    )
    .await;
    assert_eq!(larger.status, StatusCode::CREATED, "{:#}", larger.body);
    assert_eq!(larger.body["vcpus"], 1, "the template's vCPUs");
    assert_eq!(larger.body["mem_mib"], 1024);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_warm_profile_builds_stock_and_a_create_is_served_from_it() {
    let node = node();
    assert_eq!(
        register(&node, "py", 0x41).await.status,
        StatusCode::CREATED
    );
    let set = put_profile(
        &node,
        "py-pool",
        json!({"source": {"kind": "boot", "template": "py"}, "count": 2}),
    )
    .await;
    assert_eq!(set.status, StatusCode::OK, "{:#}", set.body);
    valid::<public::WarmProfile>(&set.body);
    assert_eq!(set.body["count"], 2);
    let built = node.engine().refill_warm();
    assert_eq!(built.len(), 2);
    assert!(built.iter().all(Result::is_ok), "{built:?}");
    let read = call(
        &node.router(),
        "GET",
        "/v1/warm-profiles/py-pool",
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(read.status, StatusCode::OK);
    assert_eq!(read.body["ready"], 2);
    let other = call(
        &node.router(),
        "GET",
        "/v1/warm-profiles/py-pool",
        Some(OTHER_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(
        other.status,
        StatusCode::NOT_FOUND,
        "another tenant's profile"
    );
    let list = call(
        &node.router(),
        "GET",
        "/v1/warm-profiles",
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    valid::<public::WarmProfileList>(&list.body);
    assert_eq!(list.body["profiles"].as_array().unwrap().len(), 1);

    let warm = create(
        &node,
        json!({"source": {"kind": "boot", "template": "py"}, "delivery": {"warm": "prefer"}, "labels": {"app": "x"}}),
    )
    .await;
    assert_eq!(warm.status, StatusCode::CREATED, "{:#}", warm.body);
    assert_eq!(warm.body["served_from"], "warm");
    assert_eq!(warm.body["application_start"], "restored");
    assert_eq!(warm.body["state"], "running");
    assert_eq!(
        warm.body["labels"]["app"], "x",
        "the take binds the create's labels"
    );
    assert!(warm.body["connect_ticket"].is_string());
    let never = create(
        &node,
        json!({"source": {"kind": "boot", "template": "py"}, "delivery": {"warm": "never"}}),
    )
    .await;
    assert_eq!(never.status, StatusCode::CREATED, "{:#}", never.body);
    assert_eq!(never.body["served_from"], "template");
    let read = call(
        &node.router(),
        "GET",
        "/v1/warm-profiles/py-pool",
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(read.body["ready"], 1, "one stock was taken");
    assert_eq!(node.engine().refill_warm().len(), 1, "the take is replaced");

    // A deleted profile's idle stock is retired at once.
    let deleted = call(
        &node.router(),
        "DELETE",
        "/v1/warm-profiles/py-pool",
        Some(TENANT_TOKEN),
        &[("idempotency-key", &key())],
        None,
    )
    .await;
    assert_eq!(deleted.status, StatusCode::OK, "{:#}", deleted.body);
    assert!(node.engine().warm_index().list().is_empty());
    assert!(node.engine().refill_warm().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_profile_is_checked_and_kept_across_a_restart_of_the_interfaces() {
    let node = node();
    assert_eq!(
        register(&node, "py", 0x41).await.status,
        StatusCode::CREATED
    );
    for (body, code) in [
        (
            json!({"source": {"kind": "boot", "template": "acme/py"}, "count": 1}),
            "invalid_request",
        ),
        (
            json!({"source": {"kind": "boot", "template": "missing"}, "count": 1}),
            "not_found",
        ),
        (
            json!({"source": {"kind": "boot", "template": "py"}, "count": 1, "frozen_count": 2}),
            "invalid_request",
        ),
        (
            json!({"source": {"kind": "restore", "template": "py"}, "count": 1}),
            "unsupported_combination",
        ),
    ] {
        let answer = put_profile(&node, "p", body.clone()).await;
        assert_eq!(answer.code(), code, "{body}: {:#}", answer.body);
    }
    let unkeyed = call(
        &node.router(),
        "PUT",
        "/v1/warm-profiles/p",
        Some(TENANT_TOKEN),
        &[],
        Some(json!({"source": {"kind": "boot", "template": "py"}, "count": 1})),
    )
    .await;
    assert_eq!(unkeyed.code(), "invalid_request");
    let set = put_profile(
        &node,
        "p",
        json!({"source": {"kind": "boot", "template": "py"}, "count": 1, "frozen_count": 1}),
    )
    .await;
    assert_eq!(set.status, StatusCode::OK, "{:#}", set.body);
    let twin = put_profile(
        &node,
        "q",
        json!({"source": {"kind": "boot", "template": "py"}, "count": 3}),
    )
    .await;
    assert_eq!(twin.status, StatusCode::CONFLICT, "one profile a source");
    // The interfaces built again over the same engine read the kept profile back.
    node.engine().set_warm_profiles(Vec::new());
    let again = agentrun_node_api::NodeApi::new(
        node.engine().clone(),
        agentrun_node_api::NodeApiSettings::default(),
        agentrun_node_api::Credentials::new(),
        None,
    )
    .unwrap();
    let profiles = again.engine().warm_profiles();
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].frozen_count, 1);
    assert_eq!(profiles[0].count, 0, "the whole count is frozen");
    let built = node.engine().refill_warm();
    assert_eq!(built.len(), 1);
    assert!(built[0].is_ok(), "{built:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn idle_stock_is_neither_listed_nor_read_by_its_tenant_until_a_take() {
    let node = node();
    assert_eq!(
        register(&node, "py", 0x41).await.status,
        StatusCode::CREATED
    );
    assert_eq!(
        put_profile(
            &node,
            "p",
            json!({"source": {"kind": "boot", "template": "py"}, "count": 1})
        )
        .await
        .status,
        StatusCode::OK
    );
    let built = node.engine().refill_warm();
    let stock = built[0].as_ref().unwrap().to_owned();
    assert_eq!(node.engine().get(stock).unwrap().state(), NodeState::Warm);
    let router = node.router();
    let list = call(
        &router,
        "GET",
        "/v1/sandboxes",
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(list.status, StatusCode::OK, "{:#}", list.body);
    assert_eq!(list.body["sandboxes"], json!([]), "stock is not listed");
    let read = call(
        &router,
        "GET",
        &format!("/v1/sandboxes/{stock}"),
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(read.status, StatusCode::NOT_FOUND, "{:#}", read.body);

    // The take hands it to the tenant: it is listed and read from then on.
    let taken = create(
        &node,
        json!({"source": {"kind": "boot", "template": "py"}, "delivery": {"warm": "prefer"}}),
    )
    .await;
    assert_eq!(taken.status, StatusCode::CREATED, "{:#}", taken.body);
    assert_eq!(taken.body["sandbox_id"], stock.to_string());
    let list = call(
        &router,
        "GET",
        "/v1/sandboxes",
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(list.body["sandboxes"][0]["sandbox_id"], stock.to_string());
    let read = call(
        &router,
        "GET",
        &format!("/v1/sandboxes/{stock}"),
        Some(TENANT_TOKEN),
        &[],
        None,
    )
    .await;
    assert_eq!(read.status, StatusCode::OK, "{:#}", read.body);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_warm_kill_ends_idle_stock_and_a_listing_shows_it() {
    let node = node();
    assert_eq!(
        register(&node, "py", 0x41).await.status,
        StatusCode::CREATED
    );
    assert_eq!(
        put_profile(
            &node,
            "p",
            json!({"source": {"kind": "boot", "template": "py"}, "count": 1})
        )
        .await
        .status,
        StatusCode::OK
    );
    let built = node.engine().refill_warm();
    let stock = built[0].as_ref().unwrap().to_owned();
    let key = node.engine().warm_profiles()[0].key.clone();
    let router = node.router();
    let list = call(
        &router,
        "POST",
        "/internal/v1/warm:list",
        Some(CONTROL),
        &[],
        Some(json!({"tenant_id": tenant().as_str(), "key": key})),
    )
    .await;
    assert_eq!(list.status, StatusCode::OK, "{:#}", list.body);
    assert_eq!(list.body["sandboxes"][0]["sandbox_id"], stock.to_string());
    assert_eq!(list.body["sandboxes"][0]["held_for_offer"], false);
    let kill = call(
        &router,
        "POST",
        "/internal/v1/warm:kill",
        Some(CONTROL),
        &[],
        Some(json!({"tenant_id": tenant().as_str(), "sandbox_id": stock.to_string()})),
    )
    .await;
    assert_eq!(kill.status, StatusCode::OK, "{:#}", kill.body);
    assert_eq!(kill.body["outcome"], "killed");
    assert_eq!(node.engine().get(stock).unwrap().state(), NodeState::Ended);
    assert!(node.engine().warm_index().list().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_placed_workload_that_names_warm_stock_builds_it() {
    let node = node();
    let key = "local:base:1x512:latency_sensitive:l0000000000000000";
    let body = json!({
        "request_id": agentrun_identity::Uuid::now_v7(),
        "expected_instance": {"node_id": "node1", "instance_uid": node.instance().uuid()},
        "resources": {"vcpus": 1, "mem_mib": 512, "disk_mib": 1024},
        "workload": {
            "tenant_id": tenant().as_str(),
            "start": {
                "kind": "boot_configured",
                "template_ref": support::TEMPLATE,
                "warm": {"key": key}
            },
            "budget_ms": 5_000,
            "effective_lifecycle": {"ttl_secs": 600, "on_expiry": "kill", "auto_resume": true},
            "network": {
                "egress_mode": "native",
                "required_capabilities": [],
                "adapter_profile_version": 1,
                "inspection": "packet",
                "policy": {"mandatory_epoch": 0, "restrictions": []}
            },
            "labels": {},
            "class": "latency_sensitive",
            "limits": {"disk": null, "egress": null},
            "remote_memory": ["device"],
            "rootfs": ["assembled"],
            "archive_target": "none"
        },
    });
    let answer = call(
        &node.router(),
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(answer.status, StatusCode::CREATED, "{:#}", answer.body);
    let stock = node.engine().warm_index().list();
    assert_eq!(stock.len(), 1, "the build entered the warm index");
    assert_eq!(stock[0].key, key);
    let row = node.engine().get(stock[0].sandbox_id).unwrap();
    assert_eq!(row.state(), NodeState::Warm);
}
