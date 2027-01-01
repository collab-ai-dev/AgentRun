#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Which image and kernel of a tools release a template version is pinned to.

mod support;

use serde_json::{Value, json};
use support::*;

const TEMPLATES: &str = "/internal/v1/templates";

fn image(system: &str, architecture: &str, flavor: &str) -> Value {
    let mut image = tools_image(
        architecture,
        flavor,
        &format!("{system}-{architecture}-{flavor}"),
    );
    image["system"] = json!(system);
    if flavor == "agent" {
        image["format"] = json!("agent-disk-fat32");
    }
    image
}

fn kernel(architecture: &str, switcher: Option<u32>) -> Value {
    let mut kernel = json!({
        "architecture": architecture, "backend": "firecracker", "virt": "hardware",
        "digest": digest(&format!("kernel-{architecture}")), "size_bytes": 10, "release": "6.1"
    });
    if let Some(switcher) = switcher {
        kernel["switcher_revision"] = json!(switcher);
    }
    kernel
}

/// The kernel of the PVM nodes.
fn pvm() -> Value {
    let mut kernel = kernel("x86_64", None);
    kernel["virt"] = json!("pvm");
    kernel["digest"] = json!(digest("kernel-pvm"));
    kernel
}

async fn stage(h: &Harness, name: &str, images: &[Value], kernels: &[Value]) -> Reply {
    let body = json!({"images": images, "kernels": kernels});
    h.put(&format!("/internal/v1/tools-releases/{name}"), ADMIN, body)
        .await
}

async fn active(h: &Harness, name: &str, images: &[Value], kernels: &[Value]) {
    stage(h, name, images, kernels).await.expect(200);
    turn(h, name, "activate").await;
}

async fn turn(h: &Harness, name: &str, verb: &str) {
    let path = format!("/internal/v1/tools-releases/{name}:{verb}");
    h.post(&path, ADMIN, json!(null)).await.expect(200);
}

/// A registration of the version `n` of `base` for a backend that boots a kernel.
fn version(owner: &str, n: u128, runtime: Value) -> Value {
    let mut body = registration(owner, "base", &template_artifact(owner, n), "o1");
    body["backend"] = json!("firecracker");
    body["runtime"] = runtime;
    if body["runtime"].is_null() {
        body.as_object_mut().unwrap().remove("runtime");
    }
    body
}

/// The runtime of a Linux guest.
fn linux(architecture: &str) -> Value {
    json!({
        "platform": {"os": "linux", "architecture": architecture},
        "boot": {"kind": "linux_kernel"}
    })
}

/// The runtime of a guest that boots firmware.
fn firmware(os: &str) -> Value {
    json!({
        "platform": {"os": os, "architecture": "x86_64"},
        "boot": {
            "kind": "uefi", "firmware": {"sha256": "ab".repeat(32), "size_bytes": 4096},
            "firmware_state": "volatile",
            "disk": {"logical_sector_bytes": 512, "physical_sector_bytes": 4096}
        }
    })
}

#[tokio::test]
async fn a_pin_takes_the_architecture_of_the_root_and_the_flavor_of_the_start() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let mut images = vec![
        image("linux", "aarch64", "envd"),
        image("linux", "aarch64", "plain"),
        image("linux", "x86_64", "envd"),
        image("linux", "x86_64", "plain"),
    ];
    let mut n = 0;
    for release in ["r1", "r2"] {
        let kernels = [kernel("aarch64", None), kernel("x86_64", None)];
        active(&h, release, &images, &kernels).await;
        for architecture in ["x86_64", "aarch64"] {
            for envd in [false, true] {
                n += 1;
                let mut body = version(&t, n, linux(architecture));
                body["start"] = start(envd, false);
                let made = h.post(TEMPLATES, API, body).await;
                let pin = &made.expect(201)["tools"];
                let flavor = if envd { "envd" } else { "plain" };
                assert_eq!(pin["release"], release);
                assert_eq!(pin["image"]["architecture"], architecture);
                assert_eq!(pin["image"]["flavor"], flavor);
                let kernels = pin["kernels"].as_array().unwrap();
                assert_eq!(kernels.len(), 1);
                assert_eq!(kernels[0]["architecture"], architecture);
            }
        }
        images.reverse();
    }
    // A root that names no architecture is not guessed at.
    let unnamed = h.post(TEMPLATES, API, version(&t, 90, Value::Null)).await;
    unnamed.refused(409, "lifecycle_conflict");
    let one = [image("linux", "aarch64", "plain")];
    active(&h, "r3", &one, &[kernel("aarch64", None)]).await;
    let only = h.post(TEMPLATES, API, version(&t, 91, Value::Null)).await;
    assert_eq!(
        only.expect(201)["tools"]["image"]["architecture"],
        "aarch64"
    );
}

fn start(envd: bool, sentry: bool) -> Value {
    json!({
        "argv": ["/bin/app"], "env": {}, "envd": envd, "sentry": sentry,
        "readiness": {"probe": {"kind": "exec", "argv": ["true"]}, "period_ms": 100, "timeout_secs": 30}
    })
}

#[tokio::test]
async fn a_firmware_guest_is_pinned_to_its_agent_disk_or_refused() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let linux_only = [image("linux", "x86_64", "plain")];
    active(&h, "r1", &linux_only, &[kernel("x86_64", None)]).await;
    let mut macos = version(&t, 1, firmware("macos"));
    h.post(TEMPLATES, API, macos.clone())
        .await
        .refused(400, "invalid_request");
    macos["backend"] = json!("cloud-hv");
    h.post(TEMPLATES, API, macos.clone())
        .await
        .refused(409, "lifecycle_conflict");
    let path = format!("{TEMPLATES}/{t}/base?reader={t}");
    h.get(&path, API).await.refused(404, "not_found");
    let artifact = format!(
        "/internal/v1/artifacts/{}?reader={t}",
        template_artifact(&t, 1)
    );
    h.get(&artifact, API).await.refused(404, "not_found");

    let both = [linux_only[0].clone(), image("windows", "x86_64", "agent")];
    active(&h, "r2", &both, &[kernel("x86_64", None)]).await;
    let mut windows = version(&t, 2, firmware("windows"));
    windows["backend"] = json!("cloud-hv");
    let made = h.post(TEMPLATES, API, windows).await;
    let pin = &made.expect(201)["tools"];
    assert_eq!(pin["image"]["system"], "windows");
    assert_eq!(pin["image"]["flavor"], "agent");
    assert!(pin.get("kernels").is_none_or(Value::is_null), "{pin}");
    h.post(TEMPLATES, API, macos)
        .await
        .refused(409, "lifecycle_conflict");
}

/// A release's kernel would stop Android's init: the version pins none, whatever the release has.
#[tokio::test]
async fn an_android_version_pins_the_plain_linux_drive_and_no_kernel() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let android = || {
        let mut runtime = linux("x86_64");
        runtime["platform"]["os"] = json!("android");
        runtime
    };
    active(&h, "r1", &[image("windows", "x86_64", "agent")], &[]).await;
    h.post(TEMPLATES, API, version(&t, 1, android()))
        .await
        .refused(409, "lifecycle_conflict");
    let images = [
        image("linux", "x86_64", "envd"),
        image("linux", "x86_64", "plain"),
        image("linux", "aarch64", "plain"),
    ];
    active(&h, "r2", &images, &[kernel("x86_64", None)]).await;
    let made = h.post(TEMPLATES, API, version(&t, 2, android())).await;
    let pin = &made.expect(201)["tools"];
    assert_eq!(pin["release"], "r2");
    assert_eq!(pin["image"], images[1]);
    assert!(pin.get("kernels").is_none_or(Value::is_null), "{pin}");
    let made = h
        .post(TEMPLATES, API, version(&t, 3, linux("x86_64")))
        .await;
    let pin = &made.expect(201)["tools"];
    assert_eq!(pin["image"], images[1]);
    assert_eq!(pin["kernels"].as_array().map(Vec::len), Some(1));
}

#[tokio::test]
async fn a_sentry_start_takes_a_drive_with_a_sentry_and_its_kernel() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let plain = image("linux", "x86_64", "plain");
    let mut sentried = plain.clone();
    sentried["sentry_revision"] = json!(24);
    let asked = |n| {
        let mut body = version(&t, n, linux("x86_64"));
        body["start"] = start(false, true);
        body
    };
    active(&h, "r1", &[plain], &[kernel("x86_64", None)]).await;
    h.post(TEMPLATES, API, asked(1))
        .await
        .refused(409, "lifecycle_conflict");
    // A release whose kernel switches for another sentry is not staged at all.
    let images = [sentried];
    let unlike = stage(&h, "r2", &images, &[kernel("x86_64", Some(23))]).await;
    unlike.refused(400, "invalid_request");
    let said = unlike.body["message"].as_str().unwrap();
    assert!(said.contains("(23)") && said.contains("(24)"), "{said}");
    // The kernel of the PVM nodes has no switcher: the sentry version runs on none of them.
    let kernels = [kernel("x86_64", Some(24)), pvm()];
    active(&h, "r2", &images, &kernels).await;
    let made = h.post(TEMPLATES, API, asked(1)).await;
    let pin = &made.expect(201)["tools"];
    assert_eq!(pin["image"]["sentry_revision"], 24);
    assert_eq!(pin["kernels"].as_array().unwrap().len(), 1);
    assert_eq!(pin["kernels"][0]["switcher_revision"], 24);
    // A start that asks for no sentry takes the same release.
    let mut plain = version(&t, 2, linux("x86_64"));
    plain["start"] = start(false, false);
    let made = h.post(TEMPLATES, API, plain).await;
    let pin = &made.expect(201)["tools"];
    assert_eq!(pin["release"], "r2");
    assert_eq!(pin["kernels"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn a_version_pins_a_kernel_for_each_kind_of_node_its_release_serves() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let images = [
        image("linux", "x86_64", "plain"),
        image("linux", "aarch64", "plain"),
    ];
    let mut cloud = pvm();
    cloud["backend"] = json!("cloud-hv");
    let mut arm = pvm();
    arm["architecture"] = json!("aarch64");
    let mut twin = pvm();
    twin["digest"] = json!(digest("another"));
    for kernels in [vec![cloud], vec![arm], vec![pvm(), twin]] {
        let staged = stage(&h, "r1", &images, &kernels).await;
        staged.refused(400, "invalid_request");
    }
    let kinds = |pin: &Value| -> Vec<String> {
        let kernels = pin["kernels"].as_array().unwrap().iter();
        kernels
            .map(|kernel| kernel["virt"].as_str().unwrap().to_owned())
            .collect()
    };
    for (n, release, kernels, expected) in [
        (
            1,
            "r1",
            vec![pvm(), kernel("x86_64", None)],
            vec!["hardware", "pvm"],
        ),
        (2, "r2", vec![kernel("x86_64", None)], vec!["hardware"]),
        (3, "r3", vec![pvm()], vec!["pvm"]),
    ] {
        active(&h, release, &images, &kernels).await;
        let made = h
            .post(TEMPLATES, API, version(&t, n, linux("x86_64")))
            .await;
        assert_eq!(kinds(&made.expect(201)["tools"]), expected, "{release}");
    }
}

#[tokio::test]
async fn a_linux_version_pins_the_kernel_of_its_own_backend_or_is_refused() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let images = [image("linux", "x86_64", "plain")];
    let firecracker = kernel("x86_64", None);
    let mut cloud = kernel("x86_64", None);
    cloud["backend"] = json!("cloud-hv");
    cloud["digest"] = json!(digest("kernel-cloud-hv"));
    let of = |n, backend: &str| {
        let mut body = version(&t, n, linux("x86_64"));
        body["backend"] = json!(backend);
        body
    };
    active(&h, "r1", &images, std::slice::from_ref(&firecracker)).await;
    let refused = h.post(TEMPLATES, API, of(1, "cloud-hv")).await;
    refused.refused(409, "lifecycle_conflict");
    let said = refused.body["message"].as_str().unwrap();
    assert!(said.contains("r1") && said.contains("cloud-hv"), "{said}");
    active(&h, "r2", &images, &[firecracker.clone(), cloud.clone()]).await;
    for (n, backend, kernel) in [(2, "cloud-hv", &cloud), (3, "firecracker", &firecracker)] {
        let made = h.post(TEMPLATES, API, of(n, backend)).await;
        let pin = &made.expect(201)["tools"]["kernels"][0];
        assert_eq!(pin["digest"], kernel["digest"], "{backend}");
        assert_eq!(pin["backend"], backend);
    }
}

#[tokio::test]
async fn a_registration_names_a_release_in_use_or_takes_the_last_activated() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    turn(&h, TOOLS, "retire").await;
    let body = |n, release: Option<&str>| {
        let mut body = version(&t, n, linux("x86_64"));
        if let Some(release) = release {
            body["tools_release"] = json!(release);
        }
        body
    };
    let refused = async |release: Option<&str>, code: (u16, &str)| {
        let answer = h.post(TEMPLATES, API, body(1, release)).await;
        answer.refused(code.0, code.1);
    };
    refused(None, (409, "lifecycle_conflict")).await;
    refused(Some(TOOLS), (409, "lifecycle_conflict")).await;
    refused(Some("r9"), (404, "not_found")).await;
    let images = [image("linux", "x86_64", "plain")];
    let kernels = [kernel("x86_64", None)];
    stage(&h, "r1", &images, &kernels).await.expect(200);
    refused(None, (409, "lifecycle_conflict")).await;
    // An operator tries a staged release by naming it.
    let named = h.post(TEMPLATES, API, body(1, Some("r1"))).await;
    assert_eq!(named.expect(201)["tools"]["release"], "r1");
    turn(&h, "r1", "activate").await;
    active(&h, "r2", &images, &kernels).await;
    let last = h.post(TEMPLATES, API, body(2, None)).await;
    assert_eq!(last.expect(201)["tools"]["release"], "r2");
    // One release holds one image for one kind of guest.
    let twice = [images[0].clone(), images[0].clone()];
    stage(&h, "r3", &twice, &kernels)
        .await
        .refused(400, "invalid_request");
}

#[tokio::test]
async fn a_version_of_a_running_guest_keeps_the_drive_that_guest_booted() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let of = |seed: &str| {
        let mut image = image("linux", "x86_64", "plain");
        image["digest"] = json!(digest(seed));
        [image]
    };
    let kernels = [kernel("x86_64", None)];
    for release in ["older", "newer"] {
        active(&h, release, &of(release), &kernels).await;
    }
    let startup = ready_startup(&h, &t, 7).await;
    let capture = |drive: Option<&str>, release: Option<&str>| {
        let mut body = version(&t, 1, linux("x86_64"));
        let mut record = startup_record(&t, "base", &startup)["startup"].clone();
        record["tools_drive_digest"] = json!(drive.map(digest));
        if drive.is_none() {
            record.as_object_mut().unwrap().remove("tools_drive_digest");
        }
        body["startup"] = record;
        if let Some(release) = release {
            body["tools_release"] = json!(release);
        }
        body
    };
    let refused = async |body: Value, code: (u16, &str)| {
        h.post(TEMPLATES, API, body).await.refused(code.0, code.1);
    };
    refused(capture(Some("stranger"), None), (409, "lifecycle_conflict")).await;
    refused(
        capture(Some("older"), Some("newer")),
        (409, "lifecycle_conflict"),
    )
    .await;
    refused(capture(None, None), (400, "invalid_request")).await;
    let made = h.post(TEMPLATES, API, capture(Some("older"), None)).await;
    let pin = &made.expect(201)["tools"];
    assert_eq!(pin["release"], "older");
    assert_eq!(pin["image"]["digest"], digest("older"));
    // A checkpoint of a guest on another drive is not the version's.
    let other = ready_startup(&h, &t, 8).await;
    let mut late = startup_record(&t, &template_artifact(&t, 1), &other);
    late["startup"]["tools_drive_digest"] = json!(digest("newer"));
    h.post("/internal/v1/templates:startup", ADMIN, late)
        .await
        .refused(409, "lifecycle_conflict");
    // An older release made the latest again is the one a new version takes.
    turn(&h, "older", "activate").await;
    let next = h
        .post(TEMPLATES, API, version(&t, 40, linux("x86_64")))
        .await;
    assert_eq!(next.expect(201)["tools"]["release"], "older");
    turn(&h, "older", "retire").await;
    let mut again = capture(Some("older"), None);
    again["artifact_id"] = json!(template_artifact(&t, 30));
    refused(again, (409, "lifecycle_conflict")).await;
}

#[tokio::test]
async fn a_runtime_of_another_shape_is_refused() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let flat = json!({"system": "linux", "architecture": "x86_64"});
    h.post(TEMPLATES, API, version(&t, 1, flat))
        .await
        .refused(400, "invalid_request");
}

#[tokio::test]
async fn a_registration_sent_again_answers_the_version_as_it_was_pinned() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let same = version(&t, 1, linux("x86_64"));
    let sent = async |n: u128| {
        let mut body = same.clone();
        body["artifact_id"] = json!(template_artifact(&t, n));
        let answer = h.post(TEMPLATES, API, body).await;
        assert!(answer.status.is_success(), "{:#}", answer.body);
        let of = |field: &str| answer.body[field].clone();
        (of("version"), of("created"), of("tools")["release"].clone())
    };
    let kernels = [kernel("x86_64", None)];
    active(&h, "r1", &[image("linux", "x86_64", "plain")], &kernels).await;
    let first = (json!(1), json!(true), json!("r1"));
    assert_eq!(sent(1).await, first);
    let mut other = image("linux", "x86_64", "plain");
    other["digest"] = json!(digest("another drive"));
    active(&h, "r2", &[other], &kernels).await;
    assert_eq!(sent(1).await, (json!(1), json!(false), json!("r1")));
    // The same content under a name of its own boots what is in use now.
    assert_eq!(sent(2).await, (json!(2), json!(true), json!("r2")));
    assert_eq!(sent(3).await, (json!(2), json!(false), json!("r2")));
}

#[tokio::test]
async fn a_version_registered_with_a_checkpoint_is_never_answered_as_another_of_its_disk() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let mut image = image("linux", "x86_64", "plain");
    image["digest"] = json!(digest("drive"));
    active(&h, "one", &[image], &[kernel("x86_64", None)]).await;
    let disk = version(&t, 1, linux("x86_64"));
    // The same disk under another artifact ID, and what is captured with it.
    let of = |n: u128, startup: Option<&str>| {
        let mut body = disk.clone();
        body["artifact_id"] = json!(template_artifact(&t, n));
        if let Some(startup) = startup {
            let mut record = startup_record(&t, "base", startup)["startup"].clone();
            record["tools_drive_digest"] = json!(digest("drive"));
            body["startup"] = record;
        }
        body
    };
    let (a, b) = (
        ready_startup(&h, &t, 11).await,
        ready_startup(&h, &t, 12).await,
    );
    let register = async |body: Value| {
        let reply = h.post(TEMPLATES, API, body).await;
        let record = &reply.body;
        let startups = record["startups"].as_array().cloned().unwrap_or_default();
        let held = startups
            .first()
            .map(|s| s["artifact_id"].as_str().unwrap().to_owned());
        (reply.status.as_u16(), record["version"].as_u64(), held)
    };
    assert_eq!(register(of(1, None)).await, (201, Some(1), None));
    let with_a = of(2, Some(&a));
    assert_eq!(register(with_a).await, (201, Some(2), Some(a.clone())));
    let with_b = of(3, Some(&b));
    let made = register(with_b.clone()).await;
    assert_eq!(made, (201, Some(3), Some(b.clone())));
    assert_eq!(register(with_b).await, (200, Some(3), Some(b)));
    // Its ID with another checkpoint is another request, and the disk alone is version 1.
    h.post(TEMPLATES, API, of(3, Some(&a)))
        .await
        .refused(409, "lifecycle_conflict");
    assert_eq!(register(of(4, None)).await, (200, Some(1), None));

    // With no plain version left, the disk alone is a new one and not a guest's memory.
    h.delete(&format!("{TEMPLATES}/{t}/base?version=1"), API)
        .await
        .expect(200);
    let (status, version, startup) = register(of(5, None)).await;
    assert_eq!((status, startup), (201, None), "version {version:?}");
}
