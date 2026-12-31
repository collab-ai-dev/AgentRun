#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_artifact_format::RUNTIME_CAPABILITY_PREFIX;
use agentrun_artifact_format::profile::{ANDROID, MACOS, WINDOWS};
use agentrun_error::OperationKind;

use super::*;

fn kernel(os: template_platform::Os) -> internal::TemplateRuntime {
    let mut runtime = internal::TemplateRuntime::default();
    runtime.platform.os = os;
    runtime
}

fn firmware(os: template_platform::Os, shape: Option<(u32, u64)>) -> internal::TemplateRuntime {
    let mut runtime = kernel(os);
    runtime.boot =
        internal::TemplateRuntimeBoot::TemplateFirmwareBoot(internal::TemplateFirmwareBoot {
            firmware: internal::TemplateFirmware::new("ab".repeat(32), 140_616),
            disk: internal::TemplateDiskSectors::new(512, 512),
            vm_shape: shape.map(|(vcpus, mib)| internal::TemplateVmShape::new(vcpus, mib)),
            ..internal::TemplateFirmwareBoot::default()
        });
    runtime
}

#[test]
fn a_version_s_runtime_and_a_node_s_capabilities_name_the_same_guests() {
    use template_platform::Os;
    assert_eq!(profile_of(None), &LINUX);
    assert_eq!(profile_of(Some(&kernel(Os::Android))), &ANDROID);
    assert_eq!(profile_of(Some(&firmware(Os::Windows, None))), &WINDOWS);
    assert_eq!(
        profile_of(Some(&firmware(Os::Macos, Some((4, 8_192))))),
        &MACOS
    );
    // A macOS guest whose shape is not said is none that a node boots.
    assert!(!profile_of(Some(&firmware(Os::Macos, None))).implemented);
    let node = |system: &str| {
        profile_among(&[
            "backend.cloud-hypervisor".to_owned(),
            format!("guest.{system}"),
            format!("guest.{system}.x86_64"),
        ])
    };
    assert_eq!(node("windows"), &WINDOWS);
    assert_eq!(node("macos"), &MACOS);
    assert_eq!(node("linux"), &LINUX);
    assert_eq!(profile_among(&[]), &LINUX);
}

#[test]
fn a_firmware_guest_asks_for_the_nodes_of_its_very_runtime() {
    use template_platform::Os;
    let asked =
        |runtime: &internal::TemplateRuntime| crate::targets::guest_capabilities(Some(runtime));
    let windows = asked(&firmware(Os::Windows, None));
    assert_eq!(windows.len(), 2);
    assert_eq!(windows[0], "guest.windows.x86_64");
    assert!(windows[1].starts_with(RUNTIME_CAPABILITY_PREFIX));
    let mut other = firmware(Os::Windows, None);
    if let internal::TemplateRuntimeBoot::TemplateFirmwareBoot(boot) = &mut other.boot {
        boot.firmware.sha256 = "cd".repeat(32);
    }
    assert_ne!(asked(&other)[1], windows[1]);
    assert_eq!(asked(&kernel(Os::Android)), ["guest.android.x86_64"]);
}

#[test]
fn a_create_and_a_version_are_refused_by_what_their_guests_cannot_do() {
    let lifecycle = internal::LifecyclePolicy::default();
    let refused = |profile, request: &public::CreateSandboxRequest, what: &str| {
        let error = check_create(profile, request, &lifecycle).unwrap_err();
        assert_eq!(
            error.public_code(OperationKind::Create),
            PublicCode::UnsupportedCombination
        );
        let text = error.to_string();
        assert!(text.contains(what), "{text}");
        check_create(&LINUX, request, &lifecycle).unwrap();
    };
    let plain = public::CreateSandboxRequest::default();
    for profile in [&ANDROID, &WINDOWS, &MACOS] {
        check_create(profile, &plain, &lifecycle).unwrap();
        let named = public::CreateSandboxRequest {
            env: Some([("A".to_owned(), "b".to_owned())].into()),
            ..plain.clone()
        };
        refused(profile, &named, "a sandbox environment");
        let exports = public::CreateSandboxRequest {
            exports: Some("/srv".to_owned()),
            ..plain.clone()
        };
        refused(profile, &exports, "mounts");
        let start = public::TemplateStart {
            argv: vec!["/bin/app".to_owned()],
            ..public::TemplateStart::default()
        };
        assert!(check_version(profile, Some(&start), false).is_err());
        assert!(check_version(profile, None, true).is_err());
        check_version(profile, None, false).unwrap();
    }
    let guarded = public::CreateSandboxRequest {
        memory_guard: Some(public::SandboxMemoryGuardRequest::default()),
        ..plain
    };
    refused(&WINDOWS, &guarded, "a memory guard");
    check_create(&ANDROID, &guarded, &lifecycle).unwrap();
}
