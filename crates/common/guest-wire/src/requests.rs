//! Request classes: how the agent admits each operation and where it runs, which operations it
//! remembers under their idempotency keys, and the wire each one needs.
//!
//! A request refused at admission is answered at once `resource_exhausted`, retryable, and the
//! agent's reader reads on. An admitted request runs to its end whatever happens to its
//! connection. Answers are correlated by `request_id` and **not promised in request order**: a
//! caller awaits a mutation's answer before it sends a dependent request.

use crate::operations::{AgentRequest, ReclaimStep};
use crate::version::GuestWireVersion;

/// How a request is admitted and where it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RequestClass {
    /// Applied by the reader in frame order; never waits. Besides these operations, the frames
    /// `ExecutionInput`, `KillExecution`, `FileInput` and `FileCredit` are of this class.
    Reader,
    /// A job and an ordinary connection slot.
    Ordinary,
    /// A control job.
    Control,
    /// A hook of the template, in places of its own: a guest whose clients hold every ordinary job
    /// still closes its application for a capture.
    Hook,
    /// A lifecycle job, on a dedicated thread; never remembered.
    Lifecycle,
    /// A recovery job, on a dedicated thread.
    Recovery,
    /// A write-back of one disk, on a dedicated thread, in places of its own: it may last as
    /// long as the guest's disk is slow, and neither takes a place from a pause or a mount nor
    /// waits for the ordinary work of a busy guest. Never remembered: each one writes back what
    /// is dirty by then.
    WriteBack,
}

impl RequestClass {
    /// The class's name.
    pub const fn as_str(self) -> &'static str {
        match self {
            RequestClass::Reader => "reader",
            RequestClass::Ordinary => "ordinary",
            RequestClass::Control => "control",
            RequestClass::Hook => "hook",
            RequestClass::Lifecycle => "lifecycle",
            RequestClass::Recovery => "recovery",
            RequestClass::WriteBack => "write_back",
        }
    }
}

/// What the wire says of one operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OperationRules {
    /// The operation's name.
    pub name: &'static str,
    /// Its class.
    pub class: RequestClass,
    /// Whether its answer is remembered under its key, for the sandbox, across connections.
    pub remembered: bool,
    /// Whether its outcome may not be known (it starts something it then drives): the agent
    /// reserves room for an `indeterminate` key before it starts.
    pub uncertain: bool,
}

const fn rules(
    name: &'static str,
    class: RequestClass,
    remembered: bool,
    uncertain: bool,
) -> OperationRules {
    OperationRules {
        name,
        class,
        remembered,
        uncertain,
    }
}

use RequestClass::{Control, Hook, Lifecycle, Ordinary, Reader, Recovery, WriteBack};

/// Every operation of the wire, in the operation schema's order.
pub const OPERATIONS: [OperationRules; AgentRequest::OPERATIONS.len()] = [
    rules("probe", Ordinary, false, false),
    rules("service_bootstrap", Ordinary, false, false),
    rules("service_resume", Ordinary, false, false),
    rules("get_metrics", Ordinary, false, false),
    rules("get_diagnostics", Ordinary, false, false),
    rules("get_sentry_dumps", Ordinary, false, false),
    rules("set_memory_guard", Ordinary, false, false),
    rules("mount_filesystems", Lifecycle, false, false),
    rules("unmount_filesystems", Lifecycle, false, false),
    rules("mount_block", Lifecycle, false, false),
    rules("unmount_block", Lifecycle, false, false),
    rules("write_back_block", WriteBack, false, false),
    rules("mount_nfs", Lifecycle, false, false),
    rules("unmount_nfs", Lifecycle, false, false),
    rules("place_nfs_placeholders", Lifecycle, false, false),
    rules("mount_toolkits", Lifecycle, false, false),
    rules("mount_export", Lifecycle, false, false),
    rules("wait_filesystem_devices", Lifecycle, false, false),
    rules("reclaim_guest", Lifecycle, false, false),
    rules("quiesce_guest", Lifecycle, false, false),
    rules("thaw_guest", Recovery, false, false),
    rules("hold_workload", Lifecycle, false, false),
    rules("release_workload", Recovery, false, false),
    rules("set_online_vcpus", Lifecycle, false, false),
    rules("set_online_memory", Lifecycle, false, false),
    rules("set_environment", Ordinary, true, false),
    rules("set_hooks", Ordinary, true, false),
    rules("run_hook", Hook, true, true),
    rules("start_application", Ordinary, true, true),
    rules("get_application", Ordinary, false, false),
    rules("restart_application", Ordinary, true, true),
    rules("serve_metadata", Ordinary, false, false),
    rules("execute", Ordinary, true, true),
    rules("create_session", Ordinary, true, true),
    rules("resize_pty", Reader, false, false),
    rules("close_session", Control, true, false),
    rules("attach", Ordinary, false, false),
    rules("open_transfer", Ordinary, false, false),
    rules("stat_file", Ordinary, false, false),
    rules("watch_files", Ordinary, false, false),
    rules("create_workspace", Ordinary, true, false),
    rules("diff_workspace", Ordinary, false, false),
    rules("commit_workspace", Ordinary, true, false),
    rules("delete_workspace", Ordinary, true, false),
];

/// The rules of the operation `name`, or `None` for a name the wire does not define.
pub fn rules_of(name: &str) -> Option<&'static OperationRules> {
    OPERATIONS.iter().find(|rules| rules.name == name)
}

/// The rules of an operation the table lacks: it never happens (a test holds the table to the
/// schema's operations), and these rules remember nothing.
const UNLISTED: OperationRules = rules("", Ordinary, false, false);

impl AgentRequest {
    /// What the wire says of this operation.
    pub fn rules(&self) -> &'static OperationRules {
        rules_of(self.operation()).unwrap_or(&UNLISTED)
    }

    /// How the agent admits this operation.
    pub fn class(&self) -> RequestClass {
        self.rules().class
    }

    /// Whether the agent remembers this operation's answer under its key. A lifecycle
    /// operation never is: a restored guest must not answer a quiesce from before its snapshot.
    pub fn remembered(&self) -> bool {
        self.rules().remembered
    }

    /// The lowest wire that defines everything this request carries: a mount of NFS that bounds
    /// a cached mount (`cache_secs`, `cache_lookups`) or says that its servers were replaced
    /// needs 1.4; a reclaim that stops the guest's DAMON reclaim needs 1.3; the write-back of a
    /// disk needs 1.5; every other request is 1.0.
    pub fn required_wire(&self) -> GuestWireVersion {
        match self {
            // An agent that does not know it is never asked: a cut without the write-back
            // would lack the guest's last seconds, and nobody could tell. A request without a
            // name, which means the root, came with the minor after it.
            AgentRequest::WriteBackBlock(request) => GuestWireVersion {
                major: 1,
                minor: if request.name.is_none() { 6 } else { 5 },
            },
            AgentRequest::MountNfs(mount)
                if mount.servers_replaced.is_some()
                    || mount
                        .mounts
                        .iter()
                        .any(|m| m.cache_secs.is_some() || m.cache_lookups.is_some()) =>
            {
                GuestWireVersion { major: 1, minor: 4 }
            }
            AgentRequest::Execute(exec) if exec.output_window.is_some() => {
                GuestWireVersion::PROCESS_CREDIT
            }
            AgentRequest::CreateSession(create) if create.output_window.is_some() => {
                GuestWireVersion::PROCESS_CREDIT
            }
            AgentRequest::Attach(attach)
                if attach.output_window.is_some() || attach.exit_only.is_some() =>
            {
                GuestWireVersion::PROCESS_CREDIT
            }
            AgentRequest::ReclaimGuest(reclaim)
                if reclaim.steps.contains(&ReclaimStep::StopReclaim) =>
            {
                GuestWireVersion { major: 1, minor: 3 }
            }
            _ => GuestWireVersion { major: 1, minor: 0 },
        }
    }
}

#[cfg(test)]
#[path = "requests.test.rs"]
mod tests;
