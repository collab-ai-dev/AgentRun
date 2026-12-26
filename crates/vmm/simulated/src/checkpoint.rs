//! A simulated checkpoint: placeholder files (the memory a sparse file of the guest's size) and
//! a manifest. A restore rebuilds the VM from the manifest rather than mapping an image. A diff
//! names the runs it wrote in the round's format. A layer's pages lie in the writer the node
//! lent, as with the real backends, so its checkpoint holds no memory file: one beside the base
//! would be published as a blob of the guest's size.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use agentrun_chains::round_owned::{OwnedRuns, ROUND_OWNED_FILE};
use agentrun_vmm_driver::CapturedFile;
use agentrun_vmm_ir::{RestoreFormatKey, VmDescription};
use serde::{Deserialize, Serialize};

/// The checkpoint's manifest.
pub const CHECKPOINT_FILE: &str = "sim-checkpoint.json";
/// The memory placeholder.
pub const MEMORY_FILE: &str = "memory.sim";
/// The VM state placeholder.
pub const STATE_FILE: &str = "state.sim";

/// The manifest's schema.
pub const CHECKPOINT_SCHEMA: u32 = 1;

const MEMORY_PLACEHOLDER: &[u8] = b"agentrun simulated memory\n";
const STATE_PLACEHOLDER: &[u8] = b"agentrun simulated vm state\n";

/// What a simulated checkpoint records.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SimCheckpoint {
    pub schema_version: u32,
    pub format_key: RestoreFormatKey,
    pub template: String,
    /// The VM at the capture, its size included.
    pub description: VmDescription,
    /// The guest's machine ID at the capture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub machine_id: Option<String>,
    pub memory_bytes: u64,
    /// What the memory file holds; none in a checkpoint written before it was recorded, whose
    /// memory states no layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_form: Option<SimMemoryForm>,
}

/// What a checkpoint's memory file holds, as the capture's memory form asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimMemoryForm {
    /// Every page: the image of the guest's memory.
    Image,
    /// A layer over the base the guest stands on.
    Layered,
    /// The pages written since the guest was paged in, at their image offsets.
    Diff,
}

impl SimMemoryForm {
    /// The form a capture asked.
    pub fn of(form: agentrun_vmm_driver::MemoryForm) -> Self {
        match form {
            agentrun_vmm_driver::MemoryForm::Image => SimMemoryForm::Image,
            agentrun_vmm_driver::MemoryForm::Layered => SimMemoryForm::Layered,
            agentrun_vmm_driver::MemoryForm::Diff => SimMemoryForm::Diff,
        }
    }
}

/// The memory file's length: the guest's size in whole pages.
pub fn memory_len(memory_bytes: u64) -> u64 {
    memory_bytes
        .div_ceil(4096)
        .saturating_mul(4096)
        .max(MEMORY_PLACEHOLDER.len() as u64)
}

/// The layout of a checkpoint's memory file where it holds `form`: one region of the guest's
/// size from guest address 0, the state file beside it, `image` naming the memory file, which a
/// layered checkpoint does not hold. None for another form, or a checkpoint that recorded none.
pub fn memory_layout(
    checkpoint: &SimCheckpoint,
    form: SimMemoryForm,
) -> Option<agentrun_vmm_driver::MemoryImageLayout> {
    if checkpoint.memory_form != Some(form) {
        return None;
    }
    Some(agentrun_vmm_driver::MemoryImageLayout {
        image: MEMORY_FILE.to_owned(),
        state: STATE_FILE.to_owned(),
        page_size: 4096,
        regions: vec![(0, memory_len(checkpoint.memory_bytes))],
        backend: MEMORY_BACKEND.to_owned(),
        snapshot_format: checkpoint.format_key.layout_tag().to_owned(),
    })
}

/// The backend a simulated memory chain names.
pub const MEMORY_BACKEND: &str = "simulated";

/// Writes the placeholders (no memory file for a layer), then the manifest by rename, so a
/// manifest names a whole checkpoint.
pub fn write(dir: &Path, checkpoint: &SimCheckpoint) -> io::Result<Vec<CapturedFile>> {
    fs::create_dir_all(dir)?;
    let own_memory = checkpoint.memory_form != Some(SimMemoryForm::Layered);
    if own_memory {
        fs::write(dir.join(MEMORY_FILE), MEMORY_PLACEHOLDER)?;
        // The memory is the guest's size, holes past the placeholder: the base a layer of a
        // later capture lies over.
        fs::OpenOptions::new()
            .write(true)
            .open(dir.join(MEMORY_FILE))?
            .set_len(memory_len(checkpoint.memory_bytes))?;
    }
    fs::write(dir.join(STATE_FILE), STATE_PLACEHOLDER)?;
    // A diff names the runs it wrote, as a round does: its first page, where the placeholder
    // lies. The rest of the file reads as the chain beneath, on any filesystem.
    let owned = if checkpoint.memory_form == Some(SimMemoryForm::Diff) {
        let mut runs = OwnedRuns::new();
        runs.push(0..(MEMORY_PLACEHOLDER.len() as u64).div_ceil(4096) * 4096);
        runs.write(dir)?;
        Some(fs::metadata(dir.join(ROUND_OWNED_FILE))?.len())
    } else {
        None
    };
    let json = serde_json::to_vec(checkpoint).map_err(io::Error::other)?;
    let temporary = dir.join(format!("{CHECKPOINT_FILE}.tmp"));
    fs::File::create(&temporary)?.write_all(&json)?;
    fs::rename(&temporary, dir.join(CHECKPOINT_FILE))?;
    let mut files = vec![
        file(STATE_FILE, STATE_PLACEHOLDER.len()),
        file(CHECKPOINT_FILE, json.len()),
    ];
    if own_memory {
        // The bytes the capture holds: the holes past the placeholder hold none.
        files.push(file(MEMORY_FILE, MEMORY_PLACEHOLDER.len()));
    }
    if let Some(len) = owned {
        files.push(CapturedFile {
            name: ROUND_OWNED_FILE.to_owned(),
            size_bytes: len,
        });
    }
    Ok(files)
}

/// Writes only what a capture that failed midway leaves: the memory placeholder.
pub fn write_partial(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    fs::write(dir.join(MEMORY_FILE), MEMORY_PLACEHOLDER)
}

fn file(name: &str, len: usize) -> CapturedFile {
    CapturedFile {
        name: name.to_string(),
        size_bytes: len as u64,
    }
}

/// Reads a checkpoint's manifest; none where the directory holds no simulated checkpoint.
pub fn read(dir: &Path) -> io::Result<Option<SimCheckpoint>> {
    let bytes = match fs::read(dir.join(CHECKPOINT_FILE)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let checkpoint: SimCheckpoint = serde_json::from_slice(&bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if checkpoint.schema_version != CHECKPOINT_SCHEMA {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("checkpoint schema {}", checkpoint.schema_version),
        ));
    }
    Ok(Some(checkpoint))
}

/// Records another template reference in a checkpoint's manifest, by rename; none where the
/// directory holds no simulated checkpoint.
pub fn rebind(dir: &Path, template: &str) -> io::Result<Option<()>> {
    let Some(mut checkpoint) = read(dir)? else {
        return Ok(None);
    };
    checkpoint.template = template.to_string();
    rewrite(dir, &checkpoint)?;
    Ok(Some(()))
}

/// Records that a checkpoint's memory file, a diff, now holds every page: its memory is an
/// image from then on. None where the directory holds no simulated checkpoint whose memory is a
/// diff.
pub fn lay_whole(dir: &Path) -> io::Result<Option<()>> {
    let Some(mut checkpoint) =
        read(dir)?.filter(|checkpoint| checkpoint.memory_form == Some(SimMemoryForm::Diff))
    else {
        return Ok(None);
    };
    checkpoint.memory_form = Some(SimMemoryForm::Image);
    rewrite(dir, &checkpoint)?;
    Ok(Some(()))
}

/// Writes a checkpoint's manifest again, by rename.
fn rewrite(dir: &Path, checkpoint: &SimCheckpoint) -> io::Result<()> {
    let json = serde_json::to_vec(checkpoint).map_err(io::Error::other)?;
    let temporary = dir.join(format!("{CHECKPOINT_FILE}.tmp"));
    fs::File::create(&temporary)?.write_all(&json)?;
    fs::rename(&temporary, dir.join(CHECKPOINT_FILE))
}

/// Removes a checkpoint's backend files.
pub fn delete(dir: &Path) -> io::Result<()> {
    for name in [CHECKPOINT_FILE, MEMORY_FILE, STATE_FILE] {
        match fs::remove_file(dir.join(name)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}
