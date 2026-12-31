//! The publication root: the one object that names a publication's objects, stored last.

use std::collections::BTreeMap;
use std::fmt;

use agentrun_identity::{ArtifactId, ChainIdentity, ContentDigest, CopyId, ObjectDigest, Uuid};
use sha2::{Digest, Sha256};
use snafu::ResultExt;

use crate::error::{
    BundleLengthSnafu, CopiesSnafu, IdentitySnafu, ManifestDigestSnafu, Result, VersionSnafu,
    check_limit, invalid,
};
use crate::frozen::Frozen;
use crate::json::{Reader, Writer};
use crate::manifest::{Manifest, check_blob_name};
use crate::names::{MAX_SHORT_TEXT, ObjectName, SizedObject, check_text, read_hex32, write_hex32};

/// The root version this crate reads and writes.
pub const ROOT_VERSION: u64 = 4;
/// The largest stored root, its bundle included.
pub const MAX_ROOT_BYTES: usize = 4 << 20;
/// The longest descriptor path a root's closure names.
pub const MAX_DESCRIPTOR_PATH_BYTES: usize = 4096;

/// A file a chain stands for: the reader lays it out as a hole of its size.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChainedFile {
    pub name: String,
    pub size: u64,
}

/// How a restore lays a checkpoint's closure out.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Closure {
    /// A directory: the name of its manifest file, and each chained file or `None`.
    Directory {
        manifest: String,
        memory_image: Option<ChainedFile>,
        rootfs: Option<ChainedFile>,
    },
    /// A descriptor at `path`.
    Descriptor { path: String },
}

impl Closure {
    fn validate(&self) -> Result<()> {
        match self {
            Closure::Directory {
                manifest,
                memory_image,
                rootfs,
            } => {
                check_blob_name(manifest)?;
                for file in [memory_image, rootfs].into_iter().flatten() {
                    check_blob_name(&file.name)?;
                }
            }
            Closure::Descriptor { path } => {
                check_text("a descriptor path", path, MAX_DESCRIPTOR_PATH_BYTES)?;
            }
        }
        Ok(())
    }

    fn read(r: &mut Reader<'_>) -> Result<Self> {
        let mut m = r.object()?;
        r.key(&mut m, "kind")?;
        let kind = r.str()?;
        let closure = match &*kind {
            "directory" => {
                r.key(&mut m, "manifest")?;
                let manifest = r.string()?;
                r.key(&mut m, "memory_image")?;
                let memory_image = read_chained(r)?;
                r.key(&mut m, "rootfs")?;
                let rootfs = read_chained(r)?;
                Closure::Directory {
                    manifest,
                    memory_image,
                    rootfs,
                }
            }
            "descriptor" => {
                r.key(&mut m, "path")?;
                Closure::Descriptor { path: r.string()? }
            }
            other => return invalid("a closure", format!("unknown kind `{other}`")),
        };
        r.end_object(m)?;
        Ok(closure)
    }

    fn write(&self, w: &mut Writer) {
        w.begin_object();
        w.key("kind");
        match self {
            Closure::Directory {
                manifest,
                memory_image,
                rootfs,
            } => {
                w.str("directory");
                w.key("manifest");
                w.str(manifest);
                w.key("memory_image");
                write_chained(w, memory_image.as_ref());
                w.key("rootfs");
                write_chained(w, rootfs.as_ref());
            }
            Closure::Descriptor { path } => {
                w.str("descriptor");
                w.key("path");
                w.str(path);
            }
        }
        w.end_object();
    }
}

fn read_chained(r: &mut Reader<'_>) -> Result<Option<ChainedFile>> {
    if r.null() {
        return Ok(None);
    }
    let mut m = r.object()?;
    r.key(&mut m, "name")?;
    let name = r.string()?;
    r.key(&mut m, "size")?;
    let size = r.u64()?;
    r.end_object(m)?;
    Ok(Some(ChainedFile { name, size }))
}

fn write_chained(w: &mut Writer, file: Option<&ChainedFile>) {
    match file {
        None => w.null(),
        Some(file) => {
            w.begin_object();
            w.key("name");
            w.str(&file.name);
            w.key("size");
            w.u64(file.size);
            w.end_object();
        }
    }
}

/// A chain a root names: its document and its objects.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ChainRef {
    pub document: ChainIdentity,
    pub objects: Vec<SizedObject>,
}

impl ChainRef {
    fn read(r: &mut Reader<'_>) -> Result<Option<Self>> {
        if r.null() {
            return Ok(None);
        }
        let mut m = r.object()?;
        r.key(&mut m, "document")?;
        let document = ChainIdentity::from_bytes(read_hex32(r, "a chain document's digest")?);
        r.key(&mut m, "objects")?;
        let objects = read_sized_list(r)?;
        r.end_object(m)?;
        Ok(Some(ChainRef { document, objects }))
    }

    fn write(chain: Option<&ChainRef>, w: &mut Writer) {
        match chain {
            None => w.null(),
            Some(chain) => {
                w.begin_object();
                w.key("document");
                write_hex32(w, chain.document.as_bytes());
                w.key("objects");
                write_sized_list(w, &chain.objects);
                w.end_object();
            }
        }
    }
}

/// How many of the disk chain's lowest layers assemble to a flat image that other chains share, a
/// template's, and that image: the assembly digest of those layers names it. It is a statement and
/// no object of the origin's: whoever wants the image assembles it once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RootfsBase {
    pub layers: u32,
    pub image: SizedObject,
}

/// The agent wire version of a checkpoint's guest: `major.minor`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AgentVersion {
    pub major: u32,
    pub minor: u32,
}

impl AgentVersion {
    /// Parses `major.minor`, each decimal with no sign or leading zero.
    pub fn parse(text: &str) -> Result<Self> {
        let parse_part = |part: &str| -> Option<u32> {
            if part.is_empty()
                || (part.len() > 1 && part.starts_with('0'))
                || !part.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            part.parse().ok()
        };
        match text.split_once('.') {
            Some((major, minor)) => match (parse_part(major), parse_part(minor)) {
                (Some(major), Some(minor)) => Ok(AgentVersion { major, minor }),
                _ => invalid("an agent version", "not major.minor"),
            },
            None => invalid("an agent version", "not major.minor"),
        }
    }
}

impl fmt::Display for AgentVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// One physical copy a root binds: an object's name and the copy on the root's origin.
///
/// In the root, `copy` is written as lower-case UUID text with hyphens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CopyEntry {
    pub name: ObjectName,
    pub copy: CopyId,
}

impl CopyEntry {
    /// The object key of the copy, relative to the origin's prefix: `objects/<name>.<copy>`.
    pub fn object_key(&self) -> String {
        format!("objects/{}.{}", self.name, self.copy)
    }
}

/// Parses lower-case hyphenated UUIDv7 text (RFC 9562 variant).
fn parse_hyphenated_v7(text: &str) -> Option<CopyId> {
    let bytes = text.as_bytes();
    if bytes.len() != 36 {
        return None;
    }
    let mut out = [0u8; 16];
    let mut n = 0;
    let mut i = 0;
    while i < 36 {
        if matches!(i, 8 | 13 | 18 | 23) {
            if bytes[i] != b'-' {
                return None;
            }
            i += 1;
            continue;
        }
        let hi = lower_hex(bytes[i])?;
        let lo = lower_hex(*bytes.get(i + 1)?)?;
        *out.get_mut(n)? = (hi << 4) | lo;
        n += 1;
        i += 2;
    }
    if out[6] >> 4 != 7 || out[8] >> 6 != 0b10 {
        return None;
    }
    Some(CopyId::from_uuid(Uuid::from_bytes(out)))
}

fn lower_hex(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    }
}

struct Hyphenated<'a>(&'a CopyId);

impl fmt::Display for Hyphenated<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, b) in self.0.as_bytes().iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                f.write_str("-")?;
            }
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

/// An opaque compact JSON value a root carries for another reader (the toolkits).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RawJson(String);

impl RawJson {
    /// Takes `text` if it is one compact JSON value in its one spelling.
    pub fn parse(text: &str) -> Result<Self> {
        let mut r = Reader::new(text.as_bytes())?;
        r.raw_value()?;
        r.finish()?;
        Ok(RawJson(text.to_owned()))
    }

    /// The value's text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A publication root (version 4).
///
/// It is stored as its body (compact JSON in the order of the fields below, `version` first and
/// `manifest_digest` after `artifact_id`), one newline, then the bytes of the objects `bundle`
/// names, in order; its name is the SHA-256 of all of it ([`root_name`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicationRoot {
    /// The artifact; the manifest's own.
    pub artifact_id: ArtifactId,
    /// The manifest, embedded; the body names its digest.
    pub manifest: Frozen<Manifest>,
    /// The checkpoint's template reference.
    pub template: String,
    /// The agent wire version of the checkpoint's guest.
    pub agent_version: AgentVersion,
    /// How the closure is laid out.
    pub closure: Closure,
    /// The memory chain.
    pub memory_chain: Option<ChainRef>,
    /// The disk chain, except the registered template's layers.
    pub rootfs_chain: Option<ChainRef>,
    /// The flat image the base layers assemble to; no copy is bound for it.
    pub rootfs_base: Option<RootfsBase>,
    /// The tools drive the guest booted from.
    pub tools: Option<SizedObject>,
    /// The checkpoint's toolkit mounts, export path and exports; left out when there are none.
    pub toolkits: Option<RawJson>,
    /// The image-reads document of the checkpoint's overlay images, content-named and never
    /// bundled; left out when there is none.
    pub image_reads: Option<SizedObject>,
    /// The objects whose bytes follow the body, in order.
    pub bundle: Vec<SizedObject>,
    /// The physical copy of every object the root references, sorted by name, each name once.
    pub copies: Vec<CopyEntry>,
}

/// A decoded stored root: the root and the bytes it carries.
#[derive(Debug)]
pub struct DecodedRoot<'a> {
    root: PublicationRoot,
    body: &'a [u8],
    carried: &'a [u8],
}

impl<'a> DecodedRoot<'a> {
    /// The root.
    pub fn root(&self) -> &PublicationRoot {
        &self.root
    }

    /// The root, without the bytes.
    pub fn into_root(self) -> PublicationRoot {
        self.root
    }

    /// The body's bytes.
    pub fn body(&self) -> &'a [u8] {
        self.body
    }

    /// Each bundled object with the bytes the root carries for it.
    pub fn carried(&self) -> impl Iterator<Item = (&SizedObject, &'a [u8])> + '_ {
        let mut rest = self.carried;
        self.root.bundle.iter().map(move |object| {
            let n = usize::try_from(object.size)
                .unwrap_or(usize::MAX)
                .min(rest.len());
            let (bytes, tail) = rest.split_at(n);
            rest = tail;
            (object, bytes)
        })
    }
}

/// The name of a stored root: the SHA-256 of all its bytes.
pub fn root_name(stored: &[u8]) -> ObjectDigest {
    ObjectDigest::from_bytes(Sha256::digest(stored).into())
}

impl PublicationRoot {
    /// Every object the root references, which its copies must name.
    pub fn referenced(&self) -> Vec<ObjectName> {
        let mut out = Vec::new();
        for chain in [&self.memory_chain, &self.rootfs_chain]
            .into_iter()
            .flatten()
        {
            out.push(ObjectName::Content(ObjectDigest::from_bytes(
                *chain.document.as_bytes(),
            )));
            out.extend(chain.objects.iter().map(|o| o.name));
        }
        if let Some(tools) = &self.tools {
            out.push(tools.name);
        }
        if let Some(image_reads) = &self.image_reads {
            out.push(image_reads.name);
        }
        out
    }

    /// The copy the root binds for `name`.
    pub fn copy_of(&self, name: &ObjectName) -> Option<CopyId> {
        self.copies
            .binary_search_by(|entry| entry.name.cmp(name))
            .ok()
            .and_then(|i| self.copies.get(i))
            .map(|entry| entry.copy)
    }

    /// The manifest's content digest.
    pub fn manifest_digest(&self) -> ContentDigest {
        self.manifest.digest()
    }

    /// Checks every rule of a root's body.
    pub fn validate(&self) -> Result<()> {
        if self.manifest.artifact_id != self.artifact_id {
            return invalid(
                "a publication root",
                "an artifact that is not its manifest's",
            );
        }
        check_text("a template reference", &self.template, MAX_SHORT_TEXT)?;
        self.closure.validate()?;
        if let Some(toolkits) = &self.toolkits
            && matches!(toolkits.as_str(), "null" | "{}" | "[]")
        {
            return invalid(
                "a publication root",
                "toolkits written although there are none",
            );
        }
        if let Some(base) = &self.rootfs_base
            && (base.layers == 0
                || base.image.name.content().is_none()
                || self.rootfs_chain.is_none())
        {
            return invalid(
                "a publication root",
                "a base image of no layer, of no assembly or under no disk chain",
            );
        }
        if let Some(image_reads) = &self.image_reads {
            if image_reads.name.content().is_none() {
                return invalid(
                    "a publication root",
                    "an image-reads document not named by its content",
                );
            }
            if self
                .bundle
                .iter()
                .any(|object| object.name == image_reads.name)
            {
                return invalid(
                    "a publication root",
                    "an image-reads document in the bundle",
                );
            }
        }
        if self
            .copies
            .windows(2)
            .any(|pair| pair[0].name >= pair[1].name)
        {
            return CopiesSnafu {
                reason: "not sorted by name, or a name twice",
            }
            .fail();
        }
        if let Some(missing) = self
            .referenced()
            .into_iter()
            .find(|name| self.copy_of(name).is_none())
        {
            return CopiesSnafu {
                reason: format!("no copy of {missing}"),
            }
            .fail();
        }
        self.validate_sizes()
    }

    /// Checks the sizes the root states, and that the bundle holds nothing but objects the root
    /// or its manifest names, each once and at the size stated there: a reader takes what a root
    /// carries as the bytes of that name.
    fn validate_sizes(&self) -> Result<()> {
        let chains = [&self.memory_chain, &self.rootfs_chain];
        let mut stated: BTreeMap<ObjectName, Option<u64>> = BTreeMap::new();
        for chain in chains.into_iter().flatten() {
            let document = ObjectDigest::from_bytes(*chain.document.as_bytes());
            stated.insert(ObjectName::Content(document), None);
            stated.extend((chain.objects.iter()).map(|object| (object.name, Some(object.size))));
        }
        stated.extend((self.tools.iter()).map(|tools| (tools.name, Some(tools.size))));
        for blob in &self.manifest.document().blobs {
            stated.insert(ObjectName::Content(blob.digest), Some(blob.size));
        }
        for object in chains
            .into_iter()
            .flatten()
            .flat_map(|chain| &chain.objects)
        {
            object.validate()?;
        }
        for object in (self.tools.iter()).chain(&self.image_reads) {
            object.validate()?;
        }
        for object in &self.bundle {
            // Taken out: a name twice finds nothing the second time.
            match stated.remove(&object.name) {
                Some(size) if size.is_none_or(|size| size == object.size) => {}
                _ => {
                    return invalid(
                        "a publication root",
                        format!(
                            "a bundle of {}, twice, at another size or named by nothing else",
                            object.name
                        ),
                    );
                }
            }
        }
        Ok(())
    }

    fn write_body(&self, w: &mut Writer) {
        w.begin_object();
        w.key("version");
        w.u64(ROOT_VERSION);
        w.key("artifact_id");
        w.display(&self.artifact_id);
        w.key("manifest_digest");
        write_hex32(w, self.manifest.digest().as_bytes());
        w.key("manifest");
        // The frozen manifest's bytes are its compact encoding.
        w.raw(std::str::from_utf8(self.manifest.bytes()).unwrap_or("null"));
        w.key("template");
        w.str(&self.template);
        w.key("agent_version");
        w.display(&self.agent_version);
        w.key("closure");
        self.closure.write(w);
        w.key("memory_chain");
        ChainRef::write(self.memory_chain.as_ref(), w);
        w.key("rootfs_chain");
        ChainRef::write(self.rootfs_chain.as_ref(), w);
        w.key("rootfs_base");
        match &self.rootfs_base {
            None => w.null(),
            Some(base) => {
                w.begin_object();
                w.key("layers");
                w.u64(base.layers.into());
                w.key("image");
                base.image.write(w);
                w.end_object();
            }
        }
        w.key("tools");
        match &self.tools {
            None => w.null(),
            Some(tools) => tools.write(w),
        }
        if let Some(toolkits) = &self.toolkits {
            w.key("toolkits");
            w.raw(toolkits.as_str());
        }
        if let Some(image_reads) = &self.image_reads {
            w.key("image_reads");
            image_reads.write(w);
        }
        w.key("bundle");
        write_sized_list(w, &self.bundle);
        w.key("copies");
        w.begin_array();
        for entry in &self.copies {
            w.element();
            w.begin_object();
            w.key("name");
            w.display(&entry.name);
            w.key("copy");
            w.display(&Hyphenated(&entry.copy));
            w.end_object();
        }
        w.end_array();
        w.end_object();
    }

    /// Encodes the stored root: the body, a newline, then `carried[i]` for each bundle entry
    /// `i`, which must be of the size the entry names.
    pub fn encode(&self, carried: &[&[u8]]) -> Result<Vec<u8>> {
        self.validate()?;
        if carried.len() != self.bundle.len() {
            return invalid(
                "a publication root",
                "carried bytes for another number of objects than the bundle names",
            );
        }
        for (object, bytes) in self.bundle.iter().zip(carried) {
            if bytes.len() as u64 != object.size {
                return BundleLengthSnafu {
                    named: object.size,
                    carried: bytes.len() as u64,
                }
                .fail();
            }
        }
        let mut w = Writer::with_capacity(self.manifest.bytes().len() + 4096);
        self.write_body(&mut w);
        let mut out = w.into_bytes();
        out.push(b'\n');
        for bytes in carried {
            out.extend_from_slice(bytes);
        }
        check_limit(
            "a publication root",
            out.len() as u64,
            MAX_ROOT_BYTES as u64,
        )?;
        Ok(out)
    }

    /// Decodes a stored root. It checks the version before anything else, the body's every
    /// rule, the copies, the manifest's digest and that the bundle's lengths add up to the bytes
    /// after the body; it never hashes the root or what it carries.
    pub fn decode(stored: &[u8]) -> Result<DecodedRoot<'_>> {
        check_limit(
            "a publication root",
            stored.len() as u64,
            MAX_ROOT_BYTES as u64,
        )?;
        let Some(newline) = stored.iter().position(|&b| b == b'\n') else {
            return invalid("a publication root", "no newline after its body");
        };
        let (body, rest) = stored.split_at(newline);
        let carried = rest.get(1..).unwrap_or_default();
        let mut r = Reader::new(body)?;
        let mut m = r.object()?;
        r.key(&mut m, "version")?;
        let version = r.u64()?;
        if version != ROOT_VERSION {
            return VersionSnafu {
                what: "a publication root",
                version,
            }
            .fail();
        }
        r.key(&mut m, "artifact_id")?;
        let artifact_id = ArtifactId::parse(&r.str()?).context(IdentitySnafu {
            what: "a root's artifact ID",
        })?;
        r.key(&mut m, "manifest_digest")?;
        let manifest_digest = ContentDigest::from_bytes(read_hex32(&mut r, "a manifest digest")?);
        r.key(&mut m, "manifest")?;
        let manifest = Manifest::decode(r.raw_value()?.as_bytes())?;
        r.key(&mut m, "template")?;
        let template = r.string()?;
        r.key(&mut m, "agent_version")?;
        let agent_version = AgentVersion::parse(&r.str()?)?;
        r.key(&mut m, "closure")?;
        let closure = Closure::read(&mut r)?;
        r.key(&mut m, "memory_chain")?;
        let memory_chain = ChainRef::read(&mut r)?;
        r.key(&mut m, "rootfs_chain")?;
        let rootfs_chain = ChainRef::read(&mut r)?;
        r.key(&mut m, "rootfs_base")?;
        let rootfs_base = if r.null() {
            None
        } else {
            let mut b = r.object()?;
            r.key(&mut b, "layers")?;
            let layers = crate::names::read_uint(&mut r, "a base's layer count")?;
            r.key(&mut b, "image")?;
            let image = SizedObject::read(&mut r)?;
            r.end_object(b)?;
            Some(RootfsBase { layers, image })
        };
        r.key(&mut m, "tools")?;
        let tools = if r.null() {
            None
        } else {
            Some(SizedObject::read(&mut r)?)
        };
        let toolkits = if r.optional_key(&mut m, "toolkits")? {
            Some(RawJson(r.raw_value()?.to_owned()))
        } else {
            None
        };
        let image_reads = if r.optional_key(&mut m, "image_reads")? {
            Some(SizedObject::read(&mut r)?)
        } else {
            None
        };
        r.key(&mut m, "bundle")?;
        let bundle = read_sized_list(&mut r)?;
        r.key(&mut m, "copies")?;
        let mut copies = Vec::new();
        let mut e = r.array()?;
        while r.next_element(&mut e)? {
            let mut c = r.object()?;
            r.key(&mut c, "name")?;
            let name = ObjectName::parse(&r.str()?);
            r.key(&mut c, "copy")?;
            let copy = parse_hyphenated_v7(&r.str()?);
            r.end_object(c)?;
            match (name, copy) {
                (Ok(name), Some(copy)) => copies.push(CopyEntry { name, copy }),
                (Err(_), _) => {
                    return CopiesSnafu {
                        reason: "a name that is not an object name",
                    }
                    .fail();
                }
                (_, None) => {
                    return CopiesSnafu {
                        reason: "a copy that is not lower-case UUIDv7 text",
                    }
                    .fail();
                }
            }
        }
        r.end_object(m)?;
        r.finish()?;
        if manifest.digest() != manifest_digest {
            return ManifestDigestSnafu.fail();
        }
        let root = PublicationRoot {
            artifact_id,
            manifest,
            template,
            agent_version,
            closure,
            memory_chain,
            rootfs_chain,
            rootfs_base,
            tools,
            toolkits,
            image_reads,
            bundle,
            copies,
        };
        root.validate()?;
        let named = root
            .bundle
            .iter()
            .fold(0u64, |sum, o| sum.saturating_add(o.size));
        if named != carried.len() as u64 {
            return BundleLengthSnafu {
                named,
                carried: carried.len() as u64,
            }
            .fail();
        }
        Ok(DecodedRoot {
            root,
            body,
            carried,
        })
    }
}

fn read_sized_list(r: &mut Reader<'_>) -> Result<Vec<SizedObject>> {
    let mut out = Vec::new();
    let mut e = r.array()?;
    while r.next_element(&mut e)? {
        out.push(SizedObject::read(r)?);
    }
    Ok(out)
}

fn write_sized_list(w: &mut Writer, objects: &[SizedObject]) {
    w.begin_array();
    for object in objects {
        w.element();
        object.write(w);
    }
    w.end_array();
}

#[cfg(test)]
#[path = "root.test.rs"]
mod tests;
