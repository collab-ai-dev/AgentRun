//! How the gateway opens a guest's RDP port: the owner's ticketed port stream, through the SDK.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use agentrun_desktop_protocol::RDP_PORT;
use agentrun_identity::RequestId;
use agentrun_sdk::data_plane::{DataPlaneTarget, PortOptions, PortStream};
use agentrun_sdk::{Client, Error as SdkError, RetryPolicy};
use arc_swap::ArcSwap;
use snafu::ResultExt;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::capability::PortCapability;
use crate::error::{OwnerClientSnafu, Result};

/// Why the owner did not open the port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerRefusal {
    /// The owner answered this status: the ticket, the sandbox, its state or the guest port.
    Status(u16),
    /// The owner could not be reached.
    Unreachable,
    /// The owner did not answer within the deadline.
    Timeout,
}

/// Opens the RDP port of the guest a capability names.
pub trait PortConnector: Send + Sync + 'static {
    /// The guest port's bytes.
    type Stream: AsyncRead + AsyncWrite + Unpin + Send + 'static;

    /// Opens the port; the owner verifies the capability's ticket for its sandbox first. The
    /// owner's log names the session by `request_id`.
    fn connect(
        &self,
        capability: &PortCapability,
        request_id: RequestId,
    ) -> impl Future<Output = Result<Self::Stream, OwnerRefusal>> + Send;
}

/// The SDK's port stream: `GET /v1/sandboxes/{id}/ports/3389` with `Upgrade: agentrun-vsock` and
/// the connect ticket as a bearer, on the owner's data-plane endpoint. One attempt: the browser
/// retries, and an expired ticket is renewed by the client that issued it, never by the gateway,
/// which holds no credential of the API.
#[derive(Debug)]
pub struct SdkPortConnector {
    client: ArcSwap<Client>,
    timeout: Duration,
}

/// The client needs a base URL, and the gateway calls no route of it.
const NO_API: &str = "http://127.0.0.1:9";

/// The TCP connect to an owner: a wake begins after it.
const CONNECT: Duration = Duration::from_secs(10);

/// How long a stream to a guest may be silent. A still picture sends nothing, and the gateway knows
/// by the browser's answers to its pings whether somebody is there.
const IDLE: Duration = Duration::from_secs(86_400);

fn client(owner_ca_pem: Option<&[u8]>, timeout: Duration) -> Result<Client> {
    let mut builder = Client::builder(NO_API)
        .retry_policy(RetryPolicy::NONE)
        .request_timeout(timeout)
        .connect_timeout(timeout.min(CONNECT))
        .user_agent(concat!(
            "agentrun-desktop-gateway/",
            env!("CARGO_PKG_VERSION")
        ));
    if let Some(pem) = owner_ca_pem {
        builder = builder
            .root_certificates_pem(pem)
            .context(OwnerClientSnafu)?;
    }
    builder.build().context(OwnerClientSnafu)
}

impl SdkPortConnector {
    /// A connector whose https owners are checked against `owner_ca_pem` (the host's roots where
    /// it is `None`), with `timeout` as the bound of each upgrade.
    pub fn new(owner_ca_pem: Option<&[u8]>, timeout: Duration) -> Result<Self> {
        Ok(SdkPortConnector {
            client: ArcSwap::from_pointee(client(owner_ca_pem, timeout)?),
            timeout,
        })
    }

    /// Checks the owners of later connections against `owner_ca_pem`; open ones stay.
    pub fn trust(&self, owner_ca_pem: Option<&[u8]>) -> Result<()> {
        self.client
            .store(Arc::new(client(owner_ca_pem, self.timeout)?));
        Ok(())
    }
}

impl PortConnector for SdkPortConnector {
    type Stream = PortStream;

    async fn connect(
        &self,
        capability: &PortCapability,
        request_id: RequestId,
    ) -> Result<PortStream, OwnerRefusal> {
        // The ticket never counts as expiring here: the owner judges its expiry.
        let mut target = DataPlaneTarget::new(
            capability.sandbox_id,
            capability.endpoint.clone(),
            capability.ticket.expose(),
            u64::MAX,
        );
        let options = PortOptions {
            idle: Some(IDLE),
            request_id: Some(request_id),
        };
        let client = self.client.load_full();
        client
            .connect_port_with(&mut target, RDP_PORT, &options)
            .await
            .map_err(|error| owner_refusal(&error))
    }
}

/// The refusal an SDK error stands for.
pub fn owner_refusal(error: &SdkError) -> OwnerRefusal {
    if let Some(status) = error.status() {
        return OwnerRefusal::Status(status);
    }
    match error {
        SdkError::Timeout { .. } => OwnerRefusal::Timeout,
        SdkError::InvalidArgument { .. } => OwnerRefusal::Status(400),
        _ => OwnerRefusal::Unreachable,
    }
}
