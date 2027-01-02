//! Owner ingress: the order of checks, from a request's ticket to its relayed bytes.
//!
//! 1. The ticket, offline.
//! 2. `not_here` for a sandbox the table does not hold, before the body is read, the sandbox
//!    woken or a session reserved.
//! 3. A route on its way to running is waited for, then checked again.
//! 4. Forwarded metadata is opened and stripped, and a call on the SDK route is checked as
//!    such: a request that is refused anyway wakes nothing.
//! 5. A session is reserved within the sandbox's and the node's bounds.
//! 6. A paused sandbox is woken, a closed SDK route waited for. The route of the run that is
//!    reached then decides, and a call on the SDK route takes its pass there.
//! 7. The session is bound to its run and the guest dialled.
//! 8. Bytes are relayed.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use agentrun_agent_link::EarlyForward;
use agentrun_error::DataPlaneCode;
use agentrun_identity::SandboxId;
use agentrun_relay::{STREAM_IDLE_HEADER, STREAM_IDLE_SECS, StallBounds, StallTable};
use agentrun_telemetry::{InboundId, REQUEST_ID_HEADER, request_id_from_header};
use agentrun_ticket::{
    ForwardedMetadata, ForwardedScheme, ForwardingKeys, KeySet, OfflineVerifier, SealedBy, now_secs,
};
use arc_swap::ArcSwap;
use bytes::Bytes;
use http::header::{CONNECTION, HOST, UPGRADE};
use http::{HeaderMap, HeaderValue, Request, Response, StatusCode, Version};
use hyper::body::Body as HttpBody;
use tokio::time::{Instant, timeout_at};
use tokio_util::sync::CancellationToken;

use crate::body::{Body, BodyError, empty};
use crate::config::IngressConfig;
use crate::control::ControlLink;
use crate::desktop::screen::Screens;
use crate::dialing::Dialing;
use crate::guest::{AGENT_PORT, FORWARD_PORT, Forwarded, GuestDial, forward};
use crate::metrics::{DialKind, ForwardedKey, METRICS, RefusalLabel, RelayKind};
use crate::refusal::{Refusal, RefusalReason};
use crate::relay::{Ends, Liveness};
use crate::request::{Parsed, Target};
use crate::route::{Meets, Route};
use crate::sdk_calls::{SdkCall, SdkOutcome};
use crate::session::{Counts, LimitHit, NotBound, SessionLimits, SessionPermit};
use crate::table::{Lookup, RouteTable, Slot};
use crate::wake::Wakes;
use crate::{forward as forwarding, request, sdk};

/// The stops of a draining process.
#[derive(Clone, Debug)]
pub struct Stops {
    /// Cancelled at a hot upgrade's handoff: agent streams end, so their clients reconnect to
    /// the candidate.
    pub agents: CancellationToken,
    /// Cancelled when the drain ends: every other session ends.
    pub sessions: CancellationToken,
}

/// What a request is checked with. A reload replaces it whole, so one request never sees the ticket
/// keys of one file and the forwarded metadata's of another time.
struct Checks {
    verifier: OfflineVerifier,
    forwarding: ForwardingKeys,
}

/// The network process's owner ingress: its route table, bounds, keys and the way to its guests.
pub struct Ingress<D> {
    pub(crate) table: Arc<RouteTable>,
    pub(crate) limits: Arc<SessionLimits>,
    pub(crate) wakes: Wakes,
    pub(crate) link: Arc<ControlLink>,
    checks: ArcSwap<Checks>,
    pub(crate) dial: D,
    pub(crate) config: IngressConfig,
    pub(crate) stops: Stops,
    pub(crate) stalls: Arc<StallTable>,
    pub(crate) screens: Screens,
}

impl<D> std::fmt::Debug for Ingress<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ingress")
            .field("routes", &self.table.len())
            .field("sessions", &self.limits.open())
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl<D: GuestDial> Ingress<D> {
    /// Owner ingress over `table` and `link`, verifying tickets with `keys` and forwarded
    /// metadata with `forwarding`, reaching guests through `dial`.
    pub fn new(
        config: IngressConfig,
        table: Arc<RouteTable>,
        link: Arc<ControlLink>,
        keys: KeySet,
        forwarding: ForwardingKeys,
        dial: D,
    ) -> Self {
        let stops = Stops {
            agents: CancellationToken::new(),
            sessions: table.stop().clone(),
        };
        Ingress {
            limits: Arc::new(SessionLimits::new(
                config.max_node_connections,
                config.max_sandbox_connections,
            )),
            wakes: Wakes::new(config.wake_timeout),
            checks: ArcSwap::from_pointee(Checks {
                verifier: OfflineVerifier::new(keys, config.clock_skew_secs),
                forwarding,
            }),
            table,
            link,
            dial,
            config,
            stops,
            stalls: StallTable::new(StallBounds::default()),
            screens: Screens::for_this_host(),
        }
    }

    /// The route table.
    pub fn table(&self) -> &Arc<RouteTable> {
        &self.table
    }

    /// The way back to the control process.
    pub fn link(&self) -> &Arc<ControlLink> {
        &self.link
    }

    /// The session bounds.
    pub fn limits(&self) -> &Arc<SessionLimits> {
        &self.limits
    }

    /// The wakes in flight.
    pub fn wakes(&self) -> &Wakes {
        &self.wakes
    }

    /// The stops of a drain.
    pub fn stops(&self) -> &Stops {
        &self.stops
    }

    /// Reloads the ticket keys and the forwarded metadata's (`SIGHUP`) without cutting a connection:
    /// the same ticket keys keep the verifier's table, another set starts an empty one.
    pub fn reload_keys(&self, keys: KeySet, forwarding: ForwardingKeys) {
        let held = self.checks.load();
        self.checks.store(Arc::new(Checks {
            verifier: held.verifier.reload(keys, self.config.clock_skew_secs),
            forwarding,
        }));
    }

    /// Answers one request: the guest's answer, or the refusal of the first check that fails.
    pub async fn handle<B>(self: Arc<Self>, request: Request<B>) -> Response<Body>
    where
        B: HttpBody<Data = Bytes> + Send + Unpin + 'static,
        B::Error: Into<BodyError>,
    {
        let started = Instant::now();
        let (request_id, inbound) =
            request_id_from_header(request.headers().get(REQUEST_ID_HEADER));
        if inbound == InboundId::Replaced {
            crate::metrics::EVENTS.record_invalid_request_id();
        }
        let response = match self.serve(request).await {
            Ok(response) => response,
            Err(refusal) => {
                METRICS
                    .session_refusals_total
                    .with(label(refusal.reason()))
                    .inc();
                refusal.into_response(request_id)
            }
        };
        // Counted and timed at the answer's head: a session's life is not a request's duration.
        crate::metrics::REQUESTS.record(response.status().as_u16(), started.elapsed());
        response
    }

    async fn serve<B>(self: &Arc<Self>, request: Request<B>) -> Result<Response<Body>, Refusal>
    where
        B: HttpBody<Data = Bytes> + Send + Unpin + 'static,
        B::Error: Into<BodyError>,
    {
        let parsed = request::parse(&request)?;
        let mut call = SdkCall::begin(&parsed.target);
        let answered = self.answer(request, parsed, &mut call).await;
        call.ended(&answered);
        answered
    }

    async fn answer<B>(
        self: &Arc<Self>,
        mut request: Request<B>,
        parsed: Parsed,
        call: &mut SdkCall,
    ) -> Result<Response<Body>, Refusal>
    where
        B: HttpBody<Data = Bytes> + Send + Unpin + 'static,
        B::Error: Into<BodyError>,
    {
        // 1. The ticket.
        let token = request::ticket(request.headers(), &parsed.target)?.to_owned();
        let now = now_secs();
        let checks = self.checks.load_full();
        checks
            .verifier
            .authorize(&token, now, &parsed.sandbox_id, parsed.target.access())
            .map_err(|error| {
                Refusal::code(
                    error.data_plane_code(),
                    RefusalReason::Request,
                    error.to_string(),
                )
            })?;

        // 2 and 3. The route, waited for while it is on its way to running.
        call.step(SdkOutcome::NotHere);
        let deadline = Instant::now() + self.config.handshake_timeout;
        let slot = self.settle(&parsed, deadline).await?;

        // 4. Forwarded metadata, and the SDK route's own checks.
        call.step(SdkOutcome::RefusedCall);
        let forwarded = match &parsed.target {
            Target::Internal {
                port,
                path_and_query,
            } => Some(forwarding::open(
                request.headers(),
                request.uri(),
                &parsed,
                *port,
                path_and_query,
                &token,
                &checks.forwarding,
                now,
                self.config.forwarded_max_age_secs,
            )?),
            _ => None,
        };
        let sdk_call = is_sdk_call(&parsed, &slot.route, request.headers())?;
        let asks_health = sdk_call && sdk::asks_health(&parsed.method, parsed.guest_path());
        let paused = admit_state(&slot.route, &parsed.target)?.is_some();
        if paused && asks_health {
            return Err(Refusal::code(
                DataPlaneCode::ExplicitResumeRequired,
                RefusalReason::State,
                "the sandbox is paused, and a question about its health does not wake it",
            ));
        }

        let port_idle = match parsed.target {
            Target::Port(_) => self.port_idle(request.headers())?,
            _ => self.config.stream_idle_timeout,
        };

        // Who looks or points opens no session; the request marks the sandbox in use.
        if parsed.target.only_looks_or_points() {
            return crate::desktop::serve(self, request, &parsed, &slot).await;
        }
        // What an accessibility request asks is checked before it wakes anybody.
        let question = match parsed.target {
            Target::Accessibility => {
                Some(crate::desktop::question(self, &mut request, &slot.route).await?)
            }
            _ => None,
        };

        // 5. A session.
        let counts = if asks_health {
            Counts::Nothing
        } else {
            Counts::Activity
        };
        let mut permit = self
            .limits
            .reserve(&slot.sessions, now, counts)
            .map_err(|hit| {
                at_limit(match hit {
                    LimitHit::Node => "the node's connection bound is reached",
                    LimitHit::Sandbox => "the sandbox's connection bound is reached",
                })
            })?;
        if parsed.target == Target::Agent && !permit.take_agent() {
            return Err(at_limit("the sandbox has as many agent streams as it may"));
        }

        // 6. The guest, awake and with its SDK route open. What was read before is old from here.
        call.step(SdkOutcome::WakeFailed);
        let (slot, pass) = if paused || sdk_call {
            self.reach(&parsed, request.headers(), slot, sdk_call, call)
                .await?
        } else {
            (slot, None)
        };

        // 7. Bind and dial; 8. relay.
        call.step(SdkOutcome::DialFailed);
        let (slot, pass) = match permit.bind(slot.route.run) {
            Ok(()) => (slot, pass),
            // The sandbox was idle until this request came, and is about to pause.
            Err(NotBound::Held) if !asks_health => {
                // A pause waits for what has a pass.
                drop(pass);
                call.step(SdkOutcome::WakeFailed);
                let (slot, pass) = self
                    .reach(&parsed, request.headers(), slot, sdk_call, call)
                    .await?;
                call.step(SdkOutcome::DialFailed);
                permit.bind(slot.route.run).map_err(|_| moved_on())?;
                (slot, pass)
            }
            Err(NotBound::Held | NotBound::Moved) => return Err(moved_on()),
        };
        let route = Arc::clone(&slot.route);
        let stalls = (request.version() == Version::HTTP_2)
            .then(|| (Arc::clone(&self.stalls), parsed.sandbox_id));
        match parsed.target.clone() {
            Target::Agent => {
                let guest = self.dial_agent(&route).await?;
                let liveness = Liveness::Agent(self.config.agent_silence);
                let ends = Ends {
                    run: permit.ended(),
                    stop: self.stops.agents.clone(),
                    stalls,
                };
                Ok(upgrade_to_relay(
                    &mut request,
                    guest,
                    permit,
                    liveness,
                    ends,
                    parsed.sandbox_id,
                    RelayKind::Agent,
                ))
            }
            Target::Port(port) => {
                let guest = self.dial_forward(&route, port).await?;
                let liveness = Liveness::Idle(port_idle);
                let ends = Ends {
                    run: permit.ended(),
                    stop: self.stops.sessions.clone(),
                    stalls,
                };
                Ok(upgrade_to_relay(
                    &mut request,
                    guest,
                    permit,
                    liveness,
                    ends,
                    parsed.sandbox_id,
                    RelayKind::Port,
                ))
            }
            Target::Internal {
                port,
                path_and_query,
            } => {
                let closed = pass.as_ref().map(sdk::SdkPass::closed);
                let (guest, dialing) = tokio::select! {
                    biased;
                    () = ended(closed.as_ref()) => return Err(sdk::route_closed()),
                    guest = self.dial_request(&route, port) => guest?,
                };
                crate::exchange::exchange(
                    self,
                    request,
                    guest,
                    permit,
                    crate::exchange::Exchange {
                        parsed: &parsed,
                        port,
                        path_and_query: &path_and_query,
                        forwarded: forwarded.as_ref(),
                        pass,
                        call,
                        dialing,
                    },
                )
                .await
            }
            Target::Accessibility | Target::Screen | Target::Pointer => match question {
                Some(question) => crate::desktop::answer(self, &slot, question, permit).await,
                None => Err(Refusal::invalid("the route takes no session")),
            },
        }
    }

    /// Step 6: the slot of the run that is reached, a paused sandbox woken once, and on the SDK
    /// route the pass to the daemon of that run, a closed route waited for. Each turn looks at the
    /// route again: while a request waits, its sandbox may pause, end or start another daemon.
    async fn reach(
        &self,
        parsed: &Parsed,
        headers: &HeaderMap,
        mut slot: Slot,
        sdk_call: bool,
        call: &mut SdkCall,
    ) -> Result<(Slot, Option<sdk::SdkPass>), Refusal> {
        let mut woken = false;
        let mut waiting: Option<sdk::Waiting> = None;
        loop {
            let gate = Arc::clone(&slot.sessions.sdk);
            let mut changed = std::pin::pin!(gate.changed());
            changed.as_mut().enable();
            let deadline = Instant::now() + self.config.handshake_timeout;
            slot = self.settle(parsed, deadline).await?;
            if !Arc::ptr_eq(&gate, &slot.sessions.sdk) {
                continue;
            }
            if let Some(run) = admit_state(&slot.route, &parsed.target)? {
                if woken {
                    return Err(Refusal::unavailable(
                        RefusalReason::State,
                        "the sandbox is still paused after its resume",
                    ));
                }
                woken = true;
                call.wakes();
                let waked = self.wakes.wake(&self.link, parsed.sandbox_id, run).await;
                if let Err(refusal) = waked {
                    // Another resume may have been faster, or the sandbox may have ended: its
                    // route says so, and it changed before the answer came.
                    let slot = self.settle(parsed, Instant::now()).await?;
                    if admit_state(&slot.route, &parsed.target)? == Some(run) {
                        return Err(refusal);
                    }
                }
                continue;
            }
            if !is_sdk_call(parsed, &slot.route, headers)? {
                // The run that woke has no daemon there: whatever listens is not the SDK's.
                return if sdk_call {
                    Err(sdk::route_closed())
                } else {
                    Ok((slot, None))
                };
            }
            if let Some(pass) = gate.enter(&slot.route, &self.link) {
                return Ok((slot, Some(pass)));
            }
            let place = match waiting.take() {
                Some(place) => place,
                None => gate.wait().ok_or_else(sdk::route_closed)?,
            };
            if tokio::time::timeout_at(place.until, changed).await.is_err() {
                return Err(sdk::route_closed());
            }
            waiting = Some(place);
        }
    }

    /// Steps 2 and 3: the slot of the sandbox, waited for while its route is on its way.
    async fn settle(&self, parsed: &Parsed, deadline: Instant) -> Result<Slot, Refusal> {
        match self
            .table
            .lookup_settled(&parsed.sandbox_id, deadline)
            .await
        {
            Lookup::NoState => Err(Refusal::unavailable(
                RefusalReason::Route,
                "the network process has heard no full state",
            )),
            Lookup::Found(slot) if slot.route.meets() != Meets::Ended => Ok(slot),
            Lookup::Absent | Lookup::Found(_) => Err(not_here(&parsed.target)),
        }
    }

    /// How long a port stream may be silent: what its caller asked for, within the node's most.
    fn port_idle(&self, headers: &HeaderMap) -> Result<Duration, Refusal> {
        let mut asked = headers.get_all(STREAM_IDLE_HEADER).iter();
        let Some(value) = asked.next() else {
            return Ok(self.config.stream_idle_timeout);
        };
        let secs = value.to_str().ok().and_then(|text| text.parse().ok());
        match secs.filter(|secs| STREAM_IDLE_SECS.contains(secs)) {
            Some(secs) if asked.next().is_none() => {
                Ok(Duration::from_secs(secs).min(self.config.port_stream_idle_max))
            }
            _ => Err(Refusal::invalid(
                "x-agentrun-stream-idle-secs is one number from 60 to 86400",
            )),
        }
    }

    fn dialing(&self, kind: DialKind, route: &Route) -> Dialing {
        Dialing::begin(kind, route.sandbox_id, self.config.handshake_timeout)
    }

    /// A stream to the agent of the guest behind `route`.
    pub(crate) async fn dial_agent(&self, route: &Route) -> Result<D::Stream, Refusal> {
        let vsock = vsock_of(route)?;
        let dialing = self.dialing(DialKind::Agent, route);
        let stream = dialing.within(self.dial.dial(vsock, AGENT_PORT)).await?;
        dialing.reached();
        Ok(stream)
    }

    /// The stream of one request to guest `port`, whose dial goes out with the request: what
    /// became of the dial is known once the stream is read.
    async fn dial_request(
        &self,
        route: &Route,
        port: u16,
    ) -> Result<(EarlyForward<D::Stream>, Dialing), Refusal> {
        let vsock = vsock_of(route)?;
        let dialing = self.dialing(DialKind::Forward, route);
        let stream = dialing.within(self.dial.forward(vsock, port)).await?;
        Ok((stream, dialing))
    }

    /// The forwarder's stream to guest `port`, after its `OK`. The dial and the answer share one
    /// bound.
    async fn dial_forward(&self, route: &Route, port: u16) -> Result<D::Stream, Refusal> {
        let vsock = vsock_of(route)?;
        let dialing = self.dialing(DialKind::Forward, route);
        let mut stream = dialing.within(self.dial.dial(vsock, FORWARD_PORT)).await?;
        dialing.reached();
        match timeout_at(dialing.deadline, forward(&mut stream, port)).await {
            Ok(Ok(Forwarded::Ok)) => {
                dialing.opened();
                Ok(stream)
            }
            Ok(Ok(Forwarded::Refused(refusal))) => Err(dialing.refused(refusal)),
            Ok(Err(_)) | Err(_) => {
                dialing.unanswered();
                Err(Refusal::unavailable(
                    RefusalReason::Guest,
                    "the guest's forwarder did not answer",
                ))
            }
        }
    }
}

/// The VMM's socket of the guest behind `route`.
fn vsock_of(route: &Route) -> Result<&std::path::Path, Refusal> {
    route
        .vsock
        .as_deref()
        .ok_or_else(|| Refusal::unavailable(RefusalReason::Guest, "no VMM serves the guest"))
}

/// The refusal of a session past a bound.
fn at_limit(message: &'static str) -> Refusal {
    Refusal::code(
        DataPlaneCode::ConnectionLimit,
        RefusalReason::Limit,
        message,
    )
    .with_retry_after_secs(1)
}

/// Whether the request is a call on the SDK route of `route`: then it is one the route admits by
/// its method, path and headers. The daemon's port has no other way in.
fn is_sdk_call(parsed: &Parsed, route: &Route, headers: &HeaderMap) -> Result<bool, Refusal> {
    let Some(sdk) = &route.sdk else {
        return Ok(false);
    };
    match &parsed.target {
        Target::Internal { port, .. } if *port == sdk.port => {
            sdk::check(
                &parsed.method,
                parsed.guest_path(),
                headers,
                parsed.upgrade.is_some(),
            )?;
            Ok(true)
        }
        Target::Port(port) if *port == sdk.port => Err(Refusal::code(
            DataPlaneCode::CapabilityScopeDenied,
            RefusalReason::Request,
            "the SDK daemon's port is reached through the SDK route only",
        )),
        _ => Ok(false),
    }
}

/// The end of `token`; for ever without one.
pub(crate) async fn ended(token: Option<&CancellationToken>) {
    match token {
        Some(token) => token.cancelled().await,
        None => std::future::pending().await,
    }
}

/// The refusal of a sandbox the table does not hold: the forwarded route's marked `not_here`,
/// a retryable `owner_unavailable` on the node's own routes.
fn not_here(target: &Target) -> Refusal {
    if target.is_internal() {
        Refusal::not_here()
    } else {
        Refusal::unavailable(RefusalReason::Route, "this node does not hold the sandbox")
    }
}

/// What the route's state lets a new session do: reach the guest (`None`), or wake the run it
/// paused on.
fn admit_state(route: &Route, target: &Target) -> Result<Option<agentrun_identity::Run>, Refusal> {
    match route.meets() {
        Meets::Reach => Ok(None),
        Meets::Wake(_) | Meets::ExplicitResume if target.only_looks_or_points() => {
            Err(Refusal::unavailable(
                RefusalReason::State,
                "a paused desktop guest is not woken by its screen or pointer",
            ))
        }
        Meets::Wake(run) => Ok(Some(run)),
        Meets::ExplicitResume => Err(Refusal::code(
            DataPlaneCode::ExplicitResumeRequired,
            RefusalReason::State,
            "traffic may not wake this paused sandbox",
        )),
        Meets::Held => Err(Refusal::unavailable(
            RefusalReason::Held,
            "the control process holds the guest's data plane",
        )),
        Meets::OnItsWay | Meets::Pausing | Meets::State => Err(Refusal::unavailable(
            RefusalReason::State,
            "the sandbox's state takes no session now",
        )),
        Meets::Ended => Err(not_here(target)),
    }
}

/// Answers an upgrade (`101`, or `200` to an extended CONNECT) and relays the upgraded stream
/// with `guest` in a task of its own, which holds the session.
fn upgrade_to_relay<B, S>(
    request: &mut Request<B>,
    guest: S,
    permit: SessionPermit,
    liveness: Liveness,
    ends: Ends,
    sandbox: SandboxId,
    kind: RelayKind,
) -> Response<Body>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let on_upgrade = hyper::upgrade::on(&mut *request);
    let http2 = request.version() == Version::HTTP_2;
    tokio::spawn(async move {
        let Some(client) = upgraded(on_upgrade, &ends).await else {
            tracing::debug!(%sandbox, ?kind, "the client's upgrade was not completed");
            return;
        };
        let outcome = crate::relay::relay(client, guest, liveness, ends).await;
        outcome.told(kind, sandbox);
        drop(permit);
    });
    upgrade_response(http2, crate::request::VSOCK_UPGRADE, HeaderMap::new())
}

/// How long the two sides of an upgrade may take once it was answered.
const UPGRADED: Duration = Duration::from_secs(5);

/// What `upgrading` answers, unless the session ends first or it takes too long: a client that is
/// gone completes nothing, and its session is not held for it.
pub(crate) async fn upgraded<T>(
    upgrading: impl Future<Output = Result<T, hyper::Error>>,
    ends: &Ends,
) -> Option<hyper_util::rt::TokioIo<T>>
where
    hyper_util::rt::TokioIo<T>: Sized,
{
    tokio::select! {
        biased;
        () = ends.run.cancelled() => None,
        () = ends.stop.cancelled() => None,
        upgraded = tokio::time::timeout(UPGRADED, upgrading) => {
            upgraded.ok()?.ok().map(hyper_util::rt::TokioIo::new)
        }
    }
}

/// The refusal of a request whose sandbox changed its run, or went, while it was served: nothing
/// was sent to the guest, and the same request meets the sandbox as it is now.
pub(crate) fn moved_on() -> Refusal {
    Refusal::unavailable(
        RefusalReason::State,
        "the sandbox changed while the request was on its way",
    )
    .with_retry_after_secs(1)
}

/// The answer that completes a client's upgrade: `101` with `Upgrade` over HTTP/1.1, `200`
/// over HTTP/2.
pub(crate) fn upgrade_response(
    http2: bool,
    protocol: &str,
    mut headers: HeaderMap,
) -> Response<Body> {
    let mut response = Response::new(empty());
    if http2 {
        headers.remove(UPGRADE);
        headers.remove(CONNECTION);
        *response.status_mut() = StatusCode::OK;
    } else {
        *response.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
        headers.insert(CONNECTION, HeaderValue::from_static("upgrade"));
        if let Ok(value) = HeaderValue::from_str(protocol) {
            headers.entry(UPGRADE).or_insert(value);
        }
    }
    *response.headers_mut() = headers;
    response
}

/// The `Host` a request names: its header, else its authority, else empty.
pub(crate) fn host_of(headers: &HeaderMap, uri: &http::Uri) -> String {
    headers
        .get(HOST)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
        .or_else(|| {
            uri.authority()
                .map(|authority| authority.as_str().to_owned())
        })
        .unwrap_or_default()
}

fn label(reason: RefusalReason) -> RefusalLabel {
    match reason {
        RefusalReason::State => RefusalLabel::State,
        RefusalReason::Held => RefusalLabel::Held,
        RefusalReason::Limit => RefusalLabel::Limit,
        RefusalReason::Request => RefusalLabel::Request,
        RefusalReason::Route => RefusalLabel::Route,
        RefusalReason::Guest => RefusalLabel::Guest,
    }
}

/// The scheme of forwarded metadata, for the guest's headers.
pub(crate) fn scheme_text(scheme: ForwardedScheme) -> &'static str {
    scheme.as_str()
}

/// Forwarded metadata as the guest's headers regenerate it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenedForwarded {
    /// The client address.
    pub client: String,
    /// The scheme.
    pub scheme: ForwardedScheme,
    /// The `Host` the client named.
    pub host: String,
}

/// Checks forwarded metadata, used by [`crate::forward::open`].
pub(crate) fn verify_forwarded(
    metadata: &ForwardedMetadata<'_>,
    keys: &ForwardingKeys,
    signature: &str,
    now: i64,
    max_age_secs: u32,
) -> Result<(), Refusal> {
    let sealed_by = metadata
        .verify(keys, signature, now, max_age_secs)
        .map_err(|error| {
            Refusal::code(
                error.data_plane_code(),
                RefusalReason::Request,
                error.to_string(),
            )
        })?;
    let key = match sealed_by {
        SealedBy::First => ForwardedKey::First,
        SealedBy::Second => ForwardedKey::Second,
    };
    METRICS.forwarded_total.with(key).inc();
    Ok(())
}

#[cfg(test)]
#[path = "service.test.rs"]
pub(crate) mod tests;
