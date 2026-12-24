use super::*;

use sha2::{Digest, Sha256};

use crate::issuer::TicketIssuer;
use crate::key::KeyId;

const SANDBOX: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";

fn digest(n: u64) -> [u8; 32] {
    Sha256::digest(n.to_be_bytes()).into()
}

fn claims(exp: i64) -> Remembered {
    Remembered {
        key: 0,
        port: 0,
        profile: Profile::Connect,
        sandbox: SandboxId::parse(SANDBOX).unwrap().to_binary(),
        iat: 0,
        exp,
    }
}

/// A digest that lands in the bucket of `digest(0)`.
fn same_bucket(n: u64) -> [u8; 32] {
    let mut d = digest(n);
    let home = digest(0);
    d[0] = home[0];
    d[1] = home[1];
    d
}

#[test]
fn the_table_holds_at_most_4096_tickets() {
    let cache = TicketCache::new();
    for n in 0..20_000u64 {
        cache.insert(&digest(n), claims(1_000), 0, 30);
    }
    assert_eq!(cache.len(), BUCKETS * WAYS);
    // The newest are remembered; an evicted one is simply gone.
    assert_eq!(cache.get(&digest(19_999)), Some(claims(1_000)));
    let held = (0..20_000u64)
        .filter(|&n| cache.get(&digest(n)).is_some())
        .count();
    assert_eq!(held, BUCKETS * WAYS);
}

#[test]
fn one_token_takes_one_place() {
    let cache = TicketCache::new();
    for exp in [10, 20, 30] {
        cache.insert(&digest(1), claims(exp), 0, 30);
    }
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.get(&digest(1)), Some(claims(30)));
    assert_eq!(cache.get(&digest(2)), None);
}

#[test]
fn a_full_bucket_gives_up_an_expired_ticket_first() {
    let cache = TicketCache::new();
    for n in 0..WAYS as u64 {
        // The fourth expires at 100; the others live long.
        let exp = if n == 3 { 100 } else { 10_000 };
        cache.insert(&same_bucket(n), claims(exp), 0, 30);
    }
    assert_eq!(cache.len(), WAYS);
    // At 130 the fourth is still inside the skew: the hand picks the first slot.
    cache.insert(&same_bucket(100), claims(10_000), 130, 30);
    assert_eq!(cache.get(&same_bucket(0)), None);
    assert!(cache.get(&same_bucket(3)).is_some());
    // At 131 it is refused as expired, so it goes before any live ticket.
    cache.insert(&same_bucket(101), claims(10_000), 131, 30);
    assert_eq!(cache.get(&same_bucket(3)), None);
    for n in [1, 2, 4, 5, 6, 7, 100, 101] {
        assert!(cache.get(&same_bucket(n)).is_some(), "{n}");
    }
    assert_eq!(cache.len(), WAYS);
}

#[test]
fn the_hand_goes_round_a_full_bucket() {
    let cache = TicketCache::new();
    for n in 0..WAYS as u64 {
        cache.insert(&same_bucket(n), claims(10_000), 0, 30);
    }
    for n in 0..WAYS as u64 {
        cache.insert(&same_bucket(1_000 + n), claims(10_000), 0, 30);
        assert_eq!(
            cache.get(&same_bucket(n)),
            None,
            "slot {n} replaced in turn"
        );
    }
    assert_eq!(cache.len(), WAYS);
}

#[test]
fn a_ticket_in_use_stays_while_others_come_by_once() {
    let cache = TicketCache::new();
    for n in 0..WAYS as u64 {
        cache.insert(&same_bucket(n), claims(10_000), 0, 30);
    }
    for n in 0..64 {
        assert!(cache.get(&same_bucket(5)).is_some(), "before insert {n}");
        cache.insert(&same_bucket(1_000 + n), claims(10_000), 0, 30);
    }
    assert!(cache.get(&same_bucket(5)).is_some());
    // All in use: one goes all the same.
    for n in 0..64 {
        let _ = cache.get(&same_bucket(1_000 + n));
    }
    cache.insert(&same_bucket(2_000), claims(10_000), 0, 30);
    assert!(cache.get(&same_bucket(2_000)).is_some());
    assert_eq!(cache.len(), WAYS);
}

#[test]
fn a_quarter_of_the_places_in_use_is_nearly_always_remembered() {
    let cache = TicketCache::new();
    let (mut asked, mut found) = (0u32, 0u32);
    let mut at = 1u64;
    for _ in 0..100 * 1_024 {
        // A full-period walk over 1,024 tickets, in no order of their places.
        at = (at * 5 + 3) % 1_024;
        asked += 1;
        if cache.get(&digest(at)).is_some() {
            found += 1;
        } else {
            cache.insert(&digest(at), claims(10_000), 0, 30);
        }
    }
    assert!(found * 1_000 >= (asked - 1_024) * 990, "{found} of {asked}");
}

#[test]
fn remembered_claims_give_the_ticket_back() {
    let issuer = TicketIssuer::new(KeyId::parse("k1").unwrap(), &[7; 32]);
    let keys = KeySet::new([issuer.issuer_key()]).unwrap();
    let sid = SandboxId::parse(SANDBOX).unwrap();
    for issued in [
        issuer.issue_connect(sid, 1_000),
        issuer.issue_ingress(sid, 8080, Some(60), 1_000).unwrap(),
        issuer.issue_ingress(sid, 65535, None, -1).unwrap(),
    ] {
        let remembered = Remembered::new(issued.ticket(), 0);
        assert_eq!(remembered.ticket(&keys), Some(*issued.ticket()));
        let elsewhere = Remembered {
            key: 1,
            ..remembered
        };
        assert_eq!(elsewhere.ticket(&keys), None, "no key at that place");
    }
}

#[test]
fn a_bucket_stays_small() {
    // 4,096 places of claims and digests, with no token: well under half a mebibyte.
    let table = BUCKETS * std::mem::size_of::<CachePadded<RwLock<Bucket>>>();
    assert!(table <= 448 * 1024, "{table} bytes");
}
