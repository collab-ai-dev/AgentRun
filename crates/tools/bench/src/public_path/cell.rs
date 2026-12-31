//! Both hops of the public path in one process: the public ingress and a node's owner ingress,
//! each its production code, joined by a cleartext or a mutual TLS connection. Only the guest and
//! the control plane are fakes: the guest is a function over the forwarder's stream, and the
//! control plane answers one node table.

use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agentrun_dp_ingress::{
    ApiError, ControlPlane, Domains, Drain, IngressSettings, Live, LookupSettings, OwnerClients,
    OwnerLookup, PublicIngress, TableAnswer, TrustedProxies,
};
use agentrun_identity::{ExecutionId, NodeTag, RequestId, SandboxId, Uuid};
use agentrun_internal_api::models::{DataPlaneNode, DataPlaneNodeTable, DataPlaneOwner};
use agentrun_node_channel::net::v1 as wire;
use agentrun_node_channel::{ContractVersion, encode_frame};
use agentrun_node_config::Transport;
use agentrun_owner_ingress::guest::{DialFailure, GuestDial, read_line};
use agentrun_owner_ingress::server::ListenerTransport;
use agentrun_owner_ingress::{
    ChannelServer, ControlLink, DataPlane, Ingress, IngressConfig, Lifecycle, RouteTable,
};
use agentrun_ticket::{
    ForwardedScheme, ForwardingKey, KeyId, KeySet, OfflineVerifier, SDK_DAEMON_PORT, TicketIssuer,
};
use agentrun_tls::{AddressRule, HopIdentity};
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, SanType,
};
use tokio::io::{AsyncWriteExt, DuplexStream, duplex};
use tokio::net::{TcpListener, UnixStream};
use tokio::runtime::Handle;
use tokio_util::sync::CancellationToken;

pub const ID: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";

/// The sandboxes of the node: the one of [`ID`] and its neighbours.
pub const SANDBOXES: u128 = 48;
/// A connection to the owner, its TLS handshake included. Both hops, the guests and the clients
/// share this host's CPUs here: the time an ingress ships with, for an owner on a host of its
/// own, would refuse requests on a small or busy host for want of a CPU.
const OWNER_CONNECT_WITHIN: Duration = Duration::from_secs(10);
pub const PORT: u16 = 8080;
/// The domain of the SDK origin.
const SDK_DOMAIN: &str = "sdk.test";

/// What the sandbox's SDK daemon was initialized with.
pub const DAEMON_CREDENTIAL: &str = "the-daemons-own-credential";

const FORWARDING_KEY: [u8; 32] = [9; 32];

/// Why the path could not be set up.
pub type Failure = Box<dyn std::error::Error + Send + Sync>;

/// What a guest port does with one connection, after the forwarder's `OK`.
pub type Guest = fn(DuplexStream) -> futures_util::future::BoxFuture<'static, ()>;

/// The addresses of a cell whose node is this process.
pub fn on_this_host() -> AddressRule {
    AddressRule {
        own_host: true,
        ..AddressRule::default()
    }
}

#[derive(Clone, Copy)]
struct GuestPorts(Guest);

impl GuestDial for GuestPorts {
    type Stream = DuplexStream;

    async fn dial(&self, _vsock: &Path, _port: u32) -> Result<DuplexStream, DialFailure> {
        let (host, mut guest) = duplex(64 * 1024);
        let serve = self.0;
        tokio::spawn(async move {
            if read_line(&mut guest).await.is_ok() && guest.write_all(b"OK\n").await.is_ok() {
                serve(guest).await;
            }
        });
        Ok(host)
    }
}

/// A control plane that knows one node.
#[derive(Debug)]
pub struct OneNode {
    sandbox: SandboxId,
    origin: String,
}

impl ControlPlane for OneNode {
    fn endpoints(&self) -> usize {
        1
    }

    async fn node_table(&self, _passed: &[usize]) -> Result<TableAnswer, ApiError> {
        let node = DataPlaneNode::new(self.sandbox.tag().to_string(), self.origin.clone());
        Ok(TableAnswer {
            table: DataPlaneNodeTable::new(vec![node]),
            endpoint: 0,
        })
    }

    async fn owner(
        &self,
        sandbox: &SandboxId,
        _not_here: &[NodeTag],
        _request_id: Option<RequestId>,
    ) -> Result<DataPlaneOwner, ApiError> {
        Ok(DataPlaneOwner::new(
            sandbox.to_string(),
            self.origin.clone(),
        ))
    }
}

/// The sandbox of the path.
pub fn sandbox() -> Result<SandboxId, Failure> {
    Ok(SandboxId::parse(ID)?)
}

/// The `n`th sandbox of the node; the first is the one of [`ID`].
pub fn neighbour(n: u128) -> Result<SandboxId, Failure> {
    let first = sandbox()?;
    Ok(match n {
        0 => first,
        n => SandboxId::new(first.tenant(), n, first.tag()),
    })
}

fn issuer() -> Result<TicketIssuer, Failure> {
    Ok(TicketIssuer::new(KeyId::parse("k1")?, &[7; 32]))
}

fn keys() -> Result<KeySet, Failure> {
    Ok(KeySet::new([issuer()?.issuer_key()])?)
}

/// The path of `rest` on the path origin, with a ticket for it.
pub fn target(rest: &str) -> Result<String, Failure> {
    target_of(&sandbox()?, rest)
}

/// The path of `rest` of `sandbox` on the path origin, with a ticket for it.
pub fn target_of(sandbox: &SandboxId, rest: &str) -> Result<String, Failure> {
    let ticket = issuer()?
        .issue_ingress(*sandbox, PORT, Some(600), agentrun_ticket::now_secs())?
        .into_token();
    Ok(format!("/sandbox/{sandbox}/{PORT}{rest}?cap={ticket}"))
}

/// The host of the sandbox's SDK daemon, and the ticket its calls carry.
#[allow(dead_code)]
pub fn sdk_call() -> Result<(String, String), Failure> {
    let sandbox = sandbox()?;
    let now = agentrun_ticket::now_secs();
    let ticket = issuer()?.issue_ingress(sandbox, SDK_DAEMON_PORT, Some(600), now)?;
    Ok((
        format!("{SDK_DAEMON_PORT}-{sandbox}.{SDK_DOMAIN}"),
        ticket.into_token(),
    ))
}

/// The certificate authority of a cell.
pub struct Pki {
    ca: String,
    issuer: Issuer<'static, KeyPair>,
}

impl Pki {
    /// A new authority.
    pub fn new() -> Result<Self, Failure> {
        let mut params = CertificateParams::new(Vec::<String>::new())?;
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params
            .distinguished_name
            .push(DnType::CommonName, "cell CA");
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        let key = KeyPair::generate()?;
        let ca = params.self_signed(&key)?.pem();
        Ok(Pki {
            ca,
            issuer: Issuer::new(params, key),
        })
    }

    /// The identity of the process `name`.
    pub fn identity(&self, name: &str) -> Result<HopIdentity, Failure> {
        let mut params = CertificateParams::new(vec!["localhost".to_owned()])?;
        params
            .subject_alt_names
            .push(SanType::IpAddress("127.0.0.1".parse()?));
        params.distinguished_name.push(DnType::CommonName, name);
        params.extended_key_usages = vec![
            ExtendedKeyUsagePurpose::ServerAuth,
            ExtendedKeyUsagePurpose::ClientAuth,
        ];
        let key = KeyPair::generate()?;
        let certificate = params.signed_by(&key, &self.issuer)?;
        Ok(HopIdentity::from_pem(
            certificate.pem().as_bytes(),
            key.serialize_pem().as_bytes(),
            self.ca.as_bytes(),
        )?)
    }
}

/// The public path of one node.
pub struct PublicPath {
    /// The public listener.
    pub address: SocketAddr,
    /// The owner's data-plane origin.
    #[allow(dead_code)]
    pub owner: String,
    /// The control process's end of the network channel: the owner keeps its routes while it is
    /// open.
    _control: UnixStream,
}

/// The state of the `n`th sandbox, running and open to the public path.
fn route(n: u128) -> Result<wire::Route, Failure> {
    Ok(wire::Route {
        sandbox_id: neighbour(n)?.to_string(),
        state: Lifecycle::Running as i32,
        resume_mode: None,
        vsock: Some(b"/run/vm/vsock.sock".to_vec()),
        tenancy: 1,
        execution_id: ExecutionId::from_uuid(Uuid::from_bytes([1; 16]))
            .as_bytes()
            .to_vec(),
        sdk: Some(wire::SdkRoute {
            port: u32::from(SDK_DAEMON_PORT),
            epoch: 1,
            credential: Some(DAEMON_CREDENTIAL.to_owned()),
        }),
        data_plane: DataPlane::Open as i32,
        auto_resume: None,
        desktop: None,
        desktop_system: 0,
    })
}

/// The owner of the node's running sandboxes: its state arrives over the network channel, as a control
/// process sends it.
async fn owner(
    guest: Guest,
    identity: Option<HopIdentity>,
) -> Result<(SocketAddr, UnixStream), Failure> {
    let ingress = Arc::new(Ingress::new(
        IngressConfig::default(),
        Arc::new(RouteTable::new()),
        Arc::new(ControlLink::new()),
        keys()?,
        ForwardingKey::new(&FORWARDING_KEY).into(),
        GuestPorts(guest),
    ));
    let (mut control, net) = UnixStream::pair()?;
    let channel = Arc::new(ChannelServer::new(Arc::clone(&ingress), None));
    tokio::spawn(async move { channel.connection(net).await });
    let state = wire::ToNet {
        version: Some(ContractVersion::NET.into()),
        message: Some(wire::to_net::Message::State(wire::State {
            routes: (0..SANDBOXES).map(route).collect::<Result<_, _>>()?,
            admissions: vec![],
            retiring: vec![],
        })),
    };
    control.write_all(&encode_frame(&state)?).await?;
    while ingress.table().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    let transport = match identity {
        Some(identity) => ListenerTransport {
            transport: Transport::Tls,
            identity: Some(identity),
        },
        None => ListenerTransport::cleartext(),
    };
    tokio::spawn(agentrun_owner_ingress::server::serve(
        ingress,
        transport.listen(listener)?,
        CancellationToken::new(),
    ));
    Ok((address, control))
}

/// The public ingress's shipped example, with a key that verifies this test's tickets.
pub fn ingress_example() -> Result<agentrun_dp_ingress::IngressConfig, Failure> {
    let text = include_str!("../../../../../deploy/ingress.example.toml");
    let placeholder = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    let text = text.replace(placeholder, &issuer()?.issuer_key().public_key_text());
    Ok(agentrun_dp_ingress::IngressConfig::parse(
        &text,
        Path::new("ingress.example.toml"),
    )?)
}

/// Both hops for a sandbox whose guest port is `guest`, over TLS or in clear, each hop on a runtime
/// of its own choice.
pub async fn placed(
    guest: Guest,
    pki: Option<&Pki>,
    owner_on: &Handle,
    ingress_on: &Handle,
) -> Result<PublicPath, Failure> {
    let identity = |name| pki.map(|pki| pki.identity(name)).transpose();
    let (owner, control) = owner_on.spawn(owner(guest, identity("owner")?)).await??;
    let origin = format!("{}://{owner}", if pki.is_some() { "https" } else { "http" });
    let ingress = ingress_on.spawn(ingress(origin.clone(), identity("ingress")?));
    Ok(PublicPath {
        address: ingress.await??,
        owner: origin,
        _control: control,
    })
}

async fn ingress(origin: String, identity: Option<HopIdentity>) -> Result<SocketAddr, Failure> {
    let example = ingress_example()?;
    let owners = Arc::new(OwnerLookup::new(
        Arc::new(OneNode {
            sandbox: sandbox()?,
            origin,
        }),
        LookupSettings {
            route_cache_entries: 1024,
            refresh_period: Duration::from_secs(60),
            unknown_tag_refresh: Duration::from_secs(1),
        },
        None,
    ));
    owners.refresh().await?;
    let ingress = Arc::new(PublicIngress::new(
        IngressSettings {
            scheme: ForwardedScheme::Https,
            domains: Domains {
                browser: None,
                sdk: Some(SDK_DOMAIN.to_owned()),
            },
            admission: example.admission_bounds(),
            clients: example.client_bounds(),
        },
        Live {
            verifier: OfflineVerifier::new(keys()?, 30),
            forwarding: ForwardingKey::new(&FORWARDING_KEY),
            trusted: TrustedProxies::default(),
            head_bounds: example.head_bounds(),
            connection: example.connection_bounds(),
            stop: example.stop_bounds(),
            clients: Arc::new(OwnerClients::new(
                identity,
                OWNER_CONNECT_WITHIN,
                on_this_host(),
            )),
        },
        owners,
        Drain::new(),
    ));
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = listener.local_addr()?;
    tokio::spawn(agentrun_dp_ingress::serve(listener, ingress));
    Ok(address)
}
