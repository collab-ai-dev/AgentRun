// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! `PUT vm.written-pages {"source": "dirty_log"}`: a paused guest's later
//! captures take the pages it writes from the dirty log.
//!
//! A guest restored copy-on-write finds the pages it wrote in its pagemap:
//! every page written since the restore, so each capture of a guest that
//! runs on would hold its whole working set. Once a capture took the
//! pagemap's pages, the manager starts the dirty log, with no descriptor:
//! the VM must be paused and stays paused; shared memory and a VM with no
//! copy-on-write or zero baseline are refused; it is all or nothing.

use std::fs::File;

use anyhow::anyhow;
use serde::Deserialize;

use super::VmState;
use crate::api::http::carried::{Accepted, Refused, descriptors, json_body};
use crate::{VmOwnership, Vmm};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Source {
    DirtyLog,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    #[expect(dead_code, reason = "one source is known: the dirty log")]
    source: Source,
}

pub(crate) fn accept(body: Option<&[u8]>, files: Vec<File>) -> Result<Accepted, Refused> {
    descriptors(files, 0)?;
    let _: Body = json_body(body)?;
    Ok(Accepted::OnVmm(Box::new(|vmm: &mut Vmm| {
        let VmOwnership::Owned(vm) = &vmm.vm else {
            return Err(anyhow!("the VMM has no VM"));
        };
        if vm.get_state() != VmState::Paused {
            return Err(anyhow!("the VM is not paused"));
        }
        vm.memory_manager
            .lock()
            .map_err(|_| anyhow!("the memory manager is poisoned"))?
            .start_written_log()?;
        Ok(None)
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dirty_log_is_the_one_source() {
        let _: Body = json_body(Some(br#"{"source": "dirty_log"}"#)).unwrap();
        json_body::<Body>(Some(br#"{"source": "pagemap"}"#)).unwrap_err();
        json_body::<Body>(Some(br#"{"source": "dirty_log", "x": 1}"#)).unwrap_err();
    }
}
