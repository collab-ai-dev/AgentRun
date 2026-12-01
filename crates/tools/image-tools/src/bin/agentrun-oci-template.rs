//! `agentrun-oci-template`: an image of an OCI layout as a template's overlay root, and the
//! pull that makes such a layout from a registry.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use agentrun_allocator as _;
use agentrun_image_tools::cli::{missing, parse_direct, parse_size, print_json, runtime};
use agentrun_image_tools::oci::PlatformSpec;
use agentrun_image_tools::registry::{ImageReference, PullOptions, pull};
use agentrun_image_tools::template::{TemplateOptions, UpperMode, build_template};
use agentrun_image_tools::{Result, ToolError};
use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "agentrun-oci-template",
    about = "Builds a template's overlay root from an image of an OCI layout",
    args_conflicts_with_subcommands = true,
    subcommand_negates_reqs = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    #[command(flatten)]
    build: BuildArgs,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Pulls an image from a registry into a new OCI layout.
    Pull(PullArgs),
}

#[derive(Debug, Args)]
struct BuildArgs {
    /// The OCI image layout.
    #[arg(long, required = true)]
    layout: Option<PathBuf>,
    /// The image in the layout: a name its index annotates, or a digest.
    #[arg(long)]
    reference: Option<String>,
    /// The platform of a multi-platform image (the host's by default).
    #[arg(long)]
    platform: Option<String>,
    /// The writable disk's size: whole 4,096-byte blocks (K, M, G, T suffixes).
    #[arg(long, required = true)]
    size: Option<String>,
    /// A direct subtree: PATH[:UID:GID:MODE].
    #[arg(long)]
    direct: Vec<String>,
    /// An image of the layout whose layers start this image's layers.
    #[arg(long)]
    base: Option<String>,
    /// A new directory for the images.
    #[arg(long, required = true)]
    output: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct PullArgs {
    /// The image: [registry/]repository[:tag][@sha256:...].
    #[arg(long)]
    image: String,
    /// A new directory for the OCI layout.
    #[arg(long)]
    layout: PathBuf,
    /// The platform of a multi-platform image (the host's by default).
    #[arg(long)]
    platform: Option<String>,
    /// Speak plain HTTP to the registry (a local registry only).
    #[arg(long)]
    plain_http: bool,
    /// The bound on a response's head and on each frame of its body, in seconds.
    #[arg(long, default_value_t = 60)]
    timeout_secs: u64,
}

fn platform(text: Option<&str>) -> Result<PlatformSpec> {
    match text {
        Some(text) => PlatformSpec::parse(text),
        None => Ok(PlatformSpec::host()),
    }
}

fn required<T>(value: Option<T>, name: &'static str) -> Result<T> {
    match value {
        Some(value) => Ok(value),
        None => Err(missing(name)),
    }
}

fn build(args: BuildArgs) -> Result<()> {
    let size = parse_size(&required(args.size, "--size")?)?;
    let direct = parse_direct(&args.direct)?;
    let report = build_template(&TemplateOptions {
        layout: required(args.layout, "--layout")?,
        reference: args.reference,
        platform: platform(args.platform.as_deref())?,
        size,
        direct,
        base: args.base,
        output: required(args.output, "--output")?,
        upper: UpperMode::Build,
    })?;
    print_json(&report)
}

fn pull_image(args: PullArgs) -> Result<()> {
    let reference = ImageReference::parse(&args.image)?;
    let options = PullOptions {
        platform: platform(args.platform.as_deref())?,
        plain_http: args.plain_http,
        timeout: Duration::from_secs(args.timeout_secs.max(1)),
    };
    let report = runtime()?.block_on(pull(&reference, &args.layout, &options))?;
    print_json(&report)
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let outcome: std::result::Result<(), ToolError> = match cli.command {
        Some(Command::Pull(args)) => pull_image(args),
        None => build(cli.build),
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("agentrun-oci-template: {error}\n{error:?}");
            ExitCode::FAILURE
        }
    }
}
