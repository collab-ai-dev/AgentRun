//! How the gateway opens a guest's RDP port: the owner's ticketed port stream, through the SDK.

use std::future::Future;
use std::time::Duration;

use agentrun_desktop_protocol::RDP_PORT;
use agentrun_sdk::data_plane::{DataPlaneTarget, PortStream};
use agentrun_sdk::{Client, Error as SdkError, RetryPolicy};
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

    /// Opens the port; the owner verifies the capability's ticket for its sandbox first.
    fn connect(
        &self,
        capability: &PortCapability,
    ) -> impl Future<Output = Result<Self::Stream, OwnerRefusal>> + Send;
}

/// The SDK's port stream: `GET /v1/sandboxes/{id}/ports/3389` with `Upgrade: agentrun-vsock` and
/// the connect ticket as a bearer, on the owner's data-plane endpoint. One attempt: the browser
/// retries, and an expired ticket is renewed by the client that issued it, never by the gateway,
/// which holds no credential of the API.
#[derive(Clone, Debug)]
pub struct SdkPortConnector {
    client: Client,
}

impl SdkPortConnector {
    /// A connector whose https owners are checked against `owner_ca_pem` (the host's roots where
    /// it is `None`), with `timeout` as the bound of each upgrade. `any_owner` is one configured
    /// owner endpoint: the client needs a base URL, and the gateway calls no route of it.
    pub fn new(any_owner: &str, owner_ca_pem: Option<&[u8]>, timeout: Duration) -> Result<Self> {
        let mut builder = Client::builder(any_owner)
            .retry_policy(RetryPolicy::NONE)
            .request_timeout(timeout)
            .connect_timeout(timeout)
            .user_agent(concat!(
                "agentrun-desktop-gateway/",
                env!("CARGO_PKG_VERSION")
            ));
        if let Some(pem) = owner_ca_pem {
            builder = builder
                .root_certificates_pem(pem)
                .context(OwnerClientSnafu)?;
        }
        Ok(SdkPortConnector {
            client: builder.build().context(OwnerClientSnafu)?,
        })
    }
}

impl PortConnector for SdkPortConnector {
    type Stream = PortStream;

    async fn connect(&self, capability: &PortCapability) -> Result<PortStream, OwnerRefusal> {
        // The ticket never counts as expiring here: the owner judges its expiry.
        let mut target = DataPlaneTarget::new(
            capability.sandbox_id,
            capability.endpoint.clone(),
            capability.ticket.expose(),
            u64::MAX,
        );
        self.client
            .connect_port(&mut target, RDP_PORT)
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
