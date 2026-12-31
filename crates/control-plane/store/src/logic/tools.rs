//! The tools pin of a template version: the image of a release that every start of the version
//! boots, and where the backend boots a kernel, the release's kernel for each kind of node. A pin
//! follows from the version's root and start alone, and is never changed.

use agentrun_internal_api::models::{
    NodeBackend, TemplateRuntime, TemplateRuntimeBoot, TemplateTools, ToolsImage, ToolsKernel,
    ToolsRelease, ToolsReleaseState, template_platform, tools_image, tools_kernel,
};

use super::from_json;
use super::toolkits::text_of;
use crate::backend::{Cond, Lock, Select, Tx, Value};
use crate::error::{Refusal, Result, refuse, tell};
use crate::schema::Table;

/// What a guest and its start ask of a release.
struct Wanted {
    system: tools_image::System,
    /// None where the root names no runtime.
    architecture: Option<tools_image::Architecture>,
    flavor: tools_image::Flavor,
    /// The backend whose kernel the guest boots; none for a guest that boots no kernel of the
    /// node.
    kernel: Option<tools_kernel::Backend>,
    sentry: bool,
}

/// What a version is pinned for.
#[derive(Clone, Copy, Debug)]
pub struct Pinned<'a> {
    /// The release the registration names.
    pub release: Option<&'a str>,
    pub backend: NodeBackend,
    /// The root's runtime; none is a Linux guest of an architecture not stated.
    pub runtime: Option<&'a TemplateRuntime>,
    /// Whether the start runs the SDK daemon.
    pub envd: bool,
    /// Whether the start runs under the guest sentry.
    pub sentry: bool,
    /// For a version made of a running guest, the digest of the drive that guest booted: its
    /// memory holds that drive's root.
    pub drive: Option<&'a str>,
}

impl Pinned<'_> {
    fn wanted(&self) -> Result<Wanted> {
        use template_platform::{Architecture, Os};

        let os = self.runtime.map_or(Os::Linux, |r| r.platform.os);
        // An Android guest runs the Linux agent, from the same drive.
        let system = match os {
            Os::Linux | Os::Android => tools_image::System::Linux,
            Os::Windows => tools_image::System::Windows,
            Os::Macos => tools_image::System::Macos,
        };
        let architecture = self.runtime.map(|r| match r.platform.architecture {
            Architecture::X8664 => tools_image::Architecture::X8664,
            Architecture::Aarch64 => tools_image::Architecture::Aarch64,
        });
        let flavor = match (os, self.envd) {
            (Os::Linux | Os::Android, true) => tools_image::Flavor::Envd,
            (Os::Linux | Os::Android, false) => tools_image::Flavor::Plain,
            _ => tools_image::Flavor::Agent,
        };
        let boots_kernel = self
            .runtime
            .is_none_or(|r| matches!(r.boot, TemplateRuntimeBoot::TemplateKernelBoot(_)));
        if !boots_kernel && self.backend == NodeBackend::Firecracker {
            return refuse(
                Refusal::InvalidRequest,
                "firecracker boots a kernel, and the root boots firmware",
            );
        }
        let kernel = match self.backend {
            NodeBackend::Firecracker => Some(tools_kernel::Backend::Firecracker),
            NodeBackend::CloudHv => Some(tools_kernel::Backend::CloudHv),
            NodeBackend::Simulated => None,
        }
        // A release's kernels are Linux guests'. Android boots its node's own, which has what
        // Android asks of a kernel.
        .filter(|_| boots_kernel && os == Os::Linux);
        Ok(Wanted {
            system,
            architecture,
            flavor,
            kernel,
            sentry: self.sentry,
        })
    }
}

/// The version's pin: the release the registration names, else the one last activated; for a
/// version made of a running guest, a release that holds the drive the guest booted. A pin that
/// some start of the version would be refused for is refused here.
pub fn pin(tx: &mut dyn Tx, of: &Pinned<'_>) -> Result<TemplateTools> {
    let wanted = of.wanted()?;
    let release = release(tx, of)?;
    let Some(image) = image(&release, &wanted, of.drive)? else {
        return refuse(
            Refusal::LifecycleConflict,
            format!(
                "tools release {} has no {}",
                release.name,
                described(&wanted)
            ),
        );
    };
    if wanted.sentry && image.sentry_revision.is_none() {
        return refuse(
            Refusal::LifecycleConflict,
            format!(
                "the {} of tools release {} holds no guest sentry",
                described(&wanted),
                release.name
            ),
        );
    }
    let kernels = match wanted.kernel {
        Some(backend) => Some(kernels(&release, &image, backend, wanted.sentry)?),
        None => None,
    };
    Ok(TemplateTools {
        release: release.name,
        image,
        kernels,
    })
}

fn described(wanted: &Wanted) -> String {
    let architecture = match wanted.architecture {
        Some(tools_image::Architecture::X8664) => " x86_64",
        Some(tools_image::Architecture::Aarch64) => " aarch64",
        None => "",
    };
    let system = match wanted.system {
        tools_image::System::Linux => "linux",
        tools_image::System::Windows => "windows",
        tools_image::System::Macos => "macos",
    };
    let flavor = match wanted.flavor {
        tools_image::Flavor::Plain => "plain",
        tools_image::Flavor::Envd => "envd",
        tools_image::Flavor::Agent => "agent",
    };
    format!("{system}{architecture} {flavor} image")
}

fn release(tx: &mut dyn Tx, of: &Pinned<'_>) -> Result<ToolsRelease> {
    if let Some(name) = of.release {
        let Some(row) = tx.get(Table::ToolsReleases, &[Value::text(name)], Lock::Share)? else {
            return refuse(Refusal::NotFound, format!("no tools release {name}"));
        };
        let release: ToolsRelease = from_json("tools release", row.text("body")?)?;
        if release.state == ToolsReleaseState::Retired {
            return tell(
                Refusal::LifecycleConflict,
                format!("tools release {name} is retired"),
            );
        }
        if let Some(drive) = of.drive
            && !release.images.iter().any(|i| i.digest == drive)
        {
            return tell(
                Refusal::LifecycleConflict,
                format!("the source guest booted {drive}, which is no image of {name}"),
            );
        }
        return Ok(release);
    }
    let active = Select::from(Table::ToolsReleases)
        .when(Cond::Eq("state", Value::text("active")))
        .desc("active_since")
        .lock(Lock::Share);
    let active = match of.drive {
        Some(_) => active,
        None => active.limit(1),
    };
    for row in tx.select(&active)? {
        let release: ToolsRelease = from_json("tools release", row.text("body")?)?;
        if of
            .drive
            .is_none_or(|drive| release.images.iter().any(|i| i.digest == drive))
        {
            return Ok(release);
        }
    }
    match of.drive {
        Some(drive) => tell(
            Refusal::LifecycleConflict,
            format!(
                "the source guest booted {drive}, which is no image of an active tools release"
            ),
        ),
        None => tell(
            Refusal::LifecycleConflict,
            "no tools release is active: stage one and activate it",
        ),
    }
}

/// The release's image for `wanted`, the one whose digest is `drive` where the version's memory
/// holds that drive. A root that names no architecture takes the only one the release has.
fn image(
    release: &ToolsRelease,
    wanted: &Wanted,
    drive: Option<&str>,
) -> Result<Option<ToolsImage>> {
    let mut found = release.images.iter().filter(|i| {
        i.system == wanted.system
            && i.flavor == wanted.flavor
            && wanted.architecture.is_none_or(|a| a == i.architecture)
            && drive.is_none_or(|drive| drive == i.digest)
    });
    let first = found.next();
    if found.next().is_some() {
        return refuse(
            Refusal::LifecycleConflict,
            format!(
                "tools release {} serves more than one architecture: register the root with its \
                 runtime",
                release.name
            ),
        );
    }
    Ok(first.cloned())
}

/// The release's kernels that a start of the version boots, in the order of their kinds: those of
/// the backend and the image's architecture, and under a guest sentry only those whose switcher is
/// the sentry's.
fn kernels(
    release: &ToolsRelease,
    image: &ToolsImage,
    backend: tools_kernel::Backend,
    sentry: bool,
) -> Result<Vec<ToolsKernel>> {
    let architecture = match image.architecture {
        tools_image::Architecture::X8664 => tools_kernel::Architecture::X8664,
        tools_image::Architecture::Aarch64 => tools_kernel::Architecture::Aarch64,
    };
    let of = |k: &&ToolsKernel| {
        k.backend == backend
            && k.architecture == architecture
            && (!sentry || k.switcher_revision == image.sentry_revision)
    };
    let mut found: Vec<_> = (release.kernels.iter().flatten().filter(of).cloned()).collect();
    found.sort_by_key(|kernel| kernel.virt);
    if found.is_empty() {
        return refuse(
            Refusal::LifecycleConflict,
            format!(
                "tools release {} has no kernel for the backend {} on {}{}",
                release.name,
                text_of(&backend),
                text_of(&architecture),
                if sentry {
                    " with its sentry's switcher"
                } else {
                    ""
                },
            ),
        );
    }
    Ok(found)
}
