use serde_json::{Value, json};

use super::start_vm;
use crate::models::{TemplateStart, TemplateStartVm};

fn start(more: Value) -> TemplateStart {
    let mut start = json!({
        "argv": ["srv"],
        "env": {"TOKEN": "a-secret"},
        "readiness": {"probe": {"kind": "tcp", "port": 80}, "period_ms": 100, "timeout_secs": 5},
    });
    let more = more.as_object().unwrap().clone();
    start.as_object_mut().unwrap().extend(more);
    serde_json::from_value(start).unwrap()
}

#[test]
fn a_start_that_asks_nothing_of_the_vm_has_no_shape() {
    assert_eq!(start_vm(None), None);
    assert_eq!(start_vm(Some(&start(json!({})))), None);
    assert_eq!(start_vm(Some(&start(json!({"sentry": false})))), None);
}

#[test]
fn a_shape_says_what_the_start_asks_and_nothing_of_its_application() {
    let hook = json!({
        "action": {"kind": "exec", "argv": ["srv", "--warm"]},
        "mode": "sync",
        "on_failure": "ignore",
        "timeout_ms": 1_000,
    });
    let vm = start_vm(Some(&start(json!({
        "sentry": true,
        "sentry_options": {"cpu_mitigations": true},
        "disk_atime": "relatime",
        "dev_shm_mib": 200,
        "hooks": {"after_restore": hook},
    }))))
    .unwrap();
    let options = vm.sentry.as_ref().unwrap();
    assert_eq!(options.cpu_mitigations, Some(true));
    assert_eq!(vm.dev_shm_mib, Some(200));
    assert!(vm.disk_atime.is_some());
    assert!(vm.after_restore && !vm.before_checkpoint);
    let text = serde_json::to_string(&vm).unwrap();
    assert!(
        !text.contains("a-secret") && !text.contains("srv"),
        "{text}"
    );

    let plain = start_vm(Some(&start(json!({"sentry": true})))).unwrap();
    let mut asked = TemplateStartVm::new(false, false);
    asked.sentry = Some(Default::default());
    assert_eq!(plain, asked);
}
