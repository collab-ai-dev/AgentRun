use std::mem::{offset_of, size_of};

use super::*;

#[test]
fn structures_have_the_kernel_layout() {
    assert_eq!(size_of::<UffdioApi>(), 24);
    assert_eq!(offset_of!(UffdioApi, features), 8);
    assert_eq!(offset_of!(UffdioApi, ioctls), 16);
    assert_eq!(size_of::<UffdioRange>(), 16);
    assert_eq!(size_of::<UffdioRegister>(), 32);
    assert_eq!(offset_of!(UffdioRegister, mode), 16);
    assert_eq!(offset_of!(UffdioRegister, ioctls), 24);
    assert_eq!(size_of::<UffdioCopy>(), 40);
    assert_eq!(offset_of!(UffdioCopy, src), 8);
    assert_eq!(offset_of!(UffdioCopy, len), 16);
    assert_eq!(offset_of!(UffdioCopy, mode), 24);
    assert_eq!(offset_of!(UffdioCopy, copy), 32);
    assert_eq!(size_of::<UffdioZeropage>(), 32);
    assert_eq!(offset_of!(UffdioZeropage, zeropage), 24);
    assert_eq!(size_of::<UffdioWriteprotect>(), 24);
    assert_eq!(size_of::<UffdioContinue>(), 32);
    assert_eq!(size_of::<UffdioPoison>(), 32);
    assert_eq!(size_of::<UffdioMove>(), 40);
    assert_eq!(size_of::<UffdMsg>(), 32);
    assert_eq!(offset_of!(UffdMsg, reserved2), 2);
    assert_eq!(offset_of!(UffdMsg, reserved3), 4);
    assert_eq!(offset_of!(UffdMsg, arg), 8);
}

#[test]
fn ioctls_are_encoded() {
    assert_eq!(USERFAULTFD_IOC_NEW, 0xAA00);
    assert_eq!(UFFDIO_API, 0xC018_AA3F);
    assert_eq!(UFFDIO_REGISTER, 0xC020_AA00);
    assert_eq!(UFFDIO_UNREGISTER, 0x8010_AA01);
    assert_eq!(UFFDIO_WAKE, 0x8010_AA02);
    assert_eq!(UFFDIO_COPY, 0xC028_AA03);
    assert_eq!(UFFDIO_ZEROPAGE, 0xC020_AA04);
    assert_eq!(UFFDIO_MOVE, 0xC028_AA05);
    assert_eq!(UFFDIO_WRITEPROTECT, 0xC018_AA06);
    assert_eq!(UFFDIO_CONTINUE, 0xC020_AA07);
    assert_eq!(UFFDIO_POISON, 0xC020_AA08);
    assert!(offers(1 << _UFFDIO_COPY, _UFFDIO_COPY));
    assert!(!offers(1 << _UFFDIO_COPY, _UFFDIO_ZEROPAGE));
}

#[test]
fn feature_bits_match_the_header() {
    assert_eq!(UFFD_FEATURE_EVENT_REMOVE, 0x8);
    assert_eq!(UFFD_FEATURE_THREAD_ID, 0x100);
    assert_eq!(UFFD_FEATURE_MINOR_SHMEM, 0x400);
    assert_eq!(UFFD_FEATURE_MOVE, 0x1_0000);
}

#[test]
fn messages_decode_each_event() {
    let fault = UffdMsg::with_words(UFFD_EVENT_PAGEFAULT, [1, 0x7f00_0000_1000, 77]);
    assert_eq!(
        UffdMsg::decode(&fault.encode()).map(|m| m.event()),
        Some(UffdEvent::Pagefault {
            flags: UFFD_PAGEFAULT_FLAG_WRITE,
            address: 0x7f00_0000_1000,
            thread: 77,
        })
    );
    let remove = UffdMsg::with_words(UFFD_EVENT_REMOVE, [0x1000, 0x5000, 0]);
    assert_eq!(
        remove.event(),
        UffdEvent::Remove {
            start: 0x1000,
            end: 0x5000
        }
    );
    let unmap = UffdMsg::with_words(UFFD_EVENT_UNMAP, [0x2000, 0x3000, 0]);
    assert_eq!(
        unmap.event(),
        UffdEvent::Unmap {
            start: 0x2000,
            end: 0x3000
        }
    );
    let remap = UffdMsg::with_words(UFFD_EVENT_REMAP, [1, 2, 3]);
    assert_eq!(
        remap.event(),
        UffdEvent::Remap {
            from: 1,
            to: 2,
            len: 3
        }
    );
    let fork = UffdMsg::with_words(UFFD_EVENT_FORK, [9, 0, 0]);
    assert_eq!(fork.event(), UffdEvent::Fork { ufd: 9 });
    assert_eq!(
        UffdMsg::with_words(0x40, [0; 3]).event(),
        UffdEvent::Other { event: 0x40 }
    );
    assert_eq!(UffdMsg::decode(&[0u8; 31]), None);
}
