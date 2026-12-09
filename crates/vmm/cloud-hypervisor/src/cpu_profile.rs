//! Cloud Hypervisor CPU profiles: what the host's KVM offers a guest ([`HostCpu`]), each
//! qualified CPU template rendered against it, and the profile files a create or a restore names.
//!
//! The VMM builds a guest's CPUID from its KVM's supported CPUID and clears every register no
//! adjustment of the profile names, so a profile names every register of the host's supported
//! CPUID: the ones the template constrains take its bits where it states them and the host's
//! elsewhere, every other is kept whole. A profile therefore embeds this host's KVM answers and
//! belongs to this node alone: a restore names the file of the node it runs on.
//!
//! The files are `<dir>/<hex of the digest>.json` ([`profile_file`]), in a directory every VMM
//! account reads ([`PROFILE_DIR_MODE`]), each written by a rename and read-only
//! ([`PROFILE_FILE_MODE`]); a file of a template no longer qualified is removed.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use agentrun_identity::ObjectDigest;
use agentrun_vmm_driver::cpu_template::{
    CpuTemplate, CpuTemplateCatalog, CpuTemplateSet, CpuidKey, Register, cpuid_inverted,
    msr_inverted,
};
use serde_json::{Value, json};

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod kvm;

/// The profile directory's name in the node's run directory.
pub const PROFILE_DIR: &str = "cpu-profiles";
/// The profile directory's mode: every VMM account reads it.
pub const PROFILE_DIR_MODE: u32 = 0o755;
/// A profile file's mode: read-only, for every VMM account.
pub const PROFILE_FILE_MODE: u32 = 0o444;

/// The registers of a CPUID entry, in order.
const REGISTERS: [Register; 4] = [Register::Eax, Register::Ebx, Register::Ecx, Register::Edx];

/// One entry of the CPUID the host's KVM supports: a leaf (`function`), its subleaf (`index`)
/// and its four registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuidEntry {
    pub function: u32,
    pub index: u32,
    pub eax: u32,
    pub ebx: u32,
    pub ecx: u32,
    pub edx: u32,
}

impl CpuidEntry {
    /// The value of `register`.
    pub fn register(&self, register: Register) -> u32 {
        match register {
            Register::Eax => self.eax,
            Register::Ebx => self.ebx,
            Register::Ecx => self.ecx,
            Register::Edx => self.edx,
        }
    }
}

/// What the host's KVM offers a guest: the three answers the VMM builds a guest's CPU from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostCpu {
    /// The supported CPUID (`KVM_GET_SUPPORTED_CPUID`).
    pub cpuid: Vec<CpuidEntry>,
    /// The MSRs KVM saves and restores for a vCPU (`KVM_GET_MSR_INDEX_LIST`).
    pub msr_index: Vec<u32>,
    /// The feature MSRs and their values (`KVM_GET_MSR_FEATURE_INDEX_LIST`, `KVM_GET_MSRS`).
    pub feature_msrs: Vec<(u32, u64)>,
}

impl HostCpu {
    /// Asks `/dev/kvm` what this host offers. Only on x86_64 Linux: elsewhere the read is
    /// refused as unsupported.
    pub fn read() -> io::Result<Self> {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        {
            kvm::read()
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        {
            Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "a CPU profile needs KVM on x86_64",
            ))
        }
    }

    /// The host as a template is judged against it: every register of its supported CPUID and
    /// every feature MSR, wholly specified.
    pub fn template(&self) -> CpuTemplate {
        let mut template = CpuTemplate::new();
        for entry in &self.cpuid {
            for register in REGISTERS {
                template = template.with_cpuid_value(
                    CpuidKey::new(entry.function, entry.index, register),
                    entry.register(register),
                );
            }
        }
        for &(address, value) in &self.feature_msrs {
            template = template.with_msr_value(address, value);
        }
        template
    }

    /// The Cloud Hypervisor profile of `template` on this host: the template's registers as it
    /// specifies them and the host's elsewhere, every register of the supported CPUID named, and
    /// every MSR this host saves required.
    pub fn render(&self, template: &CpuTemplate) -> Value {
        let mut adjustments: Vec<Value> = template
            .cpuid()
            .iter()
            .filter(|(_, bits)| !bits.is_unspecified())
            .map(|(key, bits)| {
                // An inverted bit the template states as 1 and the host lacks reads as the
                // host's: the VMM refuses a bit its host lacks.
                let absent = cpuid_inverted(*key) & !u64::from(self.register_of(*key));
                json!([
                    parameters(*key),
                    adjustment(bits.value(), bits.mask(), u64::from(u32::MAX), absent)
                ])
            })
            .collect();
        for entry in &self.cpuid {
            for register in REGISTERS {
                let key = CpuidKey::new(entry.function, entry.index, register);
                if template
                    .cpuid()
                    .get(&key)
                    .is_none_or(|bits| bits.is_unspecified())
                {
                    adjustments.push(json!([
                        parameters(key),
                        { "replacements": "0x0", "mask": hex(u64::from(u32::MAX)) },
                    ]));
                }
            }
        }
        let msr_adjustments: Vec<Value> = template
            .msrs()
            .iter()
            .filter(|(_, bits)| !bits.is_unspecified())
            .map(|(address, bits)| {
                let absent = msr_inverted(*address) & !self.feature_msr(*address);
                json!([
                    hex(u64::from(*address)),
                    adjustment(bits.value(), bits.mask(), u64::MAX, absent)
                ])
            })
            .collect();
        let required: BTreeSet<u32> = self
            .msr_index
            .iter()
            .copied()
            .chain(self.feature_msrs.iter().map(|(address, _)| *address))
            .collect();
        json!({
            "cpuid": { "adjustments": adjustments },
            "msr": {
                "adjustments": msr_adjustments,
                "required_msrs": required
                    .into_iter()
                    .map(|address| hex(u64::from(address)))
                    .collect::<Vec<_>>(),
            },
        })
    }

    fn register_of(&self, key: CpuidKey) -> u32 {
        self.cpuid
            .iter()
            .find(|entry| entry.function == key.leaf && entry.index == key.subleaf)
            .map_or(0, |entry| entry.register(key.register))
    }

    fn feature_msr(&self, address: u32) -> u64 {
        self.feature_msrs
            .iter()
            .find(|(candidate, _)| *candidate == address)
            .map_or(0, |(_, value)| *value)
    }
}

fn hex(value: u64) -> String {
    format!("{value:#x}")
}

fn parameters(key: CpuidKey) -> Value {
    json!({
        "leaf": hex(u64::from(key.leaf)),
        "sub_leaf": {
            "start": hex(u64::from(key.subleaf)),
            "end": hex(u64::from(key.subleaf)),
        },
        "register": key.register.as_str().to_ascii_uppercase(),
    })
}

/// The VMM computes `(host & mask) | replacements`: a bit the template leaves unspecified is the
/// host's, any other the template's; `absent` bits read as 0.
fn adjustment(value: u64, specified: u64, width: u64, absent: u64) -> Value {
    json!({
        "replacements": hex(value & !absent & width),
        "mask": hex(!specified & width),
    })
}

/// The profile file of the template `digest` in `dir`: `<hex of the digest>.json`.
pub fn profile_file(dir: &Path, digest: &ObjectDigest) -> PathBuf {
    let text = digest.to_string();
    let name = text.strip_prefix("sha256:").unwrap_or(&text);
    dir.join(format!("{name}.json"))
}

/// Makes the profile directory every VMM account reads, whatever the node's umask: it exists
/// before any VMM is spawned, as a ruleset names only what exists at its spawn.
pub fn prepare_directory(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(PROFILE_DIR_MODE))
}

/// Writes the profile file of every template `set` qualified of `catalog`, each rendered on
/// `host`, and removes every other file of the directory: a file of a template the node no
/// longer qualifies names a CPU no guest of this start runs on. Answers each file written.
pub fn write_profiles(
    dir: &Path,
    host: &HostCpu,
    catalog: &CpuTemplateCatalog,
    set: &CpuTemplateSet,
) -> io::Result<Vec<PathBuf>> {
    prepare_directory(dir)?;
    let mut written = Vec::with_capacity(set.qualified.len());
    for digest in &set.qualified {
        let Some(template) = catalog.template(digest) else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("the qualified template {digest} is not in the catalog"),
            ));
        };
        let path = profile_file(dir, digest);
        write_file(&path, &host.render(template))?;
        written.push(path);
    }
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if !written.contains(&path) {
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
    }
    Ok(written)
}

/// Writes a profile a VMM of any account reads: staged beside its name and renamed into place,
/// so a VMM never reads a part of one.
fn write_file(path: &Path, profile: &Value) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(profile).map_err(io::Error::other)?;
    let mut staged = path.as_os_str().to_owned();
    staged.push(".staged");
    let staged = PathBuf::from(staged);
    let _ = fs::remove_file(&staged);
    fs::write(&staged, bytes)?;
    fs::set_permissions(&staged, fs::Permissions::from_mode(PROFILE_FILE_MODE))?;
    fs::rename(&staged, path)
}

#[cfg(test)]
#[path = "cpu_profile.test.rs"]
mod tests;
