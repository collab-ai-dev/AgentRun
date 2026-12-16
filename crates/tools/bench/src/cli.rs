//! The command line.

use std::path::PathBuf;

use clap::Parser;

/// The largest buffer a codec cell measures.
const MAX_SIZE: usize = 64 << 20;

/// Runs AgentRun's benches and prints a JSON report.
#[derive(Debug, Parser)]
#[command(name = "agentrun-bench-crc", version)]
pub(crate) struct Args {
    /// A case to run, by its ID; every case when none is named. Repeat for several.
    #[arg(long = "case", value_name = "ID")]
    pub(crate) cases: Vec<String>,

    /// Measured samples in each cell.
    #[arg(long, default_value_t = 30, value_parser = clap::value_parser!(u32).range(1..=1_000_000))]
    pub(crate) samples: u32,

    /// Unmeasured rounds before each cell's samples.
    #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u32).range(0..=1_000_000))]
    pub(crate) warmup: u32,

    /// The buffer sizes of the codec cells, in bytes, separated by commas.
    #[arg(long, value_delimiter = ',', default_values_t = [4096usize, 65536, 1 << 20], value_parser = parse_size)]
    pub(crate) sizes: Vec<usize>,

    /// The operator attests that this host runs nothing else for the run.
    #[arg(long)]
    pub(crate) exclusive_host: bool,

    /// Fails the run unless its authority is `exclusive`.
    #[arg(long)]
    pub(crate) require_authoritative: bool,

    /// The commit the run is at; read from git when not given.
    #[arg(long, value_name = "SHA")]
    pub(crate) commit: Option<String>,

    /// Writes the report to this file instead of standard output.
    #[arg(long, value_name = "FILE")]
    pub(crate) output: Option<PathBuf>,

    /// Lists the cases, one per line (ID and name), and exits.
    #[arg(long)]
    pub(crate) list: bool,
}

fn parse_size(text: &str) -> Result<usize, String> {
    let size: usize = text
        .trim()
        .parse()
        .map_err(|_| format!("`{text}` is not a size in bytes"))?;
    if size == 0 || size > MAX_SIZE {
        return Err(format!("a size is 1 to {MAX_SIZE} bytes"));
    }
    Ok(size)
}

#[cfg(test)]
#[path = "cli.test.rs"]
mod tests;
