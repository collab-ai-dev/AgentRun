//! The placed creates: after the bursts, checkpoints made for them are pushed to the consumer at
//! the level of `--placed-base`; a placement channel to the consumer is opened as a scheduler
//! replica opens one; then every create is sent at once as a direct create over the replica's
//! one pooled connection, each built before the clock. A create's answer is its reply; its
//! settle is the reply where that is `ready`, else the settle frame the channel carries to the
//! replica that sent it. With `--aio-usable`, each settled guest is followed until its business
//! service answers its template's ID (a guest that answers another's is a `wrong_template`
//! failure), timed from the create's send.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_fact_wire::node::v1::{ResourceEntry, ResourceVector, StateSection};
use agentrun_identity::{OperationId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_placement_wire::placement::v1 as wire;
use agentrun_placement_wire::placement::v1::node_placement_client::NodePlacementClient;
use serde_json::{Value, json};
use tokio::sync::{Barrier, mpsc, oneshot};
use tokio::task::JoinSet;

use crate::levels::report::Population;
use crate::origin::args::OriginArgs;
use crate::origin::error::{self, Result};
use crate::origin::grpc::CleartextChannel;
use crate::origin::report::PlacedReport;
use crate::origin::steps::{self, Checkpoint, Endpoint, Level};

/// How long a create waits for its settle frame once it answered `creating`.
const SETTLE_BOUND: Duration = Duration::from_secs(600);

/// How often a guest's business service is asked again while it does not answer.
const USABLE_POLL: Duration = Duration::from_millis(100);

/// The placement client of the bench: the generated one over a channel in clear.
type Client = NodePlacementClient<CleartextChannel>;

/// The in-guest probe of the application: its gateway's ping, then its business service, whose
/// answer is printed.
pub fn usable_probe(gateway_port: u16, business_port: u16) -> Vec<String> {
    vec![
        "sh".to_owned(),
        "-c".to_owned(),
        format!(
            "wget -q -O /dev/null -T 2 http://127.0.0.1:{gateway_port}/v1/ping && \
             wget -q -O - -T 2 http://127.0.0.1:{business_port}/"
        ),
    ]
}

/// What a guest's business service answered, judged against the ID it must answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answered {
    Usable,
    WrongTemplate(String),
}

/// Judges a business service's answer.
pub fn judge(answer: &str, business_id: &str) -> Answered {
    let answer = answer.trim();
    if answer == business_id.trim() {
        Answered::Usable
    } else {
        Answered::WrongTemplate(answer.to_owned())
    }
}

/// The resources a placed create asks for, its entries sorted by name: one sandbox, the vCPUs
/// in millicores, memory and disk in bytes.
pub fn resource_entries(vcpus: u32, mem_mib: u64, disk_mib: u64) -> Vec<ResourceEntry> {
    let entry = |name: &str, quantity: u64| ResourceEntry {
        name: name.to_owned(),
        quantity,
    };
    vec![
        entry("disk", disk_mib << 20),
        entry("memory", mem_mib << 20),
        entry("sandbox", 1),
        entry("vcpu", u64::from(vcpus) * 1_000),
    ]
}

/// The workload of a placed create of `checkpoint`, held on the consumer as `template`: canonical
/// JSON (keys sorted, nothing insignificant), as an API server builds it.
pub fn workload(args: &OriginArgs, template: &Value, checkpoint: &Checkpoint) -> Result<Vec<u8>> {
    let workload = workload_value(args, template, checkpoint)?;
    serde_json::to_vec(&workload).map_err(|error| error::node("a placed create's workload", error))
}

/// The workload of a create of `checkpoint`, held on the consumer as `template`, checked against
/// the node's model.
pub fn workload_value(
    args: &OriginArgs,
    template: &Value,
    checkpoint: &Checkpoint,
) -> Result<Value> {
    let mut start = json!({
        "kind": "restore_startup_registered",
        "registered": template,
        "source": {"kind": "ready", "ready": checkpoint.ready(args.peer_endpoint.as_deref())?},
    });
    if let Some(application) = &args.template_start {
        start["application"] = serde_json::from_str(application)
            .map_err(|error| error::node("--template-start", error))?;
    }
    let workload = json!({
        "tenant_id": checkpoint.tenant,
        "start": start,
        "budget_ms": budget_ms(args),
        "effective_lifecycle": lifecycle(),
        "network": network(),
        "labels": {},
        "class": "latency_sensitive",
        "limits": {"disk": null, "egress": null},
        "remote_memory": if args.remote_memory { json!(["device"]) } else { json!([]) },
        "rootfs": args.realizations(),
        "archive_target": "none",
    });
    serde_json::from_value::<internal::NodeWorkload>(workload.clone())
        .map_err(|error| error::node("a placed create's workload", error))?;
    Ok(workload)
}

/// The lifecycle a created guest runs under: an hour, then killed.
pub fn lifecycle() -> Value {
    json!({"ttl_secs": 3600, "on_expiry": "kill", "auto_resume": true})
}

/// The network a created guest runs under: native egress, no restriction.
pub fn network() -> Value {
    json!({
        "egress_mode": "native",
        "required_capabilities": [],
        "adapter_profile_version": 1,
        "inspection": "packet",
        "policy": {"mandatory_epoch": 0, "restrictions": []}
    })
}

/// A create's budget: long enough for the slowest restore of a burst.
pub fn budget_ms(args: &OriginArgs) -> u64 {
    args.fill_wait_secs.max(60) * 1_000
}

/// The placed creates' identity on the consumer.
#[derive(Clone, Debug)]
pub struct Target {
    pub node_id: String,
    pub instance: Uuid,
    pub domain: String,
    pub scheduler: String,
}

/// The direct create of `checkpoint` as `template`.
pub fn try_create(
    args: &OriginArgs,
    target: &Target,
    template: &Value,
    checkpoint: &Checkpoint,
    operation: OperationId,
) -> Result<wire::TryCreateRequest> {
    let startup = checkpoint.startup()?;
    let resources = resource_entries(args.vcpus, args.mem_mib, startup.disk_mib.max(1));
    let names = resources.iter().map(|entry| entry.name.as_str());
    let meanings = agentrun_scheduling::standard_meanings(names)
        .map_err(|error| error::node("a placed create's resources", error))?
        .iter()
        .map(agentrun_placement_wire::convert::wire_meaning)
        .collect();
    Ok(wire::TryCreateRequest {
        version: Some(agentrun_placement_wire::PLACEMENT),
        operation_id: operation.to_string(),
        node_id: target.node_id.clone(),
        instance_uid: target.instance.to_string(),
        generation: 1,
        not_after_unix_ms: 0,
        domain_id: target.domain.clone(),
        resource_request: Some(ResourceVector { entries: resources }),
        workload: workload(args, template, checkpoint)?,
        meanings,
        constraints: None,
        scheduler_instance_id: target.scheduler.clone(),
        budget_ms: budget_ms(args),
    })
}

/// A reply's class: its outcome, with the code of a refusal or a failure.
pub fn class_of(reply: &wire::CreateReply) -> String {
    use wire::create_reply::Outcome;
    match &reply.outcome {
        Some(Outcome::Creating(_)) => "creating".to_owned(),
        Some(Outcome::Ready(_)) => "ready".to_owned(),
        Some(Outcome::Rejected(rejected)) => format!(
            "rejected {}",
            wire::RejectionCode::try_from(rejected.code).map_or_else(
                |_| rejected.code.to_string(),
                |code| code.as_str_name().to_owned()
            )
        ),
        Some(Outcome::Failed(failed)) => format!(
            "failed {}",
            wire::NodeErrorCode::try_from(failed.code).map_or_else(
                |_| failed.code.to_string(),
                |code| code.as_str_name().to_owned()
            )
        ),
        Some(Outcome::Indeterminate(_)) => "indeterminate".to_owned(),
        Some(Outcome::NoWarm(_)) => "no_warm".to_owned(),
        None => "no outcome".to_owned(),
    }
}

/// The sandbox a ready reply names.
fn ready_sandbox(reply: &wire::CreateReply) -> Option<String> {
    match &reply.outcome {
        Some(wire::create_reply::Outcome::Ready(accepted)) => Some(accepted.sandbox_id.clone()),
        _ => None,
    }
}

/// A request with the consumer's node control token.
fn request<T>(message: T, token: &str) -> Result<tonic::Request<T>> {
    let mut request = tonic::Request::new(message);
    let value = format!("Bearer {token}").parse().map_err(|_| {
        error::node(
            "the placement channel",
            "the control token is no header value",
        )
    })?;
    request.metadata_mut().insert("authorization", value);
    Ok(request)
}

/// The channel a replica opens: its hello sent and answered. Answers the frames' sender, which
/// keeps the channel open, and the stream of the node's frames.
async fn open_channel(
    client: &mut Client,
    target: &Target,
    token: &str,
) -> Result<(
    mpsc::Sender<wire::SchedulerFrame>,
    tonic::Streaming<wire::NodeFrame>,
)> {
    let (frames, receiver) = mpsc::channel(64);
    let hello = wire::Hello {
        version: Some(agentrun_placement_wire::PLACEMENT),
        scheduler_instance_id: target.scheduler.clone(),
        node_id: target.node_id.clone(),
        instance_uid: target.instance.to_string(),
        stream_epoch: 1,
        sections: vec![StateSection::Totals as i32],
    };
    frames
        .send(wire::SchedulerFrame {
            sequence: 1,
            payload: Some(wire::scheduler_frame::Payload::Hello(hello)),
        })
        .await
        .map_err(|_| error::node("the placement channel", "the hello was not sent"))?;
    let stream = tonic::codegen::tokio_stream::wrappers::ReceiverStream::new(receiver);
    let mut replies = client
        .placement_channel(request(stream, token)?)
        .await
        .map_err(|status| error::node("the placement channel", status))?
        .into_inner();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        let frame = tokio::time::timeout_at(deadline, replies.message())
            .await
            .map_err(|_| error::node("the placement channel", "no hello answer within 30 s"))?
            .map_err(|status| error::node("the placement channel", status))?
            .ok_or_else(|| {
                error::node("the placement channel", "closed before its hello answer")
            })?;
        match frame.payload {
            Some(wire::node_frame::Payload::HelloAck(_)) => return Ok((frames, replies)),
            Some(wire::node_frame::Payload::TicketRejected(rejected)) => {
                return Err(error::node(
                    "the placement channel",
                    format!("the hello was refused: {rejected:?}"),
                ));
            }
            // Facts may come before the answer.
            _ => {}
        }
    }
}

/// What one placed create measured.
#[derive(Debug, Default)]
struct One {
    answered: Option<Duration>,
    settled: Option<Duration>,
    usable: Option<Duration>,
    sandbox: Option<(String, String)>,
    failure: Option<(String, String)>,
    wrong_template: bool,
}

/// The placed creates: checkpoints made, pushed at the placed level, the creates sent at once,
/// their guests followed and killed. Answers the report and the checkpoints made, for their
/// release.
pub async fn run(
    args: &Arc<OriginArgs>,
    producer: &Arc<Endpoint>,
    consumer: &Arc<Endpoint>,
    target: &Target,
    revision: u64,
    made: &mut Vec<Checkpoint>,
) -> Result<PlacedReport> {
    let template = args.placed_template.as_ref().unwrap_or(&args.template);
    let count = args.placed_creates.min(args.checkpoint_count()).max(1);
    let settle = args.aio_usable.then(|| {
        (
            usable_probe(args.gateway_port, args.business_port),
            args.business_id.clone().unwrap_or_default(),
        )
    });
    let checkpoints = steps::make_checkpoints_of(
        producer.clone(),
        args.clone(),
        steps::Making {
            template: template.clone(),
            fill: template == &args.template && !args.producer_builds_unfilled,
            settle,
            count,
        },
    )
    .await?;
    made.extend(checkpoints.iter().cloned());
    let templates = steps::push_templates(args, &checkpoints, &Level::placed(args))?;
    steps::push(consumer, args, &templates, revision, checkpoints.len()).await?;

    let token = consumer.control.clone();
    let address = args
        .consumer_placement
        .as_deref()
        .ok_or_else(|| error::node("the placed creates", "no --consumer-placement"))?;
    let channel = CleartextChannel::new(address)
        .map_err(|reason| error::node("--consumer-placement", reason))?;
    let mut client = NodePlacementClient::new(channel)
        .max_decoding_message_size(agentrun_fact_wire::MAX_FRAME_BYTES)
        .max_encoding_message_size(agentrun_fact_wire::MAX_FRAME_BYTES);
    let (frames, mut replies) = open_channel(&mut client, target, &token).await?;

    // Every create is built before the clock, its settle awaited by its operation.
    let width = args.placed_creates as usize;
    let mut planned = Vec::with_capacity(width);
    let mut settles = HashMap::with_capacity(width);
    for n in 0..width {
        let index = n % checkpoints.len();
        let operation = OperationId::new_create();
        let template = &templates[index / steps::STARTUPS_PER_TARGET];
        let create = try_create(args, target, template, &checkpoints[index], operation)?;
        let (settled, settle) = oneshot::channel::<(Instant, wire::CreateReply)>();
        settles.insert(create.operation_id.clone(), settled);
        planned.push((create, checkpoints[index].tenant.clone(), settle));
    }
    let reader = tokio::spawn(async move {
        // The settles the channel carries, each to the create that waits for it.
        while let Ok(Some(frame)) = replies.message().await {
            if let Some(wire::node_frame::Payload::CreateSettled(reply)) = frame.payload
                && let Some(settled) = settles.remove(&reply.operation_id)
            {
                let _ = settled.send((Instant::now(), reply));
            }
        }
    });

    let barrier = Arc::new(Barrier::new(planned.len() + 1));
    let mut tasks = JoinSet::new();
    for (create, tenant, settle) in planned {
        let mut client = client.clone();
        let barrier = barrier.clone();
        let token = token.clone();
        let guest = if args.aio_usable {
            Some(consumer.public()?.clone())
        } else {
            None
        };
        let usable = settle_probe(args);
        tasks.spawn(async move {
            let mut one = One::default();
            let sent = request(create, &token);
            barrier.wait().await;
            let began = Instant::now();
            let reply = match sent {
                Ok(sent) => client.try_create(sent).await,
                Err(error) => Err(tonic::Status::internal(error.to_string())),
            };
            one.answered = Some(began.elapsed());
            let reply = match reply {
                Ok(reply) => reply.into_inner(),
                Err(status) => {
                    one.failure = Some((
                        format!("status {:?}", status.code()),
                        status.message().to_owned(),
                    ));
                    return one;
                }
            };
            let ready = matches!(reply.outcome, Some(wire::create_reply::Outcome::Ready(_)));
            let creating = matches!(
                reply.outcome,
                Some(wire::create_reply::Outcome::Creating(_))
            );
            let settled = if ready {
                Some((Instant::now(), reply))
            } else if creating {
                match tokio::time::timeout(SETTLE_BOUND, settle).await {
                    Ok(Ok(settled)) => Some(settled),
                    Ok(Err(_)) => {
                        one.failure = Some((
                            "unsettled".to_owned(),
                            "the channel closed before the create settled".to_owned(),
                        ));
                        None
                    }
                    Err(_) => {
                        one.failure = Some((
                            "unsettled".to_owned(),
                            format!("no settle within {} s", SETTLE_BOUND.as_secs()),
                        ));
                        None
                    }
                }
            } else {
                one.failure = Some((class_of(&reply), format!("{reply:?}")));
                None
            };
            let Some((at, reply)) = settled else {
                return one;
            };
            let Some(sandbox) = ready_sandbox(&reply) else {
                one.failure = Some((class_of(&reply), format!("{reply:?}")));
                return one;
            };
            one.settled = Some(at.duration_since(began));
            one.sandbox = Some((sandbox.clone(), tenant));
            if let (Some(guest), Some((probe, business_id, bound))) = (guest, usable) {
                loop {
                    match steps::guest_output(&guest, &sandbox, &probe).await {
                        Ok(answer) => match judge(&answer, &business_id) {
                            Answered::Usable => {
                                one.usable = Some(began.elapsed());
                                break;
                            }
                            Answered::WrongTemplate(held) => {
                                one.wrong_template = true;
                                one.failure = Some((
                                    "wrong_template".to_owned(),
                                    format!("{sandbox} answered {held:?}, not {business_id:?}"),
                                ));
                                break;
                            }
                        },
                        Err(reason) if began.elapsed() > bound => {
                            one.failure = Some((
                                "unusable".to_owned(),
                                format!(
                                    "{sandbox} did not answer within {} s: {reason}",
                                    bound.as_secs()
                                ),
                            ));
                            break;
                        }
                        Err(_) => tokio::time::sleep(USABLE_POLL).await,
                    }
                }
            }
            one
        });
    }
    barrier.wait().await;
    let mut ones = Vec::with_capacity(width);
    while let Some(joined) = tasks.join_next().await {
        ones.push(joined.map_err(|error| error::node("a placed create's task", error))?);
    }
    drop(frames);
    reader.abort();

    let sandboxes: Vec<(String, String)> =
        ones.iter().filter_map(|one| one.sandbox.clone()).collect();
    let killed = steps::kill_all(consumer, &sandboxes).await;
    let mut report = summarize(width, &ones);
    if killed > 0 {
        report
            .failures
            .push(format!("{killed} placed guest(s) were not killed"));
    }
    Ok(report)
}

/// The probe, the ID and the bound a guest is followed with, where it is followed.
fn settle_probe(args: &OriginArgs) -> Option<(Vec<String>, String, Duration)> {
    args.aio_usable.then(|| {
        (
            usable_probe(args.gateway_port, args.business_port),
            args.business_id.clone().unwrap_or_default(),
            Duration::from_secs(args.usable_timeout_secs),
        )
    })
}

/// The report of the creates.
fn summarize(sent: usize, ones: &[One]) -> PlacedReport {
    let spans = |pick: fn(&One) -> Option<Duration>| -> Vec<Duration> {
        ones.iter().filter_map(pick).collect()
    };
    let answered = spans(|one| one.answered);
    let settled = spans(|one| one.settled);
    let usable = spans(|one| one.usable);
    let mut failed_by_class = BTreeMap::new();
    for (class, _) in ones.iter().filter_map(|one| one.failure.as_ref()) {
        *failed_by_class.entry(class.clone()).or_insert(0) += 1;
    }
    PlacedReport {
        sent,
        answered: (!answered.is_empty()).then(|| Population::of(&answered)),
        settled: (!settled.is_empty()).then(|| Population::of(&settled)),
        usable: (!usable.is_empty()).then(|| Population::of(&usable)),
        failed: ones.iter().filter(|one| one.failure.is_some()).count(),
        failed_by_class,
        wrong_template: ones.iter().filter(|one| one.wrong_template).count(),
        failures: ones
            .iter()
            .filter_map(|one| one.failure.as_ref())
            .map(|(class, detail)| format!("{class}: {detail}"))
            .take(10)
            .collect(),
    }
}

#[cfg(test)]
#[path = "placed.test.rs"]
mod tests;
