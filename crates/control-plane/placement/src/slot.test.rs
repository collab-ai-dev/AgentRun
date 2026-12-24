use agentrun_fact_wire::NodeState;
use agentrun_fact_wire::node::v1 as facts;
use proptest::prelude::*;

use super::*;
use crate::testkit::{self, VCPU, full_report, key, tenant, tenants_digest};

fn reader() -> FactReader {
    let mut reader = FactReader::new(key("node-a", 1), 3);
    let inventory = FactPayload::inventory(testkit::inventory("node-a", 1));
    assert!(matches!(
        reader.read(&inventory, UnixMs(0)).unwrap(),
        Read::Update(Update {
            inventory: true,
            full: false,
            ..
        })
    ));
    reader
}

fn read(reader: &mut FactReader, report: facts::StateReport, now: u64) -> Update {
    match reader
        .read(&FactPayload::state(report), UnixMs(now))
        .unwrap()
    {
        Read::Update(update) => update,
        other => panic!("{other:?}"),
    }
}

fn gap(state_seq: u64) -> FactPayload {
    FactPayload::state(facts::StateReport {
        state_seq,
        base_seq: state_seq - 1,
        beat_seq: state_seq,
        ..facts::StateReport::default()
    })
}

#[test]
fn a_gap_asks_once_and_ends_the_channel_when_nothing_closes_it() {
    let mut reader = reader();
    read(&mut reader, full_report(1, 1, &[], &[]), 1);
    assert!(matches!(
        reader.read(&gap(5), UnixMs(7)).unwrap(),
        Read::Resync(Gap::Base(_))
    ));
    // Three beats of five seconds.
    assert!(matches!(
        reader.read(&gap(6), UnixMs(15_006)).unwrap(),
        Read::Waiting
    ));
    assert!(reader.read(&gap(7), UnixMs(15_007)).is_err());

    // A full report closes it, and the next gap is a new one.
    let mut reader = self::reader();
    read(&mut reader, full_report(1, 1, &[], &[]), 1);
    reader.read(&gap(5), UnixMs(7)).unwrap();
    assert!(read(&mut reader, full_report(6, 2, &[], &[]), 9).full);
    assert!(matches!(
        reader.read(&gap(9), UnixMs(20_000)).unwrap(),
        Read::Resync(_)
    ));
}

#[test]
fn a_report_whose_tenants_do_not_explain_its_totals_ends_the_channel() {
    let mut reader = reader();
    let mut report = full_report(1, 1, &[(0, tenant(0), &[(VCPU, 1_000)])], &[]);
    report.totals.as_mut().unwrap().committed = Some(testkit::occupancy(&[(VCPU, 2_000)]));
    assert!(reader.read(&FactPayload::state(report), UnixMs(1)).is_err());
}

#[test]
fn a_slot_is_listed_once_and_holds_the_newest_facts_of_all_that_came() {
    let mut view = NodeViewOf::new();
    let slot = Slot::new(key("node-a", 1), view.pulse.clone());
    let (inbox, mut listed) = Inbox::new();
    let mut reader = reader();
    slot.put(
        read(
            &mut reader,
            full_report(1, 1, &[(0, tenant(0), &[(VCPU, 1_000)])], &[]),
            1,
        ),
        UnixMs(1),
        &inbox,
    );
    let mut change = facts::StateReport {
        state_seq: 2,
        base_seq: 1,
        beat_seq: 2,
        totals: full_report(2, 2, &[], &[]).totals,
        ..facts::StateReport::default()
    };
    change.tenants = Some(facts::TenantSection {
        upserts: Vec::new(),
        removed: vec![0],
        digest: tenants_digest(&[]),
    });
    slot.put(read(&mut reader, change, 5), UnixMs(5), &inbox);

    assert!(Arc::ptr_eq(&listed.try_recv().unwrap(), &slot));
    assert!(listed.try_recv().is_err());
    let (update, since) = slot.take().unwrap();
    // The first report was full, whatever came after it; what stands is the last.
    assert!(update.full);
    assert_eq!(since, UnixMs(1));
    assert_eq!(update.facts.state.state_seq(), 2);
    assert!(view.take(update));
    assert!(view.view.totals().usage.is_empty());
    assert!(slot.take().is_none());

    // Taken: the next one lists it again.
    slot.put(
        read(&mut reader, full_report(3, 3, &[], &[]), 9),
        UnixMs(9),
        &inbox,
    );
    assert!(listed.try_recv().is_ok());
    assert_eq!(slot.take().unwrap().1, UnixMs(9));
}

/// A view of one member with a channel.
struct NodeViewOf {
    view: crate::view::NodeView,
    pulse: Pulse,
}

impl NodeViewOf {
    fn new() -> Self {
        let mut view =
            crate::view::NodeView::new(agentrun_scheduling::DomainId::default_domain(), 3);
        view.set_membership([key("node-a", 1)].into());
        let pulse = view.attach(key("node-a", 1), UnixMs(0));
        NodeViewOf { view, pulse }
    }

    fn take(&mut self, update: Update) -> bool {
        self.view
            .put(&key("node-a", 1), &self.pulse, update, UnixMs(1))
    }
}

proptest! {
    /// Whatever part of a node's reports fold before the view takes them, the view ends the same.
    #[test]
    fn reports_that_fold_leave_the_view_as_reports_taken_one_by_one_do(
        steps in proptest::collection::vec(
            (any::<bool>(), 0usize..4, 0u64..3, any::<bool>()),
            1..40,
        ),
    ) {
        let (mut folded, mut single) = (NodeViewOf::new(), NodeViewOf::new());
        let mut reader = reader();
        let opening = Update {
            facts: reader.consumer.facts(),
            inventory: true,
            ..Update::default()
        };
        prop_assert!(folded.take(opening.clone()));
        prop_assert!(single.take(opening));
        let mut held = [0u64; 4];
        let mut waiting: Option<Update> = None;
        for (index, (full, which, vcpus, takes)) in steps.into_iter().enumerate() {
            let seq = index as u64 + 1;
            held[which] = vcpus * 1_000;
            let holds: Vec<_> = held
                .iter()
                .enumerate()
                .filter(|(_, vcpu)| **vcpu > 0)
                .map(|(t, vcpu)| (t as u32, tenant(t), [(VCPU, *vcpu)]))
                .collect();
            let refs: Vec<testkit::TenantHeld<'_>> = holds
                .iter()
                .map(|(t, id, held)| (*t, *id, held.as_slice()))
                .collect();
            let mut report = full_report(seq, seq, &refs, &[]);
            if seq > 1 && !full {
                // The same state as a change on the one before.
                report.base_seq = seq - 1;
                report.warm_keys_reset = false;
                let section = report.tenants.as_mut().unwrap();
                section.upserts.retain(|entry| entry.tenant_ordinal == which as u32);
                if held[which] == 0
                    && single.view.totals().usage.contains_key(&tenant(which))
                {
                    section.removed = vec![which as u32];
                }
            }
            let update = read(&mut reader, report, seq);
            prop_assert!(single.take(update.clone()));
            waiting = Some(match waiting.take() {
                Some(older) => older.then(update),
                None => update,
            });
            if takes && let Some(update) = waiting.take() {
                prop_assert!(folded.take(update));
                prop_assert_eq!(folded.view.totals(), single.view.totals());
            }
        }
        if let Some(update) = waiting {
            prop_assert!(folded.take(update));
        }
        prop_assert_eq!(folded.view.totals(), single.view.totals());
        let state = |of: &NodeViewOf| -> NodeState {
            of.view.state(&key("node-a", 1)).unwrap().clone()
        };
        prop_assert_eq!(state(&folded), state(&single));
        // A tenant that came and went between two takings moved nothing.
        let moved = |of: &mut NodeViewOf| of.view.cell().map(|cell| cell.moved).unwrap_or_default();
        let one_by_one = moved(&mut single);
        prop_assert!(moved(&mut folded).iter().all(|entry| one_by_one.contains(entry)));
    }
}
