#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_fact_wire::{Catalog, Dictionaries, NodeState as Applied, ReportOutcome};
use agentrun_identity::TenantId;
use agentrun_launch::{AdmitConditions, CapacityLedger, Charge};

use super::*;

const ALL: [i32; 4] = [
    facts::StateSection::Totals as i32,
    facts::StateSection::Tenants as i32,
    facts::StateSection::Host as i32,
    facts::StateSection::Counts as i32,
];

/// The room of a node that holds one accepted create of `mib` for each of `tenants`.
fn room(revision: u64, tenants: &[(u64, u64)]) -> RoomStanding {
    let mut ledger = CapacityLedger::new(Charge::new(64, 64_000, 65_536, 0, 0));
    for (tenant, mib) in tenants {
        ledger
            .accept(
                agentrun_identity::OperationId::new_create(),
                TenantId::from_value(*tenant).unwrap(),
                Charge::new(1, 1_000, *mib, 0, 0),
                AdmitConditions::OPEN,
            )
            .unwrap();
    }
    RoomStanding {
        revision,
        view: ledger.view(),
        tenants: ledger.tenants().map(|(of, held)| (*of, *held)).collect(),
        rows: agentrun_node::RowTally::default(),
    }
}

#[test]
fn a_state_is_published_where_it_moved_or_at_a_beat() {
    let mut feed = StateFeed::new(1).unwrap();
    let host = HostStanding::default();
    let first = feed.publish((0, 0, 0), &host, &room(1, &[]), false);
    assert_eq!(first.unwrap().unwrap().state_seq(), 1);
    let same = feed.publish((0, 0, 0), &host, &room(1, &[]), false);
    assert!(same.unwrap().is_none());
    let beat = feed.publish((0, 0, 0), &host, &room(1, &[]), true);
    assert_eq!(beat.unwrap().unwrap().state_seq(), 1);
    let moved = feed.publish((0, 0, 0), &host, &room(2, &[(1, 512)]), false);
    assert_eq!(moved.unwrap().unwrap().state_seq(), 2);
}

/// A run that ended gives no room back while its VMM still exits: a scheduler told otherwise would
/// send a create there that the node refuses.
#[test]
fn a_report_counts_the_room_of_a_run_that_ended_until_its_vmm_exits() {
    let mut feed = StateFeed::new(1).unwrap();
    let mut ledger = CapacityLedger::new(Charge::new(64, 64_000, 65_536, 0, 0));
    let tag = agentrun_identity::NodeTag::from_value(7).unwrap();
    let sandbox = agentrun_identity::SandboxId::new(TenantId::from_value(1).unwrap(), 1, tag);
    let vmm = agentrun_identity::BackendId::new(agentrun_identity::BackendKind::Firecracker, 1, 1);
    let vmm = vmm.unwrap();
    let start = ledger
        .admit_start(
            sandbox,
            Charge::new(1, 1_000, 512, 0, 0),
            AdmitConditions::OPEN,
        )
        .unwrap();
    ledger.commit(start).unwrap();
    let mut told = |revision, ledger: &CapacityLedger| {
        let room = RoomStanding {
            revision,
            view: ledger.view(),
            tenants: ledger.tenants().map(|(of, held)| (*of, *held)).collect(),
            rows: agentrun_node::RowTally::default(),
        };
        let state = feed.publish((0, 0, 0), &HostStanding::default(), &room, true);
        let report = FeedStream::new(ALL).report(&state.unwrap().unwrap(), true);
        let report = report.unwrap();
        (report.totals.unwrap().committed.unwrap().entries.len(), {
            report.tenants.unwrap().upserts.len()
        })
    };
    let running = told(1, &ledger);
    assert!(running.0 > 0 && running.1 == 1);
    ledger.release_row(&sandbox, Some(vmm)).unwrap();
    assert_eq!(told(2, &ledger), running);
    ledger.release_exited(&vmm).unwrap();
    assert_eq!(told(3, &ledger), (0, 0));
}

#[test]
fn a_reader_of_the_reports_holds_the_state_that_was_published() {
    let mut feed = StateFeed::new(1).unwrap();
    let host = HostStanding::default();
    let catalog = Catalog::decode(Some(feed.catalog())).unwrap().0;
    let (mut state, mut dictionaries) = (Applied::new(), Dictionaries::default());
    let mut stream = FeedStream::new(ALL);
    let rooms: [&[(u64, u64)]; 4] = [&[(1, 512)], &[(1, 512), (2, 1_024)], &[(2, 1_024)], &[]];
    for (at, tenants) in rooms.iter().enumerate() {
        let of = room(at as u64 + 1, tenants);
        let published = feed.publish((0, 0, 0), &host, &of, false).unwrap().unwrap();
        let report = stream.report(&published, false).unwrap();
        // The first report of a stream builds on nothing; each later one on the last.
        assert_eq!(report.base_seq, at as u64);
        let outcome = state.apply(&report, &catalog, &mut dictionaries).unwrap();
        assert!(matches!(outcome, ReportOutcome::Applied(_)), "{outcome:?}");
        assert_eq!(state.tenants().count(), tenants.len());
    }
    let last = feed.publish((0, 0, 0), &host, &room(4, &[]), true);
    let full = stream.report(&last.unwrap().unwrap(), true).unwrap();
    assert_eq!(full.base_seq, 0);
}
