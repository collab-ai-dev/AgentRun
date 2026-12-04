// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeCreateTiming {
    #[serde(rename = "preflight_us")]
    pub preflight_us: u64,
    #[serde(rename = "creating_commit_us")]
    pub creating_commit_us: u64,
    #[serde(rename = "validate_us")]
    pub validate_us: u64,
    #[serde(rename = "vm_start_us")]
    pub vm_start_us: u64,
    #[serde(rename = "agent_connect_us")]
    pub agent_connect_us: u64,
    #[serde(rename = "agent_handshake_us")]
    pub agent_handshake_us: u64,
    #[serde(rename = "fs_device_wait_us")]
    pub fs_device_wait_us: u64,
    #[serde(rename = "fs_mount_probe_us")]
    pub fs_mount_probe_us: u64,
    #[serde(rename = "agent_ready_us")]
    pub agent_ready_us: u64,
    #[serde(rename = "running_commit_us")]
    pub running_commit_us: u64,
    #[serde(rename = "total_us")]
    pub total_us: u64,
}

impl NodeCreateTiming {
    pub fn new(
        preflight_us: u64,
        creating_commit_us: u64,
        validate_us: u64,
        vm_start_us: u64,
        agent_connect_us: u64,
        agent_handshake_us: u64,
        fs_device_wait_us: u64,
        fs_mount_probe_us: u64,
        agent_ready_us: u64,
        running_commit_us: u64,
        total_us: u64,
    ) -> NodeCreateTiming {
        NodeCreateTiming {
            preflight_us,
            creating_commit_us,
            validate_us,
            vm_start_us,
            agent_connect_us,
            agent_handshake_us,
            fs_device_wait_us,
            fs_mount_probe_us,
            agent_ready_us,
            running_commit_us,
            total_us,
        }
    }
}
