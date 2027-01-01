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
                hooks: None,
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
            flat: None,
            exited: false,
            sealing: false,
        },
    );
    assert_eq!(live.launches().len(), 1);
    assert_eq!(live.launches(), vec![(backend, id)]);
    let launch = live.exited(&backend).unwrap();
    assert!(launch.exited);
    assert!(live.exited(&backend).is_none(), "released once");
    assert_eq!(live.launches().len(), 0);
}

#[test]
fn a_seal_holds_the_release_of_a_launch_whose_vmm_exits() {
    let live: Live<u32> = Live::default();
    let id = sandbox();
    let backend = BackendId::new(BackendKind::Firecracker, 1, 10).unwrap();
    live.launched(
        backend,
        Launch {
            sandbox: id,
            lease: None,
            reservation: None,
            flat: None,
            exited: false,
            sealing: false,
        },
    );
    assert!(live.hold_release(&backend));
    assert!(
        live.exited(&backend).is_none(),
        "the seal holds the release"
    );
    assert_eq!(live.launches().len(), 1);
    let launch = live.let_release(&backend).unwrap();
    assert!(launch.exited);
    assert_eq!(live.launches().len(), 0);

    // A seal whose VMM has not exited yet leaves the release to the exit.
    live.launched(
        backend,
        Launch {
            sandbox: id,
            lease: None,
            reservation: None,
            flat: None,
            exited: false,
            sealing: false,
        },
    );
    assert!(live.hold_release(&backend));
    assert!(live.let_release(&backend).is_none());
    assert!(live.exited(&backend).is_some());
}

#[test]
fn an_outliving_vmm_is_taken_at_its_exit_with_how_long_it_was_kept() {
    let live: Live<u32> = Live::default();
    let backend = BackendId::new(BackendKind::Firecracker, 1, 4).unwrap();
    live.outlive(LiveVm {
        vm: 3,
        backend_id: backend,
        generation: ExecutionGeneration(1),
        hooks: None,
    });
    // Not exited yet: the handle stays.
    assert!(live.take_outliving(&backend, |_| false).is_none());
    std::thread::sleep(Duration::from_millis(20));
    let (waiting, oldest) = live.outliving();
    assert_eq!(waiting, 1);
    assert!(oldest >= Duration::from_millis(20), "{oldest:?}");
    let (vm, kept) = live.take_outliving(&backend, |vm| vm.vm == 3).unwrap();
    assert_eq!(vm.vm, 3);
    assert!(kept >= Duration::from_millis(20), "{kept:?}");
    assert!(
        live.take_outliving(&backend, |_| true).is_none(),
        "taken once"
    );
    assert_eq!(live.outliving(), (0, Duration::ZERO));
}

fn vm(vm: u32) -> LiveVm<u32> {
    LiveVm {
        vm,
        backend_id: BackendId::new(BackendKind::Firecracker, 1, u64::from(vm)).unwrap(),
        generation: ExecutionGeneration(1),
        hooks: None,
    }
}

#[test]
fn a_call_that_waits_for_its_vmm_holds_up_no_other_sandbox() {
    let live: Live<u32> = Live::default();
    let (slow, other) = (sandbox(), sandbox());
    let _ = live.file(slow, vm(7));
    let _ = live.file(other, vm(8));
    let (entered, inside) = std::sync::mpsc::channel();
    let (answer, answered) = std::sync::mpsc::channel::<()>();
    std::thread::scope(|scope| {
        let (live, slow) = (&live, &slow);
        let call = scope.spawn(move || {
            live.with(slow, |vm| {
                entered.send(()).unwrap();
                answered.recv().unwrap();
                vm.vm
            })
        });
        inside.recv().unwrap();
        // The VMM of the first one has not answered.
        assert_eq!(live.with(&other, |vm| vm.vm), Some(8));
        assert_eq!(live.take(&other).map(|vm| vm.vm), Some(8));
        assert_eq!(live.sandboxes().len(), 1);
        assert_eq!(live.with(slow, |vm| vm.vm), Some(7), "two may read it");
        let taken = scope.spawn(move || live.take(slow).map(|vm| vm.vm));
        answer.send(()).unwrap();
        assert_eq!(call.join().unwrap(), Some(7));
        assert_eq!(taken.join().unwrap(), Some(7), "after the call");
    });
    assert!(live.with(&slow, |vm| vm.vm).is_none());
}

#[test]
fn a_release_is_waited_for_until_what_the_launch_held_is_given_back() {
    use std::time::{Duration, Instant};
    let live: Arc<Live<u32>> = Arc::default();
    let id = sandbox();
    let backend = BackendId::new(BackendKind::Firecracker, 1, 11).unwrap();
    assert!(
        live.wait_released(&id, Instant::now()),
        "nothing is held for it"
    );
    live.launched(
        backend,
        Launch {
            sandbox: id,
            lease: None,
            reservation: None,
            flat: None,
            exited: false,
            sealing: false,
        },
    );
    let soon = || Instant::now() + Duration::from_millis(20);
    assert!(!live.wait_released(&id, soon()), "its VMM runs");
    assert!(live.wait_released(&sandbox(), soon()), "another's is none");
    let launch = live.exited(&backend).unwrap();
    // Taken out, and its room not yet given back.
    assert!(!live.wait_released(&id, soon()));
    let waiter = {
        let live = Arc::clone(&live);
        std::thread::spawn(move || {
            live.wait_released(&id, Instant::now() + Duration::from_secs(20))
        })
    };
    drop(launch);
    live.is_released(&backend);
    assert!(waiter.join().unwrap());
}
