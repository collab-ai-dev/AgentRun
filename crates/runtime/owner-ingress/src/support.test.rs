//! Fakes and builders the unit tests share.

use std::path::PathBuf;

use agentrun_identity::{ExecutionId, NodeTag, Run, SandboxId, Tenancy, TenantId, Uuid};
use agentrun_ticket::{KeyId, KeySet, TicketIssuer, TicketKind};

use crate::route::{DataPlane, Lifecycle, ResumeMode, Route};

/// The sandbox of number `n`.
pub(crate) fn sandbox(n: u128) -> SandboxId {
    SandboxId::new(
        TenantId::parse("t0a1b2c3").unwrap(),
        n,
        NodeTag::parse("n9x8y7w6").unwrap(),
    )
}

/// The run of number `n` at tenancy `tenancy`.
pub(crate) fn run(tenancy: u64, n: u8) -> Run {
    Run {
        tenancy: Tenancy(tenancy),
        execution: ExecutionId::from_uuid(Uuid::from_bytes([n; 16])),
    }
}

/// A running route of `sandbox` on `run`, its data plane open.
pub(crate) fn running(sandbox: SandboxId, run: Run) -> Route {
    Route {
        sandbox_id: sandbox,
        state: Lifecycle::Running,
        resume_mode: Some(ResumeMode::MemoryRestore),
        auto_resume: Some(true),
        vsock: Some(PathBuf::from("/run/vm/vsock.sock")),
        run: Some(run),
        sdk: None,
        data_plane: DataPlane::Open,
        desktop: None,
    }
}

/// The same route in `state`.
pub(crate) fn in_state(mut route: Route, state: Lifecycle) -> Route {
    route.state = state;
    route
}

/// A signer and the key set that verifies it.
pub(crate) fn issuer() -> (TicketIssuer, KeySet) {
    let issuer = TicketIssuer::new(KeyId::parse("test").unwrap(), &[7u8; 32]);
    let keys = KeySet::new([issuer.issuer_key()]).unwrap();
    (issuer, keys)
}

/// A connect ticket of `sandbox`, valid now.
pub(crate) fn connect_ticket(issuer: &TicketIssuer, sandbox: SandboxId) -> String {
    let now = crate::clock::unix_secs();
    issuer
        .sign(TicketKind::Connect, sandbox, now, now + 300)
        .into_token()
}

/// An ingress ticket of `sandbox` for `port`, valid now.
pub(crate) fn ingress_ticket(issuer: &TicketIssuer, sandbox: SandboxId, port: u16) -> String {
    let issued = issuer.issue_ingress(sandbox, port, None, crate::clock::unix_secs());
    issued.unwrap().into_token()
}

/// A ticket of `sandbox` for a raw stream to `port`, valid now.
pub(crate) fn port_ticket(issuer: &TicketIssuer, sandbox: SandboxId, port: u16) -> String {
    let issued = issuer.issue_port(sandbox, port, None, crate::clock::unix_secs());
    issued.unwrap().into_token()
}
