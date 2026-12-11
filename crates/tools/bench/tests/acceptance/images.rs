//! Templates made the way an operator makes them: a local Docker image saved as an OCI layout,
//! images derived from it with a layer of their own, an overlay root built from the layout by
//! `agentrun-oci-template`, and its remote images encoded by `agentrun-remote-image`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::ensure;

const OCI_INDEX: &str = "application/vnd.oci.image.index.v1+json";
const DOCKER_LIST: &str = "application/vnd.docker.distribution.manifest.list.v2+json";
const DOCKER_MANIFEST: &str = "application/vnd.docker.distribution.manifest.v2+json";
/// A unit every EROFS image of a root is padded to.
const PADDING: u64 = 2 << 20;

/// The directory holding `agentrun-oci-template` and `agentrun-remote-image`:
/// `AGENTRUN_ACCEPTANCE_IMAGE_TOOLS`, else the workspace's debug build, built where missing.
pub fn tools_dir() -> Result<PathBuf, String> {
    static DIR: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    DIR.get_or_init(|| {
        let holds = |dir: &Path| {
            ["agentrun-oci-template", "agentrun-remote-image"]
                .iter()
                .all(|tool| dir.join(tool).is_file())
        };
        if let Some(dir) = std::env::var_os("AGENTRUN_ACCEPTANCE_IMAGE_TOOLS") {
            let dir = PathBuf::from(dir);
            ensure!(
                holds(&dir),
                "{} holds no agentrun-oci-template and agentrun-remote-image",
                dir.display()
            );
            return Ok(dir);
        }
        let target = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .parent()
            .ok_or("no target directory")?
            .to_path_buf();
        let dir = target.join("debug");
        if !holds(&dir) {
            let status =
                Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned()))
                    .args(["build", "-q", "-p", "agentrun-image-tools", "--target-dir"])
                    .arg(&target)
                    .current_dir(env!("CARGO_MANIFEST_DIR"))
                    .status()
                    .map_err(|e| format!("build the image tools: {e}"))?;
            ensure!(status.success(), "the image tools' build failed: {status}");
        }
        ensure!(
            holds(&dir),
            "{} holds no image tools after their build",
            dir.display()
        );
        Ok(dir)
    })
    .clone()
}

/// Runs image tool `tool` with `args`; answers its JSON report.
fn run_tool(tool: &str, args: &[String]) -> Result<Value, String> {
    let program = tools_dir()?.join(tool);
    let output = Command::new(&program)
        .args(args)
        .output()
        .map_err(|e| format!("{}: {e}", program.display()))?;
    ensure!(
        output.status.success(),
        "{tool} {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    serde_json::from_slice(&output.stdout).map_err(|e| format!("{tool}'s report: {e}"))
}

fn sha256(bytes: &[u8]) -> String {
    format!("sha256:{}", hex::encode(Sha256::digest(bytes)))
}

/// An OCI image layout on disk.
pub struct Layout {
    pub dir: PathBuf,
}

/// An image of a layout: its manifest, the manifest's media type, and its configuration.
pub struct Image {
    pub manifest: Value,
    pub media_type: String,
    pub config: Value,
}

impl Layout {
    /// Saves local Docker image `image` as a layout at `dir`; pulls nothing.
    pub fn save(image: &str, dir: &Path) -> Result<Layout, String> {
        let docker = |args: &[&str]| -> Result<(), String> {
            let output = Command::new("docker")
                .args(args)
                .output()
                .map_err(|e| format!("docker: {e}"))?;
            ensure!(
                output.status.success(),
                "docker {args:?}: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
            Ok(())
        };
        docker(&["image", "inspect", image])
            .map_err(|e| format!("{e}; the scenario pulls no image: docker pull {image}"))?;
        let archive = dir.with_extension("tar");
        docker(&["save", "-o", &archive.display().to_string(), image])?;
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let status = Command::new("tar")
            .arg("-xf")
            .arg(&archive)
            .arg("-C")
            .arg(dir)
            .status()
            .map_err(|e| format!("tar: {e}"))?;
        ensure!(status.success(), "tar -xf {} failed", archive.display());
        let _ = std::fs::remove_file(&archive);
        ensure!(
            dir.join("index.json").is_file() && dir.join("oci-layout").is_file(),
            "docker saved no OCI layout of {image}: Docker 25 or later saves one"
        );
        Ok(Layout {
            dir: dir.to_path_buf(),
        })
    }

    fn blob(&self, digest: &str) -> PathBuf {
        self.dir.join("blobs").join(digest.replacen(':', "/", 1))
    }

    fn read(&self, digest: &str) -> Result<Value, String> {
        let path = self.blob(digest);
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Writes `bytes` as a blob; answers its digest.
    fn write(&self, bytes: &[u8]) -> Result<String, String> {
        let digest = sha256(bytes);
        let path = self.blob(&digest);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(digest)
    }

    fn index(&self) -> Result<Value, String> {
        let path = self.dir.join("index.json");
        serde_json::from_slice(
            &std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?,
        )
        .map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The image the index names `reference` (by its ref name), or its only image: an index is
    /// followed, up to four levels, to the host platform's manifest whose blob exists.
    pub fn image(&self, reference: Option<&str>) -> Result<Image, String> {
        let arch = if cfg!(target_arch = "aarch64") {
            "arm64"
        } else {
            "amd64"
        };
        let index = self.index()?;
        let entries = index["manifests"].as_array().cloned().unwrap_or_default();
        let mut entry = match reference {
            Some(name) => entries
                .iter()
                .find(|entry| {
                    entry["annotations"]["org.opencontainers.image.ref.name"] == json!(name)
                        || entry["annotations"]["io.containerd.image.name"]
                            .as_str()
                            .is_some_and(|full| full.ends_with(name))
                })
                .cloned()
                .ok_or_else(|| format!("the layout names no image {name}"))?,
            None => entries
                .first()
                .cloned()
                .ok_or("the layout's index is empty")?,
        };
        for _ in 0..4 {
            let media = entry["mediaType"].as_str().unwrap_or_default().to_owned();
            let digest = entry["digest"]
                .as_str()
                .ok_or("an index entry names no digest")?;
            let document = self.read(digest)?;
            let media = if media.is_empty() {
                document["mediaType"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned()
            } else {
                media
            };
            if media == OCI_INDEX || media == DOCKER_LIST {
                entry = document["manifests"]
                    .as_array()
                    .and_then(|manifests| {
                        manifests.iter().find(|m| {
                            m["platform"]["os"] == json!("linux")
                                && m["platform"]["architecture"] == json!(arch)
                                && m["digest"].as_str().is_some_and(|d| self.blob(d).is_file())
                        })
                    })
                    .cloned()
                    .ok_or_else(|| format!("the index names no linux/{arch} image held here"))?;
                continue;
            }
            let config = self.read(
                document["config"]["digest"]
                    .as_str()
                    .ok_or("the manifest names no configuration")?,
            )?;
            return Ok(Image {
                manifest: document,
                media_type: media,
                config,
            });
        }
        Err("the layout's index nests over four levels".to_owned())
    }

    /// Names the layout's first image `name` too.
    pub fn tag(&self, name: &str) -> Result<(), String> {
        let mut index = self.index()?;
        let mut entry = index["manifests"]
            .as_array()
            .and_then(|manifests| manifests.first())
            .cloned()
            .ok_or("the layout's index is empty")?;
        entry["annotations"] = json!({"org.opencontainers.image.ref.name": name});
        if let Some(manifests) = index["manifests"].as_array_mut() {
            manifests.push(entry);
        }
        std::fs::write(
            self.dir.join("index.json"),
            serde_json::to_vec(&index).map_err(|e| e.to_string())?,
        )
        .map_err(|e| format!("the layout's index: {e}"))
    }

    /// Adds image `name`: the image `base` names with `layer` over it, its configuration
    /// changed by `change`.
    pub fn derive(
        &self,
        base: Option<&str>,
        name: &str,
        layer: &Layer,
        change: impl FnOnce(&mut Value),
    ) -> Result<(), String> {
        let image = self.image(base)?;
        let bytes = layer.tar()?;
        let layer_digest = self.write(&bytes)?;
        let mut config = image.config;
        if let Some(ids) = config["rootfs"]["diff_ids"].as_array_mut() {
            ids.push(json!(layer_digest));
        }
        if let Some(history) = config["history"].as_array_mut() {
            history.push(json!({"created": "2023-11-14T22:13:20Z", "created_by": format!("agentrun acceptance {name}")}));
        }
        if !config["config"].is_object() {
            config["config"] = json!({});
        }
        change(&mut config["config"]);
        let config_bytes = serde_json::to_vec(&config).map_err(|e| e.to_string())?;
        let config_digest = self.write(&config_bytes)?;
        let docker = image.media_type == DOCKER_MANIFEST;
        let mut manifest = image.manifest;
        manifest["config"]["digest"] = json!(config_digest);
        manifest["config"]["size"] = json!(config_bytes.len());
        if let Some(layers) = manifest["layers"].as_array_mut() {
            layers.push(json!({
                "mediaType": if docker {
                    "application/vnd.docker.image.rootfs.diff.tar"
                } else {
                    "application/vnd.oci.image.layer.v1.tar"
                },
                "digest": layer_digest,
                "size": bytes.len()
            }));
        }
        let manifest_bytes = serde_json::to_vec(&manifest).map_err(|e| e.to_string())?;
        let manifest_digest = self.write(&manifest_bytes)?;
        let mut index = self.index()?;
        if let Some(manifests) = index["manifests"].as_array_mut() {
            manifests.push(json!({
                "mediaType": image.media_type,
                "digest": manifest_digest,
                "size": manifest_bytes.len(),
                "annotations": {"org.opencontainers.image.ref.name": name}
            }));
        }
        std::fs::write(
            self.dir.join("index.json"),
            serde_json::to_vec(&index).map_err(|e| e.to_string())?,
        )
        .map_err(|e| format!("the layout's index: {e}"))
    }
}

/// One entry of a layer.
pub enum Entry {
    File {
        bytes: Vec<u8>,
        mode: u32,
    },
    /// The base's entry of this name is removed.
    Whiteout,
}

/// A layer of entries, written as a root-owned ustar archive.
#[derive(Default)]
pub struct Layer {
    pub entries: Vec<(String, Entry)>,
}

impl Layer {
    pub fn file(mut self, path: &str, text: &str, mode: u32) -> Layer {
        self.entries.push((
            path.to_owned(),
            Entry::File {
                bytes: text.as_bytes().to_vec(),
                mode,
            },
        ));
        self
    }

    pub fn whiteout(mut self, path: &str) -> Layer {
        self.entries.push((path.to_owned(), Entry::Whiteout));
        self
    }

    pub fn tar(&self) -> Result<Vec<u8>, String> {
        let mut builder = tar::Builder::new(Vec::new());
        let mut made = std::collections::BTreeSet::new();
        let header = |kind: tar::EntryType, size: u64, mode: u32| {
            let mut header = tar::Header::new_ustar();
            header.set_entry_type(kind);
            header.set_size(size);
            header.set_mode(mode);
            header.set_uid(0);
            header.set_gid(0);
            header.set_mtime(1_700_000_000);
            header
        };
        for (path, entry) in &self.entries {
            let path = path.trim_start_matches('/');
            let parts: Vec<&str> = path.split('/').collect();
            for depth in 1..parts.len() {
                let dir = format!("{}/", parts[..depth].join("/"));
                if made.insert(dir.clone()) {
                    let mut head = header(tar::EntryType::Directory, 0, 0o755);
                    builder
                        .append_data(&mut head, &dir, std::io::empty())
                        .map_err(|e| format!("a layer's directory: {e}"))?;
                }
            }
            match entry {
                Entry::File { bytes, mode } => {
                    let mut head = header(tar::EntryType::Regular, bytes.len() as u64, *mode);
                    builder
                        .append_data(&mut head, path, bytes.as_slice())
                        .map_err(|e| format!("a layer's file: {e}"))?;
                }
                Entry::Whiteout => {
                    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
                    let whiteout = if dir.is_empty() {
                        format!(".wh.{name}")
                    } else {
                        format!("{dir}/.wh.{name}")
                    };
                    let mut head = header(tar::EntryType::Regular, 0, 0o644);
                    builder
                        .append_data(&mut head, whiteout, std::io::empty())
                        .map_err(|e| format!("a layer's whiteout: {e}"))?;
                }
            }
        }
        builder.into_inner().map_err(|e| format!("a layer: {e}"))
    }
}

/// A root `agentrun-oci-template` built.
pub struct Produced {
    pub report: Value,
    pub output: PathBuf,
}

impl Produced {
    /// The EROFS layers, base first.
    pub fn layers(&self) -> Vec<PathBuf> {
        self.report["layers"]
            .as_array()
            .map(|layers| {
                layers
                    .iter()
                    .filter_map(|layer| layer["file"].as_str())
                    .map(|file| self.output.join(file))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn metadata(&self) -> Option<PathBuf> {
        self.report["metadata"]["file"]
            .as_str()
            .map(|file| self.output.join(file))
    }

    pub fn upper(&self) -> Result<PathBuf, String> {
        self.report["upper"]["file"]
            .as_str()
            .map(|file| self.output.join(file))
            .ok_or_else(|| format!("the build names no upper: {}", self.report["upper"]))
    }

    /// Every EROFS image is whole 2 MiB units.
    pub fn check_padding(&self) -> Result<(), String> {
        for image in self.layers().into_iter().chain(self.metadata()) {
            let size = std::fs::metadata(&image)
                .map_err(|e| format!("{}: {e}", image.display()))?
                .len();
            ensure!(
                size % PADDING == 0,
                "{} is {size} bytes: not whole 2 MiB units",
                image.display()
            );
        }
        Ok(())
    }
}

/// Builds the overlay root of image `reference` of `layout` into `output`.
pub fn produce(
    layout: &Layout,
    reference: &str,
    base: Option<&str>,
    size: &str,
    direct: Option<&str>,
    output: &Path,
) -> Result<Produced, String> {
    let mut args = vec![
        "--layout".to_owned(),
        layout.dir.display().to_string(),
        "--reference".to_owned(),
        reference.to_owned(),
        "--size".to_owned(),
        size.to_owned(),
        "--output".to_owned(),
        output.display().to_string(),
    ];
    if let Some(base) = base {
        args.extend(["--base".to_owned(), base.to_owned()]);
    }
    if let Some(direct) = direct {
        args.extend(["--direct".to_owned(), direct.to_owned()]);
    }
    let report = run_tool("agentrun-oci-template", &args)?;
    Ok(Produced {
        report,
        output: output.to_path_buf(),
    })
}

/// The remote images of a root: a complete-local origin directory and the upper's digest.
pub struct Encoded {
    pub out: PathBuf,
    pub manifest_digest: String,
}

impl Encoded {
    /// The upper's manifest.
    pub fn manifest(&self) -> PathBuf {
        self.out.join(&self.manifest_digest)
    }
}

/// Encodes `produced`'s root for `tenant` into `out`.
pub fn encode(
    produced: &Produced,
    direct: Option<&str>,
    out: &Path,
    tenant: &str,
) -> Result<Encoded, String> {
    let mut args = Vec::new();
    for layer in produced.layers() {
        args.extend(["--layer".to_owned(), layer.display().to_string()]);
    }
    if let Some(metadata) = produced.metadata() {
        args.extend(["--metadata".to_owned(), metadata.display().to_string()]);
    }
    args.extend([
        "--upper".to_owned(),
        produced.upper()?.display().to_string(),
    ]);
    if let Some(direct) = direct {
        args.extend(["--direct".to_owned(), direct.to_owned()]);
    }
    args.extend([
        "--out".to_owned(),
        out.display().to_string(),
        "--tenant".to_owned(),
        tenant.to_owned(),
    ]);
    let mut full = vec!["encode-overlay".to_owned()];
    full.extend(args);
    let report = run_tool("agentrun-remote-image", &full)?;
    let manifest_digest = report["manifest_digest"]
        .as_str()
        .ok_or_else(|| format!("the encode names no manifest: {report}"))?
        .to_owned();
    Ok(Encoded {
        out: out.to_path_buf(),
        manifest_digest,
    })
}
