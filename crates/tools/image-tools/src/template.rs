//! `agentrun-oci-template`'s build: an image of an OCI layout as a template's overlay root.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use agentrun_image_builder::{
    ContentStore, DirectSubtree, ExplicitBase, LayerImage, Metadata, OverlayBuild, OverlayRoot,
    StagingTree, ensure_loopback_names, prepare_direct,
};
use serde::Serialize;
use snafu::ResultExt;

use crate::error::{BuildSnafu, IoSnafu, Result, invalid};
use crate::layout::{OciLayout, ResolvedImage};
use crate::oci::PlatformSpec;

/// What becomes of the writable disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpperMode {
    /// `upper.ext4`, built with `mkfs.ext4` (Linux).
    Build,
    /// Only the disk's tree, laid out as `upper.tree/`, for a disk built elsewhere.
    TreeOnly,
}

/// A template build's inputs.
#[derive(Clone, Debug)]
pub struct TemplateOptions {
    /// The OCI layout.
    pub layout: PathBuf,
    /// The image in it.
    pub reference: Option<String>,
    /// The platform of a multi-platform image.
    pub platform: PlatformSpec,
    /// The writable disk's size.
    pub size: u64,
    /// The direct subtrees.
    pub direct: Vec<DirectSubtree>,
    /// An image of the layout whose layers start the image's.
    pub base: Option<String>,
    /// A new directory for the images.
    pub output: PathBuf,
    /// What becomes of the writable disk.
    pub upper: UpperMode,
}

/// One built EROFS image in the report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ImageReport {
    /// Its file in the output.
    pub file: String,
    /// Its role.
    pub role: String,
    /// Its UUID.
    pub uuid: String,
    /// Its size.
    pub size: u64,
    /// Its inodes.
    pub inodes: u64,
    /// The bytes of its metadata prefix.
    pub metadata_bytes: u64,
}

/// The writable disk in the report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct UpperReport {
    /// The disk's file, where it was built.
    pub file: Option<String>,
    /// The disk's tree, where only it was laid out.
    pub tree: Option<String>,
    /// Its UUID.
    pub uuid: String,
    /// Its size.
    pub size: u64,
}

/// A direct subtree in the report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DirectReport {
    /// Its path.
    pub path: String,
    /// The directory's owner.
    pub uid: u32,
    /// Its group.
    pub gid: u32,
    /// Its mode, octal.
    pub mode: String,
    /// Entries of the image under the path, which the subtree hides.
    pub hidden_entries: u64,
}

/// The base in the report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BaseReport {
    /// The base's manifest digest.
    pub manifest_digest: String,
    /// Its layers: the image's first.
    pub layers: usize,
}

/// A start an operator may copy into a template's registration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StartSuggestion {
    /// The entrypoint and command.
    pub argv: Vec<String>,
    /// The environment.
    pub env: BTreeMap<String, String>,
    /// The working directory.
    pub cwd: Option<String>,
    /// The user.
    pub user: Option<String>,
}

/// The JSON report of a build.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TemplateReport {
    /// The root's layout: `overlay`.
    pub format: &'static str,
    /// The template's root: the writable disk.
    pub root: String,
    /// The writable disk's size.
    pub size: u64,
    /// The image's manifest digest.
    pub manifest_digest: String,
    /// The image's platform.
    pub platform: String,
    /// The EROFS layers, base first.
    pub layers: Vec<ImageReport>,
    /// The image of metadata, over two or more layers.
    pub metadata: Option<ImageReport>,
    /// The writable disk.
    pub upper: UpperReport,
    /// The entries of the template's tree.
    pub entries: u64,
    /// The image's OCI layers.
    pub image_layers: usize,
    /// The explicit base.
    pub base: Option<BaseReport>,
    /// The image configuration's execution parameters.
    pub config: serde_json::Value,
    /// Which `/etc/hosts` the template holds: `image` or `written`.
    pub hosts: &'static str,
    /// The direct subtrees.
    pub direct: Vec<DirectReport>,
    /// Extended attributes the layers carried that a template cannot.
    pub dropped_xattrs: u64,
    /// A suggested start; the control plane derives none.
    pub start: StartSuggestion,
}

fn image_report(image: &LayerImage) -> ImageReport {
    ImageReport {
        file: file_name(&image.path),
        role: image.role.to_string(),
        uuid: agentrun_image_builder::erofs::uuid_text(&image.uuid),
        size: image.summary.size,
        inodes: image.summary.inodes,
        metadata_bytes: image.summary.metadata_bytes,
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The start an image's configuration suggests: its entrypoint and command (a shell where it
/// names neither), environment, working directory and user.
pub fn suggest_start(config: &serde_json::Value) -> StartSuggestion {
    let strings = |key: &str| -> Vec<String> {
        config
            .get(key)
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut argv = strings("Entrypoint");
    argv.extend(strings("Cmd"));
    argv.retain(|a| !a.is_empty());
    if argv.is_empty() {
        argv.push("/bin/sh".to_owned());
    }
    let mut env = BTreeMap::new();
    for pair in strings("Env").into_iter().take(128) {
        if let Some((key, value)) = pair.split_once('=')
            && !key.is_empty()
        {
            env.insert(key.to_owned(), value.to_owned());
        }
    }
    let text = |key: &str| {
        config
            .get(key)
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    StartSuggestion {
        argv,
        env,
        cwd: text("WorkingDir"),
        user: text("User"),
    }
}

/// Where a build writes before it renames: beside the output, hidden.
fn staging_path(output: &Path) -> PathBuf {
    let name = output
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "template".to_owned());
    output.with_file_name(format!(".{name}.partial"))
}

/// Builds the template: resolves the image (and its base), checks and applies its layers,
/// writes the loopback names, makes the direct mount points, builds the EROFS images and the
/// writable disk into a new output directory, and answers the report. The output is written
/// beside its place and renamed into it once whole; an existing output is never written over.
pub fn build_template(options: &TemplateOptions) -> Result<TemplateReport> {
    if fs::symlink_metadata(&options.output).is_ok() {
        return invalid(
            "the output",
            format!(
                "`{}` exists; a build never writes over it",
                options.output.display()
            ),
        );
    }
    let staging = staging_path(&options.output);
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir(&staging).context(IoSnafu {
        action: "create",
        path: &staging,
    })?;
    match build_into(options, &staging) {
        Ok(report) => {
            fs::rename(&staging, &options.output).context(IoSnafu {
                action: "rename the build into",
                path: &options.output,
            })?;
            Ok(report)
        }
        Err(error) => {
            let _ = fs::remove_dir_all(&staging);
            Err(error)
        }
    }
}

fn build_into(options: &TemplateOptions, staging: &Path) -> Result<TemplateReport> {
    let scratch = staging.join(".scratch");
    fs::create_dir(&scratch).context(IoSnafu {
        action: "create",
        path: &scratch,
    })?;
    let layout = OciLayout::open(&options.layout)?;
    let image = layout.resolve(options.reference.as_deref(), &options.platform)?;
    let mut store = ContentStore::create(&scratch.join("content")).context(BuildSnafu)?;
    let mut dropped = 0;

    let (base, base_image) = match &options.base {
        Some(reference) => {
            let base_image = layout.resolve(Some(reference), &options.platform)?;
            let base = apply_base(&layout, &base_image, &image, &mut store, &mut dropped)?;
            (Some(base), Some(base_image))
        }
        None => (None, None),
    };
    let first = base.as_ref().map_or(0, |b| b.diff_ids.len());
    let mut tree = match &base {
        Some(base) => base.tree.clone(),
        None => StagingTree::new(Metadata::with_mode(0o755)),
    };
    for stats in layout.apply_layers(
        &image,
        first..image.manifest.layers.len(),
        &mut tree,
        &mut store,
    )? {
        dropped += stats.dropped_xattrs;
    }
    let hosts = ensure_loopback_names(&mut tree, &mut store).context(BuildSnafu)?;
    let direct = prepare_direct(&mut tree, &options.direct).context(BuildSnafu)?;
    let direct_attrs: Vec<(String, Metadata)> = direct
        .iter()
        .map(|(path, meta, _)| (path.clone(), meta.clone()))
        .collect();
    let entries = tree.walk().context(BuildSnafu)?.len() as u64;
    let input = image.manifest_digest.to_string();
    let built = OverlayRoot::build_lowers(
        &OverlayBuild {
            input: input.clone(),
            tree: &tree,
            base: base.as_ref(),
            direct: &direct_attrs,
            size: options.size,
            store: &store,
        },
        staging,
    )
    .context(BuildSnafu)?;
    drop(store);

    let upper_tree = scratch.join("upper-tree");
    built
        .upper
        .lay_out(&upper_tree, options.upper == UpperMode::Build)
        .context(BuildSnafu)?;
    let upper = match options.upper {
        UpperMode::Build => {
            let file = staging.join(OverlayRoot::file_name(
                agentrun_image_builder::ImageRole::Upper,
            ));
            built.upper.build(&upper_tree, &file).context(BuildSnafu)?;
            UpperReport {
                file: Some(file_name(&file)),
                tree: None,
                uuid: agentrun_image_builder::erofs::uuid_text(&built.upper.uuid),
                size: built.upper.size,
            }
        }
        UpperMode::TreeOnly => {
            let kept = staging.join("upper.tree");
            fs::rename(&upper_tree, &kept).context(IoSnafu {
                action: "keep the disk's tree at",
                path: &kept,
            })?;
            UpperReport {
                file: None,
                tree: Some(file_name(&kept)),
                uuid: agentrun_image_builder::erofs::uuid_text(&built.upper.uuid),
                size: built.upper.size,
            }
        }
    };
    fs::remove_dir_all(&scratch).context(IoSnafu {
        action: "remove",
        path: &scratch,
    })?;

    let config = image
        .config
        .config
        .clone()
        .unwrap_or(serde_json::Value::Null);
    Ok(TemplateReport {
        format: "overlay",
        root: upper
            .file
            .clone()
            .unwrap_or_else(|| OverlayRoot::file_name(agentrun_image_builder::ImageRole::Upper)),
        size: options.size,
        manifest_digest: input,
        platform: image.platform.to_string(),
        layers: built.layers.iter().map(image_report).collect(),
        metadata: built.metadata.as_ref().map(image_report),
        upper,
        entries,
        image_layers: image.manifest.layers.len(),
        base: base_image.map(|b| BaseReport {
            manifest_digest: b.manifest_digest.to_string(),
            layers: b.manifest.layers.len(),
        }),
        start: suggest_start(&config),
        config,
        hosts: hosts.as_str(),
        direct: direct
            .into_iter()
            .map(|(path, meta, hidden)| DirectReport {
                path,
                uid: meta.uid,
                gid: meta.gid,
                mode: format!("{:04o}", meta.mode),
                hidden_entries: hidden,
            })
            .collect(),
        dropped_xattrs: dropped,
    })
}

/// Applies the base's layers, after checking they are the image's first layers by content.
fn apply_base(
    layout: &OciLayout,
    base_image: &ResolvedImage,
    image: &ResolvedImage,
    store: &mut ContentStore,
    dropped: &mut u64,
) -> Result<ExplicitBase> {
    let base = ExplicitBase {
        identity: base_image.manifest_digest.to_string(),
        diff_ids: base_image.diff_ids()?,
        tree: StagingTree::new(Metadata::with_mode(0o755)),
    };
    base.check_prefix(&image.diff_ids()?).context(BuildSnafu)?;
    let mut tree = base.tree.clone();
    for stats in layout.apply_layers(
        base_image,
        0..base_image.manifest.layers.len(),
        &mut tree,
        store,
    )? {
        *dropped += stats.dropped_xattrs;
    }
    Ok(ExplicitBase { tree, ..base })
}

#[cfg(test)]
#[path = "template.test.rs"]
mod tests;
