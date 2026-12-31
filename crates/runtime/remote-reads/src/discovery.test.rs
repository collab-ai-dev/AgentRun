use std::time::Duration;

use agentrun_identity::ObjectDigest;
use tokio::time::Instant;

use super::*;

fn endpoint(n: u8) -> PeerEndpoint {
    PeerEndpoint::parse(&format!("{n:064x}"), &format!("node-{n}/inst"), vec![]).unwrap()
}

fn digest(n: u8) -> ObjectDigest {
    ObjectDigest::from_bytes([n; 32])
}

fn wide(n: u32) -> ObjectDigest {
    let mut bytes = [0u8; 32];
    bytes[..4].copy_from_slice(&n.to_be_bytes());
    bytes[31] = 0xff;
    ObjectDigest::from_bytes(bytes)
}

fn holder(n: u8, expires: Instant) -> Holder {
    Holder {
        endpoint: endpoint(n),
        weight: 1,
        expires,
    }
}

#[test]
fn endpoints_parse_strictly() {
    let e = endpoint(7);
    assert_eq!(e.node(), "node-7");
    assert_eq!(e.provider().instance, "node-7/inst");
    assert_eq!(e.provider().endpoint, format!("{:064x}", 7));
    for (id, key) in [
        ("ab", "n/i"),
        (&"A".repeat(64)[..], "n/i"),
        (&"0".repeat(64)[..], "n"),
        (&"0".repeat(64)[..], "/i"),
        (&"0".repeat(64)[..], "n/"),
        (&"0".repeat(64)[..], "n/i/j"),
    ] {
        assert!(PeerEndpoint::parse(id, key, vec![]).is_err(), "{id} {key}");
    }
}

#[test]
fn hints_are_bounded_and_expire() {
    let t0 = Instant::now();
    let mut discovery = Discovery::new();
    let holders: Vec<_> = (0..12)
        .map(|n| holder(n, t0 + Duration::from_secs(600)))
        .collect();
    discovery.apply_hints(digest(1), holders, t0);
    let found = discovery.holders(&digest(1), t0);
    assert_eq!(found.len(), MAX_HINTS);
    // Every expiry is clamped to 125 s ahead.
    assert!(found.iter().all(|h| h.expires == t0 + MAX_EXPIRY_AHEAD));
    assert!(
        discovery
            .holders(&digest(1), t0 + Duration::from_secs(125))
            .is_empty()
    );
    assert!(discovery.holders(&digest(2), t0).is_empty());
    discovery.expire(t0 + Duration::from_secs(200));
    assert!(discovery.holders(&digest(1), t0).is_empty());
}

#[test]
fn a_seed_offers_its_peers_from_the_first_read() {
    let t0 = Instant::now();
    let mut discovery = Discovery::new();
    discovery.apply_hints(digest(1), vec![holder(1, t0 + Duration::from_secs(10))], t0);
    discovery
        .seed(
            Seed {
                digests: vec![digest(1), digest(2)],
                holders: vec![endpoint(1), endpoint(9)],
            },
            t0,
        )
        .unwrap();
    let found: Vec<_> = discovery
        .holders(&digest(1), t0)
        .into_iter()
        .map(|h| h.endpoint.node().to_owned())
        .collect();
    assert_eq!(found, vec!["node-1", "node-9"]);
    assert_eq!(discovery.holders(&digest(2), t0).len(), 2);
    // The seed lasts 120 s; the hint 10 s.
    let later = t0 + Duration::from_secs(60);
    assert_eq!(discovery.holders(&digest(1), later).len(), 2);
    assert!(discovery.holders(&digest(2), t0 + SEED_TTL).is_empty());
    let too_big = Seed {
        digests: (0..9).map(digest).collect(),
        holders: vec![],
    };
    assert!(discovery.seed(too_big, t0).is_err());
}

#[test]
fn a_holder_only_a_seed_names_is_marked_seeded() {
    let t0 = Instant::now();
    let mut discovery = Discovery::new();
    discovery.apply_hints(digest(1), vec![holder(1, t0 + Duration::from_secs(10))], t0);
    discovery
        .seed(
            Seed {
                digests: vec![digest(1)],
                holders: vec![endpoint(1), endpoint(9)],
            },
            t0,
        )
        .unwrap();
    let marked = |at| -> Vec<(String, bool)> {
        discovery
            .holders_seeded(&digest(1), at)
            .into_iter()
            .map(|(h, seeded)| (h.endpoint.node().to_owned(), seeded))
            .collect()
    };
    // A hint names node 1: it is not counted seeded while the hint holds.
    assert_eq!(
        marked(t0),
        vec![("node-1".to_owned(), false), ("node-9".to_owned(), true)]
    );
    assert_eq!(
        marked(t0 + Duration::from_secs(60)),
        vec![("node-1".to_owned(), true), ("node-9".to_owned(), true)]
    );
}

#[test]
fn seeds_hold_at_most_two_hundred_fifty_six_digests() {
    let t0 = Instant::now();
    let mut discovery = Discovery::new();
    for n in 0..40u8 {
        discovery
            .seed(
                Seed {
                    digests: (0..8).map(|i| wide(u32::from(n) * 8 + i)).collect(),
                    holders: vec![endpoint(n)],
                },
                t0,
            )
            .unwrap();
    }
    // 40 seeds of 8 digests: only the last 32 seeds are held.
    assert!(discovery.holders(&wide(0), t0).is_empty());
    assert!(discovery.holders(&wide(7 * 8), t0).is_empty());
    assert_eq!(discovery.holders(&wide(8 * 8), t0).len(), 1);
    assert_eq!(discovery.holders(&wide(39 * 8), t0).len(), 1);
}

#[test]
fn members_expire_and_are_bounded() {
    let t0 = Instant::now();
    let mut discovery = Discovery::new();
    discovery.apply_members(
        vec![
            (endpoint(1), t0 + Duration::from_secs(10)),
            (endpoint(2), t0 + Duration::from_secs(900)),
        ],
        t0,
    );
    assert!(discovery.is_member(&format!("{:064x}", 1), t0));
    assert!(!discovery.is_member(&format!("{:064x}", 1), t0 + Duration::from_secs(10)));
    assert!(discovery.is_member(&format!("{:064x}", 2), t0 + Duration::from_secs(124)));
    assert!(!discovery.is_member(&format!("{:064x}", 2), t0 + MAX_EXPIRY_AHEAD));
    let page: Vec<_> = (0..5000u32)
        .map(|n| {
            let e = PeerEndpoint::parse(&format!("{n:064x}"), "n/i", vec![]).unwrap();
            (e, t0 + Duration::from_millis(u64::from(n) + 1))
        })
        .collect();
    discovery.apply_members(page, t0);
    assert_eq!(discovery.members(t0), MAX_MEMBERS);
    // The soonest to expire went.
    assert!(!discovery.is_member(&format!("{:064x}", 0u32), t0));
    assert!(discovery.is_member(&format!("{:064x}", 4999u32), t0));
}

#[test]
fn a_read_without_a_holder_for_long_is_an_interest_and_an_empty_answer_ends_no_hint() {
    let t0 = Instant::now();
    let mut discovery = Discovery::new();
    let interest = || Interest {
        digest: digest(1),
        kind: InterestKind::Document,
        blob: "first".to_owned(),
        tenant: None,
        artifact: None,
    };
    assert!(discovery.look(&digest(1), t0, interest).is_empty());
    assert_eq!(discovery.interests(t0), vec![interest()]);

    let until = t0 + Duration::from_secs(120);
    discovery.apply_hints(digest(1), vec![holder(1, until)], t0);
    assert_eq!(discovery.look(&digest(1), t0, interest).len(), 1);
    assert!(discovery.interests(t0).is_empty());

    // The hints end soon: the cell is asked again while the holder still serves, and a cell that
    // knows none at that moment takes nothing away.
    let late = t0 + Duration::from_secs(80);
    assert_eq!(discovery.look(&digest(1), late, interest).len(), 1);
    assert_eq!(discovery.interests(late), vec![interest()]);
    discovery.apply_hints(digest(1), Vec::new(), late);
    assert_eq!(discovery.holders(&digest(1), late).len(), 1);
    assert!(discovery.holders(&digest(1), until).is_empty());
}

#[test]
fn an_inventory_is_bounded() {
    assert!(ProviderInventory::new((0..=255).map(digest)).is_ok());
    let many = (0..1025u32).map(|n| {
        let mut bytes = [0u8; 32];
        bytes[..4].copy_from_slice(&n.to_be_bytes());
        ObjectDigest::from_bytes(bytes)
    });
    assert!(ProviderInventory::new(many).is_err());
}

#[test]
fn the_inventory_is_stated_after_a_change_at_most_every_two_seconds() {
    let t0 = Instant::now();
    let ms = Duration::from_millis;
    let mut clock = InventoryClock::new();
    assert_eq!(clock.due(t0), t0);
    clock.changed(t0);
    assert_eq!(clock.due(t0), t0 + ms(200));
    clock.stated(t0 + ms(200));
    // No change: every 30 s.
    assert_eq!(clock.due(t0 + ms(300)), t0 + ms(200) + INVENTORY_REFRESH);
    // A change soon after a statement waits for the 2 s spacing.
    clock.changed(t0 + ms(500));
    assert_eq!(clock.due(t0 + ms(500)), t0 + ms(2200));
    // A change long after waits 200 ms.
    clock.stated(t0 + ms(2200));
    clock.changed(t0 + ms(10_000));
    clock.changed(t0 + ms(10_100));
    assert_eq!(clock.due(t0 + ms(10_100)), t0 + ms(10_200));
}
