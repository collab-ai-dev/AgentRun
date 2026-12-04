//! `agentrun-codegen`: protobuf code generation behind `npm run codegen`, and the vector copy
//! check.
//!
//! ```text
//! agentrun-codegen write             generate every wire crate's code and its manifest
//! agentrun-codegen check             regenerate into a temporary directory and compare
//! agentrun-codegen vectors           check the vector copy against its manifest
//! agentrun-codegen protobuf-vectors  check every protobuf vector through the schemas alone
//! ```
//!
//! `--root <dir>` names the repository root; the default is the one this binary was built from.

#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::ExitCode;

use agentrun_codegen::protobuf_vectors::check_protobuf_vectors;
use agentrun_codegen::vectors::VectorCopy;
use agentrun_codegen::{Error, Result, default_root, output};

const USAGE: &str = "agentrun-codegen <write|check|vectors|protobuf-vectors> [--root <dir>]";

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            eprintln!("{error:?}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Vec<String>) -> Result<()> {
    let mut command = None;
    let mut root = None;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--root" => {
                let dir = args.next().ok_or_else(|| Error::usage(USAGE))?;
                root = Some(PathBuf::from(dir));
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            _ if command.is_none() => command = Some(arg),
            _ => return Err(Error::usage(USAGE)),
        }
    }
    let root = root.unwrap_or_else(default_root);
    match command.as_deref() {
        Some("write") => {
            let report = output::write(&root)?;
            for path in &report.written {
                println!("wrote {}", path.display());
            }
            for path in &report.removed {
                println!("removed {}", path.display());
            }
            if report.written.is_empty() && report.removed.is_empty() {
                println!("the generated code is up to date");
            }
        }
        Some("check") => {
            let files = output::check(&root)?;
            println!("the generated code matches its inputs ({files} files)");
        }
        Some("vectors") => {
            let files = VectorCopy::new(&root).verify()?;
            println!("the vector copy matches its manifest ({files} files)");
        }
        Some("protobuf-vectors") => {
            let report = check_protobuf_vectors(&root)?;
            println!(
                "{} protobuf vectors decode and encode, {} are refused, over {} files",
                report.decoded,
                report.refused,
                report.files.len()
            );
        }
        _ => return Err(Error::usage(USAGE)),
    }
    Ok(())
}
