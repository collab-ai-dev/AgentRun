//! Windows desktops. A desktop opens on demand: the client saves a [`DesktopGrant`], the guest's
//! one-shot helper sets up the account and the RDP listener that the grant names, and answers with
//! the certificate's digest, which every client compares before it sends the password.

use std::time::Duration;

use agentrun_desktop_protocol::bounds::MAX_HELPER_ANSWER_BYTES;
use agentrun_desktop_protocol::{
    BrowserDesktop, BrowserOrigin, CertificateDescriptor, DesktopGrant, DesktopPassword,
    DesktopProxyAccess, DesktopRequest, GrantId, Helper, HelperAnswer, HelperExit, HelperRequest,
    Secret,
};
use agentrun_identity::SandboxId;
use snafu::ResultExt;
use tokio::time::{Instant, timeout, timeout_at};

use crate::client::Client;
use crate::data_plane::{ExecEvent, ExecRequest, Execution, OutputStream, parse_sandbox_id};
use crate::error::{DesktopSnafu, Error, HelperSnafu, Result, TimeoutSnafu, TlsSnafu};

/// The bound of one helper call: a first open creates an account and a certificate, a close waits
/// for the user's programs.
pub const HELPER_TIMEOUT: Duration = Duration::from_secs(180);

/// How long a helper that ran out of time may take to be ended.
const KILL_TIMEOUT: Duration = Duration::from_secs(5);

/// What is kept of a helper's words on a refusal.
const REFUSAL_BYTES: usize = 1 << 10;

/// A new grant for a desktop of `sandbox`: a random ID and a random password. Save it before
/// [`Client::desktop_open`]: an open whose answer was lost is repeated with the same grant and
/// reaches the same account.
pub fn new_desktop_grant(sandbox: &SandboxId) -> Result<DesktopGrant> {
    let random = rustls::crypto::ring::default_provider().secure_random;
    let mut id = [0u8; 16];
    let mut entropy = [0u8; 32];
    if random.fill(&mut id).is_err() || random.fill(&mut entropy).is_err() {
        return TlsSnafu {
            reason: "the system gives no random bytes".to_string(),
        }
        .fail();
    }
    Ok(DesktopGrant {
        sandbox_id: sandbox.to_string(),
        grant_id: GrantId::from_bytes(id),
        password: DesktopPassword::from_entropy(entropy),
    })
}

/// What opens a desktop in a browser: whoever has it has the desktop until it expires or the desktop
/// is closed. It is a secret, and is not printed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesktopLink {
    /// The page's address, with the login behind its `#`.
    pub url: Secret,
    /// Until when the page may connect, in Unix seconds.
    pub expires_at: i64,
}

impl Client {
    /// Opens the desktop of `grant`, or finds it open: the account, the RDP listener and its
    /// certificate. The same grant always reaches the same account.
    pub async fn desktop_open(&self, grant: &DesktopGrant) -> Result<CertificateDescriptor> {
        let request = DesktopRequest::Open {
            grant: grant.clone(),
        };
        self.windows_helper(&parse_sandbox_id(&grant.sandbox_id)?, request)
            .await
    }

    /// Reads the desktop of a grant without changing it.
    pub async fn desktop_inspect(
        &self,
        sandbox: &SandboxId,
        grant_id: &GrantId,
    ) -> Result<CertificateDescriptor> {
        let request = DesktopRequest::Inspect {
            grant_id: grant_id.clone(),
        };
        self.windows_helper(sandbox, request).await
    }

    /// Closes the desktop of a grant: its user is signed off and the grant opens nothing again. A
    /// repeat answers the same.
    pub async fn desktop_close(
        &self,
        sandbox: &SandboxId,
        grant_id: &GrantId,
    ) -> Result<CertificateDescriptor> {
        let request = DesktopRequest::Close {
            grant_id: grant_id.clone(),
        };
        self.windows_helper(sandbox, request).await
    }

    /// Opens the desktop of `grant` and makes a link that shows it in a browser, through the
    /// desktop gateway at `gateway`. Its ticket opens the desktop's port alone, for `ttl_secs` (60 to
    /// 86,400; 28,800 where it is `None`): so long may the page connect again. A cell that issues no
    /// such tickets makes no link: a connect ticket, which also opens the agent, never takes its
    /// place.
    pub async fn desktop_link(
        &self,
        grant: &DesktopGrant,
        gateway: &BrowserOrigin,
        ttl_secs: Option<u32>,
    ) -> Result<DesktopLink> {
        let descriptor = self.desktop_open(grant).await?;
        let pin = descriptor.certificate_sha256.ok_or_else(|| {
            HelperSnafu {
                helper: Helper::Windows,
                exit: Some(HelperExit::Answered),
                message: "an open desktop has no certificate".to_string(),
            }
            .build()
        })?;
        // The ticket last: its time runs from here.
        let sandbox = parse_sandbox_id(&grant.sandbox_id)?;
        let port = descriptor.port.get();
        let target = self.data_plane_port(&sandbox, port, ttl_secs).await?;
        let expires_at = i64::try_from(target.expires_at_ms / 1_000).unwrap_or(i64::MAX);
        let desktop = BrowserDesktop {
            access: DesktopProxyAccess {
                sandbox_id: grant.sandbox_id.clone(),
                data_plane_endpoint: target.endpoint.to_string(),
                connect_ticket: Secret::new(target.ticket()),
                certificate_sha256: pin,
            },
            username: descriptor.username,
            password: Secret::new(grant.password.expose()),
            ticket_expires_at: expires_at,
        };
        let fragment = desktop.to_fragment().context(DesktopSnafu)?;
        Ok(DesktopLink {
            url: Secret::new(format!("{gateway}/#{}", fragment.expose())),
            expires_at,
        })
    }

    async fn windows_helper(
        &self,
        sandbox: &SandboxId,
        request: DesktopRequest,
    ) -> Result<CertificateDescriptor> {
        let request = HelperRequest::Windows(request);
        let output = self.helper(sandbox, &request).await?;
        match request.decode_answer(&output).context(DesktopSnafu)? {
            HelperAnswer::Descriptor(descriptor) => Ok(descriptor),
            HelperAnswer::Accessibility(_) => HelperSnafu {
                helper: Helper::Windows,
                exit: Some(HelperExit::Answered),
                message: "it answered for another system".to_string(),
            }
            .fail(),
        }
    }

    /// Runs a one-shot helper through authenticated exec, its request on standard input: no
    /// argument of a process holds it. Every wait together has the client's
    /// bound of a helper.
    async fn helper(&self, sandbox: &SandboxId, request: &HelperRequest) -> Result<Vec<u8>> {
        let helper = request.helper();
        let mut input = request.encode().context(DesktopSnafu)?;
        let bound = self.inner.helper_timeout;
        let deadline = Instant::now() + bound;
        let expired = || TimeoutSnafu { timeout: bound }.build();
        let start = async {
            let agent = self.agent(sandbox).await?;
            let execution = agent.exec(&ExecRequest::new([helper.path()])).await?;
            Ok::<_, Error>((agent, execution))
        };
        // The connection carries the execution: it stays open as long.
        let (_agent, mut execution) =
            timeout_at(deadline, start).await.map_err(|_| expired())??;
        let work = async {
            let sent = execution.write_stdin(&input).await;
            input.fill(0);
            sent?;
            execution.close_stdin().await?;
            Outcome::of(&mut execution).await
        };
        match timeout_at(deadline, work).await {
            Ok(outcome) => outcome?.answer(helper),
            Err(_) => {
                // It would go on without a reader, and hold the lock the next helper waits for.
                let _ = timeout(KILL_TIMEOUT, execution.kill(None)).await;
                Err(expired())
            }
        }
    }
}

/// How a helper ended.
#[derive(Debug)]
struct Outcome {
    exit: HelperExit,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    /// Why it never ran.
    setup: Option<String>,
}

impl Outcome {
    /// Reads a helper to its exit. An answer over its bound ends it, and is refused when it is
    /// decoded.
    async fn of(execution: &mut Execution) -> Result<Self> {
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let mut result = None;
        while let Some(event) = execution.next().await? {
            match event {
                ExecEvent::Output {
                    stream: OutputStream::Stderr,
                    data,
                    ..
                } => {
                    let room = REFUSAL_BYTES.saturating_sub(stderr.len()).min(data.len());
                    stderr.extend_from_slice(&data[..room]);
                }
                ExecEvent::Output { data, .. } => {
                    stdout.extend_from_slice(&data);
                    if stdout.len() > MAX_HELPER_ANSWER_BYTES {
                        execution.kill(None).await?;
                        break;
                    }
                }
                ExecEvent::InputRefused { .. } => {}
                ExecEvent::Exit(exit) => result = Some(exit),
            }
        }
        // Without an exit the answer was too long.
        let exit = result.as_ref().map_or(0, |result| result.exit_code);
        Ok(Outcome {
            exit: HelperExit::from_code(i32::try_from(exit).unwrap_or(i32::MAX)),
            stdout,
            stderr,
            setup: result.and_then(|result| result.setup_error),
        })
    }

    /// The helper's answer, or its refusal in its own words.
    fn answer(self, helper: Helper) -> Result<Vec<u8>> {
        let (exit, message) = match &self.setup {
            Some(setup) => (
                None,
                format!("the guest cannot run it, and may be no desktop: {setup}"),
            ),
            None if self.exit == HelperExit::Answered => return Ok(self.stdout),
            None => (
                Some(self.exit),
                String::from_utf8_lossy(&self.stderr).into_owned(),
            ),
        };
        HelperSnafu {
            helper,
            exit,
            message: one_line(&message),
        }
        .fail()
    }
}

/// A guest's words as one line, without the control characters that a terminal would obey.
fn one_line(text: &str) -> String {
    let words = text
        .split_whitespace()
        .map(|word| word.replace(char::is_control, ""));
    words.collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
#[path = "desktop.test.rs"]
mod tests;
