#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::os::unix::net::UnixDatagram;
use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use super::*;
use crate::route::Route;
use crate::session::SandboxSessions;
use crate::support;

fn slot(dir: &std::path::Path) -> (Slot, DesktopPaths) {
    let paths = DesktopPaths {
        framebuffer: dir.join("framebuffer"),
        tablet: dir.join("tablet.sock"),
        mouse: dir.join("mouse.sock"),
    };
    let route = Route {
        desktop: Some(paths.clone()),
        ..support::running(support::sandbox(1), support::run(1, 1))
    };
    let sessions = SandboxSessions::new(route.run, &CancellationToken::new());
    let slot = Slot {
        route: Arc::new(route),
        sessions: Arc::new(sessions),
    };
    (slot, paths)
}

fn drag() -> Vec<pointer::Step> {
    let body = br#"{"actions":[{"kind":"drag","from":{"x":1,"y":1},"to":{"x":90,"y":90}}]}"#;
    pointer::plan_of(body).unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_client_that_leaves_in_a_drag_still_has_its_button_released() {
    let dir = tempfile::tempdir().unwrap();
    let (slot, paths) = slot(dir.path());
    let tablet = UnixDatagram::bind(&paths.tablet).unwrap();
    tablet.set_nonblocking(true).unwrap();
    assert!(slot.sessions.activity().is_none());
    {
        // The request is dropped in the middle of its plan, as a connection that breaks drops it.
        let request = point(drag(), paths.clone(), &slot);
        let left = tokio::time::timeout(pointer::SETTLE * 3, request).await;
        assert!(left.is_err());
        // Another request does not come between: its clicks would be part of the drag.
        let refused = point(drag(), paths.clone(), &slot).await.unwrap_err();
        assert_eq!(
            refused.data_plane_code(),
            Some(DataPlaneCode::ConnectionLimit)
        );
        assert!(refused.retryable() && refused.retry_after_secs().is_some());
    }
    tokio::time::sleep(pointer::SETTLE * 20).await;
    let mut all = Vec::new();
    let mut datagram = [0u8; 256];
    while let Ok(count) = tablet.recv(&mut datagram) {
        all.push(datagram[..count].to_vec());
    }
    assert_eq!(all.len(), 24, "the whole drag, its release the last of it");
    // The place is free, and the sandbox was in use though no session opened.
    point(drag(), paths, &slot).await.unwrap();
    assert!(matches!(slot.sessions.activity(), Some(Err(at)) if at > 0));
}
