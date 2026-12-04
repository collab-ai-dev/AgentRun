use std::mem::{align_of, offset_of, size_of};

use super::*;

#[test]
fn structures_have_the_kernel_layout() {
    assert_eq!(size_of::<UblkControlCommand>(), 32);
    assert_eq!(offset_of!(UblkControlCommand, dev_id), 0);
    assert_eq!(offset_of!(UblkControlCommand, queue_id), 4);
    assert_eq!(offset_of!(UblkControlCommand, len), 6);
    assert_eq!(offset_of!(UblkControlCommand, addr), 8);
    assert_eq!(offset_of!(UblkControlCommand, data), 16);
    assert_eq!(offset_of!(UblkControlCommand, dev_path_len), 24);
    assert_eq!(offset_of!(UblkControlCommand, pad), 26);
    assert_eq!(offset_of!(UblkControlCommand, reserved), 28);

    assert_eq!(size_of::<UblkDeviceInfo>(), 64);
    assert_eq!(offset_of!(UblkDeviceInfo, nr_hw_queues), 0);
    assert_eq!(offset_of!(UblkDeviceInfo, queue_depth), 2);
    assert_eq!(offset_of!(UblkDeviceInfo, state), 4);
    assert_eq!(offset_of!(UblkDeviceInfo, io_desc_size), 6);
    assert_eq!(offset_of!(UblkDeviceInfo, max_io_buf_bytes), 8);
    assert_eq!(offset_of!(UblkDeviceInfo, dev_id), 12);
    assert_eq!(offset_of!(UblkDeviceInfo, ublksrv_pid), 16);
    assert_eq!(offset_of!(UblkDeviceInfo, flags), 24);
    assert_eq!(offset_of!(UblkDeviceInfo, ublksrv_flags), 32);
    assert_eq!(offset_of!(UblkDeviceInfo, owner_uid), 40);
    assert_eq!(offset_of!(UblkDeviceInfo, owner_gid), 44);
    assert_eq!(offset_of!(UblkDeviceInfo, reserved1), 48);
    assert_eq!(offset_of!(UblkDeviceInfo, reserved2), 56);

    assert_eq!(size_of::<UblkIoDescriptor>(), 24);
    assert_eq!(offset_of!(UblkIoDescriptor, op_flags), 0);
    assert_eq!(offset_of!(UblkIoDescriptor, nr_sectors), 4);
    assert_eq!(offset_of!(UblkIoDescriptor, start_sector), 8);
    assert_eq!(offset_of!(UblkIoDescriptor, addr), 16);

    assert_eq!(size_of::<UblkIoCommand>(), 16);
    assert_eq!(offset_of!(UblkIoCommand, q_id), 0);
    assert_eq!(offset_of!(UblkIoCommand, tag), 2);
    assert_eq!(offset_of!(UblkIoCommand, result), 4);
    assert_eq!(offset_of!(UblkIoCommand, addr), 8);

    assert_eq!(size_of::<UblkElemHeader>(), 8);
    assert_eq!(offset_of!(UblkElemHeader, buf_index), 2);
    assert_eq!(offset_of!(UblkElemHeader, result), 4);
    assert_eq!(size_of::<UblkBatchIo>(), 16);
    assert_eq!(offset_of!(UblkBatchIo, flags), 2);
    assert_eq!(offset_of!(UblkBatchIo, nr_elem), 4);
    assert_eq!(offset_of!(UblkBatchIo, elem_bytes), 6);
    assert_eq!(offset_of!(UblkBatchIo, reserved2), 8);
}

#[test]
fn parameters_have_the_kernel_layout() {
    assert_eq!(size_of::<UblkParamBasic>(), 32);
    assert_eq!(offset_of!(UblkParamBasic, attrs), 0);
    assert_eq!(offset_of!(UblkParamBasic, logical_bs_shift), 4);
    assert_eq!(offset_of!(UblkParamBasic, physical_bs_shift), 5);
    assert_eq!(offset_of!(UblkParamBasic, io_opt_shift), 6);
    assert_eq!(offset_of!(UblkParamBasic, io_min_shift), 7);
    assert_eq!(offset_of!(UblkParamBasic, max_sectors), 8);
    assert_eq!(offset_of!(UblkParamBasic, chunk_sectors), 12);
    assert_eq!(offset_of!(UblkParamBasic, dev_sectors), 16);
    assert_eq!(offset_of!(UblkParamBasic, virt_boundary_mask), 24);
    assert_eq!(size_of::<UblkParamDiscard>(), 20);
    assert_eq!(offset_of!(UblkParamDiscard, max_discard_segments), 16);
    assert_eq!(size_of::<UblkParamDevt>(), 16);
    assert_eq!(size_of::<UblkParamZoned>(), 32);
    assert_eq!(size_of::<UblkParamDmaAlign>(), 8);
    assert_eq!(size_of::<UblkParamSegment>(), 16);
    assert_eq!(offset_of!(UblkParamSegment, max_segment_size), 8);
    assert_eq!(offset_of!(UblkParamSegment, max_segments), 12);
    assert_eq!(size_of::<UblkParamIntegrity>(), 16);
    assert_eq!(offset_of!(UblkParamIntegrity, tag_size), 10);

    assert_eq!(offset_of!(UblkParams, len), 0);
    assert_eq!(offset_of!(UblkParams, types), 4);
    assert_eq!(offset_of!(UblkParams, basic), 8);
    assert_eq!(offset_of!(UblkParams, discard), 40);
    assert_eq!(offset_of!(UblkParams, devt), 60);
    assert_eq!(offset_of!(UblkParams, zoned), 76);
    assert_eq!(offset_of!(UblkParams, dma), 108);
    assert_eq!(offset_of!(UblkParams, seg), 120);
    assert_eq!(offset_of!(UblkParams, integrity), 136);
    assert_eq!(size_of::<UblkParams>(), 152);
    assert_eq!(align_of::<UblkParams>(), 8);
}

#[test]
fn commands_are_ioctl_encoded() {
    assert_eq!(UBLK_U_CMD_GET_FEATURES, 0x8020_7513);
    assert_eq!(UBLK_U_CMD_GET_DEV_INFO, 0x8020_7502);
    assert_eq!(UBLK_U_CMD_ADD_DEV, 0xC020_7504);
    assert_eq!(UBLK_U_CMD_DEL_DEV, 0xC020_7505);
    assert_eq!(UBLK_U_CMD_START_DEV, 0xC020_7506);
    assert_eq!(UBLK_U_CMD_STOP_DEV, 0xC020_7507);
    assert_eq!(UBLK_U_CMD_SET_PARAMS, 0xC020_7508);
    assert_eq!(UBLK_U_CMD_GET_PARAMS, 0x8020_7509);
    assert_eq!(UBLK_U_CMD_START_USER_RECOVERY, 0xC020_7510);
    assert_eq!(UBLK_U_CMD_END_USER_RECOVERY, 0xC020_7511);
    assert_eq!(UBLK_U_CMD_UPDATE_SIZE, 0xC020_7515);
    assert_eq!(UBLK_U_IO_FETCH_REQ, 0xC010_7520);
    assert_eq!(UBLK_U_IO_COMMIT_AND_FETCH_REQ, 0xC010_7521);
    assert_eq!(UBLK_U_IO_NEED_GET_DATA, 0xC010_7522);
    assert_eq!(UBLK_U_IO_PREP_IO_CMDS, 0xC010_7525);
    assert_eq!(UBLK_U_IO_FETCH_IO_CMDS, 0xC010_7527);
    assert_eq!(io(0x12, 98), 0x1262);
    assert_eq!(iow(0xAA, 0x0A, 16), 0x4010_AA0A);
}

#[test]
fn feature_bits_match_the_header() {
    assert_eq!(UBLK_F_USER_RECOVERY, 0x08);
    assert_eq!(UBLK_F_USER_RECOVERY_REISSUE, 0x10);
    assert_eq!(UBLK_F_USER_COPY, 0x80);
    assert_eq!(UBLK_F_UPDATE_SIZE, 0x400);
    assert_eq!(UBLK_F_BATCH_IO, 0x8000);
    assert_eq!(UBLK_F_NO_AUTO_PART_SCAN, 0x4_0000);
    assert_eq!(UBLK_IO_RES_ABORT, -19);
    assert_eq!(UBLK_MAX_NR_QUEUES, 4096);
    assert_eq!(UBLKSRV_IO_BUF_TOTAL_SIZE, 1 << 53);
}

#[test]
fn control_command_encodes_at_its_offsets() {
    let cmd = UblkControlCommand {
        dev_id: 7,
        queue_id: u16::MAX,
        len: 64,
        addr: 0x1122_3344_5566_7788,
        data: 9,
        ..UblkControlCommand::default()
    };
    let b = cmd.encode();
    assert_eq!(&b[0..4], &7u32.to_ne_bytes());
    assert_eq!(&b[4..6], &u16::MAX.to_ne_bytes());
    assert_eq!(&b[6..8], &64u16.to_ne_bytes());
    assert_eq!(&b[8..16], &0x1122_3344_5566_7788u64.to_ne_bytes());
    assert_eq!(&b[16..24], &9u64.to_ne_bytes());
    let sqe = cmd.sqe_bytes();
    assert_eq!(&sqe[..32], &b[..]);
    assert!(sqe[32..].iter().all(|&x| x == 0));
    assert_eq!(UblkControlCommand::for_device(3).queue_id, u16::MAX);
}

#[test]
fn device_info_round_trips() {
    let info = UblkDeviceInfo {
        nr_hw_queues: 4,
        queue_depth: 64,
        state: UBLK_S_DEV_QUIESCED,
        max_io_buf_bytes: 256 << 10,
        dev_id: 12,
        ublksrv_pid: -1,
        flags: UBLK_F_USER_COPY | UBLK_F_USER_RECOVERY,
        ublksrv_flags: 0xdead_beef_0000_0001,
        owner_uid: 5,
        ..UblkDeviceInfo::default()
    };
    let bytes = info.encode();
    assert_eq!(UblkDeviceInfo::decode(&bytes), Some(info));
    assert_eq!(UblkDeviceInfo::decode(&bytes[..63]), None);
}

#[test]
fn descriptor_splits_op_and_flags() {
    let desc = UblkIoDescriptor {
        op_flags: u32::from(UBLK_IO_OP_WRITE) | UBLK_IO_F_FUA,
        nr_sectors: 8,
        start_sector: 1024,
        addr: 0,
    };
    assert_eq!(desc.op(), UBLK_IO_OP_WRITE);
    assert_eq!(desc.flags(), UBLK_IO_F_FUA >> 8);
    assert!(desc.has_flag(UBLK_IO_F_FUA));
    assert!(!desc.has_flag(UBLK_IO_F_NOUNMAP));
    assert_eq!(UblkIoDescriptor::decode(&desc.encode()), Some(desc));
}

#[test]
fn io_command_encodes_a_negative_result() {
    let cmd = UblkIoCommand {
        q_id: 3,
        tag: 63,
        result: -5,
        addr: 0,
    };
    let b = cmd.encode();
    assert_eq!(&b[0..2], &3u16.to_ne_bytes());
    assert_eq!(&b[2..4], &63u16.to_ne_bytes());
    assert_eq!(&b[4..8], &(-5i32).to_ne_bytes());
}

#[test]
fn parameters_round_trip_what_every_kernel_knows() {
    let params = UblkParams {
        len: UBLK_PARAMS_LEN as u32,
        types: UBLK_PARAM_TYPE_BASIC | UBLK_PARAM_TYPE_DISCARD,
        basic: UblkParamBasic {
            attrs: UBLK_ATTR_READ_ONLY,
            logical_bs_shift: 12,
            physical_bs_shift: 12,
            io_opt_shift: 12,
            io_min_shift: 12,
            max_sectors: 512,
            chunk_sectors: 0,
            dev_sectors: 1 << 21,
            virt_boundary_mask: 0,
        },
        discard: UblkParamDiscard {
            discard_alignment: 0,
            discard_granularity: 4096,
            max_discard_sectors: 512,
            max_write_zeroes_sectors: 512,
            max_discard_segments: 1,
            reserved0: 0,
        },
        devt: UblkParamDevt {
            char_major: 240,
            char_minor: 1,
            disk_major: 259,
            disk_minor: 2,
        },
        ..UblkParams::default()
    };
    let bytes = params.encode();
    assert_eq!(&bytes[0..4], &152u32.to_ne_bytes());
    assert_eq!(&bytes[16..20], &512u32.to_ne_bytes());
    assert_eq!(&bytes[24..32], &(1u64 << 21).to_ne_bytes());
    assert_eq!(UblkParams::decode(&bytes), Some(params));
    // A kernel of fewer parameters writes back only its prefix.
    assert_eq!(UblkParams::decode(&bytes[..76]), Some(params));
    assert_eq!(UblkParams::decode(&bytes[..75]), None);
}

#[test]
fn offsets_on_the_character_device() {
    assert_eq!(queue_descriptor_bytes(64, 4096), 4096);
    assert_eq!(queue_descriptor_bytes(256, 4096), 8192);
    assert_eq!(queue_descriptor_bytes(UBLK_MAX_QUEUE_DEPTH, 4096), 98_304);
    assert_eq!(queue_descriptor_offset(0, 4096), 0);
    assert_eq!(queue_descriptor_offset(2, 4096), 2 * 98_304);
    assert_eq!(queue_descriptor_offset(1, 65_536), 131_072);
    assert_eq!(user_copy_offset(0, 0), UBLKSRV_IO_BUF_OFFSET);
    assert_eq!(
        user_copy_offset(1, 2),
        UBLKSRV_IO_BUF_OFFSET + (1 << 41) + (2 << 25)
    );
    assert_eq!(char_device_path(4), "/dev/ublkc4");
    assert_eq!(block_device_path(4), "/dev/ublkb4");
}
