// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! Requests for zeros.
//!
//! A drive that discards also offers `VIRTIO_BLK_F_WRITE_ZEROES`, so a guest that zeroes a range
//! sends one request instead of writing its zeros as data. The request parses as a discard: one
//! 16-byte segment (sector, sectors, flags), of which only the `UNMAP` flag may be set. A raw
//! drive punches a hole (`FALLOC_FL_PUNCH_HOLE | FALLOC_FL_KEEP_SIZE`), which reads as zeros on a
//! regular file and makes a block device zero the range without writing it. A filesystem or a
//! device that cannot answers `EOPNOTSUPP`, which the guest gets as an unsupported request (and
//! writes its zeros instead).

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;

use super::MAX_DISCARD_SECTORS;
use super::device::ConfigSpace;
use super::io::{
    AsyncIoError, BlockIoError, FileEngine, FileEngineOk, RequestError, RequestOk, SyncIoError,
    VmdkIoError,
};
use super::request::{IoErr, PendingRequest, RequestType};
pub(crate) use crate::devices::virtio::generated::virtio_blk::VIRTIO_BLK_T_WRITE_ZEROES;
use crate::devices::virtio::generated::virtio_blk::{
    VIRTIO_BLK_F_WRITE_ZEROES, VIRTIO_BLK_WRITE_ZEROES_FLAG_UNMAP,
};

const FALLOC_FL_KEEP_SIZE: libc::c_int = 0x01;
const FALLOC_FL_PUNCH_HOLE: libc::c_int = 0x02;

/// Offers `VIRTIO_BLK_F_WRITE_ZEROES` beside discard. The configuration space's write-zeroes
/// fields hold the discard limit, one segment, and "may unmap".
pub(crate) fn offer_write_zeroes(avail_features: &mut u64) {
    *avail_features |= 1u64 << VIRTIO_BLK_F_WRITE_ZEROES;
}

/// The configuration space of a drive with `avail_features`: where it offers
/// `VIRTIO_BLK_F_WRITE_ZEROES`, the write-zeroes fields hold the discard limit, one segment, and
/// "may unmap"; elsewhere they stay zero.
pub(crate) const fn write_zeroes_config(config: ConfigSpace, avail_features: u64) -> ConfigSpace {
    if avail_features & (1u64 << VIRTIO_BLK_F_WRITE_ZEROES) == 0 {
        return config;
    }
    ConfigSpace {
        max_write_zeroes_sectors: MAX_DISCARD_SECTORS,
        max_write_zeroes_seg: 1,
        write_zeroes_may_unmap: 1,
        ..config
    }
}

/// Whether a range of a request of `request_type` may carry `flags`: none for a discard, only
/// `UNMAP` for a write of zeros.
pub(crate) fn range_flags_allowed(request_type: RequestType, flags: u32) -> bool {
    match request_type {
        RequestType::WriteZeroes => flags & !VIRTIO_BLK_WRITE_ZEROES_FLAG_UNMAP == 0,
        _ => flags == 0,
    }
}

/// Zeroes `range` (byte offset, byte length) of `file` by punching it.
pub(crate) fn file_write_zeroes(file: &File, range: (u64, u32)) -> io::Result<u32> {
    let (offset, len) = range;
    if len == 0 {
        return Ok(0);
    }
    let off = libc::off_t::try_from(offset)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "offset overflow"))?;
    // SAFETY: the descriptor is valid for the call, and fallocate keeps no reference.
    let ret = unsafe {
        libc::fallocate(
            file.as_raw_fd(),
            FALLOC_FL_KEEP_SIZE | FALLOC_FL_PUNCH_HOLE,
            off,
            libc::off_t::from(len),
        )
    };
    if ret < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(len)
}

/// Whether `err`, the failure of a discard or of a write of zeros, is a refusal of the host's
/// filesystem or device (`EOPNOTSUPP`), which the guest gets as an unsupported request.
pub(crate) fn is_unsupported(err: &IoErr) -> bool {
    let os_error = match err {
        IoErr::FileEngine(BlockIoError::Sync(SyncIoError::Discard(err)))
        | IoErr::FileEngine(BlockIoError::Async(AsyncIoError::IO(err))) => err.raw_os_error(),
        _ => None,
    };
    os_error == Some(libc::EOPNOTSUPP)
}

impl FileEngine {
    /// Zeroes `range` (byte offset, byte length) on the device's thread.
    pub fn write_zeroes(
        &mut self,
        range: (u64, u32),
        req: PendingRequest,
    ) -> Result<FileEngineOk, RequestError<BlockIoError>> {
        let result = match self {
            FileEngine::Async(engine) => file_write_zeroes(engine.file(), range)
                .map_err(|e| BlockIoError::Async(AsyncIoError::IO(e))),
            FileEngine::Sync(engine) => file_write_zeroes(engine.file(), range)
                .map_err(|e| BlockIoError::Sync(SyncIoError::Discard(e))),
            FileEngine::Vmdk(_) => Err(BlockIoError::Vmdk(VmdkIoError::WriteNotSupported)),
            #[cfg(feature = "local-cow")]
            FileEngine::LocalCow(engine) => engine
                .zero(range.0, range.1, false)
                .map_err(BlockIoError::LocalCow),
        };
        match result {
            Ok(count) => Ok(FileEngineOk::Executed(RequestOk { req, count })),
            Err(error) => Err(RequestError { req, error }),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Seek, SeekFrom, Write};

    use vmm_sys_util::tempfile::TempFile;

    use super::*;
    use crate::devices::virtio::block::virtio::device::FileEngineType;

    #[test]
    fn test_range_flags() {
        assert!(range_flags_allowed(RequestType::Discard, 0));
        assert!(!range_flags_allowed(RequestType::Discard, 1));
        assert!(range_flags_allowed(RequestType::WriteZeroes, 0));
        assert!(range_flags_allowed(RequestType::WriteZeroes, 1));
        assert!(!range_flags_allowed(RequestType::WriteZeroes, 2));
        assert!(!range_flags_allowed(RequestType::WriteZeroes, 3));
    }

    #[test]
    fn test_write_zeroes_config() {
        assert_eq!(
            write_zeroes_config(ConfigSpace::default(), 0),
            ConfigSpace::default()
        );
        let mut features = 0;
        offer_write_zeroes(&mut features);
        let config = write_zeroes_config(ConfigSpace::default(), features);
        assert_eq!(config.max_write_zeroes_sectors, MAX_DISCARD_SECTORS);
        assert_eq!(config.max_write_zeroes_seg, 1);
        assert_eq!(config.write_zeroes_may_unmap, 1);
        // The fields follow the discard fields at the offsets of the virtio specification.
        assert_eq!(
            std::mem::offset_of!(ConfigSpace, max_write_zeroes_sectors),
            48
        );
        assert_eq!(std::mem::offset_of!(ConfigSpace, max_write_zeroes_seg), 52);
        assert_eq!(
            std::mem::offset_of!(ConfigSpace, write_zeroes_may_unmap),
            56
        );
        assert_eq!(std::mem::size_of::<ConfigSpace>(), 64);
    }

    fn check_engine(engine_type: FileEngineType) {
        let mut file = TempFile::new().unwrap().into_file();
        file.write_all(&[0x5a; 8192]).unwrap();
        let mut engine = FileEngine::from_file(file.try_clone().unwrap(), engine_type).unwrap();
        match engine.write_zeroes((0, 4096), PendingRequest::default()) {
            Ok(FileEngineOk::Executed(RequestOk { count, .. })) => assert_eq!(count, 4096),
            Err(err) => {
                assert!(is_unsupported(&IoErr::FileEngine(err.error)));
                return;
            }
            other => panic!("unexpected result: {other:?}"),
        }
        let mut data = vec![0u8; 8192];
        file.seek(SeekFrom::Start(0)).unwrap();
        file.read_exact(&mut data).unwrap();
        assert!(data[..4096].iter().all(|&b| b == 0));
        assert!(data[4096..].iter().all(|&b| b == 0x5a));
        assert_eq!(file.metadata().unwrap().len(), 8192);
    }

    #[test]
    fn test_write_zeroes_sync() {
        check_engine(FileEngineType::Sync);
    }

    #[test]
    fn test_write_zeroes_async() {
        check_engine(FileEngineType::Async);
    }

    #[test]
    fn test_unsupported_is_eopnotsupp() {
        let unsupported = IoErr::FileEngine(BlockIoError::Sync(SyncIoError::Discard(
            io::Error::from_raw_os_error(libc::EOPNOTSUPP),
        )));
        assert!(is_unsupported(&unsupported));
        let failed = IoErr::FileEngine(BlockIoError::Async(AsyncIoError::IO(
            io::Error::from_raw_os_error(libc::EIO),
        )));
        assert!(!is_unsupported(&failed));
    }
}
