//! Both hops of the public path in one process: the public ingress and a node's owner ingress,
//! each its production code, joined by a cleartext or a mutual TLS connection. Only the guest and
//! the control plane are fakes: the guest is a function over the forwarder's stream, and the
//! control plane answers one node table.

use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agentrun_dp_ingress::{
    ApiError, ControlPlane, Drain, IngressSettings, LookupSettings, OwnerClients, OwnerLookup,
    PublicIngress, TableAnswer, TrustedProxies,
};
use agentrun_identity::{ExecutionId, NodeTag, RequestId, SandboxId, Uuid};
use agentrun_internal_api::models::{DataPlaneNode, DataPlaneNodeTable, DataPlaneOwner};
use agentrun_node_channel::net::v1 as wire;
use agentrun_node_channel::{ContractVersion, encode_frame};
use agentrun_node_config::Transport;
use agentrun_owner_ingress::guest::{GuestDial, read_line};
use agentrun_owner_ingress::server::ListenerTransport;
use agentrun_owner_ingress::{
    ChannelServer, ControlLink, DataPlane, Ingress, IngressConfig, Lifecycle, RouteTable,
};
use agentrun_ticket::{
    ForwardedScheme, ForwardingKey, KeyId, KeySet, OfflineVerifier, TicketIssuer,
};
use agentrun_tls::HopIdentity;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, SanType,
};
use tokio::io::{AsyncWriteExt, DuplexStream, duplex};
use tokio::net::{TcpListener, UnixStream};
use tokio_util::sync::CancellationToken;

pub const ID: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";
pub const PORT: u16 = 8080;
const FORWARDING_KEY: [u8; 32] = [9; 32];

/// What a guest port does with one connection, after the forwarder's `OK`.
pub type Guest = fn(DuplexStream) -> futures_util::future::BoxFuture<'static, ()>;

#[derive(Clone, Copy)]
struct GuestPorts(Guest);

impl GuestDial for GuestPorts {
    type Stream = DuplexStream;

    async fn dial(&self, _vsock: &Path, _port: u32) -> io::Result<DuplexStream> {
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
    origin: String,
}

impl ControlPlane for OneNode {
    fn endpoints(&self) -> usize {
        1
    }

    async fn node_table(&self, _passed: &[usize]) -> Result<TableAnswer, ApiError> {
        let node = DataPlaneNode::new(sandbox().tag().to_string(), self.origin.clone());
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

pub fn sandbox() -> SandboxId {
    SandboxId::parse(ID).unwrap()
}

fn issuer() -> TicketIssuer {
    TicketIssuer::new(KeyId::parse("k1").unwrap(), &[7; 32])
}

fn keys() -> KeySet {
    KeySet::new([issuer().issuer_key()]).unwrap()
}

/// The path of `rest` on the path origin, with a ticket for it.
pub fn target(rest: &str) -> String {
    let ticket = issuer()
        .issue_ingress(sandbox(), PORT, Some(600), agentrun_dp_ingress::unix_now())
        .unwrap()
        .into_token();
    format!("/sandbox/{ID}/{PORT}{rest}?cap={ticket}")
}

struct Pki {
    ca: String,
    issuer: Issuer<'static, KeyPair>,
}

impl Pki {
    fn new() -> Self {
        let mut params = CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
        params
            .distinguished_name
            .push(DnType::CommonName, "cell CA");
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        let key = KeyPair::generate().unwrap();
        let ca = params.self_signed(&key).unwrap().pem();
        Pki {
            ca,
            issuer: Issuer::new(params, key),
        }
    }

    fn identity(&self, name: &str) -> HopIdentity {
        let mut params = CertificateParams::new(vec!["localhost".to_owned()]).unwrap();
        params
            .subject_alt_names
            .push(SanType::IpAddress("127.0.0.1".parse().unwrap()));
        params.distinguished_name.push(DnType::CommonName, name);
        params.extended_key_usages = vec![
            ExtendedKeyUsagePurpose::ServerAuth,
            ExtendedKeyUsagePurpose::ClientAuth,
        ];
        let key = KeyPair::generate().unwrap();
        let certificate = params.signed_by(&key, &self.issuer).unwrap();
        HopIdentity::from_pem(
            certificate.pem().as_bytes(),
            key.serialize_pem().as_bytes(),
            self.ca.as_bytes(),
        )
        .unwrap()
    }
}

/// The public path of one sandbox.
pub struct PublicPath {
    /// The public listener.
    pub address: SocketAddr,
    /// The control process's end of the network channel: the owner keeps its routes while it is
    /// open.
    _control: UnixStream,
}

/// The owner of a running sandbox: its state arrives over the network channel, as a control
/// process sends it.
async fn owner(guest: Guest, identity: Option<HopIdentity>) -> (SocketAddr, UnixStream) {
    let ingress = Arc::new(Ingress::new(
        IngressConfig::default(),
        Arc::new(RouteTable::new()),
        Arc::new(ControlLink::new()),
        keys(),
        ForwardingKey::new(&FORWARDING_KEY),
        GuestPorts(guest),
    ));
    let (mut control, net) = UnixStream::pair().unwrap();
    let channel = Arc::new(ChannelServer::new(Arc::clone(&ingress), None));
    tokio::spawn(async move { channel.connection(net).await });
    let state = wire::ToNet {
        version: Some(ContractVersion::NET.into()),
        message: Some(wire::to_net::Message::State(wire::State {
            routes: vec![wire::Route {
                sandbox_id: ID.to_owned(),
                state: Lifecycle::Running as i32,
                resume_mode: None,
                vsock: Some(b"/run/vm/vsock.sock".to_vec()),
                tenancy: 1,
                execution_id: ExecutionId::from_uuid(Uuid::from_bytes([1; 16]))
                    .as_bytes()
                    .to_vec(),
                sdk: None,
                data_plane: DataPlane::Open as i32,
                auto_resume: None,
                desktop: None,
            }],
            admissions: vec![],
            retiring: vec![],
        })),
    };
    control
        .write_all(&encode_frame(&state).unwrap())
        .await
        .unwrap();
    while ingress.table().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let transport = match identity {
        Some(identity) => ListenerTransport {
            transport: Transport::Tls,
            identity: Some(identity),
        },
        None => ListenerTransport::cleartext(),
    };
    tokio::spawn(agentrun_owner_ingress::server::serve(
        ingress,
        listener,
        transport,
        CancellationToken::new(),
    ));
    (address, control)
}

/// The public ingress's shipped example, with a key that verifies this test's tickets.
pub fn ingress_example() -> agentrun_dp_ingress::IngressConfig {
    let text = include_str!("../../../../../deploy/ingress.example.toml");
    let placeholder = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    let text = text.replace(placeholder, &issuer().issuer_key().public_key_text());
    agentrun_dp_ingress::IngressConfig::parse(&text, Path::new("ingress.example.toml")).unwrap()
}

/// Both hops for a sandbox whose guest port is `guest`, over TLS or in clear.
pub async fn public_path(guest: Guest, tls: bool) -> PublicPath {
    let pki = tls.then(Pki::new);
    let identity = |name| pki.as_ref().map(|pki| pki.identity(name));
    let (owner, control) = owner(guest, identity("owner")).await;
    let scheme = if tls { "https" } else { "http" };
    let owners = Arc::new(OwnerLookup::new(
        Arc::new(OneNode {
            origin: format!("{scheme}://{owner}"),
        }),
        LookupSettings {
            route_cache_entries: 1024,
            refresh_period: Duration::from_secs(60),
            unknown_tag_refresh: Duration::from_secs(1),
        },
        None,
    ));
    owners.refresh().await.unwrap();
    let ingress = Arc::new(PublicIngress::new(
        IngressSettings {
            scheme: ForwardedScheme::Https,
            sdk_domain: None,
            head_bounds: ingress_example().head_bounds(),
            max_connections: 1024,
        },
        OfflineVerifier::new(keys(), 30),
        ForwardingKey::new(&FORWARDING_KEY),
        TrustedProxies::default(),
        owners,
        OwnerClients::new(
            identity("ingress"),
            ingress_example().owner_connect_timeout(),
        ),
        Drain::new(),
    ));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(agentrun_dp_ingress::serve(listener, ingress));
    PublicPath {
        address,
        _control: control,
    }
}
