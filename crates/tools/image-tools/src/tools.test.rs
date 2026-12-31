use std::path::Path;

use agentrun_origin::{FilesystemConfig, OriginConfig};
use sha2::{Digest as _, Sha256};

use super::*;

fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

const ZERO: &str = "0000000000000000000000000000000000000000000000000000000000000000";

fn drive_manifest(digest: &str) -> String {
    format!(
        "format=tools-erofs\nschema_version=1\ntools_version=2.6.0\nguest_roots=overlay-layers\n\
         guest_init=/agentrun/init\nguest_tools=/run/agentrun-tools\nagent_wire_version=1.3\n\
         tools_sha256={digest}\nbusybox_sha256={ZERO}\nagent_sha256={ZERO}\nguest_init_sha256={ZERO}\n\
         envd_sha256=none\narch=aarch64\nlabel=agentrun-tools\n"
    )
}

fn kernel_manifest(digest: &str, revision: &str) -> String {
    format!(
        "schema_version=1\nkernel_sha256={digest}\nkernel_release=6.18.48\nrecipe_sha256={ZERO}\n\
         config_sha256={ZERO}\nswitcher_revision={revision}\nvirt=hardware\n"
    )
}

fn write(path: &Path, bytes: &[u8], manifest: &str) {
    std::fs::write(path, bytes).unwrap();
    let mut name = path.as_os_str().to_owned();
    name.push(".manifest");
    std::fs::write(name, manifest).unwrap();
}

#[test]
fn a_kernel_attestation_is_read_strictly() {
    let parsed = KernelAttestation::parse(&kernel_manifest(ZERO, "30")).unwrap();
    assert_eq!(parsed.switcher_revision, Some(30));
    assert_eq!(parsed.kernel_release, "6.18.48");
    assert_eq!(parsed.virt, Virt::Hardware);
    let pvm = kernel_manifest(ZERO, "none").replace("virt=hardware", "virt=pvm");
    assert_eq!(KernelAttestation::parse(&pvm).unwrap().virt, Virt::Pvm);
    assert_eq!(
        KernelAttestation::parse(&kernel_manifest(ZERO, "none"))
            .unwrap()
            .switcher_revision,
        None
    );
    for bad in [
        kernel_manifest(ZERO, "030"),
        kernel_manifest(ZERO, "thirty"),
        kernel_manifest("ABC", "none"),
        kernel_manifest(ZERO, "none").replace("schema_version=1", "schema_version=2"),
        format!("{}extra=1\n", kernel_manifest(ZERO, "none")),
        format!("{}kernel_release=x\n", kernel_manifest(ZERO, "none")),
        kernel_manifest(ZERO, "none").replace("kernel_release=6.18.48\n", ""),
        kernel_manifest(ZERO, "none").replace("virt=hardware\n", ""),
        kernel_manifest(ZERO, "none").replace("virt=hardware", "virt=any"),
    ] {
        assert!(KernelAttestation::parse(&bad).is_err(), "{bad}");
    }
}

#[test]
fn a_kernel_names_its_backend_and_architecture() {
    let input = KernelInput::parse("cloud-hv:x86_64:/k/vmlinux").unwrap();
    assert_eq!(input.backend, tools_kernel::Backend::CloudHv);
    assert_eq!(input.arch, Arch::X86_64);
    assert_eq!(input.path, PathBuf::from("/k/vmlinux"));
    assert!(KernelInput::parse("qemu:x86_64:/k").is_err());
    assert!(KernelInput::parse("firecracker:arm:/k").is_err());
    assert!(KernelInput::parse("firecracker").is_err());
}

#[test]
fn image_entries_follow_their_attestations() {
    let drive = ToolsAttestation::parse(&drive_manifest(ZERO)).unwrap();
    let entry = image_entry(&drive, 4 << 20).unwrap();
    assert_eq!(entry.system, tools_image::System::Linux);
    assert_eq!(entry.architecture, tools_image::Architecture::Aarch64);
    assert_eq!(entry.flavor, tools_image::Flavor::Plain);
    assert_eq!(entry.format, tools_image::Format::ToolsErofs);
    assert_eq!(entry.digest, format!("sha256:{ZERO}"));
    assert_eq!(entry.agent_wire, "1.3");
    assert_eq!(entry.tools_version.as_deref(), Some("2.6.0"));
    assert_eq!((entry.envd_version, entry.envd_commit), (None, None));
    // A drive with the SDK daemon names its release by version and commit.
    let commit = "f".repeat(40);
    let sdk = drive_manifest(ZERO).replace(
        "envd_sha256=none\n",
        &format!(
            "envd_sha256={ZERO}\nguest_envd=/run/agentrun-tools/bin/envd\nenvd_version=0.8.0\n\
             envd_commit={commit}\n"
        ),
    );
    let entry = image_entry(&ToolsAttestation::parse(&sdk).unwrap(), 4 << 20).unwrap();
    assert_eq!(entry.flavor, tools_image::Flavor::Envd);
    assert_eq!(entry.envd_version.as_deref(), Some("0.8.0"));
    assert_eq!(entry.envd_commit, Some(commit));
    let no_arch =
        ToolsAttestation::parse(&drive_manifest(ZERO).replace("arch=aarch64\n", "")).unwrap();
    assert!(image_entry(&no_arch, 4 << 20).is_err());

    let disk = ToolsAttestation::parse(&format!(
        "format=agent-disk-fat32\nguest_os=macos\nvolume_label=ARAGENT\n\
         disk_guid=4e5b0495-0000-4000-8000-000000000201\npartition_guid=4e5b0495-0000-4000-8000-000000000202\n\
         disk_sha256={ZERO}\nagent_sha256={ZERO}\nhelper_sha256={ZERO}\nagent_wire_version=1.3\n"
    ))
    .unwrap();
    let entry = image_entry(&disk, 64 << 20).unwrap();
    assert_eq!(entry.system, tools_image::System::Macos);
    assert_eq!(entry.flavor, tools_image::Flavor::Agent);
    assert_eq!(entry.architecture, tools_image::Architecture::X8664);
}

fn origin(root: &Path) -> OriginConfig {
    OriginConfig::Filesystem(FilesystemConfig {
        id: "local".to_string(),
        root: root.to_path_buf(),
    })
}

#[tokio::test]
async fn a_release_is_uploaded_and_staged() {
    let dir = tempfile::tempdir().unwrap();
    let drive_bytes = vec![7u8; 2 << 20];
    let drive = dir.path().join("tools.erofs");
    write(&drive, &drive_bytes, &drive_manifest(&hex(&drive_bytes)));
    let kernel_bytes = b"a kernel image".to_vec();
    let kernel = dir.path().join("Image");
    write(
        &kernel,
        &kernel_bytes,
        &kernel_manifest(&hex(&kernel_bytes), "none"),
    );
    let request = PublishTools {
        origin: origin(&dir.path().join("origin")),
        images: vec![drive],
        kernels: vec![KernelInput {
            backend: tools_kernel::Backend::Firecracker,
            arch: Arch::Aarch64,
            path: kernel,
        }],
    };
    let stage = publish_tools(&request).await.unwrap();
    assert_eq!(stage.images.len(), 1);
    assert_eq!(stage.images[0].size_bytes, 2 << 20);
    let kernels = stage.kernels.unwrap();
    assert_eq!(kernels[0].digest, format!("sha256:{}", hex(&kernel_bytes)));
    assert_eq!(kernels[0].switcher_revision, None);
    assert_eq!(kernels[0].virt, Virt::Hardware);
    let stored: Vec<_> = walk(&dir.path().join("origin"));
    assert_eq!(stored.len(), 2, "{stored:?}");
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            out.extend(walk(&path));
        } else {
            out.push(path);
        }
    }
    out
}

#[tokio::test]
async fn a_file_that_is_not_its_attestation_s_is_refused_before_any_upload() {
    let dir = tempfile::tempdir().unwrap();
    let drive = dir.path().join("tools.erofs");
    write(&drive, &vec![1u8; 2 << 20], &drive_manifest(ZERO));
    let request = PublishTools {
        origin: origin(&dir.path().join("origin")),
        images: vec![drive],
        kernels: Vec::new(),
    };
    assert!(publish_tools(&request).await.is_err());
    assert!(!dir.path().join("origin").exists() || walk(&dir.path().join("origin")).is_empty());

    let odd = dir.path().join("odd.erofs");
    let bytes = vec![2u8; 4096];
    write(&odd, &bytes, &drive_manifest(&hex(&bytes)));
    let request = PublishTools {
        origin: origin(&dir.path().join("origin")),
        images: vec![odd],
        kernels: Vec::new(),
    };
    assert!(publish_tools(&request).await.is_err());
}
