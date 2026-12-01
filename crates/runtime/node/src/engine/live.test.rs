use agentrun_identity::{BackendId, BackendKind, ExecutionGeneration};

use super::*;
use crate::testing::sandbox;

#[test]
fn a_handle_is_filed_taken_and_filed_again() {
    let live: Live<u32> = Live::default();
    let id = sandbox();
    let backend = BackendId::new(BackendKind::Firecracker, 1, 1).unwrap();
    assert!(
        live.file(
            id,
            LiveVm {
                vm: 7,
                backend_id: backend,
                generation: ExecutionGeneration(2),
            },
        )
        .is_none()
    );
    assert_eq!(live.filed(&id), Some((backend, ExecutionGeneration(2))));
    assert_eq!(live.with(&id, |vm| vm.vm), Some(7));
    let taken = live.take(&id).unwrap();
    assert!(live.filed(&id).is_none());
    live.file(id, taken);
    assert_eq!(live.sandboxes().len(), 1);
}

#[test]
fn a_launch_is_released_once_at_its_exit() {
    let live: Live<u32> = Live::default();
    let id = sandbox();
    let backend = BackendId::new(BackendKind::Firecracker, 1, 9).unwrap();
    live.launched(
        backend,
        Launch {
            sandbox: id,
            lease: None,
            reservation: None,
            exited: false,
        },
    );
    assert_eq!(live.launch_count(), 1);
    assert_eq!(live.launches(), vec![(backend, id)]);
    let launch = live.exited(&backend).unwrap();
    assert!(launch.exited);
    assert!(live.exited(&backend).is_none(), "released once");
    assert_eq!(live.launch_count(), 0);
}
