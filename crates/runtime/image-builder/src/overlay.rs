//! A template's overlay root: its EROFS layers, the image of metadata over two of them, and
//! its writable disk.

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use agentrun_artifact_format::{FilesystemProfile, check_direct};
use snafu::ResultExt;

use crate::base::{ExplicitBase, diff_from_base};
use crate::content::ContentStore;
use crate::erofs::{
    DeviceSlot, ErofsImage, FileSource, WriteSummary, check_metadata_image, import_layer,
    merge_layers, write_image,
};
use crate::error::{InputSnafu, IoSnafu, Result, bad_input, refuse};
use crate::recipe::{ImageRole, Recipe};
use crate::tree::{Metadata, Node, NodeKind, StagingTree, split_path};
use crate::upper::UpperDisk;

/// A direct subtree as an operator names it: `PATH[:UID:GID:MODE]`, the mode octal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectSubtree {
    /// The path.
    pub path: String,
    /// The directory's owner, group and mode, where given.
    pub owner: Option<(u32, u32, u16)>,
}

impl DirectSubtree {
    /// Parses `PATH[:UID:GID:MODE]`.
    pub fn parse(text: &str) -> Result<Self> {
        let mut parts = text.split(':');
        let path = parts.next().unwrap_or_default().to_owned();
        let rest: Vec<&str> = parts.collect();
        let owner = match rest.as_slice() {
            [] => None,
            [uid, gid, mode] => {
                let (Ok(uid), Ok(gid), Ok(mode)) = (
                    uid.parse::<u32>(),
                    gid.parse::<u32>(),
                    u16::from_str_radix(mode, 8),
                ) else {
                    return bad_input(format!("a direct subtree `{text}`: UID:GID:MODE (octal)"));
                };
                if mode > 0o7777 {
                    return bad_input(format!("a direct subtree `{text}`: a mode past 7777"));
                }
                Some((uid, gid, mode))
            }
            _ => return bad_input(format!("a direct subtree `{text}`: PATH[:UID:GID:MODE]")),
        };
        check_direct(std::slice::from_ref(&path)).map_err(|error| {
            InputSnafu {
                detail: format!("a direct subtree `{path}`: {error}"),
            }
            .build()
        })?;
        Ok(DirectSubtree { path, owner })
    }
}

/// Makes each direct subtree's mount point a directory of `tree` (made, with its parents,
/// where the image lacks it; a symbolic link or a non-directory on the way refuses the
/// image), and answers each subtree's path, the attributes of its directory on the writable
/// disk (as given, else the image's directory's, else root's 0755) and how many entries of the
/// image it hides. The subtrees are sorted and must be disjoint.
pub fn prepare_direct(
    tree: &mut StagingTree,
    direct: &[DirectSubtree],
) -> Result<Vec<(String, Metadata, u64)>> {
    let mut sorted = direct.to_vec();
    sorted.sort_by(|a, b| a.path.as_bytes().cmp(b.path.as_bytes()));
    let paths: Vec<String> = sorted.iter().map(|d| d.path.clone()).collect();
    check_direct(&paths).map_err(|error| {
        InputSnafu {
            detail: format!("direct subtrees: {error}"),
        }
        .build()
    })?;
    let mut out = Vec::with_capacity(sorted.len());
    for subtree in sorted {
        let components = split_path(subtree.path.as_bytes())?;
        let mut dir = tree.root();
        let mut made = false;
        for (i, name) in components.iter().enumerate() {
            let last = i + 1 == components.len();
            dir = match tree.lookup(dir, name) {
                Some(id) => match &tree.node(id)?.kind {
                    NodeKind::Directory(_) => id,
                    NodeKind::Symlink(_) => {
                        return refuse(
                            "a direct subtree",
                            format!("`{}` passes through a symbolic link", subtree.path),
                        );
                    }
                    _ => {
                        return refuse(
                            "a direct subtree",
                            format!("`{}` is not a directory in the image", subtree.path),
                        );
                    }
                },
                None => {
                    let meta = match (last, subtree.owner) {
                        (true, Some((uid, gid, mode))) => Metadata {
                            uid,
                            gid,
                            ..Metadata::with_mode(mode)
                        },
                        _ => Metadata::with_mode(0o755),
                    };
                    let id = tree.add(Node::new(meta, NodeKind::Directory(BTreeMap::new())))?;
                    tree.attach(dir, name, id)?;
                    made = last;
                    id
                }
            };
        }
        let image_meta = tree.node(dir)?.meta.clone();
        let meta = match subtree.owner {
            Some((uid, gid, mode)) => Metadata {
                uid,
                gid,
                mtime: image_meta.mtime,
                mtime_nsec: image_meta.mtime_nsec,
                ..Metadata::with_mode(mode)
            },
            None if !made => Metadata {
                xattrs: BTreeMap::new(),
                ..image_meta
            },
            None => Metadata::with_mode(0o755),
        };
        let hidden = count_under(tree, dir)?;
        out.push((subtree.path, meta, hidden));
    }
    Ok(out)
}

fn count_under(tree: &StagingTree, dir: crate::tree::NodeId) -> Result<u64> {
    let mut count = 0;
    let mut pending = vec![dir];
    while let Some(id) = pending.pop() {
        if let Some(entries) = tree.entries_of(id) {
            for child in entries.values() {
                count += 1;
                if tree.node(*child)?.kind.is_dir() {
                    pending.push(*child);
                }
            }
        }
    }
    Ok(count)
}

/// One EROFS image of a root, written and checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerImage {
    /// Where it is.
    pub path: PathBuf,
    /// Its role.
    pub role: ImageRole,
    /// Its UUID.
    pub uuid: [u8; 16],
    /// What the writer wrote.
    pub summary: WriteSummary,
    /// The filesystem profile its superblock states.
    pub profile: FilesystemProfile,
}

/// What an overlay root is built from.
#[derive(Debug)]
pub struct OverlayBuild<'a> {
    /// The image's identity (its manifest digest).
    pub input: String,
    /// The image's tree: every layer applied, its loopback names written and its direct
    /// mount points made.
    pub tree: &'a StagingTree,
    /// The explicit base, where the image stands on one.
    pub base: Option<&'a ExplicitBase>,
    /// The direct subtrees with their directories' attributes, ascending.
    pub direct: &'a [(String, Metadata)],
    /// The writable disk's size.
    pub size: u64,
    /// Where the trees' file data is.
    pub store: &'a ContentStore,
}

/// A built overlay root's images, and its writable disk to build.
#[derive(Clone, Debug)]
pub struct OverlayOutput {
    /// The layers, base first.
    pub layers: Vec<LayerImage>,
    /// The image of metadata over two or more layers.
    pub metadata: Option<LayerImage>,
    /// The writable disk.
    pub upper: UpperDisk,
}

/// Builds overlay roots.
#[derive(Clone, Copy, Debug, Default)]
pub struct OverlayRoot;

impl OverlayRoot {
    /// The file name of layer `n` (1 the base) and of the image of metadata.
    pub fn file_name(role: ImageRole) -> String {
        match role {
            ImageRole::Layer(1) => "lower.erofs".to_owned(),
            ImageRole::Layer(n) => format!("layer-{n}.erofs"),
            ImageRole::Metadata => "metadata.erofs".to_owned(),
            ImageRole::Upper => "upper.ext4".to_owned(),
        }
    }

    /// Writes the root's EROFS images into `out` (an existing directory): `lower.erofs`
    /// alone; or, over a base, `lower.erofs` (the base's tree alone), `layer-2.erofs` (what
    /// the image's own layers changed) and `metadata.erofs` over both, checked against them.
    /// An image that changes nothing of its base is the base alone. Answers the images and the
    /// writable disk to build.
    pub fn build_lowers(build: &OverlayBuild<'_>, out: &Path) -> Result<OverlayOutput> {
        let direct_paths: Vec<String> = build.direct.iter().map(|(p, _)| p.clone()).collect();
        let upper = UpperDisk {
            size: build.size,
            root: build.tree.node(build.tree.root())?.meta.clone(),
            direct: build.direct.to_vec(),
            uuid: Recipe::new(build.input.clone(), ImageRole::Upper, &direct_paths).uuid(),
        };
        upper.validate()?;
        let Some(base) = build.base else {
            let recipe = Recipe::new(build.input.clone(), ImageRole::Layer(1), &direct_paths);
            let layer = write_layer(build.tree, build.store, &recipe, 0, Vec::new(), out)?;
            return Ok(OverlayOutput {
                layers: vec![layer],
                metadata: None,
                upper,
            });
        };
        let base_recipe = Recipe::new(base.identity.clone(), ImageRole::Layer(1), &[]);
        let base_layer = write_layer(&base.tree, build.store, &base_recipe, 0, Vec::new(), out)?;
        let skip: Vec<Vec<Vec<u8>>> = direct_paths
            .iter()
            .map(|p| split_path(p.as_bytes()))
            .collect::<Result<_>>()?;
        let Some(diff) = diff_from_base(&base.tree, build.tree, &skip)? else {
            return Ok(OverlayOutput {
                layers: vec![base_layer],
                metadata: None,
                upper,
            });
        };
        let own_recipe = Recipe::new(build.input.clone(), ImageRole::Layer(2), &direct_paths);
        let own_layer = write_layer(&diff, build.store, &own_recipe, 0, Vec::new(), out)?;
        let layers = vec![base_layer, own_layer];
        let paths: Vec<PathBuf> = layers.iter().map(|layer| layer.path.clone()).collect();
        let metadata = write_metadata(&build.input, &direct_paths, &paths, build.store, out)?;
        Ok(OverlayOutput {
            layers,
            metadata: Some(metadata),
            upper,
        })
    }
}

/// Writes an image of metadata over `layers` (the layers' image files, base first) into `out`,
/// and checks it against them.
pub(crate) fn write_metadata(
    input: &str,
    direct: &[String],
    layers: &[PathBuf],
    store: &ContentStore,
    out: &Path,
) -> Result<LayerImage> {
    let mut opened = Vec::with_capacity(layers.len());
    let mut trees = Vec::with_capacity(layers.len());
    let mut devices = Vec::with_capacity(layers.len());
    for (i, layer) in layers.iter().enumerate() {
        let image = ErofsImage::open(FileSource::open(layer)?)?;
        let Ok(device) = u16::try_from(i + 1) else {
            return bad_input("more layers than a device table holds");
        };
        trees.push(import_layer(&image, device)?);
        devices.push(DeviceSlot::for_layer(
            &image.superblock().uuid,
            u64::from(image.superblock().blocks),
        ));
        opened.push(image);
    }
    let base_root = opened[0].root()?;
    let build_time = u64::try_from(base_root.mtime).unwrap_or(0);
    let merged = merge_layers(trees)?;
    let recipe = Recipe::new(input, ImageRole::Metadata, direct);
    let metadata = write_layer(&merged, store, &recipe, build_time, devices, out)?;
    let image = ErofsImage::open(FileSource::open(&metadata.path)?)?;
    check_metadata_image(&image, &opened)?;
    if metadata.summary.size > crate::erofs::MAX_METADATA_IMAGE_BYTES {
        return refuse("an image of metadata", "larger than 256 MiB");
    }
    Ok(metadata)
}

/// Writes `tree` as the EROFS image of `recipe` into `out`, then reads its superblock back
/// and checks it against the recipe.
pub(crate) fn write_layer(
    tree: &StagingTree,
    store: &ContentStore,
    recipe: &Recipe,
    build_time: u64,
    devices: Vec<DeviceSlot>,
    out: &Path,
) -> Result<LayerImage> {
    let path = out.join(OverlayRoot::file_name(recipe.role));
    let device_count = devices.len();
    let options = recipe.erofs_options(build_time, devices);
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .context(IoSnafu {
            action: "create the image",
            path: &path,
        })?;
    let mut sink = BufWriter::with_capacity(1 << 20, file);
    let summary = write_image(tree, store, &options, &mut sink, &path)?;
    drop(sink);
    let image = ErofsImage::open(FileSource::open(&path)?)?;
    let profile = recipe.check_erofs(&image, build_time, device_count)?;
    Ok(LayerImage {
        path,
        role: recipe.role,
        uuid: options.uuid,
        summary,
        profile,
    })
}

#[cfg(test)]
#[path = "overlay.test.rs"]
mod tests;
