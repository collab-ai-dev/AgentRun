use std::net::{SocketAddr, TcpListener, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::*;

fn spec(kind: ProbeKind, target: Option<SocketAddr>) -> ProbeSpec {
    ProbeSpec {
        kind,
        target,
        window: Duration::from_millis(30),
        windows: 2,
        interval: Duration::from_micros(200),
        unit: 1_000,
        timeout: Duration::from_millis(500),
    }
}

#[test]
fn local_probes_fill_their_windows() {
    for kind in [ProbeKind::Wakeup, ProbeKind::Cpu] {
        let mut seen = 0;
        let windows = run(&spec(kind, None), |_| {
            seen += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(windows.len(), 2);
        assert_eq!(seen, 2);
        assert!(
            windows.iter().all(|w| w.samples > 0 && w.errors == 0),
            "{windows:?}"
        );
        assert_eq!(windows[1].window, 1);
    }
}

#[test]
fn a_network_probe_needs_a_target_and_a_window() {
    assert!(run(&spec(ProbeKind::TcpRtt, None), |_| Ok(())).is_err());
    let mut empty = spec(ProbeKind::Cpu, None);
    empty.windows = 0;
    assert!(run(&empty, |_| Ok(())).is_err());
}

#[test]
fn round_trips_reach_the_echo_servers() {
    let stop = Arc::new(AtomicBool::new(false));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let tcp = listener.local_addr().unwrap();
    let udp_socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let udp = udp_socket.local_addr().unwrap();
    std::thread::scope(|scope| {
        let tcp_stop = Arc::clone(&stop);
        scope.spawn(move || crate::serve::echo_tcp(listener, &tcp_stop).unwrap());
        let udp_stop = Arc::clone(&stop);
        scope.spawn(move || crate::serve::echo_udp(udp_socket, &udp_stop).unwrap());
        for (kind, target) in [
            (ProbeKind::TcpRtt, tcp),
            (ProbeKind::TcpConnect, tcp),
            (ProbeKind::UdpRtt, udp),
        ] {
            let windows = run(&spec(kind, Some(target)), |_| Ok(())).unwrap();
            assert!(
                windows.iter().all(|w| w.samples > 0),
                "{kind:?} {windows:?}"
            );
        }
        stop.store(true, Ordering::Relaxed);
    });
}
