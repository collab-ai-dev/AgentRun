//! The entry of `agentrun-sentry-oci`, the OCI runtime that containerd's runc shim drives.

#![forbid(unsafe_code)]

use agentrun_allocator as _;
use agentrun_sentry_oci::{Io, Paths, SystemHost, run};

fn main() {
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let mut out = std::io::stdout().lock();
    let mut err = std::io::stderr().lock();
    let mut input = std::io::stdin().lock();
    let code = run(
        &args,
        &SystemHost,
        Paths::system(),
        Io {
            out: &mut out,
            err: &mut err,
            input: &mut input,
        },
        true,
    );
    drop(out);
    std::process::exit(code);
}
