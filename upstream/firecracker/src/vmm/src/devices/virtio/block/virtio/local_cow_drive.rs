// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! The drive configurations a local COW engine takes.

use super::VirtioBlockError;
#[cfg(feature = "local-cow")]
use super::device::FileEngineType;
use super::device::VirtioBlockConfig;
#[cfg(feature = "local-cow")]
use super::io::{BlockIoError, DiskImageFormat, local_cow::LocalCowError};

/// Refuses a local COW drive the engine does not take: a read-only one (the engine writes its
/// writer), or one of another image format.
pub(crate) fn check_config(config: &VirtioBlockConfig) -> Result<(), VirtioBlockError> {
    #[cfg(feature = "local-cow")]
    if config.file_engine_type == FileEngineType::LocalCow {
        let refuse = |what| {
            VirtioBlockError::FileEngine(BlockIoError::LocalCow(LocalCowError::Unsupported(what)))
        };
        if config.is_read_only {
            return Err(refuse("read-only drive"));
        }
        if config.image_format != DiskImageFormat::Raw {
            return Err(refuse("image format but a local delta"));
        }
    }
    let _ = config;
    Ok(())
}

/// The bound of a running cut's wait for the requests a drive holds: the guest runs meanwhile, and
/// a drive of one queue holds the VMM's own thread.
pub const SETTLE_WAIT: std::time::Duration = std::time::Duration::from_millis(150);

/// The bound of a seal's wait for them. A guest is paused before its drives are sealed where they
/// are, so only the capture waits, and a slow disk does not fail it.
pub const SEAL_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// What a drive update asks of a local COW drive's engine.
#[cfg(feature = "local-cow")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CowUpdate {
    /// Seal the writer where it is: the update named the writer itself.
    Seal,
    /// Seal the writer and serve the child at this absolute path, made over it.
    Switch(std::path::PathBuf),
}

/// An absolute path for `path`: a relative one resolves against the process's working directory,
/// read from `/proc/self/cwd` (the VMM thread's filter allows no `getcwd`).
#[cfg(feature = "local-cow")]
fn absolute(path: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    if path.is_absolute() {
        return Ok(path.to_path_buf());
    }
    Ok(std::fs::read_link("/proc/self/cwd")?.join(path))
}

/// The update a `PATCH /drives/{id}` path asks of a drive whose engine serves `writer`: a seal
/// where the path names the writer itself (same device and inode), else a switch to a child.
///
/// The writer is asked through its descriptor and not by its name: the engine of a queue that
/// served no request since the last switch still holds the writer the drive left, whose name may
/// be gone. Such an engine answers a switch to the drive's own writer, which the image takes as
/// its seal.
#[cfg(feature = "local-cow")]
pub(crate) fn cow_update(
    writer: &std::fs::File,
    path: &str,
) -> Result<CowUpdate, VirtioBlockError> {
    use std::os::unix::fs::MetadataExt;

    let io = |err: std::io::Error| VirtioBlockError::BackingFile(err, path.to_string());
    let asked = std::fs::metadata(path).map_err(io)?;
    let current = writer.metadata().map_err(io)?;
    if asked.dev() == current.dev() && asked.ino() == current.ino() {
        return Ok(CowUpdate::Seal);
    }
    Ok(CowUpdate::Switch(
        absolute(std::path::Path::new(path)).map_err(io)?,
    ))
}

/// The refusal of an update while a queue of the drive still holds a request: the drive keeps its
/// writer, and its requests go on.
#[cfg(feature = "local-cow")]
pub(crate) fn still_held(wait: std::time::Duration) -> VirtioBlockError {
    VirtioBlockError::FileEngine(BlockIoError::LocalCow(LocalCowError::Engine(format!(
        "the drive still holds a request after {} ms",
        wait.as_millis()
    ))))
}

/// Applies `update` to the engine of a drive's only queue, which holds no request: its queue
/// settled, and what ended is on the used ring.
#[cfg(feature = "local-cow")]
pub(crate) fn apply(
    engine: &mut super::io::local_cow::LocalCowEngine,
    update: &CowUpdate,
) -> Result<(), VirtioBlockError> {
    let started = std::time::Instant::now();
    let result = match update {
        CowUpdate::Seal => engine.engine().seal(),
        CowUpdate::Switch(child) => engine.engine().switch_to(child),
    };
    if started.elapsed() > SETTLE_WAIT {
        crate::logger::warn!("A local COW drive update took {:?}", started.elapsed());
    }
    result.map_err(|err| {
        VirtioBlockError::FileEngine(BlockIoError::LocalCow(LocalCowError::Engine(
            err.to_string(),
        )))
    })
}

/// A `PATCH /drives/{id}` of a local COW drive: seal its writer, or seal it and switch to a child,
/// keeping the drive's configured path and identity. Answers false for a drive of another engine.
#[cfg(feature = "local-cow")]
pub(crate) fn update_drive(
    block: &mut super::VirtioBlock,
    path: &str,
) -> Result<bool, VirtioBlockError> {
    use super::device::BlockRuntimeState;
    use super::io::FileEngine;

    if block.file_engine_type() != FileEngineType::LocalCow {
        return Ok(false);
    }
    let read_only = block.config.is_read_only;
    // The drive's own path asks for the seal of its writer.
    let wait = if path == block.config.path_on_host {
        SEAL_WAIT
    } else {
        SETTLE_WAIT
    };
    let resources = match &mut block.state {
        BlockRuntimeState::Configuring(resources, _) => resources.as_mut_slice(),
        BlockRuntimeState::Inline(worker) => {
            worker.update_local_cow(path, wait)?;
            return Ok(true);
        }
        BlockRuntimeState::Threaded(active) => {
            update_workers(&active.worker_handles, path, read_only, wait)?;
            return Ok(true);
        }
        BlockRuntimeState::Placeholder => return Ok(false),
    };
    if let [resource] = resources {
        let FileEngine::LocalCow(engine) = &mut resource.disk.file_engine else {
            return Ok(false);
        };
        let update = cow_update(engine.file(), path)?;
        apply(engine, &update)?;
        return Ok(true);
    }
    // Several queues not yet started: each engine joins, the last applies.
    for resource in resources {
        resource.disk.update(path.to_string(), read_only)?;
    }
    Ok(true)
}

/// Has the engine of `disk`'s queue leave the update that it joined, and serve what the update
/// left. A queue leaves before its next request anyway; one that stays idle would keep every file
/// of the chain that the drive left open, and none of their space would come back.
pub(crate) fn follow_update(disk: &mut super::device::DiskProperties) {
    #[cfg(feature = "local-cow")]
    if let super::io::FileEngine::LocalCow(engine) = &mut disk.file_engine {
        engine.engine().leave();
    }
    let _ = disk;
}

/// The update of a drive whose queues run on workers: every worker settles its queue and pauses,
/// all of them at once; each joins the update in turn and the last engine to join applies it; then
/// every worker resumes. A queue that still holds a request, or a refusal of any engine, refuses
/// the update, and the drive keeps its writer.
#[cfg(feature = "local-cow")]
fn update_workers(
    handles: &[super::worker::WorkerHandle],
    path: &str,
    read_only: bool,
    wait: std::time::Duration,
) -> Result<(), VirtioBlockError> {
    for handle in handles {
        handle.begin_settle(wait);
    }
    let mut result = Ok(());
    // Every worker answers, also after one that holds a request.
    for handle in handles {
        if !handle.settled() {
            result = Err(still_held(wait));
        }
    }
    for handle in handles {
        if result.is_err() {
            break;
        }
        if let Err(err) = handle.update_disk_image(path.to_string(), read_only) {
            result = Err(err);
        }
    }
    for handle in handles {
        handle.kick(true);
    }
    result
}

/// The join of one engine of a drive of several queues to the update `path` asks: the last engine
/// to join applies it.
#[cfg(feature = "local-cow")]
pub(crate) fn join_update(
    engine: &mut super::io::local_cow::LocalCowEngine,
    path: &str,
) -> Result<(), VirtioBlockError> {
    let update = match cow_update(engine.file(), path)? {
        CowUpdate::Seal => agentrun_cow::DriveUpdate::Seal,
        CowUpdate::Switch(child) => agentrun_cow::DriveUpdate::Switch { child },
    };
    if engine.engine().engines() == 1 {
        return apply(
            engine,
            &match update {
                agentrun_cow::DriveUpdate::Switch { child } => CowUpdate::Switch(child),
                _ => CowUpdate::Seal,
            },
        );
    }
    engine.engine().join(&update).map(drop).map_err(|err| {
        VirtioBlockError::FileEngine(BlockIoError::LocalCow(LocalCowError::Engine(
            err.to_string(),
        )))
    })
}

/// The disk of queue `resources.len()` of a drive: a local COW drive's queues after the first
/// attach to the first one's engine, over one image; every other drive opens its file per queue.
pub(crate) fn queue_disk(
    resources: &[super::device::BlockResources],
    path: &str,
    read_only: bool,
    engine_type: super::device::FileEngineType,
    image_format: super::io::DiskImageFormat,
) -> Result<super::device::DiskProperties, VirtioBlockError> {
    #[cfg(feature = "local-cow")]
    if let Some(first) = resources.first()
        && let super::io::FileEngine::LocalCow(engine) = &first.disk.file_engine
    {
        let attached = engine
            .attach()
            .map_err(|err| VirtioBlockError::FileEngine(BlockIoError::LocalCow(err)))?;
        return Ok(super::device::DiskProperties {
            file_engine: super::io::FileEngine::LocalCow(attached),
            nsectors: first.disk.nsectors,
            image_id: first.disk.image_id,
            direct: None,
        });
    }
    let _ = resources;
    super::device::DiskProperties::new(path, read_only, engine_type, image_format)
}

#[cfg(all(test, feature = "local-cow"))]
mod tests {
    use std::fs::File;

    use agentrun_cow::DeltaHeader;
    use agentrun_cow::delta::{FlushPolicy, ParentKind, PartKind, PayloadCache};

    use super::*;
    use crate::devices::virtio::block::virtio::io::local_cow::LocalCowEngine;
    use crate::devices::virtio::block::virtio::io::local_cow::tests::delta_drive;

    #[test]
    fn test_seal_then_switch() {
        let (dir, drive) = delta_drive(4 << 20);
        let mut engine = LocalCowEngine::open(&drive, File::open(&drive).unwrap()).unwrap();
        let writer = dir.as_path().join("disk.cow");

        // The writer's own path seals it.
        let update = cow_update(engine.file(), writer.to_str().unwrap()).unwrap();
        assert_eq!(update, CowUpdate::Seal);
        apply(&mut engine, &update).unwrap();
        assert!(engine.engine().is_sealed());

        // A child over the writer: the drive moves to it.
        let child = dir.as_path().join("disk.1.cow");
        let header = DeltaHeader {
            size: 4 << 20,
            sealed: false,
            parent_kind: ParentKind::SealedDelta,
            parent_name: "disk.cow".into(),
            flush_policy: FlushPolicy::Order,
            payload_cache: PayloadCache::PageCache,
            level: 0,
            part_kind: PartKind::Payload,
            allocate_ahead: 0,
            rebase: false,
            remote: None,
        };
        agentrun_cow::file::create_delta(&child, &header).unwrap();
        let update = cow_update(engine.file(), child.to_str().unwrap()).unwrap();
        assert!(matches!(update, CowUpdate::Switch(_)));
        apply(&mut engine, &update).unwrap();
        assert_eq!(engine.writer_path(), child.canonicalize().unwrap());

        // A path that is neither is refused by the engine; the drive keeps its writer.
        let stray = dir.as_path().join("base.raw");
        let update = cow_update(engine.file(), stray.to_str().unwrap()).unwrap();
        apply(&mut engine, &update).unwrap_err();
        assert_eq!(engine.writer_path(), child.canonicalize().unwrap());
    }

    /// The descriptors of this process open on the file at `path`.
    fn open_descriptors(path: &std::path::Path) -> usize {
        use std::os::unix::fs::MetadataExt;
        let want = std::fs::metadata(path).unwrap();
        std::fs::read_dir("/proc/self/fd")
            .unwrap()
            .flatten()
            .filter_map(|entry| std::fs::metadata(entry.path()).ok())
            .filter(|meta| meta.dev() == want.dev() && meta.ino() == want.ino())
            .count()
    }

    #[test]
    fn test_the_drive_descriptor_follows_a_switch() {
        use std::os::unix::fs::MetadataExt;

        let (dir, drive) = delta_drive(4 << 20);
        let writer = dir.as_path().join("disk.cow");
        let mut engine = LocalCowEngine::open(&drive, File::open(&drive).unwrap()).unwrap();
        let mut second = engine.attach().unwrap();
        assert_eq!(
            engine.file().metadata().unwrap().ino(),
            std::fs::metadata(&writer).unwrap().ino()
        );
        // The writer's lock is the only descriptor the drive holds of it (one per engine), not
        // the file the device opened.
        assert_eq!(open_descriptors(&writer), 2);

        let child = dir.as_path().join("disk.1.cow");
        let header = DeltaHeader {
            size: 4 << 20,
            sealed: false,
            parent_kind: ParentKind::SealedDelta,
            parent_name: "disk.cow".into(),
            flush_policy: FlushPolicy::Order,
            payload_cache: PayloadCache::PageCache,
            level: 0,
            part_kind: PartKind::Payload,
            allocate_ahead: 0,
            rebase: false,
            remote: None,
        };
        agentrun_cow::file::create_delta(&child, &header).unwrap();
        let CowUpdate::Switch(path) = cow_update(engine.file(), child.to_str().unwrap()).unwrap()
        else {
            panic!("the child's path is not a switch");
        };
        // Both engines join; the last applies, and each serves the child at its next request.
        let asked = agentrun_cow::DriveUpdate::Switch { child: path };
        engine.engine().join(&asked).unwrap();
        second.engine().join(&asked).unwrap();
        let mut buf = [0u8; 512];
        engine.engine().read(0, &mut buf).unwrap();
        second.engine().read(0, &mut buf).unwrap();

        let child_ino = std::fs::metadata(&child).unwrap().ino();
        assert_eq!(engine.file().metadata().unwrap().ino(), child_ino);
        assert_eq!(second.file().metadata().unwrap().ino(), child_ino);
        // The left writer is open only for the chain that reads it (once per engine), never
        // for the drive's descriptor.
        let held = open_descriptors(&writer);
        drop(engine);
        drop(second);
        assert_eq!(open_descriptors(&writer), 0);
        assert!(held <= 2, "{held} descriptors of the left writer");
    }

    /// A child of `parent` in `dir`, not sealed.
    fn child_of(dir: &std::path::Path, name: &str, parent: &str) -> std::path::PathBuf {
        let child = dir.join(name);
        let header = DeltaHeader {
            size: 4 << 20,
            sealed: false,
            parent_kind: ParentKind::SealedDelta,
            parent_name: parent.into(),
            flush_policy: FlushPolicy::Order,
            payload_cache: PayloadCache::PageCache,
            level: 0,
            part_kind: PartKind::Payload,
            allocate_ahead: 0,
            rebase: false,
            remote: None,
        };
        agentrun_cow::file::create_delta(&child, &header).unwrap();
        child
    }

    #[test]
    fn test_an_idle_queue_joins_after_the_left_writer_lost_its_name() {
        let (dir, drive) = delta_drive(4 << 20);
        let dir = dir.as_path();
        let mut engine = LocalCowEngine::open(&drive, File::open(&drive).unwrap()).unwrap();
        let mut second = engine.attach().unwrap();

        // Three switches and a seal, with no request of either queue between them. After each
        // switch the writer that was left keeps its sealed name alone.
        let mut left = "disk.cow".to_string();
        for n in 1..=3 {
            let sealed = format!("sealed.{n}.cow");
            std::fs::hard_link(dir.join(&left), dir.join(&sealed)).unwrap();
            let name = format!("disk.{n}.cow");
            let child = child_of(dir, &name, &sealed);
            join_update(&mut engine, child.to_str().unwrap()).unwrap();
            join_update(&mut second, child.to_str().unwrap()).unwrap();
            std::fs::remove_file(dir.join(&left)).unwrap();
            left = name;
        }
        let writer = dir.join(&left);
        join_update(&mut engine, writer.to_str().unwrap()).unwrap();
        join_update(&mut second, writer.to_str().unwrap()).unwrap();
        engine.engine().leave();
        second.engine().leave();
        for engine in [&mut engine, &mut second] {
            assert_eq!(engine.writer_path(), writer.canonicalize().unwrap());
            assert!(engine.engine().is_sealed());
        }
    }

    #[test]
    fn test_an_engine_that_leaves_holds_nothing_of_the_writer_it_left_but_the_chain() {
        let (dir, drive) = delta_drive(4 << 20);
        let dir = dir.as_path();
        let mut engine = LocalCowEngine::open(&drive, File::open(&drive).unwrap()).unwrap();
        let mut second = engine.attach().unwrap();
        let child = child_of(dir, "disk.1.cow", "disk.cow");
        join_update(&mut engine, child.to_str().unwrap()).unwrap();
        join_update(&mut second, child.to_str().unwrap()).unwrap();
        let idle = open_descriptors(&dir.join("disk.cow"));
        engine.engine().leave();
        second.engine().leave();
        let after = open_descriptors(&dir.join("disk.cow"));
        assert!(
            after < idle,
            "{after} descriptors after the leave, {idle} before"
        );
        assert_eq!(engine.writer_path(), child.canonicalize().unwrap());
        assert_eq!(second.writer_path(), child.canonicalize().unwrap());
    }
}

/// The engine a restored drive runs on: a drive saved on the local COW engine whose path is now a
/// block device restores on the raw async engine; a writable drive saved raw whose path is a
/// writer of the local COW engine restores on that engine; any other drive restores on its saved
/// engine. A writable drive whose file cannot be told, or is a sealed delta, is refused: the raw
/// engine would let the guest write over the delta's own header and map.
pub(crate) fn restore_engine(
    saved: super::device::FileEngineType,
    path: &str,
    read_only: bool,
) -> Result<super::device::FileEngineType, VirtioBlockError> {
    #[cfg(feature = "local-cow")]
    {
        use std::os::unix::fs::FileTypeExt;

        let is_local = saved == FileEngineType::LocalCow;
        if read_only && !is_local {
            return Ok(saved);
        }
        let unread = |err| VirtioBlockError::BackingFile(err, path.to_string());
        let file_type = std::fs::metadata(path).map_err(unread)?.file_type();
        if is_local {
            return Ok(if file_type.is_block_device() {
                FileEngineType::Async
            } else {
                saved
            });
        }
        if file_type.is_file() {
            let refuse = |err| VirtioBlockError::FileEngine(BlockIoError::LocalCow(err));
            let file = std::fs::File::open(path).map_err(unread)?;
            let header = agentrun_cow::file::delta_header(&file)
                .map_err(|err| refuse(LocalCowError::Engine(err.to_string())))?;
            return match header {
                Some(header) if header.sealed => Err(refuse(LocalCowError::Unsupported(
                    "sealed delta as a writable drive",
                ))),
                Some(_) => Ok(FileEngineType::LocalCow),
                None => Ok(saved),
            };
        }
    }
    let _ = (path, read_only);
    Ok(saved)
}

#[cfg(all(test, feature = "local-cow"))]
mod restore_tests {
    use super::*;
    use crate::devices::virtio::block::virtio::io::local_cow::tests::delta_drive;

    #[test]
    fn test_restore_engine() {
        let (dir, drive) = delta_drive(1 << 20);
        let path = drive.to_str().unwrap();
        let engine = |saved, path: &str, read_only| restore_engine(saved, path, read_only);
        // A raw drive whose path is now a writer restores on the local COW engine.
        for saved in [
            FileEngineType::Async,
            FileEngineType::Sync,
            FileEngineType::LocalCow,
        ] {
            assert_eq!(
                engine(saved, path, false).unwrap(),
                FileEngineType::LocalCow
            );
        }
        assert_eq!(
            engine(FileEngineType::Sync, path, true).unwrap(),
            FileEngineType::Sync
        );
        // A raw file stays raw.
        let base = dir.as_path().join("base.raw");
        assert_eq!(
            engine(FileEngineType::Async, base.to_str().unwrap(), false).unwrap(),
            FileEngineType::Async
        );
    }

    #[test]
    fn test_a_drive_that_is_no_writer_and_no_raw_file_restores_on_no_engine() {
        use std::os::unix::fs::FileExt;

        let (dir, drive) = delta_drive(1 << 20);
        let refused = |path: &std::path::Path| {
            restore_engine(FileEngineType::Async, path.to_str().unwrap(), false).unwrap_err()
        };
        assert!(matches!(
            refused(&dir.as_path().join("gone.cow")),
            VirtioBlockError::BackingFile(..)
        ));
        let writer = std::fs::File::options()
            .read(true)
            .write(true)
            .open(&drive)
            .unwrap();
        // A sealed delta, then one whose header is damaged.
        let mut header = agentrun_cow::file::delta_header(&writer).unwrap().unwrap();
        header.sealed = true;
        let header = header.encode().unwrap();
        writer.write_all_at(&header[..], 0).unwrap();
        let sealed = refused(&drive).to_string();
        assert!(sealed.contains("sealed delta"), "{sealed}");
        writer.write_all_at(&[0xff], 8).unwrap();
        assert!(matches!(refused(&drive), VirtioBlockError::FileEngine(_)));
    }
}
