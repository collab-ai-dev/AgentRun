#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_fact_wire::{Catalog, Dictionaries, NodeState as Applied, ReportOutcome};
use agentrun_scheduling::ResourceVector;

use super::*;

fn tenant(n: u64) -> TenantId {
    TenantId::from_value(500 + n).unwrap()
}

fn catalog() -> Arc<CatalogIndex> {
    Arc::new(CatalogIndex::standard(3).unwrap())
}

fn snapshot(catalog: &CatalogIndex, tenants: &[(TenantId, Charge)]) -> StateSnapshot {
    let mut total = Charge::ZERO;
    for (_, charge) in tenants {
        total = total.checked_add(charge).unwrap();
    }
    StateSnapshot {
        totals: facts::StateTotals {
            capacity_revision: 1,
            committed: Some(wire_occupancy(&catalog.occupancy(&total).unwrap())),
            offered: Some(wire_occupancy(&[])),
            ..facts::StateTotals::default()
        },
        tenants: Tenants::next(&Arc::default(), tenants, catalog).unwrap(),
        host: facts::HostState {
            pressure: facts::Pressure::Normal as i32,
            drain_progress: facts::DrainProgress::Open as i32,
            ..facts::HostState::default()
        },
        counts: facts::SandboxCounts {
            running: tenants.len() as u64,
            ..facts::SandboxCounts::default()
        },
        ..StateSnapshot::default()
    }
}

/// Publishes snapshots as the node does: the sequence of the state rises with a change.
#[derive(Default)]
struct States(Option<Published>);

impl States {
    fn publish(&mut self, snapshot: StateSnapshot) -> Published {
        let (state_seq, beat_seq) = self
            .0
            .as_ref()
            .map_or((0, 0), |last| (last.state_seq, last.beat_seq));
        let same = self
            .0
            .as_ref()
            .is_some_and(|last| *last.snapshot == snapshot);
        let published = Published {
            snapshot: Arc::new(snapshot),
            state_seq: state_seq + u64::from(!same),
            beat_seq: beat_seq + 1,
        };
        self.0 = Some(published.clone());
        published
    }
}

const ALL: [facts::StateSection; 9] = [
    facts::StateSection::Totals,
    facts::StateSection::Tenants,
    facts::StateSection::Host,
    facts::StateSection::Counts,
    facts::StateSection::Holdings,
    facts::StateSection::Warm,
    facts::StateSection::Images,
    facts::StateSection::Disk,
    facts::StateSection::Mounts,
];

struct Reader {
    state: Applied,
    catalog: Catalog,
    dictionaries: Dictionaries,
}

impl Reader {
    fn new(index: &CatalogIndex) -> Self {
        Reader {
            state: Applied::new(),
            catalog: Catalog::decode(Some(index.wire())).unwrap().0,
            dictionaries: Dictionaries::default(),
        }
    }

    fn apply(&mut self, report: &facts::StateReport) {
        match self
            .state
            .apply(report, &self.catalog, &mut self.dictionaries)
            .unwrap()
        {
            ReportOutcome::Applied(_) => {}
            ReportOutcome::Gap(why) => panic!("a gap: {why:?}"),
        }
    }

    fn held(&self, tenant: TenantId) -> Option<ResourceVector> {
        self.state
            .tenant(&tenant)
            .map(|held| held.to_vector().unwrap())
    }
}

#[test]
fn a_charge_occupies_the_catalog_by_ordinal_in_its_units() {
    let catalog = catalog();
    let occupancy = catalog
        .occupancy(&Charge::new(1, 2_000, 512, 1_024, 0))
        .unwrap();
    assert_eq!(
        occupancy,
        [(0, 1), (1, 2_000), (2, 512 << 20), (3, 1_024 << 20)]
    );
    assert!(catalog.occupancy(&Charge::ZERO).unwrap().is_empty());
}

#[test]
fn a_tenant_that_holds_what_it_held_is_the_same_entry_and_an_equal_set_the_same_value() {
    let catalog = catalog();
    let one = Charge::new(1, 1_000, 256, 1_024, 0);
    let two = Charge::new(1, 2_000, 512, 1_024, 0);
    let first = Tenants::next(
        &Arc::default(),
        &[(tenant(0), one), (tenant(1), two)],
        &catalog,
    )
    .unwrap();
    let same = Tenants::next(&first, &[(tenant(0), one), (tenant(1), two)], &catalog).unwrap();
    assert!(Arc::ptr_eq(&first, &same));
    let moved = Tenants::next(&first, &[(tenant(0), one), (tenant(2), two)], &catalog).unwrap();
    assert!(Arc::ptr_eq(
        &first.held.get(&tenant(0)).unwrap().held,
        &moved.held.get(&tenant(0)).unwrap().held
    ));
    // The digest is of what is held, however the set came to be.
    let afresh = Tenants::next(
        &Arc::default(),
        &[(tenant(2), two), (tenant(0), one)],
        &catalog,
    )
    .unwrap();
    assert_eq!(moved, afresh);
    let empty = Tenants::next(&moved, &[], &catalog).unwrap();
    assert_eq!(*empty, Tenants::default());
}

/// However the tenants of a node come, change and go, the kept digest is that of the same set made
/// afresh, and what did not change is shared with the state before.
#[test]
fn a_set_of_tenants_followed_change_by_change_is_the_set_made_afresh() {
    let catalog = catalog();
    let mut standing: BTreeMap<TenantId, Charge> = BTreeMap::new();
    let mut kept = Arc::<Tenants>::default();
    let mut draw = 7u64;
    for step in 0..600u64 {
        draw = draw.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let who = tenant((draw >> 33) % 90);
        match (draw >> 60) % 4 {
            0 => drop(standing.remove(&who)),
            // A tenant that holds nothing is as one that is not there.
            1 => drop(standing.insert(who, Charge::default())),
            _ => drop(standing.insert(who, Charge::new(1, 1_000 * (1 + step % 7), 256, 64, 0))),
        }
        let listed: Vec<_> = standing
            .iter()
            .map(|(who, charge)| (*who, *charge))
            .collect();
        let next = Tenants::next(&kept, &listed, &catalog).unwrap();
        let afresh = Tenants::next(&Arc::default(), &listed, &catalog).unwrap();
        assert_eq!(next, afresh, "at step {step}");
        assert!(SharedMap::changes(&kept.held, &next.held).len() <= 1);
        kept = next;
    }
    assert!(kept.held.len() > 20);
}

#[test]
fn full_and_change_reports_apply_with_matching_digests() {
    let catalog = catalog();
    let mut publisher = States::default();
    let mut encoder = StateEncoder::new(ALL.iter().map(|section| *section as i32));
    let mut ordinals = TenantOrdinals::default();
    let mut reader = Reader::new(&catalog);
    let one = Charge::new(1, 1_000, 256, 1_024, 0);
    let two = Charge::new(1, 2_000, 512, 1_024, 0);

    let published = publisher.publish(snapshot(&catalog, &[(tenant(0), one), (tenant(1), two)]));
    let full = encoder.report(&published, false, &mut ordinals).unwrap();
    assert_eq!(full.base_seq, 0, "the first report is full");
    assert_eq!(full.tenant_dict.len(), 2);
    assert!(
        full.holdings.is_none(),
        "a node with no holdings source states none"
    );
    assert!(full.warm.is_some() && full.warm_keys_reset);
    reader.apply(&full);
    assert_eq!(reader.held(tenant(1)).unwrap().get("vcpu"), 2_000);

    // Nothing changed: a beat carries its sequences alone.
    let beat = encoder
        .report(
            &publisher.publish(snapshot(&catalog, &[(tenant(0), one), (tenant(1), two)])),
            false,
            &mut ordinals,
        )
        .unwrap();
    assert_eq!(beat.base_seq, beat.state_seq);
    assert!(
        beat.totals.is_none()
            && beat.tenants.is_none()
            && beat.host.is_none()
            && beat.counts.is_none()
    );
    reader.apply(&beat);

    // A tenant leaves, another arrives.
    let published = publisher.publish(snapshot(&catalog, &[(tenant(1), two), (tenant(2), one)]));
    let change = encoder.report(&published, false, &mut ordinals).unwrap();
    assert_ne!(change.base_seq, 0);
    let section = change.tenants.as_ref().unwrap();
    assert_eq!(section.upserts.len(), 1);
    assert_eq!(section.removed.len(), 1);
    assert_eq!(
        change.tenant_dict.len(),
        1,
        "only the new tenant is introduced"
    );
    reader.apply(&change);
    assert!(reader.held(tenant(0)).is_none());
    assert_eq!(reader.held(tenant(2)).unwrap().get("sandbox"), 1);
    assert_eq!(
        reader.state.check(
            &Charge::new(64, 1_000_000, 1_000_000, 1_000_000, 0)
                .to_resource_vector()
                .unwrap()
        ),
        None
    );

    // After a reset of the dictionary a removal binds its tenant again.
    ordinals.clear();
    let mut reader = Reader::new(&catalog);
    reader.apply(&encoder.report(&published, true, &mut ordinals).unwrap());
    let published = publisher.publish(snapshot(&catalog, &[(tenant(2), one)]));
    let change = encoder.report(&published, false, &mut ordinals).unwrap();
    reader.apply(&change);
    assert!(reader.held(tenant(1)).is_none());
}

#[test]
fn the_host_section_reports_degraded_traffic_and_its_return() {
    let catalog = catalog();
    let mut publisher = States::default();
    let mut encoder = StateEncoder::new([facts::StateSection::Host as i32]);
    let mut ordinals = TenantOrdinals::default();
    let first = encoder
        .report(
            &publisher.publish(snapshot(&catalog, &[])),
            true,
            &mut ordinals,
        )
        .unwrap();
    assert!(first.host.is_some_and(|host| !host.traffic_degraded));
    let mut degraded = snapshot(&catalog, &[]);
    degraded.host.traffic_degraded = true;
    let change = encoder
        .report(&publisher.publish(degraded), false, &mut ordinals)
        .unwrap();
    assert!(
        change.host.is_some_and(|host| host.traffic_degraded),
        "a change of the traffic alone is reported"
    );
    let back = encoder
        .report(
            &publisher.publish(snapshot(&catalog, &[])),
            false,
            &mut ordinals,
        )
        .unwrap();
    assert!(back.host.is_some_and(|host| !host.traffic_degraded));
}

#[test]
fn a_reader_reads_only_its_sections() {
    let catalog = catalog();
    let mut publisher = States::default();
    let mut encoder = StateEncoder::new([facts::StateSection::Host as i32]);
    let report = encoder
        .report(
            &publisher.publish(snapshot(
                &catalog,
                &[(tenant(0), Charge::new(1, 1_000, 1, 1, 0))],
            )),
            true,
            &mut TenantOrdinals::default(),
        )
        .unwrap();
    assert!(report.host.is_some());
    assert!(report.totals.is_none() && report.tenants.is_none() && report.counts.is_none());
    assert!(report.tenant_dict.is_empty());
}

#[test]
fn a_stream_s_dictionary_names_a_tenant_once_and_refuses_what_it_has_no_number_for() {
    let mut ordinals = TenantOrdinals::default();
    for n in 0..65_536u64 {
        assert_eq!(
            ordinals.ordinal(tenant(n)).unwrap(),
            u32::try_from(n).unwrap()
        );
    }
    assert_eq!(
        ordinals.ordinal(tenant(5)).unwrap(),
        5,
        "a bound tenant keeps its ordinal"
    );
    assert!(ordinals.ordinal(tenant(70_000)).is_err());
    assert_eq!(ordinals.take_additions().len(), 65_536);
    ordinals.clear();
    assert_eq!(ordinals.ordinal(tenant(70_000)).unwrap(), 0);
}

fn holdings(revision: u64, templates: &[(&str, u8)]) -> Option<Arc<Holdings>> {
    Some(Arc::new(Holdings {
        cut: false,
        revision,
        templates: templates
            .iter()
            .map(|(template, readiness)| {
                (
                    (*template).to_owned(),
                    crate::facts::Holding {
                        identity_digest: format!("sha256:{}", "a".repeat(64)),
                        readiness: *readiness,
                    },
                )
            })
            .collect(),
    }))
}

fn warm(entries: &[(TenantId, &str, u64, u64)]) -> Arc<Warm> {
    Arc::new(Warm::of(
        entries
            .iter()
            .map(|(tenant, key, ready, creating)| {
                (
                    (*tenant, (*key).to_owned()),
                    WarmCount {
                        ready: *ready,
                        creating: *creating,
                        oldest_ready_age_secs: (*ready > 0).then_some(7),
                    },
                )
            })
            .collect(),
    ))
}

#[test]
fn holdings_warm_stock_images_mounts_and_offers_travel_and_apply() {
    let catalog = catalog();
    let mut publisher = States::default();
    let mut encoder = StateEncoder::new(ALL.iter().map(|section| *section as i32));
    let mut ordinals = TenantOrdinals::default();
    let mut reader = Reader::new(&catalog);
    let one = Charge::new(1, 1_000, 256, 1_024, 0);
    let mut first = snapshot(&catalog, &[(tenant(0), one)]);
    let offered = catalog.occupancy(&Charge::new(1, 500, 128, 0, 0)).unwrap();
    first.totals.offered = Some(wire_occupancy(&offered));
    first.totals.queued_tickets = 2;
    first.totals.live_offers = 1;
    first.totals.queue_revision = 5;
    let images = vec![(
        "art1-t0a1b2c3-0123456789abcdef0123456789abcdef".to_owned(),
        false,
    )];
    first.vitals = Arc::new(Vitals::of(
        holdings(0, &[("t0a1b2c3/base@1", 0), ("t0a1b2c3/py@2", 3)]),
        images.clone(),
        vec![1, 0],
        None,
    ));
    first.warm = warm(&[(tenant(0), "base", 2, 1), (tenant(1), "py", 0, 1)]);
    let full = encoder
        .report(&publisher.publish(first.clone()), false, &mut ordinals)
        .unwrap();
    let totals = full.totals.as_ref().unwrap();
    assert_eq!(
        (
            totals.queued_tickets,
            totals.live_offers,
            totals.queue_revision
        ),
        (2, 1, 5)
    );
    assert!(!totals.offered.as_ref().unwrap().entries.is_empty());
    assert_eq!(full.holdings.as_ref().unwrap().upserts.len(), 2);
    assert_eq!(full.warm.as_ref().unwrap().upserts.len(), 2);
    assert_eq!(full.warm_keys.len(), 2);
    assert_eq!(full.images.as_ref().unwrap().images.len(), 1);
    assert_eq!(full.mounts.as_ref().unwrap().counts, vec![1, 0]);
    reader.apply(&full);
    assert_eq!(reader.state.holdings().unwrap().templates.len(), 2);
    assert_eq!(reader.state.warm().len(), 2);
    assert_eq!(reader.state.mounts(), Some(&[1, 0][..]));

    assert!(full.disk.is_none() && reader.state.disk().is_none());

    // A template is forgotten, one key's stock moves, another key appears and one leaves; the
    // node's disks are measured.
    let mut second = first.clone();
    let disk = facts::DiskState {
        free_sandbox_bytes: 9 << 30,
        free_artifact_bytes: 3 << 30,
    };
    second.vitals = Arc::new(Vitals {
        disk: Some(disk),
        ..Vitals::of(
            holdings(1, &[("t0a1b2c3/py@2", 3)]),
            images,
            vec![0, 0],
            None,
        )
    });
    second.warm = warm(&[(tenant(0), "base", 1, 0), (tenant(2), "go", 1, 0)]);
    let change = encoder
        .report(&publisher.publish(second.clone()), false, &mut ordinals)
        .unwrap();
    assert_ne!(change.base_seq, 0);
    assert!(change.totals.is_none() && change.images.is_none());
    assert_eq!(change.disk, Some(disk));
    let held = change.holdings.as_ref().unwrap();
    assert_eq!(
        (held.upserts.len(), held.removed.len(), held.revision),
        (0, 1, 1)
    );
    let stock = change.warm.as_ref().unwrap();
    assert_eq!((stock.upserts.len(), stock.removed.len()), (2, 1));
    assert_eq!(change.warm_keys.len(), 1, "only the new key is introduced");
    reader.apply(&change);
    assert_eq!(reader.state.holdings().unwrap().templates.len(), 1);
    assert_eq!(reader.state.warm().len(), 2);
    assert_eq!(reader.state.mounts(), Some(&[0, 0][..]));

    // Nothing changed: no section travels.
    let beat = encoder
        .report(&publisher.publish(second), false, &mut ordinals)
        .unwrap();
    assert!(beat.holdings.is_none() && beat.warm.is_none() && beat.mounts.is_none());
    reader.apply(&beat);
}

#[test]
fn a_stream_s_warm_keys_start_again_with_each_full_report() {
    let catalog = catalog();
    let mut publisher = States::default();
    let mut encoder = StateEncoder::new([facts::StateSection::Warm as i32]);
    let mut ordinals = TenantOrdinals::default();
    let mut state = snapshot(&catalog, &[]);
    state.warm = warm(&[(tenant(0), "base", 1, 0)]);
    let published = publisher.publish(state);
    let full = encoder.report(&published, false, &mut ordinals).unwrap();
    assert_eq!(full.warm_keys[0].ordinal, 0);
    let again = encoder.report(&published, true, &mut ordinals).unwrap();
    assert!(again.warm_keys_reset);
    assert_eq!(
        again.warm_keys.len(),
        1,
        "a full report introduces its keys again"
    );
}

/// A small generator, so that a failure names its seed.
struct Draw(u64);

impl Draw {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % bound
    }
}

/// Whatever changes between two reports and however many states a slow stream passes over, its
/// reader holds the state of the last report: every section's digest is checked as it applies.
#[test]
fn a_reader_follows_any_history_of_states_through_the_reports_it_gets() {
    let catalog = catalog();
    for seed in 1..=40u64 {
        let mut draw = Draw(seed * 0x9e37_79b9);
        let mut publisher = States::default();
        let mut encoder = StateEncoder::new(ALL.iter().map(|section| *section as i32));
        let mut ordinals = TenantOrdinals::default();
        let mut reader = Reader::new(&catalog);
        let mut held: BTreeMap<TenantId, Charge> = BTreeMap::new();
        let mut stock: BTreeMap<(TenantId, String), WarmCount> = BTreeMap::new();
        let mut state = snapshot(&catalog, &[]);
        for step in 0..250u64 {
            for _ in 0..=draw.below(3) {
                let who = tenant(draw.below(12));
                match draw.below(6) {
                    0 => {
                        held.remove(&who);
                    }
                    1 | 2 => {
                        let cpus = 1 + draw.below(4);
                        held.insert(who, Charge::new(1, cpus * 1_000, 256, 1, 0));
                    }
                    3 => {
                        let key = format!("key-{}", draw.below(5));
                        let count = WarmCount {
                            ready: draw.below(3),
                            creating: draw.below(2),
                            oldest_ready_age_secs: None,
                        };
                        if count == WarmCount::default() {
                            stock.remove(&(who, key));
                        } else {
                            stock.insert((who, key), count);
                        }
                    }
                    4 => state.host.draining = !state.host.draining,
                    _ => {
                        state.vitals = Arc::new(Vitals::of(
                            holdings(step, &[("a/b@1", 0)][..usize::from(draw.below(2) == 0)]),
                            Vec::new(),
                            vec![u32::try_from(draw.below(3)).unwrap()],
                            None,
                        ));
                    }
                }
            }
            let tenants: Vec<(TenantId, Charge)> =
                held.iter().map(|(who, charge)| (*who, *charge)).collect();
            let now = snapshot(&catalog, &tenants);
            state.totals = now.totals;
            state.totals.capacity_revision = step + 1;
            state.tenants = Tenants::next(&state.tenants, &tenants, &catalog).unwrap();
            state.warm = Arc::new(Warm::of(stock.clone()));
            let published = publisher.publish(state.clone());
            if draw.below(3) == 0 {
                continue;
            }
            let full = draw.below(20) == 0;
            let report = encoder.report(&published, full, &mut ordinals).unwrap();
            reader.apply(&report);
            assert_eq!(
                reader.state.tenants().count(),
                held.len(),
                "seed {seed}, step {step}"
            );
            for (who, charge) in &held {
                assert_eq!(
                    reader.held(*who).unwrap().get("vcpu"),
                    charge.to_resource_vector().unwrap().get("vcpu"),
                    "seed {seed}, step {step}"
                );
            }
            assert_eq!(reader.state.warm().len(), stock.len());
            assert_eq!(reader.state.host().unwrap().draining, state.host.draining);
        }
    }
}

/// Tenants and warm keys come and go for longer than the stream has ordinals: the report that finds
/// none left is a full one with fresh dictionaries, the next is a change again, and the reader never
/// loses the state.
#[test]
fn a_stream_that_ran_out_of_ordinals_starts_its_dictionaries_again() {
    // Each step has 512 tenants of its own, each with a warm key of its own.
    const EACH: u64 = 512;
    let catalog = catalog();
    let mut publisher = States::default();
    let mut encoder = StateEncoder::new(ALL.iter().map(|section| *section as i32));
    let mut ordinals = TenantOrdinals::default();
    let mut reader = Reader::new(&catalog);
    let mut again = Vec::new();
    for step in 0..300u64 {
        let live = step * EACH..(step + 1) * EACH;
        let held: Vec<(TenantId, Charge)> = live
            .clone()
            .map(|n| (tenant(n), Charge::new(1, 1_000, 1, 1, 0)))
            .collect();
        let mut state = snapshot(&catalog, &held);
        let keys: Vec<String> = live.clone().map(|n| format!("key-{n}")).collect();
        let stock: Vec<(TenantId, &str, u64, u64)> = held
            .iter()
            .zip(&keys)
            .map(|((who, _), key)| (*who, key.as_str(), 1, 0))
            .collect();
        state.warm = warm(&stock);
        let report = encoder
            .report(&publisher.publish(state), false, &mut ordinals)
            .unwrap();
        let full = report.base_seq == 0;
        assert_eq!(full, report.warm_keys_reset);
        if full && step > 0 {
            assert!(report.tenants_reset);
            assert_eq!(report.warm_keys.len(), 512, "only what is live is named");
            assert_eq!(report.tenant_dict.len(), 512);
            again.push(step);
        }
        reader.apply(&report);
        assert_eq!(reader.state.tenants().count(), 512, "after step {step}");
        assert_eq!(reader.state.warm().len(), 512);
        assert!(reader.held(tenant(step * EACH)).is_some());
    }
    assert_eq!(again, [128, 256], "65,536 tenants, and as many keys");
}

/// A dense host's small tenants are all there at one time.
#[test]
fn a_node_of_five_thousand_tenants_states_them_all_and_goes_on() {
    let catalog = catalog();
    let mut publisher = States::default();
    let mut encoder = StateEncoder::new(ALL.iter().map(|section| *section as i32));
    let mut ordinals = TenantOrdinals::default();
    let mut reader = Reader::new(&catalog);
    let mut held: Vec<(TenantId, Charge)> = (0..5_000)
        .map(|n| (tenant(n), Charge::new(1, 1_000, 1, 1, 0)))
        .collect();
    let opening = encoder
        .report(
            &publisher.publish(snapshot(&catalog, &held)),
            true,
            &mut ordinals,
        )
        .unwrap();
    reader.apply(&opening);
    assert_eq!(reader.state.tenants().count(), 5_000);
    // Then one goes and one comes, and the stream goes on with changes.
    held.remove(7);
    held.push((tenant(5_000), Charge::new(1, 1_000, 1, 1, 0)));
    let change = encoder
        .report(
            &publisher.publish(snapshot(&catalog, &held)),
            false,
            &mut ordinals,
        )
        .unwrap();
    assert!(change.base_seq > 0);
    assert_eq!(change.tenant_dict.len(), 1);
    reader.apply(&change);
    assert!(reader.held(tenant(7)).is_none());
    assert!(reader.held(tenant(5_000)).is_some());
}

#[test]
fn more_live_tenants_than_a_fresh_dictionary_holds_is_an_error_and_never_a_part_of_them() {
    let catalog = catalog();
    let mut publisher = States::default();
    let mut encoder = StateEncoder::new([facts::StateSection::Tenants as i32]);
    let held: Vec<(TenantId, Charge)> = (0..65_537)
        .map(|n| (tenant(n), Charge::new(1, 1, 1, 1, 0)))
        .collect();
    let published = publisher.publish(snapshot(&catalog, &held));
    assert!(
        encoder
            .report(&published, true, &mut TenantOrdinals::default())
            .is_err()
    );
    let published = publisher.publish(snapshot(&catalog, &held[1..]));
    let report = encoder
        .report(&published, true, &mut TenantOrdinals::default())
        .unwrap();
    assert_eq!(report.tenants.unwrap().upserts.len(), 65_536);
}

#[test]
fn of_more_images_than_a_node_may_state_the_first_are_stated_each_once() {
    let held = (0..IMAGES + 9).map(|n| (format!("c{n:06}"), n % 2 == 0));
    // One restored from its image is also one the node sealed.
    let images = first_images([("c000001".to_owned(), true)].into_iter().chain(held));
    assert_eq!(images.len(), IMAGES);
    assert_eq!(images[1], ("c000001".to_owned(), true));
    assert!(images.is_sorted() && images.last().unwrap().0 == format!("c{:06}", IMAGES - 1));
}

/// A name of the longest length, another for each `n`, that deflates to nothing smaller in
/// practice: what a tenant may choose.
fn longest(n: u64) -> String {
    use sha2::{Digest, Sha256};
    let mut name = String::new();
    for part in 0u8.. {
        let digest = Sha256::digest([&n.to_be_bytes()[..], &[part]].concat());
        name.extend(digest.iter().map(|byte| format!("{byte:02x}")));
        if name.len() >= 240 {
            break;
        }
    }
    name.truncate(240);
    name
}

fn digest(n: u64) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    Sha256::digest(n.to_be_bytes()).to_vec()
}

/// The state of a node that holds as much of everything as it may state, with as many tenants
/// and warm keys as it runs sandboxes.
fn fullest(catalog: &CatalogIndex, keys_from: u64) -> StateSnapshot {
    use agentrun_fact_wire::limits;
    const SANDBOXES: u64 = 4_096;
    let tenants: Vec<(TenantId, Charge)> = (0..SANDBOXES)
        .map(|n| (tenant(n), Charge::new(1, 1_000, 1 << 20, 1 << 20, 1)))
        .collect();
    let list = |from: u64| -> Vec<Vec<u8>> {
        (0..limits::PROVIDER_DIGESTS as u64)
            .map(|n| digest(from + n))
            .collect()
    };
    let provider = facts::RangeProviderInventory {
        endpoint_id: longest(0),
        node_instance: longest(1),
        direct_addresses: (0..limits::PROVIDER_ADDRESSES as u64)
            .map(longest)
            .collect(),
        generation: u64::MAX,
        sequence: u64::MAX,
        manifest_digests: list(0),
        root_manifests: list(10_000),
        document_digests: list(20_000),
        artifact_bindings: (0..limits::PROVIDER_DIGESTS as u64)
            .map(|n| {
                let hex = digest(n).iter().map(|byte| format!("{byte:02x}")).collect();
                (artifact(n), hex)
            })
            .collect(),
        available_read_permits: u32::MAX,
        available_buffer_bytes: u64::MAX,
        sampled_at_ms: i64::MAX,
        valid_for_secs: 120,
        ..facts::RangeProviderInventory::default()
    };
    let holdings = Holdings {
        revision: u64::MAX,
        templates: (0..limits::TEMPLATES as u64)
            .map(|n| {
                let holding = crate::facts::holdings::Holding {
                    identity_digest: format!("sha256:{}", &longest(n)[..64]),
                    readiness: 63,
                };
                (longest(n), holding)
            })
            .collect(),
        cut: true,
    };
    let images = (0..limits::IMAGES as u64)
        .map(|n| (artifact(n), true))
        .collect();
    let mounts = vec![u32::MAX; limits::MOUNT_PROVIDERS];
    let stock = (0..SANDBOXES)
        .map(|n| {
            let count = WarmCount {
                ready: 1,
                creating: 1,
                oldest_ready_age_secs: Some(u64::from(u32::MAX)),
            };
            ((tenant(n), longest(keys_from + n)), count)
        })
        .collect();
    StateSnapshot {
        warm: Arc::new(Warm::of(stock)),
        vitals: Arc::new(Vitals::of(
            Some(Arc::new(holdings)),
            images,
            mounts,
            Some(provider),
        )),
        ..snapshot(catalog, &tenants)
    }
}

fn artifact(n: u64) -> String {
    format!("art1-tenant01-{}", &longest(n)[..32])
}

/// A report the frame does not take ends every stream of the node, and the next one the same: so
/// the largest there can be is measured, as it is before it is deflated.
#[test]
fn the_largest_report_of_a_node_fits_a_frame() {
    let catalog = catalog();
    let mut publisher = States::default();
    let sections = ALL
        .iter()
        .chain([&facts::StateSection::RangeProvider])
        .map(|section| *section as i32);
    let mut encoder = StateEncoder::new(sections);
    let mut ordinals = TenantOrdinals::default();
    let mut reader = Reader::new(&catalog);
    let full = encoder
        .report(
            &publisher.publish(fullest(&catalog, 0)),
            true,
            &mut ordinals,
        )
        .unwrap();
    let bytes = prost::Message::encoded_len(&full);
    assert!(bytes > 2 << 20, "the test states too little: {bytes}");
    assert!(
        bytes <= agentrun_fact_wire::MAX_FRAME_BYTES * 7 / 8,
        "the largest full report is {bytes} bytes"
    );
    reader.apply(&full);
    assert_eq!(reader.state.tenants().count(), 4_096);
    assert_eq!(reader.state.warm().len(), 4_096);
    assert_eq!(reader.state.images().unwrap().len(), 4_096);
    let holdings = reader.state.holdings().unwrap();
    assert!(holdings.templates.len() == 4_096 && holdings.cut);
    assert_eq!(
        reader.state.range_provider().unwrap().manifests.len(),
        1_024
    );

    // And a change of every warm key at once.
    let change = encoder
        .report(
            &publisher.publish(fullest(&catalog, 1_000_000)),
            false,
            &mut ordinals,
        )
        .unwrap();
    assert!(change.base_seq > 0);
    assert!(prost::Message::encoded_len(&change) <= 2 << 20);
    reader.apply(&change);
    assert_eq!(reader.state.warm().len(), 4_096);
}
