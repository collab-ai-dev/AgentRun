//! The structures, command numbers and flags of the kernel's ublk driver, as its user API header
//! defines them, with their encodings in the byte order of the host.
//!
//! Every structure is `#[repr(C)]` with the header's field order, so its size and offsets are
//! the kernel's; each one that crosses the kernel boundary as bytes has an `encode` (and, where
//! the kernel writes it, a `decode`) that writes each field at its `offset_of!` position.

use std::mem::{offset_of, size_of};

// ---------------------------------------------------------------- ring completions

/// The completion of one control command.
#[derive(Debug)]
pub struct ControlCompletion {
    /// The caller's token of the command.
    pub token: u64,
    /// The kernel's answer: 0 or more on success, a negative errno on failure.
    pub result: i32,
    /// The command's buffer, as the kernel left it.
    pub buffer: Option<Vec<u8>>,
}

/// One completion of an I/O ring: the user data of its submission and its result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IoCompletion {
    pub user_data: u64,
    pub result: i32,
}

// ---------------------------------------------------------------- ioctl encoding

const IOC_NRBITS: u32 = 8;
const IOC_TYPEBITS: u32 = 8;
const IOC_SIZEBITS: u32 = 14;
const IOC_NRSHIFT: u32 = 0;
const IOC_TYPESHIFT: u32 = IOC_NRSHIFT + IOC_NRBITS;
const IOC_SIZESHIFT: u32 = IOC_TYPESHIFT + IOC_TYPEBITS;
const IOC_DIRSHIFT: u32 = IOC_SIZESHIFT + IOC_SIZEBITS;
const IOC_NONE: u32 = 0;
const IOC_WRITE: u32 = 1;
const IOC_READ: u32 = 2;

/// `_IOC(dir, type, nr, size)` of the generic ioctl layout (x86_64, aarch64).
pub const fn ioc(dir: u32, ty: u8, nr: u8, size: usize) -> u32 {
    (dir << IOC_DIRSHIFT)
        | ((ty as u32) << IOC_TYPESHIFT)
        | ((nr as u32) << IOC_NRSHIFT)
        | ((size as u32) << IOC_SIZESHIFT)
}

/// `_IO(type, nr)`.
pub const fn io(ty: u8, nr: u8) -> u32 {
    ioc(IOC_NONE, ty, nr, 0)
}

/// `_IOR(type, nr, size)`.
pub const fn ior(ty: u8, nr: u8, size: usize) -> u32 {
    ioc(IOC_READ, ty, nr, size)
}

/// `_IOW(type, nr, size)`.
pub const fn iow(ty: u8, nr: u8, size: usize) -> u32 {
    ioc(IOC_WRITE, ty, nr, size)
}

/// `_IOWR(type, nr, size)`.
pub const fn iowr(ty: u8, nr: u8, size: usize) -> u32 {
    ioc(IOC_READ | IOC_WRITE, ty, nr, size)
}

/// The ioctl type of every ublk command.
pub const UBLK_IOCTL_TYPE: u8 = b'u';

const CTRL: usize = size_of::<UblkControlCommand>();
const IO_CMD: usize = size_of::<UblkIoCommand>();
const BATCH: usize = size_of::<UblkBatchIo>();

// ---------------------------------------------------------------- control commands

/// Legacy control opcodes (the command number of the ioctl-encoded ones).
pub const UBLK_CMD_GET_QUEUE_AFFINITY: u8 = 0x01;
pub const UBLK_CMD_GET_DEV_INFO: u8 = 0x02;
pub const UBLK_CMD_ADD_DEV: u8 = 0x04;
pub const UBLK_CMD_DEL_DEV: u8 = 0x05;
pub const UBLK_CMD_START_DEV: u8 = 0x06;
pub const UBLK_CMD_STOP_DEV: u8 = 0x07;
pub const UBLK_CMD_SET_PARAMS: u8 = 0x08;
pub const UBLK_CMD_GET_PARAMS: u8 = 0x09;
pub const UBLK_CMD_START_USER_RECOVERY: u8 = 0x10;
pub const UBLK_CMD_END_USER_RECOVERY: u8 = 0x11;
pub const UBLK_CMD_GET_DEV_INFO2: u8 = 0x12;

/// The ioctl-encoded control commands, sent on `/dev/ublk-control` as `IORING_OP_URING_CMD`.
pub const UBLK_U_CMD_GET_QUEUE_AFFINITY: u32 =
    ior(UBLK_IOCTL_TYPE, UBLK_CMD_GET_QUEUE_AFFINITY, CTRL);
pub const UBLK_U_CMD_GET_DEV_INFO: u32 = ior(UBLK_IOCTL_TYPE, UBLK_CMD_GET_DEV_INFO, CTRL);
pub const UBLK_U_CMD_ADD_DEV: u32 = iowr(UBLK_IOCTL_TYPE, UBLK_CMD_ADD_DEV, CTRL);
pub const UBLK_U_CMD_DEL_DEV: u32 = iowr(UBLK_IOCTL_TYPE, UBLK_CMD_DEL_DEV, CTRL);
pub const UBLK_U_CMD_START_DEV: u32 = iowr(UBLK_IOCTL_TYPE, UBLK_CMD_START_DEV, CTRL);
pub const UBLK_U_CMD_STOP_DEV: u32 = iowr(UBLK_IOCTL_TYPE, UBLK_CMD_STOP_DEV, CTRL);
pub const UBLK_U_CMD_SET_PARAMS: u32 = iowr(UBLK_IOCTL_TYPE, UBLK_CMD_SET_PARAMS, CTRL);
pub const UBLK_U_CMD_GET_PARAMS: u32 = ior(UBLK_IOCTL_TYPE, UBLK_CMD_GET_PARAMS, CTRL);
pub const UBLK_U_CMD_START_USER_RECOVERY: u32 =
    iowr(UBLK_IOCTL_TYPE, UBLK_CMD_START_USER_RECOVERY, CTRL);
pub const UBLK_U_CMD_END_USER_RECOVERY: u32 =
    iowr(UBLK_IOCTL_TYPE, UBLK_CMD_END_USER_RECOVERY, CTRL);
pub const UBLK_U_CMD_GET_DEV_INFO2: u32 = ior(UBLK_IOCTL_TYPE, UBLK_CMD_GET_DEV_INFO2, CTRL);
pub const UBLK_U_CMD_GET_FEATURES: u32 = ior(UBLK_IOCTL_TYPE, 0x13, CTRL);
pub const UBLK_U_CMD_DEL_DEV_ASYNC: u32 = ior(UBLK_IOCTL_TYPE, 0x14, CTRL);
pub const UBLK_U_CMD_UPDATE_SIZE: u32 = iowr(UBLK_IOCTL_TYPE, 0x15, CTRL);
pub const UBLK_U_CMD_QUIESCE_DEV: u32 = iowr(UBLK_IOCTL_TYPE, 0x16, CTRL);
pub const UBLK_U_CMD_TRY_STOP_DEV: u32 = iowr(UBLK_IOCTL_TYPE, 0x17, CTRL);

/// The bytes of the feature word `UBLK_U_CMD_GET_FEATURES` writes.
pub const UBLK_FEATURES_LEN: u16 = 8;

// ---------------------------------------------------------------- I/O commands

/// Legacy I/O opcodes.
pub const UBLK_IO_FETCH_REQ: u8 = 0x20;
pub const UBLK_IO_COMMIT_AND_FETCH_REQ: u8 = 0x21;
pub const UBLK_IO_NEED_GET_DATA: u8 = 0x22;

/// The ioctl-encoded I/O commands, sent on `/dev/ublkc<N>`.
pub const UBLK_U_IO_FETCH_REQ: u32 = iowr(UBLK_IOCTL_TYPE, UBLK_IO_FETCH_REQ, IO_CMD);
pub const UBLK_U_IO_COMMIT_AND_FETCH_REQ: u32 =
    iowr(UBLK_IOCTL_TYPE, UBLK_IO_COMMIT_AND_FETCH_REQ, IO_CMD);
pub const UBLK_U_IO_NEED_GET_DATA: u32 = iowr(UBLK_IOCTL_TYPE, UBLK_IO_NEED_GET_DATA, IO_CMD);
pub const UBLK_U_IO_REGISTER_IO_BUF: u32 = iowr(UBLK_IOCTL_TYPE, 0x23, IO_CMD);
pub const UBLK_U_IO_UNREGISTER_IO_BUF: u32 = iowr(UBLK_IOCTL_TYPE, 0x24, IO_CMD);
/// The batch commands of `UBLK_F_BATCH_IO`.
pub const UBLK_U_IO_PREP_IO_CMDS: u32 = iowr(UBLK_IOCTL_TYPE, 0x25, BATCH);
pub const UBLK_U_IO_COMMIT_IO_CMDS: u32 = iowr(UBLK_IOCTL_TYPE, 0x26, BATCH);
pub const UBLK_U_IO_FETCH_IO_CMDS: u32 = iowr(UBLK_IOCTL_TYPE, 0x27, BATCH);

/// The result of a fetch: a request is ready in the tag's descriptor.
pub const UBLK_IO_RES_OK: i32 = 0;
/// The result of a fetch under `UBLK_F_NEED_GET_DATA`: send a buffer for the write.
pub const UBLK_IO_RES_NEED_GET_DATA: i32 = 1;
/// The result of a fetch the driver aborts as the device stops: `-ENODEV`.
pub const UBLK_IO_RES_ABORT: i32 = -19;

/// The mapped command buffer (the queues' descriptors) starts here on the character device.
pub const UBLKSRV_CMD_BUF_OFFSET: u64 = 0;
/// Under user copy, request data is read and written from this offset of the character device.
pub const UBLKSRV_IO_BUF_OFFSET: u64 = 0x8000_0000;
/// The deepest queue.
pub const UBLK_MAX_QUEUE_DEPTH: u16 = 4096;
pub const UBLK_IO_BUF_OFF: u32 = 0;
pub const UBLK_IO_BUF_BITS: u32 = 25;
pub const UBLK_IO_BUF_BITS_MASK: u64 = (1 << UBLK_IO_BUF_BITS) - 1;
pub const UBLK_TAG_OFF: u32 = UBLK_IO_BUF_BITS;
pub const UBLK_TAG_BITS: u32 = 16;
pub const UBLK_TAG_BITS_MASK: u64 = (1 << UBLK_TAG_BITS) - 1;
pub const UBLK_QID_OFF: u32 = UBLK_TAG_OFF + UBLK_TAG_BITS;
pub const UBLK_QID_BITS: u32 = 12;
pub const UBLK_QID_BITS_MASK: u64 = (1 << UBLK_QID_BITS) - 1;
/// The most queues a device has.
pub const UBLK_MAX_NR_QUEUES: u32 = 1 << UBLK_QID_BITS;
pub const UBLKSRV_IO_BUF_TOTAL_BITS: u32 = UBLK_QID_OFF + UBLK_QID_BITS;
pub const UBLKSRV_IO_BUF_TOTAL_SIZE: u64 = 1 << UBLKSRV_IO_BUF_TOTAL_BITS;

// ---------------------------------------------------------------- feature flags

pub const UBLK_F_SUPPORT_ZERO_COPY: u64 = 1 << 0;
pub const UBLK_F_URING_CMD_COMP_IN_TASK: u64 = 1 << 1;
pub const UBLK_F_NEED_GET_DATA: u64 = 1 << 2;
/// A device survives its server: I/O queues while no server serves.
pub const UBLK_F_USER_RECOVERY: u64 = 1 << 3;
/// With recovery, the requests at a dead server are reissued to its successor.
pub const UBLK_F_USER_RECOVERY_REISSUE: u64 = 1 << 4;
pub const UBLK_F_UNPRIVILEGED_DEV: u64 = 1 << 5;
pub const UBLK_F_CMD_IOCTL_ENCODE: u64 = 1 << 6;
/// Request data moves by `pread`/`pwrite` on the character device.
pub const UBLK_F_USER_COPY: u64 = 1 << 7;
pub const UBLK_F_ZONED: u64 = 1 << 8;
pub const UBLK_F_USER_RECOVERY_FAIL_IO: u64 = 1 << 9;
/// `UBLK_U_CMD_UPDATE_SIZE` resizes a device.
pub const UBLK_F_UPDATE_SIZE: u64 = 1 << 10;
pub const UBLK_F_AUTO_BUF_REG: u64 = 1 << 11;
pub const UBLK_F_QUIESCE: u64 = 1 << 12;
pub const UBLK_F_PER_IO_DAEMON: u64 = 1 << 13;
pub const UBLK_F_BUF_REG_OFF_DAEMON: u64 = 1 << 14;
/// The batch I/O commands.
pub const UBLK_F_BATCH_IO: u64 = 1 << 15;
pub const UBLK_F_INTEGRITY: u64 = 1 << 16;
pub const UBLK_F_SAFE_STOP_DEV: u64 = 1 << 17;
/// The start adds the disk without scanning its partitions.
pub const UBLK_F_NO_AUTO_PART_SCAN: u64 = 1 << 18;
pub const UBLK_F_SHMEM_ZC: u64 = 1 << 19;
pub const UBLK_F_IO_DESC_SIZE: u64 = 1 << 20;

// ---------------------------------------------------------------- device states

/// Added and not started, or stopped.
pub const UBLK_S_DEV_DEAD: u16 = 0;
/// Started and served.
pub const UBLK_S_DEV_LIVE: u16 = 1;
/// Its server is gone; I/O waits for a recovery.
pub const UBLK_S_DEV_QUIESCED: u16 = 2;
/// Its server is gone; I/O fails.
pub const UBLK_S_DEV_FAIL_IO: u16 = 3;

// ---------------------------------------------------------------- requests

pub const UBLK_IO_OP_READ: u8 = 0;
pub const UBLK_IO_OP_WRITE: u8 = 1;
pub const UBLK_IO_OP_FLUSH: u8 = 2;
pub const UBLK_IO_OP_DISCARD: u8 = 3;
pub const UBLK_IO_OP_WRITE_SAME: u8 = 4;
pub const UBLK_IO_OP_WRITE_ZEROES: u8 = 5;
pub const UBLK_IO_OP_ZONE_OPEN: u8 = 10;
pub const UBLK_IO_OP_ZONE_CLOSE: u8 = 11;
pub const UBLK_IO_OP_ZONE_FINISH: u8 = 12;
pub const UBLK_IO_OP_ZONE_APPEND: u8 = 13;
pub const UBLK_IO_OP_ZONE_RESET_ALL: u8 = 14;
pub const UBLK_IO_OP_ZONE_RESET: u8 = 15;
pub const UBLK_IO_OP_REPORT_ZONES: u8 = 18;

/// Request flags (bits 8 to 31 of `op_flags`).
pub const UBLK_IO_F_FAILFAST_DEV: u32 = 1 << 8;
pub const UBLK_IO_F_FAILFAST_TRANSPORT: u32 = 1 << 9;
pub const UBLK_IO_F_FAILFAST_DRIVER: u32 = 1 << 10;
pub const UBLK_IO_F_META: u32 = 1 << 11;
pub const UBLK_IO_F_FUA: u32 = 1 << 13;
pub const UBLK_IO_F_NOUNMAP: u32 = 1 << 15;
pub const UBLK_IO_F_SWAP: u32 = 1 << 16;
pub const UBLK_IO_F_NEED_REG_BUF: u32 = 1 << 17;
pub const UBLK_IO_F_INTEGRITY: u32 = 1 << 18;
pub const UBLK_IO_F_SHMEM_ZC: u32 = 1 << 19;

/// Batch command flags.
pub const UBLK_BATCH_F_HAS_ZONE_LBA: u16 = 1 << 0;
pub const UBLK_BATCH_F_HAS_BUF_ADDR: u16 = 1 << 1;
pub const UBLK_BATCH_F_AUTO_BUF_REG_FALLBACK: u16 = 1 << 2;

// ---------------------------------------------------------------- parameters

pub const UBLK_ATTR_READ_ONLY: u32 = 1 << 0;
pub const UBLK_ATTR_ROTATIONAL: u32 = 1 << 1;
pub const UBLK_ATTR_VOLATILE_CACHE: u32 = 1 << 2;
pub const UBLK_ATTR_FUA: u32 = 1 << 3;

pub const UBLK_PARAM_TYPE_BASIC: u32 = 1 << 0;
pub const UBLK_PARAM_TYPE_DISCARD: u32 = 1 << 1;
pub const UBLK_PARAM_TYPE_DEVT: u32 = 1 << 2;
pub const UBLK_PARAM_TYPE_ZONED: u32 = 1 << 3;
pub const UBLK_PARAM_TYPE_DMA_ALIGN: u32 = 1 << 4;
pub const UBLK_PARAM_TYPE_SEGMENT: u32 = 1 << 5;
pub const UBLK_PARAM_TYPE_INTEGRITY: u32 = 1 << 6;

/// The smallest segment `ublk_param_segment` takes.
pub const UBLK_MIN_SEGMENT_SIZE: u32 = 4096;

// ---------------------------------------------------------------- structures

/// `struct ublksrv_ctrl_cmd`: a control command, carried in the 80 command bytes of a 128-byte
/// submission.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UblkControlCommand {
    /// The device; `u32::MAX` asks `ADD_DEV` to choose one.
    pub dev_id: u32,
    /// The queue; `u16::MAX` where the command is for no queue.
    pub queue_id: u16,
    /// The bytes of the buffer at `addr`.
    pub len: u16,
    /// The command's buffer, in or out.
    pub addr: u64,
    /// Inline data (the new size of `UPDATE_SIZE`, the pid of `START_DEV`).
    pub data: u64,
    pub dev_path_len: u16,
    pub pad: u16,
    pub reserved: u32,
}

impl UblkControlCommand {
    /// A command for device `dev_id` and no queue, with no buffer.
    pub const fn for_device(dev_id: u32) -> Self {
        UblkControlCommand {
            dev_id,
            queue_id: u16::MAX,
            len: 0,
            addr: 0,
            data: 0,
            dev_path_len: 0,
            pad: 0,
            reserved: 0,
        }
    }

    /// The command's bytes in host order.
    pub fn encode(&self) -> [u8; size_of::<UblkControlCommand>()] {
        let mut b = [0u8; size_of::<UblkControlCommand>()];
        put_u32(&mut b, offset_of!(Self, dev_id), self.dev_id);
        put_u16(&mut b, offset_of!(Self, queue_id), self.queue_id);
        put_u16(&mut b, offset_of!(Self, len), self.len);
        put_u64(&mut b, offset_of!(Self, addr), self.addr);
        put_u64(&mut b, offset_of!(Self, data), self.data);
        put_u16(&mut b, offset_of!(Self, dev_path_len), self.dev_path_len);
        put_u16(&mut b, offset_of!(Self, pad), self.pad);
        put_u32(&mut b, offset_of!(Self, reserved), self.reserved);
        b
    }

    /// The 80 command bytes of a 128-byte submission that carries the command.
    pub fn sqe_bytes(&self) -> [u8; 80] {
        let mut cmd = [0u8; 80];
        cmd[..size_of::<UblkControlCommand>()].copy_from_slice(&self.encode());
        cmd
    }
}

/// `struct ublksrv_ctrl_dev_info`: a device's information, which `ADD_DEV` reads and writes back
/// and `GET_DEV_INFO` writes.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UblkDeviceInfo {
    pub nr_hw_queues: u16,
    pub queue_depth: u16,
    /// `UBLK_S_DEV_*`.
    pub state: u16,
    /// The descriptor size under `UBLK_F_IO_DESC_SIZE`; zero otherwise.
    pub io_desc_size: u16,
    pub max_io_buf_bytes: u32,
    pub dev_id: u32,
    /// The pid of the device's server, 0 or less where none started it.
    pub ublksrv_pid: i32,
    pub pad1: u32,
    /// `UBLK_F_*`.
    pub flags: u64,
    /// The server's own word, which the kernel keeps and reports back.
    pub ublksrv_flags: u64,
    pub owner_uid: u32,
    pub owner_gid: u32,
    pub reserved1: u64,
    pub reserved2: u64,
}

/// The bytes of a device's information.
pub const UBLK_DEVICE_INFO_LEN: usize = size_of::<UblkDeviceInfo>();

impl UblkDeviceInfo {
    /// The information's bytes in host order.
    pub fn encode(&self) -> [u8; UBLK_DEVICE_INFO_LEN] {
        let mut b = [0u8; UBLK_DEVICE_INFO_LEN];
        put_u16(&mut b, offset_of!(Self, nr_hw_queues), self.nr_hw_queues);
        put_u16(&mut b, offset_of!(Self, queue_depth), self.queue_depth);
        put_u16(&mut b, offset_of!(Self, state), self.state);
        put_u16(&mut b, offset_of!(Self, io_desc_size), self.io_desc_size);
        put_u32(
            &mut b,
            offset_of!(Self, max_io_buf_bytes),
            self.max_io_buf_bytes,
        );
        put_u32(&mut b, offset_of!(Self, dev_id), self.dev_id);
        put_u32(
            &mut b,
            offset_of!(Self, ublksrv_pid),
            self.ublksrv_pid as u32,
        );
        put_u32(&mut b, offset_of!(Self, pad1), self.pad1);
        put_u64(&mut b, offset_of!(Self, flags), self.flags);
        put_u64(&mut b, offset_of!(Self, ublksrv_flags), self.ublksrv_flags);
        put_u32(&mut b, offset_of!(Self, owner_uid), self.owner_uid);
        put_u32(&mut b, offset_of!(Self, owner_gid), self.owner_gid);
        put_u64(&mut b, offset_of!(Self, reserved1), self.reserved1);
        put_u64(&mut b, offset_of!(Self, reserved2), self.reserved2);
        b
    }

    /// Decodes the information the kernel wrote; `None` where fewer bytes came.
    pub fn decode(b: &[u8]) -> Option<Self> {
        if b.len() < UBLK_DEVICE_INFO_LEN {
            return None;
        }
        Some(UblkDeviceInfo {
            nr_hw_queues: get_u16(b, offset_of!(Self, nr_hw_queues)),
            queue_depth: get_u16(b, offset_of!(Self, queue_depth)),
            state: get_u16(b, offset_of!(Self, state)),
            io_desc_size: get_u16(b, offset_of!(Self, io_desc_size)),
            max_io_buf_bytes: get_u32(b, offset_of!(Self, max_io_buf_bytes)),
            dev_id: get_u32(b, offset_of!(Self, dev_id)),
            ublksrv_pid: get_u32(b, offset_of!(Self, ublksrv_pid)) as i32,
            pad1: get_u32(b, offset_of!(Self, pad1)),
            flags: get_u64(b, offset_of!(Self, flags)),
            ublksrv_flags: get_u64(b, offset_of!(Self, ublksrv_flags)),
            owner_uid: get_u32(b, offset_of!(Self, owner_uid)),
            owner_gid: get_u32(b, offset_of!(Self, owner_gid)),
            reserved1: get_u64(b, offset_of!(Self, reserved1)),
            reserved2: get_u64(b, offset_of!(Self, reserved2)),
        })
    }
}

/// `struct ublksrv_io_desc`: one tag's request, in the queue's mapped descriptor array.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UblkIoDescriptor {
    /// The operation in bits 0 to 7, its flags in bits 8 to 31.
    pub op_flags: u32,
    /// The request's sectors (its zones for `REPORT_ZONES`).
    pub nr_sectors: u32,
    pub start_sector: u64,
    /// The buffer address the driver gave; unused under user copy.
    pub addr: u64,
}

/// The bytes of one descriptor.
pub const UBLK_IO_DESCRIPTOR_LEN: usize = size_of::<UblkIoDescriptor>();

impl UblkIoDescriptor {
    /// `UBLK_IO_OP_*`.
    pub const fn op(&self) -> u8 {
        (self.op_flags & 0xff) as u8
    }

    /// `UBLK_IO_F_*`, shifted down by 8 as `ublksrv_get_flags` returns them.
    pub const fn flags(&self) -> u32 {
        self.op_flags >> 8
    }

    /// Whether `UBLK_IO_F_*` flag `flag` (as defined, unshifted) is set.
    pub const fn has_flag(&self, flag: u32) -> bool {
        self.op_flags & flag != 0
    }

    /// Decodes a descriptor's bytes.
    pub fn decode(b: &[u8]) -> Option<Self> {
        if b.len() < UBLK_IO_DESCRIPTOR_LEN {
            return None;
        }
        Some(UblkIoDescriptor {
            op_flags: get_u32(b, offset_of!(Self, op_flags)),
            nr_sectors: get_u32(b, offset_of!(Self, nr_sectors)),
            start_sector: get_u64(b, offset_of!(Self, start_sector)),
            addr: get_u64(b, offset_of!(Self, addr)),
        })
    }

    /// The descriptor's bytes.
    pub fn encode(&self) -> [u8; UBLK_IO_DESCRIPTOR_LEN] {
        let mut b = [0u8; UBLK_IO_DESCRIPTOR_LEN];
        put_u32(&mut b, offset_of!(Self, op_flags), self.op_flags);
        put_u32(&mut b, offset_of!(Self, nr_sectors), self.nr_sectors);
        put_u64(&mut b, offset_of!(Self, start_sector), self.start_sector);
        put_u64(&mut b, offset_of!(Self, addr), self.addr);
        b
    }
}

/// `struct ublksrv_io_cmd`: a fetch or a commit of one tag, carried in the 16 command bytes of
/// a submission.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UblkIoCommand {
    pub q_id: u16,
    pub tag: u16,
    /// The request's answer, for a commit: bytes done, or a negative errno.
    pub result: i32,
    /// A buffer address (zero under user copy), or a zone append's LBA.
    pub addr: u64,
}

impl UblkIoCommand {
    /// The command's bytes in host order.
    pub fn encode(&self) -> [u8; size_of::<UblkIoCommand>()] {
        let mut b = [0u8; size_of::<UblkIoCommand>()];
        put_u16(&mut b, offset_of!(Self, q_id), self.q_id);
        put_u16(&mut b, offset_of!(Self, tag), self.tag);
        put_u32(&mut b, offset_of!(Self, result), self.result as u32);
        put_u64(&mut b, offset_of!(Self, addr), self.addr);
        b
    }
}

/// `struct ublk_elem_header`: the mandatory head of each element of a batch buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UblkElemHeader {
    pub tag: u16,
    pub buf_index: u16,
    pub result: i32,
}

/// `struct ublk_batch_io`: the command of a batch of elements.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UblkBatchIo {
    pub q_id: u16,
    /// `UBLK_BATCH_F_*`.
    pub flags: u16,
    pub nr_elem: u16,
    pub elem_bytes: u8,
    pub reserved: u8,
    pub reserved2: u64,
}

/// `struct ublk_param_basic`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UblkParamBasic {
    /// `UBLK_ATTR_*`.
    pub attrs: u32,
    pub logical_bs_shift: u8,
    pub physical_bs_shift: u8,
    pub io_opt_shift: u8,
    pub io_min_shift: u8,
    pub max_sectors: u32,
    pub chunk_sectors: u32,
    pub dev_sectors: u64,
    pub virt_boundary_mask: u64,
}

/// `struct ublk_param_discard`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UblkParamDiscard {
    pub discard_alignment: u32,
    pub discard_granularity: u32,
    pub max_discard_sectors: u32,
    pub max_write_zeroes_sectors: u32,
    pub max_discard_segments: u16,
    pub reserved0: u16,
}

/// `struct ublk_param_devt`: written by `GET_PARAMS`, read-only.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UblkParamDevt {
    pub char_major: u32,
    pub char_minor: u32,
    pub disk_major: u32,
    pub disk_minor: u32,
}

/// `struct ublk_param_zoned`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UblkParamZoned {
    pub max_open_zones: u32,
    pub max_active_zones: u32,
    pub max_zone_append_sectors: u32,
    pub reserved: [u8; 20],
}

/// `struct ublk_param_dma_align`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UblkParamDmaAlign {
    pub alignment: u32,
    pub pad: [u8; 4],
}

/// `struct ublk_param_segment`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UblkParamSegment {
    pub seg_boundary_mask: u64,
    pub max_segment_size: u32,
    pub max_segments: u16,
    pub pad: [u8; 2],
}

/// `struct ublk_param_integrity`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UblkParamIntegrity {
    pub flags: u32,
    pub max_integrity_segments: u16,
    pub interval_exp: u8,
    pub metadata_size: u8,
    pub pi_offset: u8,
    pub csum_type: u8,
    pub tag_size: u8,
    pub pad: [u8; 5],
}

/// `struct ublk_params`: what `SET_PARAMS` publishes and `GET_PARAMS` reads back. `len` is the
/// bytes passed; a kernel that knows fewer parameters reads only its own prefix.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UblkParams {
    pub len: u32,
    /// `UBLK_PARAM_TYPE_*` included.
    pub types: u32,
    pub basic: UblkParamBasic,
    pub discard: UblkParamDiscard,
    pub devt: UblkParamDevt,
    pub zoned: UblkParamZoned,
    pub dma: UblkParamDmaAlign,
    pub seg: UblkParamSegment,
    pub integrity: UblkParamIntegrity,
}

/// The bytes of the parameters.
pub const UBLK_PARAMS_LEN: usize = size_of::<UblkParams>();

impl UblkParams {
    /// The parameters' bytes in host order.
    pub fn encode(&self) -> [u8; UBLK_PARAMS_LEN] {
        let mut b = [0u8; UBLK_PARAMS_LEN];
        put_u32(&mut b, offset_of!(Self, len), self.len);
        put_u32(&mut b, offset_of!(Self, types), self.types);
        let o = offset_of!(Self, basic);
        let p = &self.basic;
        put_u32(&mut b, o + offset_of!(UblkParamBasic, attrs), p.attrs);
        put_u8(
            &mut b,
            o + offset_of!(UblkParamBasic, logical_bs_shift),
            p.logical_bs_shift,
        );
        put_u8(
            &mut b,
            o + offset_of!(UblkParamBasic, physical_bs_shift),
            p.physical_bs_shift,
        );
        put_u8(
            &mut b,
            o + offset_of!(UblkParamBasic, io_opt_shift),
            p.io_opt_shift,
        );
        put_u8(
            &mut b,
            o + offset_of!(UblkParamBasic, io_min_shift),
            p.io_min_shift,
        );
        put_u32(
            &mut b,
            o + offset_of!(UblkParamBasic, max_sectors),
            p.max_sectors,
        );
        put_u32(
            &mut b,
            o + offset_of!(UblkParamBasic, chunk_sectors),
            p.chunk_sectors,
        );
        put_u64(
            &mut b,
            o + offset_of!(UblkParamBasic, dev_sectors),
            p.dev_sectors,
        );
        put_u64(
            &mut b,
            o + offset_of!(UblkParamBasic, virt_boundary_mask),
            p.virt_boundary_mask,
        );
        let o = offset_of!(Self, discard);
        let d = &self.discard;
        put_u32(
            &mut b,
            o + offset_of!(UblkParamDiscard, discard_alignment),
            d.discard_alignment,
        );
        put_u32(
            &mut b,
            o + offset_of!(UblkParamDiscard, discard_granularity),
            d.discard_granularity,
        );
        put_u32(
            &mut b,
            o + offset_of!(UblkParamDiscard, max_discard_sectors),
            d.max_discard_sectors,
        );
        put_u32(
            &mut b,
            o + offset_of!(UblkParamDiscard, max_write_zeroes_sectors),
            d.max_write_zeroes_sectors,
        );
        put_u16(
            &mut b,
            o + offset_of!(UblkParamDiscard, max_discard_segments),
            d.max_discard_segments,
        );
        let o = offset_of!(Self, devt);
        put_u32(&mut b, o, self.devt.char_major);
        put_u32(&mut b, o + 4, self.devt.char_minor);
        put_u32(&mut b, o + 8, self.devt.disk_major);
        put_u32(&mut b, o + 12, self.devt.disk_minor);
        let o = offset_of!(Self, zoned);
        put_u32(&mut b, o, self.zoned.max_open_zones);
        put_u32(&mut b, o + 4, self.zoned.max_active_zones);
        put_u32(&mut b, o + 8, self.zoned.max_zone_append_sectors);
        let o = offset_of!(Self, dma);
        put_u32(&mut b, o, self.dma.alignment);
        let o = offset_of!(Self, seg);
        put_u64(&mut b, o, self.seg.seg_boundary_mask);
        put_u32(
            &mut b,
            o + offset_of!(UblkParamSegment, max_segment_size),
            self.seg.max_segment_size,
        );
        put_u16(
            &mut b,
            o + offset_of!(UblkParamSegment, max_segments),
            self.seg.max_segments,
        );
        let o = offset_of!(Self, integrity);
        let i = &self.integrity;
        put_u32(&mut b, o, i.flags);
        put_u16(
            &mut b,
            o + offset_of!(UblkParamIntegrity, max_integrity_segments),
            i.max_integrity_segments,
        );
        put_u8(
            &mut b,
            o + offset_of!(UblkParamIntegrity, interval_exp),
            i.interval_exp,
        );
        put_u8(
            &mut b,
            o + offset_of!(UblkParamIntegrity, metadata_size),
            i.metadata_size,
        );
        put_u8(
            &mut b,
            o + offset_of!(UblkParamIntegrity, pi_offset),
            i.pi_offset,
        );
        put_u8(
            &mut b,
            o + offset_of!(UblkParamIntegrity, csum_type),
            i.csum_type,
        );
        put_u8(
            &mut b,
            o + offset_of!(UblkParamIntegrity, tag_size),
            i.tag_size,
        );
        b
    }

    /// Decodes the parameters `GET_PARAMS` wrote: the basic, discard and device-number
    /// parameters every kernel of the node knows. `None` where fewer bytes came.
    pub fn decode(b: &[u8]) -> Option<Self> {
        let devt_end = offset_of!(Self, devt) + size_of::<UblkParamDevt>();
        if b.len() < devt_end {
            return None;
        }
        let o = offset_of!(Self, basic);
        let basic = UblkParamBasic {
            attrs: get_u32(b, o + offset_of!(UblkParamBasic, attrs)),
            logical_bs_shift: get_u8(b, o + offset_of!(UblkParamBasic, logical_bs_shift)),
            physical_bs_shift: get_u8(b, o + offset_of!(UblkParamBasic, physical_bs_shift)),
            io_opt_shift: get_u8(b, o + offset_of!(UblkParamBasic, io_opt_shift)),
            io_min_shift: get_u8(b, o + offset_of!(UblkParamBasic, io_min_shift)),
            max_sectors: get_u32(b, o + offset_of!(UblkParamBasic, max_sectors)),
            chunk_sectors: get_u32(b, o + offset_of!(UblkParamBasic, chunk_sectors)),
            dev_sectors: get_u64(b, o + offset_of!(UblkParamBasic, dev_sectors)),
            virt_boundary_mask: get_u64(b, o + offset_of!(UblkParamBasic, virt_boundary_mask)),
        };
        let o = offset_of!(Self, discard);
        let discard = UblkParamDiscard {
            discard_alignment: get_u32(b, o + offset_of!(UblkParamDiscard, discard_alignment)),
            discard_granularity: get_u32(b, o + offset_of!(UblkParamDiscard, discard_granularity)),
            max_discard_sectors: get_u32(b, o + offset_of!(UblkParamDiscard, max_discard_sectors)),
            max_write_zeroes_sectors: get_u32(
                b,
                o + offset_of!(UblkParamDiscard, max_write_zeroes_sectors),
            ),
            max_discard_segments: get_u16(
                b,
                o + offset_of!(UblkParamDiscard, max_discard_segments),
            ),
            reserved0: 0,
        };
        let o = offset_of!(Self, devt);
        let devt = UblkParamDevt {
            char_major: get_u32(b, o),
            char_minor: get_u32(b, o + 4),
            disk_major: get_u32(b, o + 8),
            disk_minor: get_u32(b, o + 12),
        };
        Some(UblkParams {
            len: get_u32(b, offset_of!(Self, len)),
            types: get_u32(b, offset_of!(Self, types)),
            basic,
            discard,
            devt,
            ..UblkParams::default()
        })
    }
}

// ---------------------------------------------------------------- offsets on the character device

/// The bytes of the descriptor area a queue of `depth` tags maps, rounded up to `page_size`.
pub const fn queue_descriptor_bytes(depth: u16, page_size: u64) -> u64 {
    round_up(depth as u64 * UBLK_IO_DESCRIPTOR_LEN as u64, page_size)
}

/// Where queue `q_id`'s descriptor area starts on the character device: each queue's slot is as
/// large as the deepest queue's area.
pub const fn queue_descriptor_offset(q_id: u16, page_size: u64) -> u64 {
    UBLKSRV_CMD_BUF_OFFSET + q_id as u64 * queue_descriptor_bytes(UBLK_MAX_QUEUE_DEPTH, page_size)
}

/// Where the data of tag `tag` of queue `q_id` is read and written under user copy.
pub const fn user_copy_offset(q_id: u16, tag: u16) -> u64 {
    UBLKSRV_IO_BUF_OFFSET
        + (((q_id as u64) & UBLK_QID_BITS_MASK) << UBLK_QID_OFF)
        + (((tag as u64) & UBLK_TAG_BITS_MASK) << UBLK_TAG_OFF)
}

/// The control device.
pub const UBLK_CONTROL_PATH: &str = "/dev/ublk-control";

/// The character device of device `dev_id`.
pub fn char_device_path(dev_id: u32) -> String {
    format!("/dev/ublkc{dev_id}")
}

/// The block device of device `dev_id`.
pub fn block_device_path(dev_id: u32) -> String {
    format!("/dev/ublkb{dev_id}")
}

const fn round_up(value: u64, to: u64) -> u64 {
    value.div_ceil(to) * to
}

// ---------------------------------------------------------------- byte helpers

fn put_u8(b: &mut [u8], at: usize, v: u8) {
    if let Some(slot) = b.get_mut(at) {
        *slot = v;
    }
}

fn put_u16(b: &mut [u8], at: usize, v: u16) {
    if let Some(slot) = b.get_mut(at..at + 2) {
        slot.copy_from_slice(&v.to_ne_bytes());
    }
}

fn put_u32(b: &mut [u8], at: usize, v: u32) {
    if let Some(slot) = b.get_mut(at..at + 4) {
        slot.copy_from_slice(&v.to_ne_bytes());
    }
}

fn put_u64(b: &mut [u8], at: usize, v: u64) {
    if let Some(slot) = b.get_mut(at..at + 8) {
        slot.copy_from_slice(&v.to_ne_bytes());
    }
}

fn get_u8(b: &[u8], at: usize) -> u8 {
    b.get(at).copied().unwrap_or(0)
}

fn get_u16(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2)
        .and_then(|s| s.try_into().ok())
        .map_or(0, u16::from_ne_bytes)
}

fn get_u32(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4)
        .and_then(|s| s.try_into().ok())
        .map_or(0, u32::from_ne_bytes)
}

fn get_u64(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 8)
        .and_then(|s| s.try_into().ok())
        .map_or(0, u64::from_ne_bytes)
}

#[cfg(test)]
#[path = "abi.test.rs"]
mod tests;
