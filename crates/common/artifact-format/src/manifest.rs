//! The artifact manifest: one artifact's closure, and its content digest.

use std::fmt;

use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest, TenantId};
use snafu::ResultExt;

use crate::error::{EncodingSnafu, IdentitySnafu, Result, VersionSnafu, check_limit, invalid};
use crate::frozen::Frozen;
use crate::json::{Reader, Writer};
use crate::names::{MAX_SHORT_TEXT, check_text, read_hex32, read_text, write_hex32};

/// The manifest version this crate reads and writes.
pub const MANIFEST_VERSION: u64 = 1;
/// The most blobs a manifest names.
pub const MAX_BLOBS: usize = 16_384;
/// The largest encoded manifest.
pub const MAX_MANIFEST_BYTES: usize = 4 << 20;
/// The largest blob.
pub const MAX_BLOB_BYTES: u64 = 1 << 40;
/// The largest artifact: the sum of its blobs.
pub const MAX_ARTIFACT_BYTES: u64 = 16 << 40;
/// The longest blob name.
pub const MAX_BLOB_NAME_BYTES: usize = 240;

/// What an artifact is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ArtifactKind {
    /// A template version's disk.
    Rootfs,
    /// A checkpoint: startup, fork, pause, recovery or replica.
    Snapshot,
    /// A toolkit's EROFS image.
    Toolkit,
}

impl ArtifactKind {
    /// The kind's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            ArtifactKind::Rootfs => "rootfs",
            ArtifactKind::Snapshot => "snapshot",
            ArtifactKind::Toolkit => "toolkit",
        }
    }

    /// The kind of `text`.
    pub fn parse(text: &str) -> Result<Self> {
        match text {
            "rootfs" => Ok(ArtifactKind::Rootfs),
            "snapshot" => Ok(ArtifactKind::Snapshot),
            "toolkit" => Ok(ArtifactKind::Toolkit),
            _ => invalid("artifact kind", format!("`{text}` is not a kind")),
        }
    }
}

impl fmt::Display for ArtifactKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One stored file of a closure.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Blob {
    /// Its relative, `/`-separated name.
    pub name: String,
    /// The SHA-256 of its canonical bytes.
    pub digest: ObjectDigest,
    /// Its size in bytes.
    pub size: u64,
    /// Its media type.
    pub media_type: String,
}

/// An artifact manifest: what one artifact's closure is. It carries no access policy and names
/// no copy, so a grant, a copy repair or a policy change never changes it.
///
/// Its encoding is compact JSON with keys in the order `version`, `artifact_id`, `kind`,
/// `tenant_id`, `parent`, `blobs`, and each blob's in the order `name`, `digest`, `size`,
/// `media_type`; blobs sorted by name. Digests are 64 lower-case hexadecimal digits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// The artifact; its tenant is the manifest's `tenant_id`.
    pub artifact_id: ArtifactId,
    /// What the artifact is.
    pub kind: ArtifactKind,
    /// The parent's content digest, if any.
    pub parent: Option<ContentDigest>,
    /// The stored files.
    pub blobs: Vec<Blob>,
}

impl Manifest {
    /// The owner.
    pub fn tenant(&self) -> TenantId {
        self.artifact_id.tenant()
    }

    /// Freezes the manifest: sorts its blobs by name, validates it and encodes it.
    pub fn freeze(mut self) -> Result<Frozen<Manifest>> {
        self.blobs
            .sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
        self.validate()?;
        let mut w = Writer::with_capacity(256 + 160 * self.blobs.len());
        self.write(&mut w);
        let bytes = w.into_bytes();
        check_limit("a manifest", bytes.len() as u64, MAX_MANIFEST_BYTES as u64)?;
        Ok(Frozen::new(self, bytes))
    }

    /// Decodes and validates manifest bytes. The bytes are accepted only when they are the
    /// manifest's one encoding.
    pub fn decode(bytes: &[u8]) -> Result<Frozen<Manifest>> {
        check_limit("a manifest", bytes.len() as u64, MAX_MANIFEST_BYTES as u64)?;
        let mut r = Reader::new(bytes)?;
        let manifest = Manifest::read(&mut r)?;
        r.finish()?;
        manifest.validate()?;
        let mut w = Writer::with_capacity(bytes.len());
        manifest.write(&mut w);
        if w.as_bytes() != bytes {
            return EncodingSnafu { what: "a manifest" }.fail();
        }
        Ok(Frozen::new(manifest, bytes.to_vec()))
    }

    /// The manifest a JSON value spells, its members in any order (as a JSON body carries it):
    /// its one encoding is rebuilt from the value and decoded, so a value with an unknown
    /// member, a missing one or another spelling of one is refused. An absent `parent` is its
    /// `null`, as canonical JSON drops a null member.
    pub fn from_json(value: &serde_json::Value) -> Result<Frozen<Manifest>> {
        const MEMBERS: [&str; 6] = [
            "version",
            "artifact_id",
            "kind",
            "tenant_id",
            "parent",
            "blobs",
        ];
        const BLOB: [&str; 4] = ["name", "digest", "size", "media_type"];
        fn object<'a>(
            value: &'a serde_json::Value,
            members: &[&str],
        ) -> Result<&'a serde_json::Map<String, serde_json::Value>> {
            let Some(object) = value.as_object() else {
                return invalid("a manifest", "a member that is not an object");
            };
            if let Some(unknown) = object.keys().find(|key| !members.contains(&key.as_str())) {
                return invalid("a manifest", format!("an unknown member `{unknown}`"));
            }
            Ok(object)
        }
        fn scalar(w: &mut Writer, value: Option<&serde_json::Value>) -> Result<()> {
            match value {
                Some(serde_json::Value::String(text)) => w.str(text),
                Some(serde_json::Value::Null) => w.null(),
                Some(serde_json::Value::Number(number)) => match number.as_u64() {
                    Some(number) => w.u64(number),
                    None => return invalid("a manifest", "a number that is not a whole one"),
                },
                _ => return invalid("a manifest", "a missing or misshapen member"),
            }
            Ok(())
        }
        let manifest = object(value, &MEMBERS)?;
        let mut w = Writer::with_capacity(512);
        w.begin_object();
        for member in MEMBERS {
            w.key(member);
            if member == "parent" && manifest.get(member).is_none() {
                w.null();
                continue;
            }
            if member != "blobs" {
                scalar(&mut w, manifest.get(member))?;
                continue;
            }
            let Some(serde_json::Value::Array(blobs)) = manifest.get(member) else {
                return invalid("a manifest", "no blobs");
            };
            w.begin_array();
            for blob in blobs {
                let blob = object(blob, &BLOB)?;
                w.element();
                w.begin_object();
                for field in BLOB {
                    w.key(field);
                    scalar(&mut w, blob.get(field))?;
                }
                w.end_object();
            }
            w.end_array();
        }
        w.end_object();
        Manifest::decode(w.as_bytes())
    }

    /// Checks every rule a frozen manifest keeps.
    pub fn validate(&self) -> Result<()> {
        let count = self.blobs.len();
        if count == 0 || count > MAX_BLOBS {
            return invalid("a manifest", format!("{count} blobs, not 1 to {MAX_BLOBS}"));
        }
        let mut total: u64 = 0;
        for (i, blob) in self.blobs.iter().enumerate() {
            check_blob_name(&blob.name)?;
            check_text("a blob's media type", &blob.media_type, MAX_SHORT_TEXT)?;
            check_limit("a blob", blob.size, MAX_BLOB_BYTES)?;
            total = total.saturating_add(blob.size);
            if let Some(previous) = i.checked_sub(1).and_then(|p| self.blobs.get(p))
                && previous.name.as_bytes() >= blob.name.as_bytes()
            {
                return invalid("a manifest", "blobs not sorted by name, or a name repeated");
            }
        }
        check_limit("an artifact", total, MAX_ARTIFACT_BYTES)?;
        let mut digests: Vec<&[u8; 32]> = self.blobs.iter().map(|b| b.digest.as_bytes()).collect();
        digests.sort_unstable();
        if digests.windows(2).any(|pair| pair[0] == pair[1]) {
            return invalid("a manifest", "a digest repeated");
        }
        Ok(())
    }

    pub(crate) fn read(r: &mut Reader<'_>) -> Result<Self> {
        let mut m = r.object()?;
        r.key(&mut m, "version")?;
        let version = r.u64()?;
        if version != MANIFEST_VERSION {
            return VersionSnafu {
                what: "a manifest",
                version,
            }
            .fail();
        }
        r.key(&mut m, "artifact_id")?;
        let artifact_id = ArtifactId::parse(&r.str()?).context(IdentitySnafu {
            what: "the manifest's artifact ID",
        })?;
        r.key(&mut m, "kind")?;
        let kind = ArtifactKind::parse(&r.str()?)?;
        r.key(&mut m, "tenant_id")?;
        let tenant = TenantId::parse(&r.str()?).context(IdentitySnafu {
            what: "the manifest's tenant ID",
        })?;
        if tenant != artifact_id.tenant() {
            return invalid("a manifest", "its tenant is not the artifact's owner");
        }
        r.key(&mut m, "parent")?;
        let parent = if r.null() {
            None
        } else {
            Some(ContentDigest::from_bytes(read_hex32(
                r,
                "a manifest's parent",
            )?))
        };
        r.key(&mut m, "blobs")?;
        let mut blobs = Vec::new();
        let mut e = r.array()?;
        while r.next_element(&mut e)? {
            if blobs.len() == MAX_BLOBS {
                return invalid("a manifest", format!("more than {MAX_BLOBS} blobs"));
            }
            blobs.push(read_blob(r)?);
        }
        r.end_object(m)?;
        Ok(Manifest {
            artifact_id,
            kind,
            parent,
            blobs,
        })
    }

    pub(crate) fn write(&self, w: &mut Writer) {
        w.begin_object();
        w.key("version");
        w.u64(MANIFEST_VERSION);
        w.key("artifact_id");
        w.display(&self.artifact_id);
        w.key("kind");
        w.str(self.kind.as_str());
        w.key("tenant_id");
        w.display(&self.artifact_id.tenant());
        w.key("parent");
        match &self.parent {
            Some(parent) => write_hex32(w, parent.as_bytes()),
            None => w.null(),
        }
        w.key("blobs");
        w.begin_array();
        for blob in &self.blobs {
            w.element();
            w.begin_object();
            w.key("name");
            w.str(&blob.name);
            w.key("digest");
            write_hex32(w, blob.digest.as_bytes());
            w.key("size");
            w.u64(blob.size);
            w.key("media_type");
            w.str(&blob.media_type);
            w.end_object();
        }
        w.end_array();
        w.end_object();
    }
}

impl Frozen<Manifest> {
    /// The content digest: the SHA-256 of the encoding.
    pub fn digest(&self) -> ContentDigest {
        ContentDigest::from_bytes(self.sha256())
    }
}

fn read_blob(r: &mut Reader<'_>) -> Result<Blob> {
    let mut m = r.object()?;
    r.key(&mut m, "name")?;
    let name = r.string()?;
    r.key(&mut m, "digest")?;
    let digest = ObjectDigest::from_bytes(read_hex32(r, "a blob's digest")?);
    r.key(&mut m, "size")?;
    let size = r.u64()?;
    r.key(&mut m, "media_type")?;
    let media_type = read_text(r, "a blob's media type", MAX_SHORT_TEXT)?;
    r.end_object(m)?;
    Ok(Blob {
        name,
        digest,
        size,
        media_type,
    })
}

/// Checks a blob name: relative and `/`-separated, with no empty, `.` or `..` part, no control
/// byte (NUL and DEL included) and no backslash, at most 240 bytes.
pub fn check_blob_name(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > MAX_BLOB_NAME_BYTES {
        return invalid(
            "a blob name",
            format!("must hold 1 to {MAX_BLOB_NAME_BYTES} bytes"),
        );
    }
    if name.bytes().any(|b| b < 0x20 || b == 0x7f || b == b'\\') {
        return invalid("a blob name", "holds a control byte or a backslash");
    }
    if name
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return invalid("a blob name", "holds an empty, `.` or `..` part");
    }
    Ok(())
}

#[cfg(test)]
#[path = "manifest.test.rs"]
mod tests;
