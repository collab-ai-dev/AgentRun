//! Recipes: what each image of a template is, its UUID, and the check of a written image
//! against its recipe.

use std::fmt;

use agentrun_artifact_format::FilesystemProfile;
use agentrun_layer_codec::ByteSource;
use sha2::{Digest, Sha256};

use crate::erofs::{BLOCK_BITS, DeviceSlot, ErofsImage, ErofsOptions, PAD_BYTES};
use crate::error::{RecipeSnafu, Result};

/// The volume label of every EROFS image this builder writes: file data is never inlined.
pub const LABEL_NOINLINE: &str = "ar-noinline";
/// The producer release, part of every UUID it derives.
pub const PRODUCER: &str = concat!("agentrun-image-builder ", env!("CARGO_PKG_VERSION"));
/// The EROFS format the writer produces.
const EROFS_FORMAT: &str = "erofs-4096-noinline-1";

/// An image's role in a template's root.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageRole {
    /// Layer `n` of the root, 1 the base.
    Layer(u8),
    /// The image of metadata over the layers.
    Metadata,
    /// The writable disk.
    Upper,
}

impl fmt::Display for ImageRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImageRole::Layer(n) => write!(f, "layer-{n}"),
            ImageRole::Metadata => f.write_str("metadata"),
            ImageRole::Upper => f.write_str("upper"),
        }
    }
}

/// What one image is made from: the input's identity (an OCI image's manifest digest, or the
/// base's for layer 1 over a base), its role, the direct subtrees and the producer release.
/// One recipe gives one UUID, so one input builds one image byte for byte.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipe {
    /// The input's identity.
    pub input: String,
    /// The image's role.
    pub role: ImageRole,
    /// The direct subtrees, in order.
    pub direct: Vec<String>,
    /// The producer release.
    pub producer: String,
}

impl Recipe {
    /// The recipe of `role` over `input` with `direct`, by this producer.
    pub fn new(input: impl Into<String>, role: ImageRole, direct: &[String]) -> Self {
        Recipe {
            input: input.into(),
            role,
            direct: direct.to_vec(),
            producer: PRODUCER.to_owned(),
        }
    }

    /// The image's UUID: version 8, from the SHA-256 of the recipe's fields.
    pub fn uuid(&self) -> [u8; 16] {
        let mut hasher = Sha256::new();
        hasher.update(b"agentrun-image-uuid\0");
        let role = self.role.to_string();
        let direct = self.direct.join("\n");
        for field in [
            self.input.as_bytes(),
            role.as_bytes(),
            EROFS_FORMAT.as_bytes(),
            direct.as_bytes(),
            self.producer.as_bytes(),
        ] {
            hasher.update((field.len() as u32).to_le_bytes());
            hasher.update(field);
        }
        let digest = hasher.finalize();
        let mut uuid = [0u8; 16];
        uuid.copy_from_slice(&digest[..16]);
        uuid[6] = (uuid[6] & 0x0f) | 0x80;
        uuid[8] = (uuid[8] & 0x3f) | 0x80;
        uuid
    }

    /// The writer's options for this recipe's EROFS image.
    pub fn erofs_options(&self, build_time: u64, devices: Vec<DeviceSlot>) -> ErofsOptions {
        ErofsOptions {
            uuid: self.uuid(),
            label: LABEL_NOINLINE.as_bytes().to_vec(),
            build_time,
            build_time_nsec: 0,
            devices,
            pad_to: PAD_BYTES,
        }
    }

    /// Reads a written EROFS image's superblock back and states its filesystem profile only
    /// once the superblock agrees with the recipe: 4,096-byte blocks, the label, the UUID, the
    /// build time, the device count, whole 2 MiB.
    pub fn check_erofs<S: ByteSource>(
        &self,
        image: &ErofsImage<S>,
        build_time: u64,
        devices: usize,
    ) -> Result<FilesystemProfile> {
        let sb = image.superblock();
        let mut wrong = Vec::new();
        if sb.blkszbits != BLOCK_BITS {
            wrong.push("block size");
        }
        if sb.label() != LABEL_NOINLINE.as_bytes() {
            wrong.push("label");
        }
        if sb.uuid != self.uuid() {
            wrong.push("UUID");
        }
        if sb.build_time != build_time || sb.build_time_nsec != 0 {
            wrong.push("build time");
        }
        if usize::from(sb.extra_devices) != devices {
            wrong.push("devices");
        }
        if !image.source().len().is_multiple_of(PAD_BYTES)
            || u64::from(sb.blocks) * sb.block_size() != image.source().len()
        {
            wrong.push("size");
        }
        if !wrong.is_empty() {
            return RecipeSnafu {
                detail: format!("the {} image's {}", self.role, wrong.join(", ")),
            }
            .fail();
        }
        Ok(sb.profile())
    }
}

#[cfg(test)]
#[path = "recipe.test.rs"]
mod tests;
