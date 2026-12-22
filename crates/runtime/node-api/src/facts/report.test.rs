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
    let mut held = BTreeMap::new();
    for (tenant, charge) in tenants {
        total = total.checked_add(charge).unwrap();
        held.insert(*tenant, catalog.occupancy(charge).unwrap());
    }
    StateSnapshot {
        committed: catalog.occupancy(&total).unwrap(),
        tenants: held,
        pressure: facts::Pressure::Normal as i32,
        draining: false,
        drain_progress: facts::DrainProgress::Open as i32,
        running: tenants.len() as u64,
        paused: 0,
        inflight: 0,
        ..StateSnapshot::default()
    }
}

const ALL: [facts::StateSection; 8] = [
    facts::StateSection::Totals,
    facts::StateSection::Tenants,
    facts::StateSection::Host,
    facts::StateSection::Counts,
    facts::StateSection::Holdings,
    facts::StateSection::Warm,
    facts::StateSection::Images,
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
            catalog: Catalog::decode(Some(index.wire())).unwrap(),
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
            ReportOutcome::Gap(why) => panic!("a gap: {why}"),
        }
    }

    fn held(&self, tenant: TenantId) -> Option<ResourceVector> {
        self.state.tenant(&tenant).cloned()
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
fn the_publisher_moves_its_sequences_only_with_the_state() {
    let catalog = catalog();
    let publisher = StatePublisher::default();
    let first = publisher.publish(snapshot(&catalog, &[]));
    assert_eq!(
        (first.state_seq, first.capacity_revision, first.beat_seq),
        (1, 1, 1)
    );
    let same = publisher.publish(snapshot(&catalog, &[]));
    assert_eq!(
        (same.state_seq, same.capacity_revision, same.beat_seq),
        (1, 1, 2)
    );
    let mut drained = snapshot(&catalog, &[]);
    drained.draining = true;
    let host = publisher.publish(drained);
    assert_eq!(
        (host.state_seq, host.capacity_revision),
        (2, 1),
        "the host is not capacity"
    );
    let more = publisher.publish(snapshot(
        &catalog,
        &[(tenant(0), Charge::new(1, 1_000, 256, 1, 0))],
    ));
    assert_eq!((more.state_seq, more.capacity_revision), (3, 2));
    assert_eq!(publisher.capacity_revision(), 2);
}

#[test]
fn full_and_change_reports_apply_with_matching_digests() {
    let catalog = catalog();
    let publisher = StatePublisher::default();
    let mut encoder = StateEncoder::new(
        ALL.iter().map(|section| *section as i32),
        Arc::clone(&catalog),
    );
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
    let publisher = StatePublisher::default();
    let mut encoder = StateEncoder::new([facts::StateSection::Host as i32], Arc::clone(&catalog));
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
    degraded.traffic_degraded = true;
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
    let publisher = StatePublisher::default();
    let mut encoder = StateEncoder::new([facts::StateSection::Host as i32], Arc::clone(&catalog));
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
fn a_stream_s_dictionary_holds_1024_tenants() {
    let mut ordinals = TenantOrdinals::default();
    for n in 0..1_024u64 {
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
    assert!(ordinals.ordinal(tenant(5_000)).is_err());
    assert_eq!(ordinals.take_additions().len(), 1_024);
    ordinals.clear();
    assert_eq!(ordinals.ordinal(tenant(5_000)).unwrap(), 0);
}

fn holdings(revision: u64, templates: &[(&str, u8)]) -> Option<Arc<Holdings>> {
    Some(Arc::new(Holdings {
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

fn warm(entries: &[(TenantId, &str, u64, u64)]) -> BTreeMap<(TenantId, String), WarmCount> {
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
        .collect()
}

#[test]
fn holdings_warm_stock_images_mounts_and_offers_travel_and_apply() {
    let catalog = catalog();
    let publisher = StatePublisher::default();
    let mut encoder = StateEncoder::new(
        ALL.iter().map(|section| *section as i32),
        Arc::clone(&catalog),
    );
    let mut ordinals = TenantOrdinals::default();
    let mut reader = Reader::new(&catalog);
    let one = Charge::new(1, 1_000, 256, 1_024, 0);
    let mut first = snapshot(&catalog, &[(tenant(0), one)]);
    first.offered = catalog.occupancy(&Charge::new(1, 500, 128, 0, 0)).unwrap();
    first.queued_tickets = 2;
    first.live_offers = 1;
    first.queue_revision = 4;
    first.holdings = holdings(0, &[("t0a1b2c3/base@1", 0), ("t0a1b2c3/py@2", 3)]);
    first.warm = warm(&[(tenant(0), "base", 2, 1), (tenant(1), "py", 0, 1)]);
    first.images = vec![(
        "art1-t0a1b2c3-0123456789abcdef0123456789abcdef".to_owned(),
        false,
    )];
    first.mounts = vec![1, 0];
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
    assert_eq!(reader.state.warm().count(), 2);
    assert_eq!(reader.state.mounts(), Some(&[1, 0][..]));

    // A template is forgotten, one key's stock moves, another key appears and one leaves.
    let mut second = first.clone();
    second.holdings = holdings(1, &[("t0a1b2c3/py@2", 3)]);
    second.warm = warm(&[(tenant(0), "base", 1, 0), (tenant(2), "go", 1, 0)]);
    second.mounts = vec![0, 0];
    let change = encoder
        .report(&publisher.publish(second.clone()), false, &mut ordinals)
        .unwrap();
    assert_ne!(change.base_seq, 0);
    assert!(change.totals.is_none() && change.images.is_none());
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
    assert_eq!(reader.state.warm().count(), 2);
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
    let publisher = StatePublisher::default();
    let mut encoder = StateEncoder::new([facts::StateSection::Warm as i32], Arc::clone(&catalog));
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
