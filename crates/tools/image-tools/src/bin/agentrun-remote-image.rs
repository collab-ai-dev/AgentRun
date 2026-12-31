//! `agentrun-remote-image`: makes a template readable lazily, encoding its images as remote
//! images into a directory that is a complete-local origin.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;

use agentrun_allocator as _;
use agentrun_identity::{ContentDigest, TenantId};
use agentrun_image_builder::ObjectCompression;
use agentrun_image_tools::cli::{print_json, runtime, runtime_text};
use agentrun_image_tools::disk::{DiskEncode, encode_whole_disk, parse_disk_runtime};
use agentrun_image_tools::encode::{
    OverlayEncode, Owner, encode_disk, encode_overlay, inspect, parse_runtime,
};
use agentrun_image_tools::publish::{PublishRequest, publish, read_origin};
use agentrun_image_tools::qcow2;
use agentrun_image_tools::tools::{KernelInput, PublishTools, publish_tools};
use agentrun_image_tools::{Result, ToolError};
use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "agentrun-remote-image",
    about = "Encodes a template's images as remote images"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// A manifest per layer, one for the image of metadata over two or more, and the upper's
    /// naming them; the upper is the template.
    EncodeOverlay(OverlayArgs),
    /// One layer over an all-zero base: a plain ext4 disk, for comparing readers.
    Encode(DiskArgs),
    /// Checks the partition table of a Windows or macOS guest's raw disk and encodes the disk as
    /// one layer over an all-zero base; the disk is the template.
    EncodeDisk(WholeDiskArgs),
    /// Joins the parts of a qcow2 image, each checked against its SHA-256, checks the whole, and
    /// writes it as a new read-only file.
    ImportQcow2(ImportArgs),
    /// The checks of an import on a file that is there: before it becomes the backing file of an
    /// image's preparation.
    VerifyQcow2(VerifyArgs),
    /// What a manifest binds, without reading objects.
    Inspect(InspectArgs),
    /// Uploads a template's objects to a durable origin, bottom up, and prints the
    /// registration body.
    Publish(PublishArgs),
    /// Hashes each tools image and guest kernel against its attestation, uploads it to a durable
    /// origin under its content name, and prints the body of a tools release's stage.
    PublishTools(PublishToolsArgs),
}

#[derive(Debug, Args)]
struct Encoding {
    /// The owning tenant of the images.
    #[arg(long)]
    tenant: String,
    /// Every tenant of the cell may read the images.
    #[arg(long)]
    published: bool,
    /// How layer files are stored: `lz4`, `zstd:N` (N from 1 to 22) or `none`.
    #[arg(long, default_value = "lz4")]
    object_compression: String,
    /// The ZFile block size, KiB.
    #[arg(long, default_value_t = 16)]
    zfile_block_kib: u32,
}

impl Encoding {
    fn owner(&self) -> Result<Owner> {
        let tenant = TenantId::parse(&self.tenant)
            .map_err(|error| agentrun_image_tools::cli::invalid_text("--tenant", &error))?;
        Ok(Owner {
            tenant,
            published: self.published,
        })
    }

    fn compression(&self) -> Result<ObjectCompression> {
        agentrun_image_tools::cli::compression(&self.object_compression, self.zfile_block_kib)
    }
}

#[derive(Debug, Args)]
struct OverlayArgs {
    /// An EROFS layer, base first (1 to 4).
    #[arg(long = "layer", required = true)]
    layers: Vec<PathBuf>,
    /// The image of metadata over two or more layers.
    #[arg(long)]
    metadata: Option<PathBuf>,
    /// The writable disk.
    #[arg(long)]
    upper: PathBuf,
    /// A direct subtree's path.
    #[arg(long)]
    direct: Vec<String>,
    /// The runtime of a root that is not Linux's default, as JSON or a file of it.
    #[arg(long)]
    runtime: Option<String>,
    /// The output directory: a complete-local origin.
    #[arg(long)]
    out: PathBuf,
    #[command(flatten)]
    encoding: Encoding,
}

#[derive(Debug, Args)]
struct DiskArgs {
    /// The disk image.
    #[arg(long)]
    image: PathBuf,
    /// The output directory: a complete-local origin.
    #[arg(long)]
    out: PathBuf,
    #[command(flatten)]
    encoding: Encoding,
}

#[derive(Debug, Args)]
struct WholeDiskArgs {
    #[command(flatten)]
    disk: DiskArgs,
    /// The guest's runtime, as JSON or a file of it: its platform, its firmware by content, its
    /// disk's sectors and, for macOS, the shape its firmware tables were fitted for.
    #[arg(long)]
    runtime: String,
}

#[derive(Debug, Args)]
struct ImportArgs {
    /// The parts' checksums, as `sha256sum` writes them: one line for each part.
    #[arg(long)]
    checksums: PathBuf,
    /// The SHA-256 of the whole image, as 64 hex digits.
    #[arg(long)]
    sha256: String,
    /// The image to write; an existing file is never replaced.
    #[arg(long)]
    out: PathBuf,
    /// The `qemu-img` that checks the image's own tables.
    #[arg(long, default_value = "qemu-img")]
    qemu_img: PathBuf,
    /// The parts, in order.
    #[arg(required = true)]
    parts: Vec<PathBuf>,
}

#[derive(Debug, Args)]
struct VerifyArgs {
    /// The image, which must be read-only.
    #[arg(long)]
    image: PathBuf,
    /// Its SHA-256, as 64 hex digits.
    #[arg(long)]
    sha256: String,
    /// The `qemu-img` that checks the image's own tables.
    #[arg(long, default_value = "qemu-img")]
    qemu_img: PathBuf,
}

#[derive(Debug, Args)]
struct PublishArgs {
    /// The directory an encode wrote.
    #[arg(long)]
    dir: PathBuf,
    /// The durable origin's configuration (TOML, tagged by `kind`).
    #[arg(long)]
    origin: PathBuf,
    /// The template's manifest digest: the upper's, as the encode printed it.
    #[arg(long)]
    manifest: String,
    /// The backend the registration names.
    #[arg(long)]
    backend: Option<String>,
}

#[derive(Debug, Args)]
struct PublishToolsArgs {
    /// The durable origin's configuration (TOML, tagged by `kind`).
    #[arg(long)]
    origin: PathBuf,
    /// A tools drive or agent disk, with `<file>.manifest` beside it.
    #[arg(long = "image", required = true)]
    images: Vec<PathBuf>,
    /// A guest kernel as `<firecracker|cloud-hv>:<x86_64|aarch64>:<file>`, with
    /// `<file>.manifest` beside it.
    #[arg(long = "kernel")]
    kernels: Vec<String>,
}

#[derive(Debug, Args)]
struct InspectArgs {
    /// The manifest file.
    #[arg(long)]
    manifest: PathBuf,
}

fn run(cli: Cli) -> Result<()> {
    match cli.command {
        Command::EncodeOverlay(args) => {
            let runtime = match &args.runtime {
                Some(text) => Some(parse_runtime(&runtime_text(text)?)?),
                None => None,
            };
            let report = encode_overlay(&OverlayEncode {
                layers: args.layers,
                metadata: args.metadata,
                upper: args.upper,
                direct: args.direct,
                runtime,
                out: args.out,
                owner: args.encoding.owner()?,
                compression: args.encoding.compression()?,
            })?;
            print_json(&report)
        }
        Command::Encode(args) => {
            let report = encode_disk(
                &args.image,
                &args.out,
                args.encoding.owner()?,
                args.encoding.compression()?,
            )?;
            print_json(&report)
        }
        Command::EncodeDisk(args) => {
            let report = encode_whole_disk(&DiskEncode {
                runtime: parse_disk_runtime(&runtime_text(&args.runtime)?)?,
                owner: args.disk.encoding.owner()?,
                compression: args.disk.encoding.compression()?,
                image: args.disk.image,
                out: args.disk.out,
            })?;
            print_json(&report)
        }
        Command::ImportQcow2(args) => {
            let expected = qcow2::digest("--sha256", &args.sha256)?;
            qcow2::import(
                &args.parts,
                &args.checksums,
                expected,
                &args.out,
                &args.qemu_img,
            )
        }
        Command::VerifyQcow2(args) => {
            let expected = qcow2::digest("--sha256", &args.sha256)?;
            qcow2::verify(&args.image, expected, &args.qemu_img)
        }
        Command::Inspect(args) => print_json(&inspect(&args.manifest)?),
        Command::Publish(args) => {
            let manifest = ContentDigest::parse(&args.manifest)
                .map_err(|error| agentrun_image_tools::cli::invalid_text("--manifest", &error))?;
            let request = PublishRequest {
                dir: args.dir,
                origin: read_origin(&args.origin)?,
                manifest,
                backend: args.backend,
            };
            let registration = runtime()?.block_on(publish(&request))?;
            print_json(&registration)
        }
        Command::PublishTools(args) => {
            let request = PublishTools {
                origin: read_origin(&args.origin)?,
                images: args.images,
                kernels: args
                    .kernels
                    .iter()
                    .map(|text| KernelInput::parse(text))
                    .collect::<Result<_>>()?,
            };
            let stage = runtime()?.block_on(publish_tools(&request))?;
            print_json(&stage)
        }
    }
}

fn main() -> ExitCode {
    let outcome: std::result::Result<(), ToolError> = run(Cli::parse());
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("agentrun-remote-image: {error}\n{error:?}");
            ExitCode::FAILURE
        }
    }
}
