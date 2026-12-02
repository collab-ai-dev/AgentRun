// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The options a `vm.restore` request may name beside upstream's fields.
//!
//! A VMM serves one VM, so an option is in force only while the one restore
//! request that names it runs on the VMM thread, and is cleared when that
//! request answers, whatever the outcome. The HTTP thread reads the options
//! from the request's body and takes the descriptors they lend from the end
//! of the request's descriptors (after upstream's: each NIC's queues); it
//! refuses (400) a request that names an option with `resume: true`, or with
//! a memory restore mode the option does not take. The VMM thread takes the
//! options as its restore starts ([`InForce`]); the restore's code asks for
//! the ones it serves; a check that fails once the devices are built fails
//! the restore, and upstream then deletes the VM before the answer.

use std::fs::File;
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use agentrun_cow::RunTable;
use log::info;
use net_util::owned_tap;
use serde::Deserialize;

use crate::config::{MemoryRestoreMode, RestoreConfig};
use crate::interrupt::routes_at_once;
use crate::memory_manager::written;
use crate::pagemap::scan;

/// The options, as the body names them. Fields of upstream's restore
/// configuration are upstream's to parse.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub(crate) struct Named {
    /// Give the hypervisor the interrupt routes once the devices are built.
    pub(crate) irq_routes_at_once: bool,
    /// The guest's clock continues from its saved value.
    pub(crate) clock_continues: bool,
    /// Each NIC's lent TAP queue is its owner's, set up already.
    pub(crate) net_queues_owned: bool,
    /// The memory file's data runs, `[offset, length]` in bytes, in order.
    pub(crate) memory_runs: Option<Vec<[u64; 2]>>,
    /// The number of memory layers lent after the run table.
    pub(crate) memory_layers: Option<u32>,
    /// The VMM's pagemap is lent last.
    pub(crate) pagemap: bool,
    /// The memory is chained from a device: captures join no gap.
    pub(crate) memory_chained: bool,
}

impl Named {
    fn any(&self) -> bool {
        *self != Named::default()
    }

    /// The options that map the memory file copy-on-write.
    fn maps_its_file(&self) -> bool {
        self.memory_runs.is_some() || self.memory_layers.is_some() || self.pagemap
    }
}

/// The options of one restore and the descriptors they lend.
#[derive(Debug, Default)]
pub(crate) struct RestoreOptions {
    pub(crate) named: Named,
    /// The run table and its layers, until the restore maps them.
    pub(crate) layers: Option<Layers>,
    /// The restore mapped its layers.
    pub(crate) layers_mapped: bool,
    /// The VMM's own pagemap, which a confined VMM cannot open.
    pub(crate) pagemap: Option<File>,
}

/// A run table and the layers it numbers, newest first.
#[derive(Debug)]
pub(crate) struct Layers {
    pub(crate) table: RunTable,
    pub(crate) files: Vec<File>,
}

/// Reads a run table whole from offset 0.
fn read_table(file: &File) -> Result<RunTable, String> {
    let mut bytes = Vec::new();
    let mut chunk = vec![0u8; 1 << 20];
    loop {
        let read = file
            .read_at(&mut chunk, bytes.len() as u64)
            .map_err(|e| format!("the run table cannot be read: {e}"))?;
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..read]);
        if bytes.len() > MAX_TABLE {
            return Err("the run table is too long".into());
        }
    }
    RunTable::decode(&bytes).map_err(|e| format!("the run table does not parse: {e}"))
}

/// The longest run table: its header and the most runs.
const MAX_TABLE: usize = 32 + 32 * (1 << 20);

static PENDING: Mutex<Option<RestoreOptions>> = Mutex::new(None);
static IN_FORCE: Mutex<Option<RestoreOptions>> = Mutex::new(None);
/// Interrupt routes wait for the end of the restore's device build.
static ROUTES_AT_ONCE: AtomicBool = AtomicBool::new(false);

fn lock(
    slot: &'static Mutex<Option<RestoreOptions>>,
) -> MutexGuard<'static, Option<RestoreOptions>> {
    slot.lock().unwrap_or_else(|p| p.into_inner())
}

/// Reads a restore request's options on the HTTP thread and takes the
/// descriptors they lend from the end of `files`; answers the descriptors
/// left for upstream. The HTTP thread serves one request at a time and waits
/// for its answer, so the options it leaves are the next restore's.
pub(crate) fn accept(
    body: &[u8],
    restore: &RestoreConfig,
    files: Vec<File>,
) -> Result<Vec<File>, String> {
    let named: Named =
        serde_json::from_slice(body).map_err(|e| format!("malformed restore options: {e}"))?;
    *lock(&PENDING) = None;
    if named.any() && restore.resume {
        return Err("a restore that names an option of this build takes `resume: false`".into());
    }
    if named.maps_its_file() && restore.memory_restore_mode != MemoryRestoreMode::CopyOnWrite {
        return Err("the restore's options take `memory_restore_mode: CopyOnWrite`".into());
    }
    if named.memory_chained && !named.pagemap {
        return Err("`memory_chained` takes `pagemap: true`".into());
    }
    // The count is checked before any descriptor is taken.
    let layers = named.memory_layers.unwrap_or(0) as usize;
    let lent = if named.memory_layers.is_some() {
        1 + layers
    } else {
        0
    } + usize::from(named.pagemap);
    if files.len() < lent {
        return Err(format!(
            "the restore's options lend {lent} descriptors after upstream's, received {} in all",
            files.len()
        ));
    }
    let mut files = files;
    let pagemap = if named.pagemap { files.pop() } else { None };
    let layers = match named.memory_layers {
        Some(count) => {
            let layer_files = files.split_off(files.len() - layers);
            let table = read_table(&files.pop().ok_or("no run table")?)?;
            if table.layers != count {
                return Err(format!(
                    "the run table numbers {} layers, the request lends {count}",
                    table.layers
                ));
            }
            Some(Layers {
                table,
                files: layer_files,
            })
        }
        None => None,
    };
    let options = RestoreOptions {
        named,
        layers,
        layers_mapped: false,
        pagemap,
    };
    if options.named.any() {
        info!("Restore options: {:?}", options.named);
        *lock(&PENDING) = Some(options);
    }
    Ok(files)
}

/// The options in force while one restore runs on the VMM thread.
pub(crate) struct InForce(());

impl InForce {
    /// Takes the options the HTTP thread left for this restore.
    pub(crate) fn take() -> Self {
        let options = lock(&PENDING).take();
        ROUTES_AT_ONCE.store(
            options.as_ref().is_some_and(|o| o.named.irq_routes_at_once),
            Ordering::SeqCst,
        );
        owned_tap::set_in_force(options.as_ref().is_some_and(|o| o.named.net_queues_owned));
        // A restore lays out its own baseline.
        written::reset();
        scan::set_chained(options.as_ref().is_some_and(|o| o.named.memory_chained));
        *lock(&IN_FORCE) = options;
        InForce(())
    }
}

impl Drop for InForce {
    fn drop(&mut self) {
        ROUTES_AT_ONCE.store(false, Ordering::SeqCst);
        owned_tap::set_in_force(false);
        *lock(&IN_FORCE) = None;
    }
}

/// Runs `f` over the options in force, if a restore runs with options.
pub(crate) fn with<T>(f: impl FnOnce(&mut RestoreOptions) -> T) -> Option<T> {
    lock(&IN_FORCE).as_mut().map(f)
}

/// Whether the restore in force named an option that maps its memory file.
pub(crate) fn maps_its_file() -> bool {
    with(|o| o.named.maps_its_file()) == Some(true)
}

/// Whether interrupt route changes wait for the end of the restore's device
/// build. Read on every route change, so it is one atomic load.
pub(crate) fn routes_at_once() -> bool {
    ROUTES_AT_ONCE.load(Ordering::Relaxed)
}

/// What a restore with options does once its devices are built, before it
/// answers: a failure fails the restore.
pub(crate) fn finish() -> anyhow::Result<()> {
    if with(|o| o.named.memory_layers.is_some() && !o.layers_mapped) == Some(true) {
        anyhow::bail!("a layered restore did not map its layers");
    }
    if routes_at_once() {
        ROUTES_AT_ONCE.store(false, Ordering::SeqCst);
        routes_at_once::give_routes()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn restore(resume: bool) -> RestoreConfig {
        RestoreConfig {
            resume,
            ..Default::default()
        }
    }

    // The slots are the process's: one test touches them.
    #[test]
    fn options_are_in_force_for_one_restore() {
        let body = br#"{"source_url": "/s", "resume": true, "irq_routes_at_once": true}"#;
        accept(body, &restore(true), Vec::new()).unwrap_err();
        accept(
            br#"{"source_url": "/s", "resume": true}"#,
            &restore(true),
            Vec::new(),
        )
        .unwrap();

        let body = br#"{"source_url": "/s", "resume": false, "irq_routes_at_once": true}"#;
        accept(body, &restore(false), Vec::new()).unwrap();
        {
            let _in_force = InForce::take();
            assert!(routes_at_once());
            assert_eq!(with(|o| o.named.irq_routes_at_once), Some(true));
        }
        assert!(!routes_at_once());
        assert_eq!(with(|o| o.named.irq_routes_at_once), None);

        // The next restore names none.
        accept(br#"{"source_url": "/s"}"#, &restore(false), Vec::new()).unwrap();
        let _in_force = InForce::take();
        assert!(!routes_at_once());
    }
}
