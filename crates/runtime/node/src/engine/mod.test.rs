use agentrun_node_store::{NodeStore, RowCountBook, StoreConfig};

use super::*;
use crate::testing::{FakeNode, mutation};
use crate::{DrainProgress, KillOutcome};

#[test]
fn an_engine_refuses_a_store_opened_with_another_book() {
    let node = FakeNode::new();
    let other = tempfile::tempdir().unwrap();
    let store = NodeStore::open(
        StoreConfig::new(other.path()),
        node.identity.clone(),
        Box::new(RowCountBook::default()),
    )
    .unwrap();
    let key = load_or_create_owner_key(other.path()).unwrap();
    let identity = NodeIdentity::establish(
        &store,
        agentrun_identity::NodeId::parse("node2").unwrap(),
        node.identity.instance,
        key.clone(),
    )
    .unwrap();
    let driver = crate::testing::FakeDriver::new(node.host.clone(), key, other.path());
    let parts = EngineParts::new(
        node.settings.clone(),
        store,
        driver,
        identity,
        Arc::clone(&node.guest) as Arc<dyn GuestAgent>,
        Arc::clone(&node.assembly) as Arc<dyn StartAssembly>,
    );
    assert!(Engine::new(parts).is_err());
}

#[test]
fn a_fresh_node_serves_with_its_fence_open() {
    let node = FakeNode::new();
    let engine = node.engine();
    assert_eq!(engine.phase(), Phase::Serving);
    assert!(
        !engine.fence().is_closed(),
        "{:?}",
        engine.fence().reasons()
    );
    assert_eq!(engine.drain_progress(), DrainProgress::Open);
}

#[test]
fn the_operator_drain_is_stored_and_survives_a_restart() {
    let mut node = FakeNode::new();
    node.engine().hold_drain("maintenance").unwrap();
    assert_eq!(node.engine().drain_progress(), DrainProgress::Empty);
    node.restart();
    assert!(node.engine().fence().has(FenceReason::Drain));
    assert_eq!(node.engine().drain_progress(), DrainProgress::Empty);
    let refused = node
        .engine()
        .create(node.boot_request(crate::testing::sandbox()));
    assert!(refused.is_err(), "a drained node admits nothing");
    node.engine().end_drain().unwrap();
    node.restart();
    assert!(!node.engine().fence().is_closed());
}

#[test]
fn the_ledger_charges_a_run_until_its_vmm_exits() {
    let node = FakeNode::new();
    let engine = node.engine();
    let sandbox = node.create();
    let view = engine.ledger_view();
    assert_eq!(view.committed.sandboxes(), 1);
    assert_eq!(engine.launches_admitted(), 1);
    assert_eq!(engine.drain_progress(), DrainProgress::Open);
    let outcome = engine.kill(sandbox, mutation()).unwrap();
    assert!(matches!(outcome, KillOutcome::Ended(_)));
    assert!(engine.ledger_view().committed.is_zero());
    // The launch is the VMM's until its exit is taken.
    assert_eq!(engine.run_chores(), 1);
    assert_eq!(engine.launches_admitted(), 0);
    assert!(engine.launches_held().is_empty());
    assert_eq!(node.assembly.released.lock().len(), 1);
}

#[test]
fn a_halted_engine_refuses_every_call() {
    let node = FakeNode::new();
    let engine = node.engine().clone();
    engine.halt();
    assert!(!engine.is_alive());
    assert!(engine.get(crate::testing::sandbox()).is_err());
    assert_eq!(engine.phase(), Phase::Stopping);
}

/// A catalog of one file, `name`, whose template states `cpuid(0x7,0,ebx)` bit `bit` as `value`.
fn catalog(name: &str, bit: u32, value: char) -> CpuTemplateCatalog {
    catalog_of(&[(name, bit, value)])
}

/// A catalog of templates that each state one bit of `cpuid(0x7,0,ebx)`.
fn catalog_of(templates: &[(&str, u32, char)]) -> CpuTemplateCatalog {
    let file = |&(name, bit, value): &(&str, u32, char)| {
        let bitmap: String = (0..32u32)
            .rev()
            .map(|b| if b == bit { value } else { 'x' })
            .collect();
        agentrun_vmm_driver::cpu_template::CatalogFile {
            name: name.to_string(),
            bytes: format!(
                r#"{{"cpuid_modifiers":[{{"leaf":"0x7","subleaf":"0x0","flags":1,
                    "modifiers":[{{"register":"ebx","bitmap":"0b{bitmap}"}}]}}]}}"#
            )
            .into_bytes(),
        }
    };
    CpuTemplateCatalog::read(&templates.iter().map(file).collect::<Vec<_>>()).unwrap()
}

#[test]
fn a_catalog_reaches_the_driver_and_a_create_pins_its_template() {
    let mut node = FakeNode::new();
    assert!(node.engine().cpu_templates().derived);
    let catalog = catalog("hide-rdseed.json", 18, '0');
    let digest = catalog.entries()[0].digest();
    node.cpu_catalog = Some(catalog);
    node.restart();
    let engine = node.engine();
    assert!(!engine.cpu_templates().derived);
    assert_eq!(engine.cpu_templates().pinned, digest);
    assert_eq!(engine.cpu_templates().qualified, [digest]);
    // The fake driver refuses a create of any template but the one it pinned.
    node.create();
    assert_eq!(engine.launches_admitted(), 1);
}

/// As on a node with a newer CPU than the one that saved the guest: it qualified the saved
/// template and pins another.
#[test]
fn a_restore_keeps_the_template_of_its_checkpoint_and_a_cold_boot_takes_the_node_s() {
    let (old, new) = (("hide-rdseed.json", 18, '0'), ("rdseed.json", 18, '1'));
    let mut node = FakeNode::local();
    node.cpu_catalog = Some(catalog_of(&[old]));
    node.restart();
    let was = node.engine().cpu_templates().pinned;
    let id = node.create();
    let pause = |filesystem_only| crate::PauseRequest {
        mutation: mutation(),
        filesystem_only,
        drop_page_cache: false,
        hook_timeout_ms: None,
        archived: false,
    };
    node.engine().pause(id, pause(false)).unwrap();
    node.cpu_catalog = Some(catalog_of(&[old, new]));
    node.restart();
    let now = node.engine().cpu_templates().pinned;
    assert_ne!(now, was);
    assert!(node.engine().cpu_templates().qualifies(&was));
    // The template the VMM was given, and the one the sandbox's record states.
    let runs_under = |node: &FakeNode| {
        let (backend, _) = node.host.live_of(id)[0];
        let given = node.host.description(backend).unwrap().spec().cpu_template;
        let view = node.engine().get(id).unwrap();
        (given, view.entry().record.cpu_template.clone())
    };
    node.engine().resume(id, mutation()).unwrap();
    assert_eq!(runs_under(&node), (was, was.to_string()));
    node.engine().pause(id, pause(true)).unwrap();
    node.engine().resume(id, mutation()).unwrap();
    assert_eq!(runs_under(&node), (now, now.to_string()));
    // What is saved of that run is the new one's.
    node.engine().pause(id, pause(false)).unwrap();
    node.engine().resume(id, mutation()).unwrap();
    assert_eq!(runs_under(&node), (now, now.to_string()));
}

#[test]
fn a_catalog_the_driver_refuses_fails_the_start_naming_its_template() {
    let node = FakeNode::new();
    let other = tempfile::tempdir().unwrap();
    let store = Engine::<crate::testing::FakeDriver>::open_store(
        StoreConfig::new(other.path()),
        node.identity.clone(),
        &node.settings,
    )
    .unwrap();
    let key = load_or_create_owner_key(other.path()).unwrap();
    let identity = NodeIdentity::establish(
        &store,
        agentrun_identity::NodeId::parse("node2").unwrap(),
        node.identity.instance,
        key.clone(),
    )
    .unwrap();
    let driver = crate::testing::FakeDriver::new(node.host.clone(), key, other.path());
    let mut parts = EngineParts::new(
        node.settings.clone(),
        store,
        driver,
        identity,
        Arc::clone(&node.guest) as Arc<dyn GuestAgent>,
        Arc::clone(&node.assembly) as Arc<dyn StartAssembly>,
    );
    // The fake host has RDSEED and nothing else: a template that needs ADX is not presented.
    let refused = catalog("needs-adx.json", 19, '1');
    let digest = refused.entries()[0].digest();
    parts.cpu_catalog = Some(refused);
    let error = Engine::new(parts).unwrap_err();
    let crate::error::EngineError::Driver {
        operation, source, ..
    } = &error
    else {
        panic!("not the driver's refusal: {error:?}");
    };
    assert_eq!(*operation, "name its CPU templates");
    let reason = source.to_string();
    assert!(
        reason.contains("needs-adx.json") && reason.contains(&digest.to_string()),
        "{reason}"
    );
    assert!(
        reason.contains("the host lacks bits 0x80000 of cpuid(0x7,0,ebx)"),
        "{reason}"
    );
}
