//! `agentrun`: the tenant's and the operator's command line over the public API, built on the
//! Rust SDK.

#![forbid(unsafe_code)]

mod cli;
mod commands;
mod desktop;
mod error;
mod logs;
mod output;
mod terminal;

use std::io::Write;
use std::process::ExitCode;
use std::time::Duration;

use agentrun_allocator as _;
use clap::Parser;

use crate::cli::Cli;
use crate::commands::Outcome;
use crate::output::Format;

fn main() -> ExitCode {
    let cli = Cli::parse();
    let format = cli.global.output;
    let _logs = match logs::init(cli.global.verbose) {
        Ok(guard) => guard,
        Err(error) => {
            eprintln!("{}", error::report(&error));
            return ExitCode::from(error::exit_status(&error));
        }
    };
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("error: cannot start the runtime: {error}");
            return ExitCode::from(1);
        }
    };
    let outcome = runtime.block_on(commands::run(&cli));
    // A read of standard input may still be pending on a blocking thread; nothing waits for it.
    runtime.shutdown_timeout(Duration::from_millis(100));
    let status = match outcome {
        Ok(Outcome::Print(output)) => {
            let mut stdout = std::io::stdout().lock();
            // A closed pipe on the reading side is not this command's failure.
            let _ = stdout.write_all(output.render(format).as_bytes());
            let _ = stdout.flush();
            0
        }
        Ok(Outcome::Exit(status)) => status,
        Err(error) => {
            match format {
                Format::Json => eprintln!("{}", error::error_json(&error)),
                Format::Text => eprintln!("{}", error::report(&error)),
            }
            error::exit_status(&error)
        }
    };
    ExitCode::from(status)
}
