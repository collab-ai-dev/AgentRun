//! What a tools release may hold: images that the guests of their systems can use, and kernels
//! that fit them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use serde_json::{Value, json};
use support::*;

const RELEASES: &str = "/internal/v1/tools-releases";

/// An image of `tools_image`, changed.
fn image(architecture: &str, flavor: &str, change: Value) -> Value {
    let seed = format!("{architecture}-{flavor}");
    let mut image = tools_image(architecture, flavor, &seed);
    for (field, value) in change.as_object().unwrap() {
        match value {
            Value::Null => drop(image.as_object_mut().unwrap().remove(field)),
            value => image[field] = value.clone(),
        }
    }
    image
}

fn kernel(architecture: &str, backend: &str, switcher: Option<u32>) -> Value {
    let mut kernel = json!({
        "architecture": architecture, "backend": backend, "virt": "hardware",
        "digest": digest(&format!("{architecture}-{backend}")), "size_bytes": 10,
        "release": "6.1"
    });
    if let Some(switcher) = switcher {
        kernel["switcher_revision"] = json!(switcher);
    }
    kernel
}

/// The names of the releases of the store.
async fn names(h: &Harness) -> Vec<Value> {
    let list = h.get(RELEASES, API).await;
    let releases = list.expect(200)["releases"].as_array().unwrap().iter();
    releases.map(|r| r["name"].clone()).collect()
}

/// A template version is pinned to an image for good. One that its guest cannot use would show
/// only as a sandbox that never comes up.
#[tokio::test]
async fn an_image_that_a_guest_of_its_system_cannot_use_is_refused() {
    let h = Harness::new();
    let before = names(&h).await;
    let agent = json!({"system": "windows", "format": "agent-disk-fat32"});
    let with = |more: Value| {
        let mut change = agent.clone();
        for (field, value) in more.as_object().unwrap() {
            change[field] = value.clone();
        }
        image("x86_64", "agent", change)
    };
    let plain = || image("x86_64", "plain", json!({}));
    for (what, images) in [
        ("one image twice", vec![plain(), plain()]),
        (
            "a drive as an agent disk",
            vec![image("x86_64", "agent", json!({}))],
        ),
        (
            "an agent disk as a drive",
            vec![image("x86_64", "plain", agent.clone())],
        ),
        (
            "a drive in the format of a disk",
            vec![image(
                "x86_64",
                "plain",
                json!({"format": "agent-disk-fat32"}),
            )],
        ),
        (
            "a disk in the format of a drive",
            vec![with(json!({"format": "tools-erofs"}))],
        ),
        (
            "a drive with an SDK daemon of no version",
            vec![image("x86_64", "envd", json!({"envd_version": null}))],
        ),
        (
            "a drive with an SDK daemon of no commit",
            vec![image("x86_64", "envd", json!({"envd_commit": null}))],
        ),
        (
            "a commit of an SDK daemon that is not there",
            vec![image(
                "x86_64",
                "plain",
                json!({"envd_commit": "4".repeat(40)}),
            )],
        ),
        (
            "a version of an SDK daemon that is not there",
            vec![image("x86_64", "plain", json!({"envd_version": "0.5.0"}))],
        ),
        (
            "a malformed version",
            vec![image("x86_64", "envd", json!({"envd_version": "v0.5"}))],
        ),
        (
            "a malformed commit",
            vec![image("x86_64", "envd", json!({"envd_commit": "main"}))],
        ),
        (
            "a malformed wire",
            vec![image("x86_64", "plain", json!({"agent_wire": "one"}))],
        ),
        (
            "a malformed digest",
            vec![image("x86_64", "plain", json!({"digest": "sha256:12"}))],
        ),
        (
            "an agent disk with a sentry",
            vec![with(json!({"sentry_revision": 24}))],
        ),
    ] {
        let mut images = images;
        images.push(image("aarch64", "plain", json!({})));
        let stage = json!({"images": images});
        let answer = h.put(&format!("{RELEASES}/r1"), ADMIN, stage).await;
        assert_eq!(answer.status.as_u16(), 400, "{what}: {:#}", answer.body);
    }
    let good = json!({"images": [plain(), image("x86_64", "envd", json!({})), with(json!({}))]});
    for name in ["Bad%20Name", "UPPER", ".hidden"] {
        let answer = h
            .put(&format!("{RELEASES}/{name}"), ADMIN, good.clone())
            .await;
        assert_eq!(answer.status.as_u16(), 400, "{name}: {:#}", answer.body);
    }
    assert_eq!(names(&h).await, before);
    h.put(&format!("{RELEASES}/r1"), ADMIN, good)
        .await
        .expect(200);
}

/// The switcher in the kernel enters the sentry in the drive: they are one build.
#[tokio::test]
async fn a_release_s_kernels_fit_the_sentry_of_its_drives() {
    let h = Harness::new();
    let sentry = json!({"sentry_revision": 24});
    let drives =
        || ["x86_64", "aarch64"].map(|architecture| image(architecture, "plain", sentry.clone()));
    let kernels = |switchers: [Option<u32>; 4]| {
        let places = [
            ("x86_64", "firecracker"),
            ("x86_64", "cloud-hv"),
            ("aarch64", "firecracker"),
            ("aarch64", "cloud-hv"),
        ];
        let all = places.into_iter().zip(switchers);
        all.map(|((architecture, backend), switcher)| kernel(architecture, backend, switcher))
            .collect::<Vec<_>>()
    };
    let fit = [Some(24); 4];
    let mut twins = kernels(fit);
    twins[1] = kernel("x86_64", "firecracker", Some(24));
    let path = format!("{RELEASES}/r1");
    for (what, kernels) in [
        ("two kernels of one backend", twins),
        ("no switcher", kernels([None; 4])),
        (
            "one older",
            kernels([Some(24), Some(24), Some(24), Some(23)]),
        ),
    ] {
        let stage = json!({"images": drives(), "kernels": kernels});
        let answer = h.put(&path, ADMIN, stage).await;
        assert_eq!(answer.status.as_u16(), 400, "{what}: {:#}", answer.body);
    }
    let stage = json!({"images": drives(), "kernels": kernels(fit)});
    h.put(&path, ADMIN, stage).await.expect(200);
}
