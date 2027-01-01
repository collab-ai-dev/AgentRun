//! `agentrun desktop`: the desktop of a Windows or macOS guest. A Windows login lives in a grant
//! file, which only the caller can read; no command prints the password or puts it in an argument.

use std::fmt::Write as _;
use std::io::{ErrorKind, Write as _};
use std::net::SocketAddr;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Arc;

use agentrun_sdk::{
    AccessibilityRequest, BrowserOrigin, CertificateDescriptor, Client, DesktopGrant,
    PointerRequest, SandboxId, new_desktop_grant,
};
use snafu::{ResultExt, ensure};
use tokio::net::{TcpListener, TcpStream};

use crate::cli::DesktopCommand;
use crate::commands::{Outcome, print, read_json};
use crate::error::{CliError, TunnelSnafu, UsageSnafu, WriteFileSnafu};
use crate::output::Output;

/// Runs a command of `agentrun desktop`.
pub async fn run(client: &Client, command: &DesktopCommand) -> Result<Outcome, CliError> {
    let (path, descriptor) = match command {
        DesktopCommand::Open { id, grant: path } => {
            let grant = grant_for(path, id)?;
            (path, client.desktop_open(&grant).await?)
        }
        DesktopCommand::Inspect { grant: path } => {
            let (grant, sandbox) = read_grant(path)?;
            let descriptor = client.desktop_inspect(&sandbox, &grant.grant_id).await?;
            (path, descriptor)
        }
        DesktopCommand::Close { grant: path } => {
            let (grant, sandbox) = read_grant(path)?;
            let descriptor = client.desktop_close(&sandbox, &grant.grant_id).await?;
            (path, descriptor)
        }
        DesktopCommand::Browser {
            grant: path,
            gateway,
            link,
            ttl_secs,
        } => return browser(client, path, gateway, link, *ttl_secs).await,
        DesktopCommand::Connect {
            grant: path,
            listen,
            rdp_file,
        } => return connect(client, path, *listen, rdp_file).await,
        DesktopCommand::Screen { id, output } => {
            is_new(output)?;
            let mut target = client.data_plane(id).await?;
            let screen = client.screen(&mut target).await?;
            return save(output, &screen.png);
        }
        DesktopCommand::Pointer { id, actions } => {
            let request: PointerRequest = read_json(actions, "pointer request")?;
            let mut target = client.data_plane(id).await?;
            client.pointer(&mut target, &request).await?;
            return Ok(Outcome::Exit(0));
        }
        DesktopCommand::Accessibility { id, request } => {
            let request: AccessibilityRequest = read_json(request, "accessibility request")?;
            let mut target = client.data_plane(id).await?;
            let answer = client.accessibility(&mut target, &request).await?;
            return print(Output::Accessibility(Box::new(answer)));
        }
        DesktopCommand::Diagnose { id, output } => {
            is_new(output)?;
            let found = client.windows_diagnostics(id).await?;
            let text = serde_json::to_vec_pretty(&found).map_err(|error| {
                UsageSnafu {
                    message: format!("the diagnostics have no JSON form: {error}"),
                }
                .build()
            })?;
            return save(output, &text);
        }
    };
    print(Output::Desktop {
        descriptor: Box::new(descriptor),
        grant_file: path.display().to_string(),
    })
}

/// The grant that `path` holds, or a new one written there first: an open whose answer is lost is
/// then repeated with the same grant and reaches the same account.
fn grant_for(path: &Path, sandbox: &SandboxId) -> Result<DesktopGrant, CliError> {
    let grant = new_desktop_grant(sandbox)?;
    let text = serde_json::to_vec_pretty(&grant).map_err(|error| {
        UsageSnafu {
            message: format!("the grant has no JSON form: {error}"),
        }
        .build()
    })?;
    match write_private(path, &text) {
        Ok(()) => return Ok(grant),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
        Err(error) => {
            return Err(error).context(WriteFileSnafu {
                path: path.display().to_string(),
            });
        }
    }
    let (held, of) = read_grant(path)?;
    ensure!(
        of == *sandbox,
        UsageSnafu {
            message: format!("{} holds a grant of sandbox {of}", path.display()),
        }
    );
    Ok(held)
}

fn read_grant(path: &Path) -> Result<(DesktopGrant, SandboxId), CliError> {
    let grant: DesktopGrant = read_json(path, "desktop grant")?;
    match SandboxId::parse(&grant.sandbox_id) {
        Ok(sandbox) => Ok((grant, sandbox)),
        Err(error) => UsageSnafu {
            message: format!("{} names no sandbox: {error}", path.display()),
        }
        .fail(),
    }
}

/// Writes a new file that only its owner can read, and refuses one that exists.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    // A desktop's grant is written before the guest makes an account for its password: a grant
    // lost here leaves an account that nobody can open or close.
    #[allow(clippy::disallowed_methods)]
    let written = file.write_all(bytes).and_then(|()| file.sync_all());
    if written.is_err() {
        // Half a file would refuse the next try.
        let _ = std::fs::remove_file(path);
    }
    written
}

/// Refuses a file that is there, before a guest is asked for nothing; the write looks again.
fn is_new(path: &Path) -> Result<(), CliError> {
    ensure!(
        !path.exists(),
        UsageSnafu {
            message: format!("{} exists already; name a new file", path.display()),
        }
    );
    Ok(())
}

/// Writes what a guest answered to a new file of the caller alone, and says so.
fn save(path: &Path, bytes: &[u8]) -> Result<Outcome, CliError> {
    let file = path.display().to_string();
    write_private(path, bytes).context(WriteFileSnafu { path: file.clone() })?;
    print(Output::File {
        file,
        bytes: bytes.len(),
    })
}

/// Opens the desktop and writes a browser's link to it to the new file `link`.
async fn browser(
    client: &Client,
    path: &Path,
    gateway: &BrowserOrigin,
    link: &Path,
    ttl_secs: u32,
) -> Result<Outcome, CliError> {
    is_new(link)?;
    let (grant, _) = read_grant(path)?;
    let made = client.desktop_link(&grant, gateway, Some(ttl_secs)).await?;
    let link_file = link.display().to_string();
    write_private(link, made.url.expose().as_bytes()).context(WriteFileSnafu {
        path: link_file.clone(),
    })?;
    print(Output::DesktopLink {
        link_file,
        expires_at: made.expires_at,
    })
}

/// Opens the desktop and carries each connection of a loopback port to it, until it is
/// interrupted: a native RDP client then speaks TLS to the guest itself.
async fn connect(
    client: &Client,
    path: &Path,
    listen: SocketAddr,
    rdp_file: &Path,
) -> Result<Outcome, CliError> {
    ensure!(
        listen.ip().is_loopback(),
        UsageSnafu {
            message: format!("--listen {listen} is not a loopback address"),
        }
    );
    let (grant, sandbox) = read_grant(path)?;
    let descriptor = client.desktop_open(&grant).await?;
    let listener = TcpListener::bind(listen)
        .await
        .context(TunnelSnafu { address: listen })?;
    let address = listener
        .local_addr()
        .context(TunnelSnafu { address: listen })?;
    std::fs::write(rdp_file, rdp_text(address, &descriptor.username)).context(WriteFileSnafu {
        path: rdp_file.display().to_string(),
    })?;
    eprintln!(
        "Open {} with an RDP client while this command runs.\n\
         User:         {}\n\
         Password:     in {}, field `password`\n\
         Certificate:  SHA-256 {}\n\
         Compare the certificate before you type the password. Ctrl-C ends the tunnel; the \
         programs of the desktop keep running.",
        rdp_file.display(),
        descriptor.username,
        path.display(),
        digest_of(&descriptor),
    );
    let client = Arc::new(client.clone());
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                // A failed accept is one lost connection; the client tries again.
                if let Ok((stream, _)) = accepted {
                    let client = Arc::clone(&client);
                    let port = descriptor.port.get();
                    tokio::spawn(async move {
                        if let Err(error) = carry(&client, &sandbox, port, stream).await {
                            eprintln!("agentrun: {}", crate::error::report(&error));
                        }
                    });
                }
            }
            _ = tokio::signal::ctrl_c() => return Ok(Outcome::Exit(0)),
        }
    }
}

/// Carries one connection. Each has a ticket and an owner's address of its own, so one made after
/// the sandbox moved finds it.
async fn carry(
    client: &Client,
    sandbox: &SandboxId,
    port: u16,
    mut local: TcpStream,
) -> Result<(), CliError> {
    let mut target = client.data_plane(sandbox).await?;
    let mut guest = client.connect_port(&mut target, port).await?;
    // How a session ends is between the RDP client and the guest.
    let _ = tokio::io::copy_bidirectional(&mut local, &mut guest).await;
    Ok(())
}

/// The digest of the guest's certificate, as every RDP client shows it.
pub fn digest_of(descriptor: &CertificateDescriptor) -> String {
    match &descriptor.certificate_sha256 {
        Some(pin) => pin.to_hex(),
        None => "-".to_string(),
    }
}

/// An RDP file for the tunnel at `address`. It holds no password, and shares nothing of this
/// computer with the guest: a sandbox runs code that nobody reviewed.
fn rdp_text(address: SocketAddr, username: &str) -> String {
    let mut text = String::new();
    for (name, value) in [
        ("full address", format!("s:{address}")),
        ("username", format!("s:.\\{username}")),
        ("prompt for credentials", "i:1".to_string()),
        ("enablecredsspsupport", "i:1".to_string()),
        // Warn of a certificate that no authority signed; the caller compares its digest.
        ("authentication level", "i:2".to_string()),
        ("redirectclipboard", "i:0".to_string()),
        ("redirectprinters", "i:0".to_string()),
        ("redirectsmartcards", "i:0".to_string()),
        ("redirectcomports", "i:0".to_string()),
        ("drivestoredirect", "s:".to_string()),
        ("devicestoredirect", "s:".to_string()),
        ("camerastoredirect", "s:".to_string()),
        ("audiocapturemode", "i:0".to_string()),
    ] {
        let _ = write!(text, "{name}:{value}\r\n");
    }
    text
}

#[cfg(test)]
#[path = "desktop.test.rs"]
mod tests;
