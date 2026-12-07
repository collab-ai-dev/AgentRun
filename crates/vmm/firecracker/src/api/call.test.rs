use super::*;
use crate::api::model::{
    DirtyBitmap, DriveEngine, DriveUpdate, HotplugMemoryUpdate, MemoryLayers, RateLimiter,
    TokenBucket, Topology, VmRunState,
};

fn json(call: &ApiCall) -> serde_json::Value {
    serde_json::from_slice(&call.body().unwrap().unwrap()).unwrap()
}

#[test]
fn each_call_names_its_method_and_path() {
    let drive = ApiCall::Drive(Drive {
        drive_id: "d1".into(),
        path_on_host: "d1".into(),
        is_root_device: false,
        is_read_only: false,
        io_engine: DriveEngine::LocalCow,
        rate_limiter: None,
        num_queues: Some(2),
        discard: true,
        blk_size: 4096,
        topology: Topology {
            physical_block_exp: 0,
            alignment_offset: 0,
            min_io_size: 0,
            opt_io_size: 128,
        },
    });
    assert_eq!(drive.method(), Method::PUT);
    assert_eq!(drive.path(), "/drives/d1");
    let patch = ApiCall::PatchDrive(DriveUpdate {
        drive_id: "d3".into(),
        path_on_host: None,
        rate_limiter: Some(RateLimiter::EMPTY),
    });
    assert_eq!(patch.method(), Method::PATCH);
    assert_eq!(patch.path(), "/drives/d3");
    assert_eq!(ApiCall::GetInstanceInfo.method(), Method::GET);
    assert_eq!(ApiCall::GetInstanceInfo.path(), "/");
    assert_eq!(ApiCall::GetHotplugMemory.path(), "/hotplug/memory");
    assert_eq!(
        ApiCall::PatchHotplugMemory(HotplugMemoryUpdate {
            requested_size_mib: 1
        })
        .method(),
        Method::PATCH
    );
    assert_eq!(ApiCall::InstanceStart.path(), "/actions");
    assert_eq!(ApiCall::PatchVm(VmRunState::Paused).path(), "/vm");
    assert_eq!(
        ApiCall::DirtyPagesHarvest(DirtyBitmap {
            bitmap_path: "x".into()
        })
        .path(),
        "/dirty-pages/harvest"
    );
    assert_eq!(
        ApiCall::MemoryLayers(MemoryLayers { layers: 2 }).path(),
        "/memory-layers"
    );
}

#[test]
fn bodies_are_the_api_fields() {
    assert_eq!(
        json(&ApiCall::InstanceStart),
        serde_json::json!({"action_type": "InstanceStart"})
    );
    assert_eq!(
        json(&ApiCall::PatchVm(VmRunState::Resumed)),
        serde_json::json!({"state": "Resumed"})
    );
    let patch = ApiCall::PatchDrive(DriveUpdate {
        drive_id: "d1".into(),
        path_on_host: Some("/c/drive-1.1.cow".into()),
        rate_limiter: None,
    });
    assert_eq!(
        json(&patch),
        serde_json::json!({"drive_id": "d1", "path_on_host": "/c/drive-1.1.cow"})
    );
    let limited = ApiCall::PatchDrive(DriveUpdate {
        drive_id: "d1".into(),
        path_on_host: None,
        rate_limiter: Some(RateLimiter {
            bandwidth: TokenBucket {
                size: 10,
                refill_time: 1000,
            },
            ops: TokenBucket::EMPTY,
        }),
    });
    assert_eq!(
        json(&limited),
        serde_json::json!({"drive_id": "d1", "rate_limiter": {
            "bandwidth": {"size": 10, "refill_time": 1000},
            "ops": {"size": 0, "refill_time": 0}
        }})
    );
    assert!(ApiCall::GetInstanceInfo.body().unwrap().is_none());
}

#[test]
fn names_are_distinct_for_pause_and_resume() {
    assert_ne!(
        ApiCall::PatchVm(VmRunState::Paused).name(),
        ApiCall::PatchVm(VmRunState::Resumed).name()
    );
}

#[test]
fn a_hinting_run_is_a_start_status_reads_and_a_stop_of_the_balloon() {
    let start = ApiCall::StartHinting(HintingStart {
        acknowledge_on_stop: true,
    });
    assert_eq!(start.method(), Method::PATCH);
    assert_eq!(start.path(), "/balloon/hinting/start");
    assert_eq!(
        json(&start),
        serde_json::json!({"acknowledge_on_stop": true})
    );
    assert_eq!(ApiCall::GetHintingStatus.method(), Method::GET);
    assert_eq!(ApiCall::GetHintingStatus.path(), "/balloon/hinting/status");
    assert!(ApiCall::GetHintingStatus.body().unwrap().is_none());
    assert_eq!(ApiCall::StopHinting.method(), Method::PATCH);
    assert_eq!(ApiCall::StopHinting.path(), "/balloon/hinting/stop");
    assert!(ApiCall::StopHinting.body().unwrap().is_none());
    let status: crate::api::model::HintingStatus =
        serde_json::from_value(serde_json::json!({"host_cmd": 1, "guest_cmd": 0, "more": 2}))
            .unwrap();
    assert_eq!(status.host_cmd, 1);
    assert_eq!(status.guest_cmd, Some(0));
    let status: crate::api::model::HintingStatus =
        serde_json::from_value(serde_json::json!({"host_cmd": 2})).unwrap();
    assert_eq!(status.guest_cmd, None);
}
