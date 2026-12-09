//! CPU templates: their content, containment, digest and qualification.
//!
//! A template is a set of KVM capabilities, a map from (CPUID leaf, subleaf, register) to bits,
//! and a map from MSR address to bits. Bits are a width (32 for CPUID, 64 for an MSR), a mask of
//! specified bits and a value; their text is an optional `0b`, then one character a bit, most
//! significant first: `0`, `1`, or `x` for unspecified. An `x` is never read as 0.
//!
//! A register outside the field policy is never comparable, so a template that constrains one is
//! presentable nowhere: it fails closed. A host presents a template where every register the
//! template constrains is in the policy, the host has it, and its kind's rule holds, and every
//! KVM capability the template names is the host's. Template A is contained in B where B
//! presents A.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use agentrun_identity::ObjectDigest;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::{CpuTemplateSnafu, DriverError, Result};

/// A CPUID register.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Register {
    Eax,
    Ebx,
    Ecx,
    Edx,
}

impl Register {
    /// The register's name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Register::Eax => "eax",
            Register::Ebx => "ebx",
            Register::Ecx => "ecx",
            Register::Edx => "edx",
        }
    }

    fn parse(text: &str) -> Result<Self> {
        match text {
            "eax" => Ok(Register::Eax),
            "ebx" => Ok(Register::Ebx),
            "ecx" => Ok(Register::Ecx),
            "edx" => Ok(Register::Edx),
            _ => refuse(format!("unknown CPUID register `{text}`")),
        }
    }
}

/// A CPUID register of one leaf and subleaf; ordered by leaf, subleaf, then register.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CpuidKey {
    pub leaf: u32,
    pub subleaf: u32,
    pub register: Register,
}

impl CpuidKey {
    /// A key of these parts.
    pub const fn new(leaf: u32, subleaf: u32, register: Register) -> Self {
        CpuidKey {
            leaf,
            subleaf,
            register,
        }
    }
}

impl fmt::Display for CpuidKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "cpuid({:#x},{},{})",
            self.leaf,
            self.subleaf,
            self.register.as_str()
        )
    }
}

/// Bits of a register: a width, the specified bits and their value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Bits {
    width: u32,
    mask: u64,
    value: u64,
}

impl Bits {
    /// Parses the text of `width` bits: an optional `0b`, then exactly `width` characters of
    /// `0`, `1` or `x`, most significant first.
    pub fn parse(text: &str, width: u32) -> Result<Self> {
        let digits = text.strip_prefix("0b").unwrap_or(text);
        if digits.len() != width as usize {
            return refuse(format!("bits `{text}` are not {width} wide"));
        }
        let mut mask = 0u64;
        let mut value = 0u64;
        for c in digits.bytes() {
            mask <<= 1;
            value <<= 1;
            match c {
                b'0' => mask |= 1,
                b'1' => {
                    mask |= 1;
                    value |= 1;
                }
                b'x' => {}
                _ => return refuse(format!("bits `{text}` hold a character other than 0, 1, x")),
            }
        }
        Ok(Bits { width, mask, value })
    }

    /// Fully specified bits of a value.
    pub fn exact(width: u32, value: u64) -> Self {
        let mask = full_mask(width);
        Bits {
            width,
            mask,
            value: value & mask,
        }
    }

    /// The width.
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// The specified bits.
    pub const fn mask(&self) -> u64 {
        self.mask
    }

    /// The value of the specified bits.
    pub const fn value(&self) -> u64 {
        self.value & self.mask
    }

    /// Whether no bit is specified.
    pub const fn is_unspecified(&self) -> bool {
        self.mask == 0
    }

    /// Whether every bit is specified.
    pub fn is_full(&self) -> bool {
        self.mask == full_mask(self.width)
    }

    /// The bits specified as 1.
    pub const fn ones(&self) -> u64 {
        self.mask & self.value
    }

    /// The text: one character a bit, most significant first, with no prefix.
    pub fn text(&self) -> String {
        (0..self.width)
            .rev()
            .map(|bit| {
                let b = 1u64 << bit;
                match (self.mask & b != 0, self.value & b != 0) {
                    (false, _) => 'x',
                    (true, false) => '0',
                    (true, true) => '1',
                }
            })
            .collect()
    }

    fn force_ones(&mut self, bits: u64) {
        self.mask |= bits;
        self.value |= bits;
    }
}

fn full_mask(width: u32) -> u64 {
    if width >= 64 {
        u64::MAX
    } else {
        (1u64 << width) - 1
    }
}

/// How a register is compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    /// The template's value is at most the host's.
    Numeric,
    /// The values are equal.
    Identity,
    /// Every bit the template requires the host specifies as 1.
    Bitmask,
}

/// The field policy of a CPUID register; none outside the policy.
pub fn cpuid_kind(key: CpuidKey) -> Option<FieldKind> {
    use Register::{Eax, Ebx, Ecx, Edx};
    match (key.leaf, key.subleaf, key.register) {
        (0x0, 0, Eax) | (0x8000_0000, 0, Eax) => Some(FieldKind::Numeric),
        (0x0, 0, Ebx | Ecx | Edx) | (0x1, 0, Eax) | (0x4000_0000, 0, Ebx | Ecx | Edx) => {
            Some(FieldKind::Identity)
        }
        (0x1, 0, Ecx | Edx)
        | (0x6, 0, Eax)
        | (0x7, 0, Ebx | Ecx | Edx)
        | (0x7, 1, Eax)
        | (0x8000_0001, 0, Ecx | Edx)
        | (0x8000_0007, 0, Edx)
        | (0x8000_0008, 0, Ebx) => Some(FieldKind::Bitmask),
        _ => None,
    }
}

/// `IA32_ARCH_CAPABILITIES`.
pub const MSR_ARCH_CAPABILITIES: u32 = 0x10a;

/// The field policy of an MSR; none outside the policy.
pub fn msr_kind(address: u32) -> Option<FieldKind> {
    (address == MSR_ARCH_CAPABILITIES).then_some(FieldKind::Bitmask)
}

/// The bits of a CPUID register whose 1 means less: forced to 1 as a template enters, and exempt
/// from the host check (`FDP_EXCPTN_ONLY` and FPU CS/DS deprecated).
pub fn cpuid_inverted(key: CpuidKey) -> u64 {
    if key == CpuidKey::new(0x7, 0, Register::Ebx) {
        (1 << 6) | (1 << 13)
    } else {
        0
    }
}

/// The inverted bits of an MSR (`RSBA`, `RRSBA`).
pub fn msr_inverted(address: u32) -> u64 {
    if address == MSR_ARCH_CAPABILITIES {
        (1 << 2) | (1 << 19)
    } else {
        0
    }
}

/// Why a host does not present a template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exclusion {
    /// The template constrains a register outside the field policy.
    OutsidePolicy { register: String },
    /// The host does not have the register (or does not specify it wholly).
    HostLacks { register: String },
    /// A numeric register above the host's.
    Above {
        register: String,
        template: u64,
        host: u64,
    },
    /// An identity register that differs.
    Differs { register: String },
    /// Required bits the host does not specify as 1.
    MissingBits { register: String, bits: u64 },
    /// A KVM capability the host does not have.
    Capability { name: String },
}

impl fmt::Display for Exclusion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Exclusion::OutsidePolicy { register } => {
                write!(f, "{register} is outside the field policy")
            }
            Exclusion::HostLacks { register } => write!(f, "the host lacks {register}"),
            Exclusion::Above {
                register,
                template,
                host,
            } => write!(f, "{register} {template:#x} is above the host's {host:#x}"),
            Exclusion::Differs { register } => write!(f, "{register} differs from the host's"),
            Exclusion::MissingBits { register, bits } => {
                write!(f, "the host lacks bits {bits:#x} of {register}")
            }
            Exclusion::Capability { name } => write!(f, "the host lacks KVM capability {name}"),
        }
    }
}

/// A CPU template's content.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CpuTemplate {
    kvm_capabilities: BTreeSet<String>,
    cpuid: BTreeMap<CpuidKey, Bits>,
    msrs: BTreeMap<u32, Bits>,
}

impl CpuTemplate {
    /// An empty template.
    pub fn new() -> Self {
        CpuTemplate::default()
    }

    /// Adds a KVM capability.
    pub fn with_capability(mut self, name: impl Into<String>) -> Self {
        self.kvm_capabilities.insert(name.into());
        self
    }

    /// Sets a CPUID register; its width must be 32.
    pub fn with_cpuid(mut self, key: CpuidKey, bits: Bits) -> Result<Self> {
        if bits.width != 32 {
            return refuse(format!("{key} is not 32 bits wide"));
        }
        self.cpuid.insert(key, bits);
        Ok(self)
    }

    /// Sets an MSR; its width must be 64.
    pub fn with_msr(mut self, address: u32, bits: Bits) -> Result<Self> {
        if bits.width != 64 {
            return refuse(format!("msr({address:#x}) is not 64 bits wide"));
        }
        self.msrs.insert(address, bits);
        Ok(self)
    }

    /// Sets a CPUID register to a value, every bit specified: a host's register.
    pub fn with_cpuid_value(mut self, key: CpuidKey, value: u32) -> Self {
        self.cpuid.insert(key, Bits::exact(32, u64::from(value)));
        self
    }

    /// Sets an MSR to a value, every bit specified: a host's MSR.
    pub fn with_msr_value(mut self, address: u32, value: u64) -> Self {
        self.msrs.insert(address, Bits::exact(64, value));
        self
    }

    /// The template's CPUID registers.
    pub fn cpuid(&self) -> &BTreeMap<CpuidKey, Bits> {
        &self.cpuid
    }

    /// The template's MSRs.
    pub fn msrs(&self) -> &BTreeMap<u32, Bits> {
        &self.msrs
    }

    /// Parses a template in the CPU template helper's format: `kvm_capabilities` (names),
    /// `cpuid_modifiers` (`leaf`, `subleaf`, `flags`, `modifiers` of `register` and `bitmap`)
    /// and `msr_modifiers` (`addr`, `bitmap`). Any other member refuses the catalog.
    pub fn parse_helper(bytes: &[u8]) -> Result<Self> {
        let value: Value = serde_json::from_slice(bytes)
            .or_else(|error| refuse(format!("a template that is not JSON: {error}")))?;
        let Value::Object(top) = value else {
            return refuse("a template that is not an object");
        };
        let mut template = CpuTemplate::new();
        for (name, member) in top {
            match name.as_str() {
                "kvm_capabilities" => {
                    for capability in array(&member, "kvm_capabilities")? {
                        let Some(name) = capability.as_str() else {
                            return refuse("a KVM capability that is not text");
                        };
                        template.kvm_capabilities.insert(name.to_string());
                    }
                }
                "cpuid_modifiers" => {
                    for entry in array(&member, "cpuid_modifiers")? {
                        template.parse_cpuid_entry(entry)?;
                    }
                }
                "msr_modifiers" => {
                    for entry in array(&member, "msr_modifiers")? {
                        let object = object_of(entry, "an MSR modifier", &["addr", "bitmap"])?;
                        let address = number(field(object, "addr")?, "an MSR address")?;
                        let bits = Bits::parse(text(field(object, "bitmap")?, "a bitmap")?, 64)?;
                        if template.msrs.insert(address, bits).is_some() {
                            return refuse(format!("msr({address:#x}) is named twice"));
                        }
                    }
                }
                other => return refuse(format!("an unknown template member `{other}`")),
            }
        }
        Ok(template)
    }

    fn parse_cpuid_entry(&mut self, entry: &Value) -> Result<()> {
        let object = object_of(
            entry,
            "a CPUID modifier",
            &["leaf", "subleaf", "flags", "modifiers"],
        )?;
        let leaf = number(field(object, "leaf")?, "a CPUID leaf")?;
        let subleaf = number(field(object, "subleaf")?, "a CPUID subleaf")?;
        for modifier in array(field(object, "modifiers")?, "modifiers")? {
            let modifier = object_of(modifier, "a register modifier", &["register", "bitmap"])?;
            let register = Register::parse(text(field(modifier, "register")?, "a register")?)?;
            let bits = Bits::parse(text(field(modifier, "bitmap")?, "a bitmap")?, 32)?;
            let key = CpuidKey::new(leaf, subleaf, register);
            if self.cpuid.insert(key, bits).is_some() {
                return refuse(format!("{key} is named twice"));
            }
        }
        Ok(())
    }

    /// Normalizes the template as it enters: a wholly unspecified register constrains nothing
    /// and is dropped, and the inverted bits of each register it names are forced to 1.
    pub fn normalize(&mut self) {
        self.cpuid.retain(|_, bits| !bits.is_unspecified());
        self.msrs.retain(|_, bits| !bits.is_unspecified());
        for (key, bits) in &mut self.cpuid {
            bits.force_ones(cpuid_inverted(*key));
        }
        for (address, bits) in &mut self.msrs {
            bits.force_ones(msr_inverted(*address));
        }
    }

    /// Checks the widths, and that a numeric or identity register is wholly specified or wholly
    /// unspecified.
    pub fn validate(&self) -> Result<()> {
        for (key, bits) in &self.cpuid {
            if bits.width != 32 {
                return refuse(format!("{key} is not 32 bits wide"));
            }
            if matches!(
                cpuid_kind(*key),
                Some(FieldKind::Numeric | FieldKind::Identity)
            ) && !bits.is_full()
                && !bits.is_unspecified()
            {
                return refuse(format!("{key} is partly specified"));
            }
        }
        for (address, bits) in &self.msrs {
            if bits.width != 64 {
                return refuse(format!("msr({address:#x}) is not 64 bits wide"));
            }
        }
        Ok(())
    }

    /// The digest: `sha256:` and the hex SHA-256 of the normalized template's canonical bytes.
    pub fn digest(&self) -> ObjectDigest {
        let mut hash = Sha256::new();
        hash.update(b"cpu-template\0");
        for capability in &self.kvm_capabilities {
            hash.update(b"kvm\0");
            hash.update(capability.as_bytes());
            hash.update(b"\0");
        }
        for (key, bits) in &self.cpuid {
            hash.update(b"cpuid\0");
            hash.update(key.leaf.to_be_bytes());
            hash.update(key.subleaf.to_be_bytes());
            hash.update(key.register.as_str().as_bytes());
            hash.update(b"\0");
            hash.update(bits.text().as_bytes());
            hash.update(b"\0");
        }
        for (address, bits) in &self.msrs {
            hash.update(b"msr\0");
            hash.update(address.to_be_bytes());
            hash.update(b"\0");
            hash.update(bits.text().as_bytes());
            hash.update(b"\0");
        }
        ObjectDigest::from_bytes(hash.finalize().into())
    }

    /// Why this host does not present `template`; empty where it does.
    pub fn exclusions(&self, template: &CpuTemplate) -> Vec<Exclusion> {
        let mut out = Vec::new();
        for (key, bits) in &template.cpuid {
            if bits.is_unspecified() {
                continue;
            }
            let register = key.to_string();
            match cpuid_kind(*key) {
                None => out.push(Exclusion::OutsidePolicy { register }),
                Some(kind) => compare(
                    kind,
                    register,
                    bits,
                    self.cpuid.get(key),
                    cpuid_inverted(*key),
                    &mut out,
                ),
            }
        }
        for (address, bits) in &template.msrs {
            if bits.is_unspecified() {
                continue;
            }
            let register = format!("msr({address:#x})");
            match msr_kind(*address) {
                None => out.push(Exclusion::OutsidePolicy { register }),
                Some(kind) => compare(
                    kind,
                    register,
                    bits,
                    self.msrs.get(address),
                    msr_inverted(*address),
                    &mut out,
                ),
            }
        }
        for capability in &template.kvm_capabilities {
            if !self.kvm_capabilities.contains(capability) {
                out.push(Exclusion::Capability {
                    name: capability.clone(),
                });
            }
        }
        out
    }

    /// Whether this host (or template) presents `template`.
    pub fn presents(&self, template: &CpuTemplate) -> bool {
        self.exclusions(template).is_empty()
    }

    /// Whether this template is contained in `other`: `other` presents it.
    pub fn contained_in(&self, other: &CpuTemplate) -> bool {
        other.presents(self)
    }
}

fn compare(
    kind: FieldKind,
    register: String,
    template: &Bits,
    host: Option<&Bits>,
    exempt: u64,
    out: &mut Vec<Exclusion>,
) {
    let Some(host) = host else {
        out.push(Exclusion::HostLacks { register });
        return;
    };
    match kind {
        FieldKind::Numeric | FieldKind::Identity if !host.is_full() => {
            out.push(Exclusion::HostLacks { register });
        }
        FieldKind::Numeric => {
            if template.value() > host.value() {
                out.push(Exclusion::Above {
                    register,
                    template: template.value(),
                    host: host.value(),
                });
            }
        }
        FieldKind::Identity => {
            if template.value() != host.value() {
                out.push(Exclusion::Differs { register });
            }
        }
        FieldKind::Bitmask => {
            let missing = template.ones() & !exempt & !host.ones();
            if missing != 0 {
                out.push(Exclusion::MissingBits {
                    register,
                    bits: missing,
                });
            }
        }
    }
}

/// A catalog file: the name it is known by (its path) and its bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// Where a catalog entry came from: the name of its file and the file's body, where it was read
/// from one.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Source {
    name: String,
    body: Option<Value>,
}

/// A node's configured catalog: each entry normalized as it entered, with the file it was read
/// from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CpuTemplateCatalog {
    entries: Vec<CpuTemplate>,
    sources: Vec<Source>,
}

impl CpuTemplateCatalog {
    /// A catalog of these templates, normalized and validated; duplicate digests refuse it. Each
    /// is named by its place (`#1` first).
    pub fn new(templates: Vec<CpuTemplate>) -> Result<Self> {
        let sources = (1..=templates.len())
            .map(|place| Source {
                name: format!("#{place}"),
                body: None,
            })
            .collect();
        CpuTemplateCatalog::of(templates, sources)
    }

    fn of(templates: Vec<CpuTemplate>, sources: Vec<Source>) -> Result<Self> {
        let mut entries = Vec::with_capacity(templates.len());
        let mut digests = BTreeSet::new();
        for (mut template, source) in templates.into_iter().zip(&sources) {
            template.normalize();
            template
                .validate()
                .map_err(|error| named(&source.name, error))?;
            if !digests.insert(template.digest()) {
                return refuse(format!(
                    "{}: the digest {} is in the catalog twice",
                    source.name,
                    template.digest()
                ));
            }
            entries.push(template);
        }
        Ok(CpuTemplateCatalog { entries, sources })
    }

    /// Parses catalog files in the helper's format, each named by its place.
    pub fn parse(files: &[&[u8]]) -> Result<Self> {
        let files: Vec<CatalogFile> = files
            .iter()
            .enumerate()
            .map(|(index, bytes)| CatalogFile {
                name: format!("#{}", index + 1),
                bytes: bytes.to_vec(),
            })
            .collect();
        CpuTemplateCatalog::read(&files)
    }

    /// Reads catalog files in the helper's format, keeping each file's name and body. A file that
    /// does not parse, or whose template is not valid, refuses the catalog, naming the file.
    pub fn read(files: &[CatalogFile]) -> Result<Self> {
        let mut templates = Vec::with_capacity(files.len());
        let mut sources = Vec::with_capacity(files.len());
        for file in files {
            let template =
                CpuTemplate::parse_helper(&file.bytes).map_err(|error| named(&file.name, error))?;
            let body = serde_json::from_slice(&file.bytes).ok();
            templates.push(template);
            sources.push(Source {
                name: file.name.clone(),
                body,
            });
        }
        CpuTemplateCatalog::of(templates, sources)
    }

    /// The entries.
    pub fn entries(&self) -> &[CpuTemplate] {
        &self.entries
    }

    /// Whether the catalog has no entry.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn place(&self, digest: &ObjectDigest) -> Option<usize> {
        self.entries
            .iter()
            .position(|template| template.digest() == *digest)
    }

    /// The template of `digest`.
    pub fn template(&self, digest: &ObjectDigest) -> Option<&CpuTemplate> {
        self.place(digest).map(|place| &self.entries[place])
    }

    /// The name of the file of the template of `digest`.
    pub fn name(&self, digest: &ObjectDigest) -> Option<&str> {
        self.place(digest)
            .and_then(|place| self.sources.get(place))
            .map(|source| source.name.as_str())
    }

    /// The body of the file of the template of `digest`, as the file wrote it, where it was read
    /// from one.
    pub fn body(&self, digest: &ObjectDigest) -> Option<&Value> {
        self.place(digest)
            .and_then(|place| self.sources.get(place))
            .and_then(|source| source.body.as_ref())
    }

    fn name_at(&self, place: usize) -> &str {
        self.sources
            .get(place)
            .map_or("a template", |source| source.name.as_str())
    }
}

/// The templates a node runs under: those it qualified and the pinned one every create takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CpuTemplateSet {
    pub pinned: ObjectDigest,
    pub qualified: Vec<ObjectDigest>,
    /// Whether the set is the one template derived from a host with no catalog, which nothing
    /// applies: the guest sees the host CPU.
    pub derived: bool,
}

impl CpuTemplateSet {
    /// Whether a checkpoint of this template restores here.
    pub fn qualifies(&self, digest: &ObjectDigest) -> bool {
        self.qualified.contains(digest)
    }

    /// Refuses a digest the node did not qualify.
    pub fn check(&self, digest: &ObjectDigest) -> Result<()> {
        if self.qualifies(digest) {
            Ok(())
        } else {
            refuse(format!(
                "the CPU template {digest} is not qualified on this node"
            ))
        }
    }
}

/// The one template of a node with no catalog: `sha256:` and the hex SHA-256 of `cpu-host\0`
/// and the host's CPU identity, with no content.
pub fn derived_set(host_identity: &[u8]) -> CpuTemplateSet {
    let mut hash = Sha256::new();
    hash.update(b"cpu-host\0");
    hash.update(host_identity);
    let digest = ObjectDigest::from_bytes(hash.finalize().into());
    CpuTemplateSet {
        pinned: digest,
        qualified: vec![digest],
        derived: true,
    }
}

/// The most exclusions a refusal states of one template.
const STATED_EXCLUSIONS: usize = 4;

/// Qualifies a catalog on a host: every entry the host presents qualifies; none refuses the
/// start, stating why the host presents each; of the qualified entries, those no other contains
/// are maximal, and exactly one must be, which becomes the pinned template. An unreadable host
/// CPU refuses the start.
pub fn qualify(catalog: &CpuTemplateCatalog, host: Option<&CpuTemplate>) -> Result<CpuTemplateSet> {
    let Some(host) = host else {
        return refuse("the host CPU cannot be read and a catalog is configured");
    };
    let mut qualified: Vec<(usize, &CpuTemplate)> = Vec::new();
    let mut excluded: Vec<String> = Vec::new();
    for (place, template) in catalog.entries.iter().enumerate() {
        let exclusions = host.exclusions(template);
        if exclusions.is_empty() {
            qualified.push((place, template));
            continue;
        }
        let mut stated: Vec<String> = exclusions
            .iter()
            .take(STATED_EXCLUSIONS)
            .map(ToString::to_string)
            .collect();
        if exclusions.len() > STATED_EXCLUSIONS {
            stated.push(format!("{} more", exclusions.len() - STATED_EXCLUSIONS));
        }
        excluded.push(format!(
            "{} ({}): {}",
            catalog.name_at(place),
            template.digest(),
            stated.join(", ")
        ));
    }
    if qualified.is_empty() {
        return refuse(if excluded.is_empty() {
            "the catalog holds no template".to_string()
        } else {
            format!(
                "the host presents no template of the catalog: {}",
                excluded.join("; ")
            )
        });
    }
    let maximal: Vec<(usize, &CpuTemplate)> = qualified
        .iter()
        .enumerate()
        .filter(|(i, (_, template))| {
            !qualified
                .iter()
                .enumerate()
                .any(|(j, (_, other))| *i != j && template.contained_in(other))
        })
        .map(|(_, entry)| *entry)
        .collect();
    let [(_, pinned)] = maximal.as_slice() else {
        let names: Vec<&str> = maximal
            .iter()
            .map(|(place, _)| catalog.name_at(*place))
            .collect();
        return refuse(format!(
            "{} maximal templates ({}): a create could pin none of them",
            maximal.len(),
            names.join(", ")
        ));
    };
    Ok(CpuTemplateSet {
        pinned: pinned.digest(),
        qualified: qualified
            .iter()
            .map(|(_, template)| template.digest())
            .collect(),
        derived: false,
    })
}

/// A refusal of the file `name`: its reason, the file named.
fn named(name: &str, error: DriverError) -> DriverError {
    match error {
        DriverError::CpuTemplate { reason, .. } => cpu_error(format!("{name}: {reason}")),
        other => other,
    }
}

fn refuse<T>(reason: impl Into<String>) -> Result<T> {
    CpuTemplateSnafu {
        reason: reason.into(),
    }
    .fail()
}

fn array<'a>(value: &'a Value, what: &str) -> Result<&'a Vec<Value>> {
    value
        .as_array()
        .ok_or_else(|| cpu_error(format!("`{what}` is not an array")))
}

fn object_of<'a>(
    value: &'a Value,
    what: &str,
    allowed: &[&str],
) -> Result<&'a serde_json::Map<String, Value>> {
    let Some(map) = value.as_object() else {
        return refuse(format!("{what} is not an object"));
    };
    if let Some(unknown) = map.keys().find(|key| !allowed.contains(&key.as_str())) {
        return refuse(format!("{what} has an unknown member `{unknown}`"));
    }
    Ok(map)
}

fn field<'a>(map: &'a serde_json::Map<String, Value>, name: &str) -> Result<&'a Value> {
    map.get(name)
        .ok_or_else(|| cpu_error(format!("a member `{name}` is missing")))
}

fn text<'a>(value: &'a Value, what: &str) -> Result<&'a str> {
    value
        .as_str()
        .ok_or_else(|| cpu_error(format!("{what} is not text")))
}

/// A u32 as a JSON number, `0x` hexadecimal text, or decimal text.
fn number(value: &Value, what: &str) -> Result<u32> {
    let parsed = match value {
        Value::Number(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()),
        Value::String(s) => match s.strip_prefix("0x") {
            Some(hex) if !hex.is_empty() => u32::from_str_radix(hex, 16).ok(),
            Some(_) => None,
            None => s.parse().ok(),
        },
        _ => None,
    };
    parsed.ok_or_else(|| cpu_error(format!("{what} is not a 32-bit number")))
}

fn cpu_error(reason: String) -> DriverError {
    CpuTemplateSnafu { reason }.build()
}

#[cfg(test)]
#[path = "cpu_template.test.rs"]
mod tests;
