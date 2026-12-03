use std::time::Duration;

use agentrun_guest_wire::operations::SetOnlineMemoryRequest;

use super::{OnlineMemory, plugged_online};

const MAP: &str = "40000000-7fffffff : System RAM\n  40200000-4123ffff : Kernel code\n100000000-107ffffff : System RAM (virtio_mem)\n108000000-10fffffff : System RAM (virtio_mem)\n";

#[test]
fn the_plugged_memory_online_is_the_sum_of_the_virtio_mem_ranges() {
    assert_eq!(plugged_online(MAP), 256 << 20);
    assert_eq!(plugged_online("40000000-7fffffff : System RAM\n"), 0);
}

#[test]
fn the_wait_answers_once_the_plugged_memory_is_online_and_fails_past_its_bound() {
    let dir = tempfile::tempdir().unwrap();
    let iomem = dir.path().join("iomem");
    std::fs::write(&iomem, MAP).unwrap();
    let memory = OnlineMemory::new(&iomem, Duration::from_millis(1), Duration::from_millis(50));
    let answer = memory
        .wait(&SetOnlineMemoryRequest { plugged_mib: 256 })
        .unwrap();
    assert_eq!(answer.plugged_mib, 256);
    assert_eq!(
        memory
            .wait(&SetOnlineMemoryRequest { plugged_mib: 0 })
            .unwrap()
            .plugged_mib,
        256
    );
    let error = memory
        .wait(&SetOnlineMemoryRequest { plugged_mib: 512 })
        .unwrap_err();
    assert!(error.message.contains("not 512"), "{error:?}");
}
