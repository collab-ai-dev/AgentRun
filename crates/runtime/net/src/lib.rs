//! Host networking of a node, under its control process.

#![deny(unsafe_code)]

mod admission;
pub mod channel;
mod conntrack;
mod deny;
mod digest;
mod direct;
mod epoch;
mod error;
mod evidence;
mod exchange;
mod flows;
mod hub;
mod ipam;
mod joined;
mod links;
mod marks;
mod metrics;
mod names;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod namespace;
pub mod nft;
mod pace;
mod plan;
mod policy;
mod prove;
mod routes;
mod starts;
mod statistics;
mod stock;
mod sweep;
pub mod sys;
mod tables;
mod threads;

pub use admission::{
    Admission, AdmissionKey, AdmissionPhase, AdmitPlan, Forward, LISTENER_V4, LISTENER_V6,
    LinkCounters, NamespaceIdentity, listener_address, same_key,
};
pub use conntrack::{
    CtEntry, CtZones, IPCTNL_MSG_CT_DELETE, IPCTNL_MSG_CT_GET, IPCTNL_MSG_CT_GET_STATS,
    IPCTNL_MSG_CT_NEW, IPPROTO_TCP, IPPROTO_UDP, OnwardFlow, SOCK_DESTROY, SOCK_DIAG_BY_FAMILY,
    SockEntry, TableFill, ct_delete_onward, ct_delete_request, ct_dump_request, ct_stats_request,
    parse_ct_entry, parse_ct_stats, parse_sock_entry, parse_sock_entry_of, sock_destroy_request,
    sock_dump_request, sock_dump_request_of,
};
pub use deny::{deny_set_from_files, read_list};
pub use digest::{
    DnsServers, MAX_DNS_SERVERS, NO_DNS_SERVERS, composition_digest, digest_hex, effective_digest,
};
pub use direct::REFUSED_DIRECT;
pub use epoch::{DiagSockets, EpochProof, EpochSockets, Leftover, host_marks, sweep_epoch};
pub use error::{NetError, Result};
pub use evidence::{
    Evidence, EvidencePhase, PURGE_BATCH, close_update, commit_update, forget_evidence,
    read_evidence, write_evidence,
};
pub use exchange::close_aside;
pub use flows::{
    HubLook, TRIM_KEEPS, TRIM_WAIT, TRIM_WAIT_MOST, TrimPace, Trimmed, look_at_hub, surplus_of,
    trim_hub,
};
pub use hub::{
    Binding, GATEWAY_MAC, GUEST_MAC, GuestLink, HUB_TABLE, HubLimits, HubSettings, HubTables,
    LISTENER4, LISTENER6, LiveBinding, STEER_TABLE, SlotElements, UPLINK_HUB_MAC, UPLINK_ROOT_MAC,
    claim_install, host_gate, link_local, seal_host_gates,
};
pub use ipam::{
    EARLY_REUSE, Ipam, IpamCounts, IpamSettings, MAX_SUBNETS, Retired, SWEEP_HOLD, SlotGeneration,
    UplinkAddresses,
};
pub use joined::{BatchError, BatchSender, JoinedSocket, MAX_BATCH_MESSAGES};
pub use links::{
    DeleteLink, DeleteMulticastRoute, DeviceRoute, FwmarkRule, LinkSetup, NewDummy, NewVeth,
    NoQueue, VethPeer, exists, no_address, no_device, no_route,
};
pub use marks::{
    ADMISSION_BIT, AdmissionMark, Claim, ClaimDecision, GENERATION_BASE, GenerationMark,
    LOCAL_DELIVERY, LedgerState, MarkLedger, MarkRange, NetworkEpoch, RESERVATION_BLOCK, Take,
    Zone,
};
pub use metrics::{
    AdmissionOutcome, BATCH_EDGES, ConnectionTable, Doom, EndedStep, EndedTransaction, GroupState,
    IpamFamily, IpamSlot, IpamState, NET_METRICS, NetMetrics, PlaceState, RefusedFlow, SlotCounts,
    SlotPlace, SlotStep, StepEnd, Supplied, TRANSACTION_EDGES, TableSocket, TransactionEnd,
    WorkerCounts,
};
pub use names::{
    CLAIM_TABLE_PREFIX, HostNames, HubTag, IFNAME_MAX, IfName, LOOPBACK, POLICY_TABLE_PREFIX,
    STEER, UPLINK_HUB,
};
pub use pace::{
    BUILD_RECHECK, BUILDS_BESIDE_A_START, Backoff, BuildTicket, FIRST_BACKOFF, LAST_BACKOFF, Pace,
    SLOW_BUILD, SLOW_FACTOR, Told,
};
pub use plan::{
    FragmentLimits, HubPlan, PlannedAddress, PlannedNeighbour, PlannedRoute, RouteTarget, Sysctl,
    TPROXY_RULE_PRIORITY, TPROXY_TABLE, TapSettings,
};
pub use policy::{
    CT_ESTABLISHED_RELATED, CT_INVALID_UNTRACKED, DENIED_DIALS, PolicyTable, PolicyTableSettings,
};
pub use prove::{NetworkProof, prove_network};
pub use routes::{
    DeleteAddress, DeleteRoute, HostRoute, LinkAddress, RoutesBeside, address_dump_request,
    earlier_addresses, earlier_routes, judge_routes, parse_address, parse_route,
    route_dump_request,
};
pub use starts::{RunningStarts, START_QUIET};
pub use statistics::LinkView;
pub use stock::{
    ATTACH_AGAIN, ATTACH_TRIES, Attaching, DESTROY_PACE, DESTROY_URGENT, Drained, RELEASE_READY,
    ReleaseTicket, SPENT_RECHECK, SlotStock, StockSettings, Stray, TARGET_RELAX, Work, YIELD_MOST,
};
pub use sweep::{
    Halved, Purge, Purged, Refusal, SWEEP_AGE, SWEEP_APART, SWEEP_BATCH, SWEEP_RETRY,
    SWEEP_RETRY_MOST, SweepPass, SweptHub, in_halves, pass_due,
};
pub use tables::{
    DroppingChain, chain_dump_request, parse_dropping_chain, parse_table, rule_dump_request,
    rule_names, table_dump_request,
};
