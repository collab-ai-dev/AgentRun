//! The operator's flags.

use std::path::PathBuf;

use clap::Parser;

/// The operator's flags.
#[derive(Debug, Parser)]
#[command(name = "agentrun-operator", version)]
pub struct Flags {
    /// The public API.
    #[arg(long)]
    pub api_url: Option<String>,
    /// A file that holds the tenant's bearer token.
    #[arg(long)]
    pub token_file: Option<PathBuf>,
    /// The namespace whose resources the operator reconciles; else `POD_NAMESPACE`, else
    /// `default`.
    #[arg(long)]
    pub namespace: Option<String>,
    /// The longest a public API call waits (a create waits for its guest).
    #[arg(long, default_value_t = 120)]
    pub call_timeout_secs: u64,
    /// Prints the resource definitions as YAML and exits.
    #[arg(long)]
    pub print_crds: bool,
    /// Checks the flags and exits.
    #[arg(long)]
    pub check: bool,
}

/// The tenant's bearer token, read from its file.
pub fn token(flags: &Flags) -> Result<String, String> {
    let path = flags
        .token_file
        .as_ref()
        .ok_or("--token-file is required")?;
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let token = text.trim().to_owned();
    if token.is_empty() || token.len() > 16 * 1024 {
        return Err("the token file is empty or larger than 16 KiB".to_owned());
    }
    Ok(token)
}

/// Checks the flags: the API URL and its token.
pub fn check(flags: &Flags) -> Result<(String, String), String> {
    let url = flags.api_url.clone().ok_or("--api-url is required")?;
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("--api-url is an http or https URL".to_owned());
    }
    if flags.call_timeout_secs == 0 {
        return Err("--call-timeout-secs must be above 0".to_owned());
    }
    Ok((url, token(flags)?))
}

#[cfg(test)]
#[path = "config.test.rs"]
mod tests;
