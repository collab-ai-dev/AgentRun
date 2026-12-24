//! What a version's start makes of its VM: the part of the start that a template's reference
//! carries to every node that holds the version.

use crate::models::{TemplateStart, TemplateStartVm};

/// What `start` asks of the VM; none where it asks nothing, and without a start. It holds nothing
/// of the application, whose environment only a node that boots the version is told.
pub fn start_vm(start: Option<&TemplateStart>) -> Option<TemplateStartVm> {
    let start = start?;
    let hooks = start.hooks.as_ref();
    let vm = TemplateStartVm {
        sentry: (start.sentry == Some(true))
            .then(|| start.sentry_options.clone().unwrap_or_default()),
        disk_atime: start.disk_atime,
        dev_shm_mib: start.dev_shm_mib,
        before_checkpoint: hooks.is_some_and(|hooks| hooks.before_checkpoint.is_some()),
        after_restore: hooks.is_some_and(|hooks| hooks.after_restore.is_some()),
    };
    (vm != TemplateStartVm::new(false, false)).then_some(vm)
}

#[cfg(test)]
#[path = "start_vm.test.rs"]
mod tests;
