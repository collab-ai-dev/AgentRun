use std::collections::BTreeSet;

use super::*;

fn socket(protocol: u8, port: u16) -> SockEntry {
    SockEntry {
        family: Family::V4,
        protocol,
        state: 1,
        local: "10.0.0.1".parse().unwrap(),
        local_port: port,
        remote: "192.0.2.9".parse().unwrap(),
        remote_port: 443,
        id: [0; 48],
    }
}

/// A namespace's sockets: a destroy of a TCP connection removes it unless it is stuck.
#[derive(Default)]
struct Sockets {
    held: Vec<SockEntry>,
    stuck: BTreeSet<u16>,
    destroys: usize,
}

impl EpochSockets for Sockets {
    fn list(&mut self, family: Family, protocol: u8) -> Result<Vec<SockEntry>> {
        Ok(self
            .held
            .iter()
            .filter(|entry| entry.family == family && entry.protocol == protocol)
            .copied()
            .collect())
    }

    fn destroy(&mut self, entry: &SockEntry) -> Result<()> {
        self.destroys += 1;
        if self.stuck.contains(&entry.local_port) {
            return crate::error::UnsupportedSnafu {
                what: "a stuck socket",
            }
            .fail();
        }
        self.held.retain(|held| held != entry);
        Ok(())
    }
}

#[test]
fn a_proof_destroys_the_epochs_connections_and_counts_what_is_left() {
    let mut sockets = Sockets {
        held: vec![socket(IPPROTO_TCP, 1), socket(IPPROTO_TCP, 2)],
        ..Sockets::default()
    };
    let host = sweep_epoch(&mut sockets).unwrap();
    assert_eq!(host.destroyed, 2);
    assert!(host.left.is_empty());

    // A UDP socket is never destroyed, and a connection whose destroy fails is left.
    let mut sockets = Sockets {
        held: vec![
            socket(IPPROTO_TCP, 1),
            socket(IPPROTO_TCP, 2),
            socket(IPPROTO_UDP, 3),
        ],
        stuck: BTreeSet::from([2]),
        ..Sockets::default()
    };
    let hub = sweep_epoch(&mut sockets).unwrap();
    assert_eq!(sockets.destroys, 2);
    assert_eq!(hub.destroyed, 1);
    assert_eq!(
        hub.left,
        vec![socket(IPPROTO_TCP, 2), socket(IPPROTO_UDP, 3)]
    );

    let proof = EpochProof {
        host,
        hub: hub.clone(),
    };
    assert!(!proof.holds());
    let refusal = proof.refusal().unwrap();
    assert!(refusal.starts_with("2 socket(s)"), "{refusal}");
    assert!(
        refusal.contains("hub udp 10.0.0.1:3 -> 192.0.2.9:443"),
        "{refusal}"
    );
    assert!(EpochProof::default().holds());
    assert_eq!(EpochProof::default().refusal(), None);

    // The proof names four sockets at most.
    let many = EpochProof {
        host: Leftover {
            destroyed: 0,
            left: (1..=6).map(|port| socket(IPPROTO_UDP, port)).collect(),
        },
        hub: Leftover::default(),
    };
    assert_eq!(many.refusal().unwrap().matches("host udp").count(), 4);

    let range = MarkRange::new(0x8001_0000, 0xffff_0000).unwrap();
    assert_eq!(host_marks(range), (0x8001_0000, 0xffff_0000));
}
