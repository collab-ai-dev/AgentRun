use std::sync::atomic::Ordering;

use super::*;
use crate::ipc::ns::{IPC_CREAT, IPC_PRIVATE, get_u32, get_u64};
use crate::ipc::tests::{call, context_of, space};
use crate::platform::SpaceCore;
use crate::testhost::World;

const BUF: u64 = 0x40000;

fn args(ctx: &mut ThreadContext, a: &[u64]) {
    let mut v = [0u64; 6];
    v[..a.len()].copy_from_slice(a);
    ctx.regs.set_args(v);
}

#[test]
fn shmget_makes_a_named_memfd_and_checks_sizes() {
    let world = World::new();
    let mut ctx = world.context();
    assert_eq!(
        call(&mut ctx, shmget, &[1, 0, (IPC_CREAT | 0o600) as u64]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(
            &mut ctx,
            shmget,
            &[1, SHMMAX + 1, (IPC_CREAT | 0o600) as u64]
        ),
        Err(Errno::EINVAL)
    );
    let id = call(
        &mut ctx,
        shmget,
        &[0x1234, 5000, (IPC_CREAT | 0o600) as u64],
    )
    .unwrap();
    let memfds = world.host.net.memfds.lock().unwrap().clone();
    assert_eq!(memfds.len(), 1);
    assert_eq!(memfds[0].1, b"SYSV00001234".to_vec());
    assert_eq!(memfds[0].2, 5000);
    // An existing segment smaller than the size: EINVAL.
    assert_eq!(
        call(&mut ctx, shmget, &[0x1234, 5001, 0]),
        Err(Errno::EINVAL)
    );
    assert_eq!(call(&mut ctx, shmget, &[0x1234, 10, 0]), Ok(id));
    let ns = crate::ipc::namespace(&ctx);
    assert_eq!(ns.shm_pages.load(Ordering::SeqCst), 2);
}

#[test]
fn huge_pages_are_refused_and_counted() {
    let world = World::new();
    let mut ctx = world.context();
    let flags = (IPC_CREAT | SHM_HUGETLB | 0o600) as u64;
    assert_eq!(
        call(&mut ctx, shmget, &[0, 4096, flags]),
        Err(Errno::ENOMEM)
    );
    let mut other = context_of(&world, 1000, 1000);
    assert_eq!(
        call(&mut other, shmget, &[0, 4096, flags]),
        Err(Errno::EPERM)
    );
    assert_eq!(world.kernel.stats.refusals.kind(RefusalKind::HugeShm), 2);
    assert_eq!(
        crate::ipc::namespace(&ctx).shm_pages.load(Ordering::SeqCst),
        0
    );
}

#[test]
fn shmat_checks_in_order() {
    let world = World::new();
    let mut ctx = world.context();
    let id = call(&mut ctx, shmget, &[IPC_PRIVATE as u64, 8192, 0o600]).unwrap();
    args(&mut ctx, &[u64::MAX, 0, 0]);
    assert_eq!(shmat_checks(&mut ctx).err(), Some(Errno::EINVAL));
    args(&mut ctx, &[id, 0x1001, 0]);
    assert_eq!(shmat_checks(&mut ctx).err(), Some(Errno::EINVAL));
    args(&mut ctx, &[id, 0, SHM_REMAP as u64]);
    assert_eq!(shmat_checks(&mut ctx).err(), Some(Errno::EINVAL));
    args(&mut ctx, &[id, 0x10, (SHM_RND | SHM_REMAP) as u64]);
    assert_eq!(shmat_checks(&mut ctx).err(), Some(Errno::EINVAL));
    // SHM_RND of a small address rounds to 0 and stays a fixed request.
    args(&mut ctx, &[id, 0x10, SHM_RND as u64]);
    let req = shmat_checks(&mut ctx).unwrap();
    assert_eq!(req.addr, Some(0));
    assert_eq!(req.len, 8192);
    assert_eq!(req.name, b"/SYSV00000000 (deleted)".to_vec());
    drop(req);
    args(&mut ctx, &[id + 1, 0, 0]);
    assert_eq!(shmat_checks(&mut ctx).err(), Some(Errno::EINVAL));
    // A reader of a segment of 0o440 attaches read-only only.
    let ro = call(&mut ctx, shmget, &[IPC_PRIVATE as u64, 4096, 0o444]).unwrap();
    let mut other = context_of(&world, 1000, 1000);
    args(&mut other, &[ro, 0, 0]);
    assert_eq!(shmat_checks(&mut other).err(), Some(Errno::EACCES));
    args(&mut other, &[ro, 0, SHM_RDONLY as u64]);
    let req = shmat_checks(&mut other).unwrap();
    assert!(!req.write && !req.exec);
    args(&mut other, &[ro, 0, (SHM_RDONLY | SHM_EXEC) as u64]);
    assert_eq!(shmat_checks(&mut other).err(), Some(Errno::EACCES));
}

#[test]
fn attachments_are_counted_by_mappings_and_the_last_removes_a_marked_segment() {
    let world = World::new();
    let mut ctx = world.context();
    let id = call(&mut ctx, shmget, &[0x55, 5000, (IPC_CREAT | 0o600) as u64]).unwrap();
    let at = call(&mut ctx, shmat, &[id, 0, 0]).unwrap();
    assert_ne!(at, 0);
    // The address map holds a shared mapping of two pages of the segment's memfd.
    let map = ctx.process.mm.map.get();
    let record = map.lock().find(at).cloned().unwrap();
    assert_eq!(record.len(), 8192);
    assert!(record.shared);
    match &record.backing {
        crate::mm::Backing::File(f) => {
            assert_eq!(f.sysv, Some(id as i32));
            assert_eq!(&*f.path, b"/SYSV00000055 (deleted)");
        }
        other => panic!("backing {other:?}"),
    }
    // A copy of the record (a fork, a split) is one more attachment.
    call(&mut ctx, shmctl, &[id, IPC_STAT as u64, BUF]).unwrap();
    let mut ds = [0u8; DS_SIZE];
    space(&world, &ctx).read(BUF, &mut ds).unwrap();
    assert_eq!(get_u64(&ds, 88), 2);
    assert_eq!(get_u64(&ds, 48), 5000);
    assert_eq!(get_u32(&ds, 80) as i32, ctx.process.id());
    assert_eq!(get_u32(&ds, 84) as i32, ctx.process.id());
    // IPC_RMID while attached: SHM_DEST, and the key becomes private.
    call(&mut ctx, shmctl, &[id, IPC_RMID as u64]).unwrap();
    assert_eq!(call(&mut ctx, shmget, &[0x55, 4096, 0]), Err(Errno::ENOENT));
    call(&mut ctx, shmctl, &[id, IPC_STAT as u64, BUF]).unwrap();
    space(&world, &ctx).read(BUF, &mut ds).unwrap();
    assert_eq!(get_u32(&ds, 0), 0);
    assert_ne!(u16::from_le_bytes([ds[20], ds[21]]) & SHM_DEST, 0);
    drop(record);
    // A detach at an address with no segment, then the detach of the attachment.
    assert_eq!(call(&mut ctx, shmdt, &[at + 4096]), Err(Errno::EINVAL));
    call(&mut ctx, shmdt, &[at]).unwrap();
    assert!(map.lock().find(at).is_none());
    assert_eq!(
        call(&mut ctx, shmctl, &[id, IPC_STAT as u64, BUF]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        crate::ipc::namespace(&ctx).shm_pages.load(Ordering::SeqCst),
        0
    );
}

#[test]
fn a_given_address_stays_fixed_and_meets_no_mapping_without_shm_remap() {
    let world = World::new();
    let mut ctx = world.context();
    let id = call(&mut ctx, shmget, &[IPC_PRIVATE as u64, 4096, 0o600]).unwrap();
    let at = call(&mut ctx, shmat, &[id, 0, 0]).unwrap();
    assert_eq!(call(&mut ctx, shmat, &[id, at, 0]), Err(Errno::EINVAL));
    assert_eq!(call(&mut ctx, shmat, &[id, at, SHM_REMAP as u64]), Ok(at));
    assert_eq!(
        call(&mut ctx, shmat, &[id, !4095u64, 0]),
        Err(Errno::EINVAL)
    );
    let ro = call(&mut ctx, shmat, &[id, 0, SHM_RDONLY as u64]).unwrap();
    let map = ctx.process.mm.map.get();
    assert_eq!(map.lock().find(ro).map(|m| m.prot), Some(1));
}

#[test]
fn a_segment_with_no_attachment_goes_at_once() {
    let world = World::new();
    let mut ctx = world.context();
    let id = call(&mut ctx, shmget, &[IPC_PRIVATE as u64, 4096, 0o600]).unwrap();
    let mut other = context_of(&world, 1000, 1000);
    assert_eq!(
        call(&mut other, shmctl, &[id, IPC_RMID as u64]),
        Err(Errno::EPERM)
    );
    call(&mut ctx, shmctl, &[id, IPC_RMID as u64]).unwrap();
    assert_eq!(
        call(&mut ctx, shmctl, &[id, IPC_RMID as u64]),
        Err(Errno::EINVAL)
    );
    assert!(
        world
            .host
            .log()
            .contains(&crate::testhost::HostLog::Close(3000))
    );
}

#[test]
fn shmctl_info_lock_and_unknown_commands() {
    let world = World::new();
    let mut ctx = world.context();
    assert_eq!(call(&mut ctx, shmctl, &[0, IPC_INFO as u64, BUF]), Ok(0));
    let mut info = [0u8; IPC_INFO_SIZE];
    space(&world, &ctx).read(BUF, &mut info).unwrap();
    assert_eq!(get_u64(&info, 0), SHMMAX);
    assert_eq!(get_u64(&info, 16), 4096);
    assert_eq!(get_u64(&info, 24), 4096);
    let mut other = context_of(&world, 1000, 1000);
    let id = call(&mut other, shmget, &[IPC_PRIVATE as u64, 4096, 0o600]).unwrap();
    call(&mut other, shmctl, &[id, SHM_LOCK as u64]).unwrap();
    other
        .process
        .state
        .lock()
        .rlimits
        .set(crate::task::rlimit::RLIMIT_MEMLOCK, 0, 0)
        .unwrap();
    assert_eq!(
        call(&mut other, shmctl, &[id, SHM_LOCK as u64]),
        Err(Errno::EPERM)
    );
    call(&mut other, shmctl, &[id, SHM_UNLOCK as u64]).unwrap();
    let mut third = context_of(&world, 2000, 2000);
    assert_eq!(
        call(&mut third, shmctl, &[id, SHM_UNLOCK as u64]),
        Err(Errno::EPERM)
    );
    call(&mut ctx, shmctl, &[id, SHM_LOCK as u64]).unwrap();
    assert_eq!(call(&mut ctx, shmctl, &[id, 99]), Err(Errno::EINVAL));
    assert_eq!(call(&mut ctx, shmctl, &[id, u64::MAX]), Err(Errno::EINVAL));
    assert_eq!(call(&mut ctx, shmctl, &[0, SHM_INFO as u64, BUF]), Ok(0));
    assert_eq!(call(&mut ctx, shmctl, &[0, SHM_STAT as u64, BUF]), Ok(id));
}

#[test]
fn shmdt_refuses_an_unaligned_address() {
    let world = World::new();
    let mut ctx = world.context();
    assert_eq!(call(&mut ctx, shmdt, &[0x1001]), Err(Errno::EINVAL));
}
