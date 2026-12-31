//! `agentrun-remote-image publish-tools`: a tools release's images and guest kernels, each hashed
//! against its attestation (`<file>.manifest` beside it), uploaded to a durable origin under its
//! content name, and the body of the release's stage (`PUT /internal/v1/tools-releases/{name}`)
//! that names them.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_artifact_format::ObjectName;
use agentrun_guest_wire::{ToolsAttestation, ToolsFormat};
use agentrun_identity::ObjectDigest;
use agentrun_internal_api::models::{
    ToolsImage, ToolsKernel, ToolsReleaseStage, Virt, tools_image, tools_kernel,
};
use agentrun_origin::{
    ClientSettings, NoPermits, Origin, OriginClient, OriginConfig, PhysicalCopy, Upload,
};
use sha2::{Digest as _, Sha256};
use snafu::ResultExt;

use crate::error::{IoSnafu, OriginSnafu, Result, invalid};

/// An image's or a kernel's architecture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    X86_64,
    Aarch64,
}

impl Arch {
    /// Parses `x86_64` or `aarch64`.
    pub fn parse(text: &str) -> Result<Arch> {
        match text {
            "x86_64" => Ok(Arch::X86_64),
            "aarch64" => Ok(Arch::Aarch64),
            _ => invalid(
                "an architecture",
                format!("`{text}` is neither x86_64 nor aarch64"),
            ),
        }
    }
}

/// A guest kernel of the release: the backend and architecture it serves, and its file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KernelInput {
    pub backend: tools_kernel::Backend,
    pub arch: Arch,
    pub path: PathBuf,
}

impl KernelInput {
    /// Parses `<firecracker|cloud-hv>:<arch>:<file>`.
    pub fn parse(text: &str) -> Result<KernelInput> {
        let mut parts = text.splitn(3, ':');
        let (Some(backend), Some(arch), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            return invalid(
                "--kernel",
                format!("`{text}` is not <backend>:<arch>:<file>"),
            );
        };
        let backend = match backend {
            "firecracker" => tools_kernel::Backend::Firecracker,
            "cloud-hv" => tools_kernel::Backend::CloudHv,
            _ => {
                return invalid(
                    "--kernel",
                    format!("`{backend}` is neither firecracker nor cloud-hv"),
                );
            }
        };
        Ok(KernelInput {
            backend,
            arch: Arch::parse(arch)?,
            path: PathBuf::from(path),
        })
    }
}

/// A guest kernel's attestation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KernelAttestation {
    pub kernel_sha256: String,
    pub kernel_release: String,
    pub recipe_sha256: String,
    pub config_sha256: String,
    /// The switcher's interface revision, or none.
    pub switcher_revision: Option<u32>,
    /// The kind of node the kernel boots on.
    pub virt: Virt,
}

fn is_digest(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

impl KernelAttestation {
    /// Reads `schema_version=1`, `kernel_sha256`, `kernel_release`, `recipe_sha256`,
    /// `config_sha256`, `switcher_revision` (a number or `none`) and `virt` (`hardware` or
    /// `pvm`), each once; another key is refused.
    pub fn parse(text: &str) -> Result<KernelAttestation> {
        let mut fields = std::collections::BTreeMap::new();
        for line in text.lines().filter(|line| !line.is_empty()) {
            let Some((key, value)) = line.split_once('=') else {
                return invalid("a kernel attestation", format!("`{line}` is not key=value"));
            };
            if fields.insert(key, value).is_some() {
                return invalid("a kernel attestation", format!("`{key}` is named twice"));
            }
        }
        let mut take = |key: &str| -> Result<String> {
            match fields.remove(key) {
                Some(value) if !value.is_empty() => Ok(value.to_string()),
                _ => invalid("a kernel attestation", format!("no `{key}`")),
            }
        };
        if take("schema_version")? != "1" {
            return invalid(
                "a kernel attestation",
                "schema_version is not 1".to_string(),
            );
        }
        let attestation = KernelAttestation {
            kernel_sha256: take("kernel_sha256")?,
            kernel_release: take("kernel_release")?,
            recipe_sha256: take("recipe_sha256")?,
            config_sha256: take("config_sha256")?,
            switcher_revision: match take("switcher_revision")?.as_str() {
                "none" => None,
                number => Some(
                    number
                        .parse::<u32>()
                        .ok()
                        .filter(|_| {
                            !number.starts_with('0') && number.bytes().all(|b| b.is_ascii_digit())
                        })
                        .map_or_else(
                            || {
                                invalid(
                                    "a kernel attestation",
                                    format!("switcher_revision `{number}`"),
                                )
                            },
                            Ok,
                        )?,
                ),
            },
            virt: match take("virt")?.as_str() {
                "hardware" => Virt::Hardware,
                "pvm" => Virt::Pvm,
                other => {
                    return invalid("a kernel attestation", format!("virt `{other}`"));
                }
            },
        };
        if let Some(key) = fields.keys().next() {
            return invalid("a kernel attestation", format!("an unknown key `{key}`"));
        }
        for (key, digest) in [
            ("kernel_sha256", &attestation.kernel_sha256),
            ("recipe_sha256", &attestation.recipe_sha256),
            ("config_sha256", &attestation.config_sha256),
        ] {
            if !is_digest(digest) {
                return invalid(
                    "a kernel attestation",
                    format!("`{key}` is not 64 lowercase hex digits"),
                );
            }
        }
        Ok(attestation)
    }
}

/// The release's entry of a tools image, from its attestation, its size and (for a Linux drive)
/// the architecture its manifest records; a Windows or macOS agent disk is x86_64.
pub fn image_entry(attestation: &ToolsAttestation, size: u64) -> Result<ToolsImage> {
    let (system, flavor, format, arch, tools_version, envd, sentry_revision) = match attestation {
        ToolsAttestation::Drive(drive) => {
            let Some(arch) = drive.recorded.get("arch") else {
                return invalid("a tools drive's attestation", "no `arch`".to_string());
            };
            let sentry_revision = match &drive.sentry {
                None => None,
                Some(sentry) => Some(sentry.revision.parse::<u32>().map_or_else(
                    |_| {
                        invalid(
                            "a tools drive's attestation",
                            format!("sentry_revision `{}`", sentry.revision),
                        )
                    },
                    Ok,
                )?),
            };
            (
                tools_image::System::Linux,
                if drive.envd.is_some() {
                    tools_image::Flavor::Envd
                } else {
                    tools_image::Flavor::Plain
                },
                tools_image::Format::ToolsErofs,
                Arch::parse(arch)?,
                Some(drive.tools_version.to_string()),
                drive.envd.as_ref(),
                sentry_revision,
            )
        }
        ToolsAttestation::AgentDisk(disk) => {
            let system = match disk.guest_os.as_str() {
                "windows" => tools_image::System::Windows,
                "macos" => tools_image::System::Macos,
                other => {
                    return invalid("an agent disk's attestation", format!("guest_os `{other}`"));
                }
            };
            (
                system,
                tools_image::Flavor::Agent,
                tools_image::Format::AgentDiskFat32,
                Arch::X86_64,
                None,
                None,
                None,
            )
        }
    };
    let mut image = ToolsImage::new(
        system,
        match arch {
            Arch::X86_64 => tools_image::Architecture::X8664,
            Arch::Aarch64 => tools_image::Architecture::Aarch64,
        },
        flavor,
        format!("sha256:{}", attestation.image_sha256()),
        size,
        format,
        attestation.agent_wire_version().to_string(),
    );
    image.tools_version = tools_version;
    image.envd_version = envd.map(|envd| envd.version.clone());
    image.envd_commit = envd.map(|envd| envd.commit.clone());
    image.sentry_revision = sentry_revision;
    Ok(image)
}

/// The release's entry of a guest kernel.
pub fn kernel_entry(
    input: &KernelInput,
    attestation: &KernelAttestation,
    size: u64,
) -> ToolsKernel {
    let mut kernel = ToolsKernel::new(
        match input.arch {
            Arch::X86_64 => tools_kernel::Architecture::X8664,
            Arch::Aarch64 => tools_kernel::Architecture::Aarch64,
        },
        input.backend,
        attestation.virt,
        format!("sha256:{}", attestation.kernel_sha256),
        size,
        attestation.kernel_release.clone(),
    );
    kernel.switcher_revision = attestation.switcher_revision;
    kernel
}

/// What `publish-tools` needs.
#[derive(Clone, Debug)]
pub struct PublishTools {
    pub origin: OriginConfig,
    /// Tools images (drives and agent disks), each with `<file>.manifest` beside it.
    pub images: Vec<PathBuf>,
    pub kernels: Vec<KernelInput>,
}

fn manifest_of(path: &Path) -> Result<String> {
    let mut manifest = path.as_os_str().to_owned();
    manifest.push(".manifest");
    let manifest = PathBuf::from(manifest);
    fs::read_to_string(&manifest).context(IoSnafu {
        action: "read the attestation",
        path: &manifest,
    })
}

/// The SHA-256 of a file, as lowercase hex, and its size.
fn hash_file(path: &Path) -> Result<(String, u64)> {
    let bytes = fs::read(path).context(IoSnafu {
        action: "read the file",
        path,
    })?;
    let digest = Sha256::digest(&bytes);
    Ok((
        digest.iter().map(|b| format!("{b:02x}")).collect(),
        bytes.len() as u64,
    ))
}

/// Checks every file against its attestation before anything is uploaded, then uploads each
/// under its content name and answers the stage's body.
pub async fn publish_tools(request: &PublishTools) -> Result<ToolsReleaseStage> {
    if request.images.is_empty() {
        return invalid("publish-tools", "no image".to_string());
    }
    let mut uploads: Vec<(PathBuf, String, u64)> = Vec::new();
    let mut images = Vec::new();
    for path in &request.images {
        let attestation = match ToolsAttestation::parse(&manifest_of(path)?) {
            Ok(attestation) => attestation,
            Err(error) => {
                return invalid(
                    "a tools image's attestation",
                    format!("{}: {error}", path.display()),
                );
            }
        };
        let (digest, size) = hash_file(path)?;
        if let Err(error) = attestation.check_image_digest(&digest) {
            return invalid("a tools image", format!("{}: {error}", path.display()));
        }
        if attestation.format() == ToolsFormat::ToolsErofs && size % (2 << 20) != 0 {
            return invalid(
                "a tools drive",
                format!("{} is not whole 2 MiB", path.display()),
            );
        }
        images.push(image_entry(&attestation, size)?);
        uploads.push((path.clone(), digest, size));
    }
    let mut kernels = Vec::new();
    for input in &request.kernels {
        let attestation = KernelAttestation::parse(&manifest_of(&input.path)?)?;
        let (digest, size) = hash_file(&input.path)?;
        if digest != attestation.kernel_sha256 {
            return invalid(
                "a guest kernel",
                format!("{} hashes to {digest}", input.path.display()),
            );
        }
        kernels.push(kernel_entry(input, &attestation, size));
        uploads.push((input.path.clone(), digest, size));
    }

    let client = OriginClient::new(ClientSettings::default()).context(OriginSnafu)?;
    let origin = Origin::open(&request.origin, &client).context(OriginSnafu)?;
    origin.warmed().await.context(OriginSnafu)?;
    // Each file once, under a new copy the stage names, so a node fetches it there by digest.
    let mut sent: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();
    for (path, digest, size) in uploads {
        if sent.contains_key(&digest) {
            continue;
        }
        let Ok(object) = ObjectDigest::parse(&format!("sha256:{digest}")) else {
            return invalid("a digest", digest);
        };
        let file = fs::File::open(&path).context(IoSnafu {
            action: "open the file",
            path: &path,
        })?;
        let copy = PhysicalCopy::mint(ObjectName::Content(object));
        Upload {
            origin: &origin,
            copy,
            size,
            resume: None,
            minted: true,
        }
        .send(Arc::new(file), Arc::new(NoPermits))
        .await
        .context(OriginSnafu)?;
        sent.insert(digest, copy.copy.to_string());
    }
    let copy_of = |digest: &str| {
        sent.get(digest.strip_prefix("sha256:").unwrap_or(digest))
            .cloned()
    };
    for image in &mut images {
        image.copy = copy_of(&image.digest);
    }
    for kernel in &mut kernels {
        kernel.copy = copy_of(&kernel.digest);
    }
    let mut stage = ToolsReleaseStage::new(images);
    stage.origin_id = Some(origin.id().to_owned());
    if !kernels.is_empty() {
        stage.kernels = Some(kernels);
    }
    Ok(stage)
}

#[cfg(test)]
#[path = "tools.test.rs"]
mod tests;
