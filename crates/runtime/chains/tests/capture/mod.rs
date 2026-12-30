//! A capture as a node with a VMM runs it: the VMM's part on the engines, then the node's.

use std::path::Path;

use agentrun_chains::cut::{Cut, Drive, DriveUpdater, Served};
use agentrun_chains::names::sealed_name;
use agentrun_chains::{
    ChainError, DeltaRoot, DiskChain, FoldPolicy, Hold, Taking, ensure_parent_index, take_into,
};
use agentrun_cow::DriveUpdate;
use agentrun_error::BoxError;

/// What the node calls once the VMM did its part: nothing is left to do.
pub struct Done;

impl DriveUpdater for Done {
    fn update(&mut self, _update: &DriveUpdate) -> Result<(), BoxError> {
        Ok(())
    }

    fn serves(&mut self, _file: &Path) -> Served {
        Served::Unknown
    }
}

/// The VMM's part of a capture into the hold `name`; answers the name of the drive's chain there.
pub fn stop(
    drive: &Drive,
    name: &str,
    taking: Taking,
    updater: &mut dyn DriveUpdater,
) -> Result<String, ChainError> {
    let head = sealed_name(name, drive.index(), None);
    match taking {
        Taking::Cut => {
            ensure_parent_index(drive)?;
            Cut::run(drive, &head, true, updater)?;
        }
        Taking::Sealed => drop(drive.seal_in_place(updater)?),
    }
    Ok(head)
}

/// The node's part: the hold of the checkpoint `owner`, with the drive's chain. One that cannot
/// be is let go.
pub fn hold(
    root: &DeltaRoot,
    drive: &Drive,
    head: &str,
    owner: &Path,
    taking: Taking,
    policy: FoldPolicy,
) -> Result<(Hold, DiskChain), ChainError> {
    let name = owner.file_name().unwrap().to_str().unwrap();
    let hold = Hold::create(root, name, owner)?;
    match take_into(root, &hold, head, drive, taking, &mut Done, policy) {
        Ok(chain) => Ok((hold, chain)),
        Err(error) => {
            hold.release().unwrap();
            Err(error)
        }
    }
}
