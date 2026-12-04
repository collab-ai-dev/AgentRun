//! NUMA policies: one node, node 0. `set_mempolicy` keeps the thread's policy (inherited by its
//! new tasks), `mbind` records a policy on each mapping of a range, `get_mempolicy` reads either.
//! Nothing ever moves.

use std::sync::atomic::Ordering;

use super::record::{PAGE, aligned};
use crate::context::ThreadContext;
use crate::platform::{Errno, SysResult};
use crate::sys::{CallTable, nr};

pub const MPOL_DEFAULT: u32 = 0;
pub const MPOL_PREFERRED: u32 = 1;
pub const MPOL_BIND: u32 = 2;
pub const MPOL_INTERLEAVE: u32 = 3;
pub const MPOL_LOCAL: u32 = 4;
pub const MPOL_PREFERRED_MANY: u32 = 5;
pub const MPOL_WEIGHTED_INTERLEAVE: u32 = 6;
pub const MPOL_MAX: u32 = 7;
pub const MPOL_F_STATIC_NODES: u32 = 1 << 15;
pub const MPOL_F_RELATIVE_NODES: u32 = 1 << 14;
pub const MPOL_F_NUMA_BALANCING: u32 = 1 << 13;
pub const MPOL_MODE_FLAGS: u32 =
    MPOL_F_STATIC_NODES | MPOL_F_RELATIVE_NODES | MPOL_F_NUMA_BALANCING;

/// `get_mempolicy` flags.
pub const MPOL_F_NODE: u64 = 1;
pub const MPOL_F_ADDR: u64 = 2;
pub const MPOL_F_MEMS_ALLOWED: u64 = 4;

/// `mbind` flags.
pub const MPOL_MF_STRICT: u32 = 1;
pub const MPOL_MF_MOVE: u32 = 2;
pub const MPOL_MF_MOVE_ALL: u32 = 4;

/// The largest node mask: one page of bits.
pub const MAX_NODE_BITS: u64 = 4096 * 8;

pub(super) fn register(table: &mut CallTable) {
    table.handle(nr::MBIND, mbind);
    table.handle(nr::SET_MEMPOLICY, set_mempolicy);
    table.handle(nr::GET_MEMPOLICY, get_mempolicy);
}

/// The mode and its flags apart: a mode past the last, both node flags, or the balancing flag
/// with a mode other than bind or preferred-many `EINVAL`.
fn split_mode(mode: u64) -> SysResult<(u32, u32)> {
    let mode = mode as u32 as i32 as u32;
    let flags = mode & MPOL_MODE_FLAGS;
    let mode = mode & !MPOL_MODE_FLAGS;
    if mode >= MPOL_MAX {
        return Err(Errno::EINVAL);
    }
    if flags & MPOL_F_STATIC_NODES != 0 && flags & MPOL_F_RELATIVE_NODES != 0 {
        return Err(Errno::EINVAL);
    }
    if flags & MPOL_F_NUMA_BALANCING != 0 && mode != MPOL_BIND && mode != MPOL_PREFERRED_MANY {
        return Err(Errno::EINVAL);
    }
    Ok((mode, flags))
}

/// Reads a node mask of `maxnode - 1` bits, a word at a time: past one page of bits `EINVAL`; a
/// fault `EFAULT`; a node other than 0 `EINVAL`. Answers whether node 0 is in it.
fn read_nodes(ctx: &ThreadContext, addr: u64, maxnode: u64) -> SysResult<bool> {
    let bits = maxnode.wrapping_sub(1);
    if bits == 0 || addr == 0 {
        return Ok(false);
    }
    if bits > MAX_NODE_BITS {
        return Err(Errno::EINVAL);
    }
    let words = bits.div_ceil(64) as usize;
    let mut b = vec![0u8; words * 8];
    ctx.space.read(addr, &mut b).map_err(|_| Errno::EFAULT)?;
    let mut node0 = false;
    for (i, w) in b.chunks_exact(8).enumerate() {
        let mut word = [0u8; 8];
        word.copy_from_slice(w);
        let mut v = u64::from_le_bytes(word);
        let used = bits - (i as u64) * 64;
        if used < 64 {
            v &= (1u64 << used) - 1;
        }
        if i == 0 {
            node0 = v & 1 != 0;
            v &= !1;
        }
        if v != 0 {
            return Err(Errno::EINVAL);
        }
    }
    Ok(node0)
}

/// The policy word a mode and its node mask make: the default asks no node, a preferred policy
/// with none is local (with a node flag `EINVAL`), local asks none, every other mode one.
fn policy_word(mode: u32, flags: u32, node0: bool) -> SysResult<u32> {
    match mode {
        MPOL_DEFAULT => {
            if node0 {
                return Err(Errno::EINVAL);
            }
            Ok(0)
        }
        MPOL_PREFERRED if !node0 => {
            if flags & (MPOL_F_STATIC_NODES | MPOL_F_RELATIVE_NODES) != 0 {
                return Err(Errno::EINVAL);
            }
            Ok(MPOL_LOCAL)
        }
        MPOL_LOCAL => {
            if node0 || flags & (MPOL_F_STATIC_NODES | MPOL_F_RELATIVE_NODES) != 0 {
                return Err(Errno::EINVAL);
            }
            Ok(MPOL_LOCAL | flags)
        }
        _ if !node0 => Err(Errno::EINVAL),
        _ => Ok(mode | flags),
    }
}

/// `set_mempolicy(mode, nodes, maxnode)`: the thread's policy.
pub fn set_mempolicy(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (mode, flags) = split_mode(ctx.arg(0))?;
    let node0 = read_nodes(ctx, ctx.arg(1), ctx.arg(2))?;
    let word = policy_word(mode, flags, node0)?;
    ctx.thread.mm.policy.store(word, Ordering::Relaxed);
    Ok(0)
}

/// `mbind(start, len, mode, nodes, maxnode, flags)`: recorded on each mapping of the range;
/// flags past the three `EINVAL`; `MPOL_MF_MOVE_ALL` `EPERM` (no tenant holds `CAP_SYS_NICE`); an
/// unaligned start `EINVAL`; an end that wraps `EINVAL`; a length of 0 answers 0; a hole `EFAULT`
/// unless the policy is the default; the splits past the count of mappings `ENOMEM`.
pub fn mbind(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (start, len) = (ctx.arg(0), ctx.arg(1));
    let (mode, mflags) = split_mode(ctx.arg(2))?;
    let node0 = read_nodes(ctx, ctx.arg(3), ctx.arg(4))?;
    let flags = ctx.arg_u32(5);
    if flags & !(MPOL_MF_STRICT | MPOL_MF_MOVE | MPOL_MF_MOVE_ALL) != 0 {
        return Err(Errno::EINVAL);
    }
    if flags & MPOL_MF_MOVE_ALL != 0 {
        return Err(Errno::EPERM);
    }
    if !aligned(start) {
        return Err(Errno::EINVAL);
    }
    let len = len.wrapping_add(PAGE - 1) & !(PAGE - 1);
    let end = start.wrapping_add(len);
    if end < start {
        return Err(Errno::EINVAL);
    }
    if end == start {
        return Ok(0);
    }
    let word = policy_word(mode, mflags, node0)?;
    let map_limit = ctx.kernel.mm.map_limit();
    let map = ctx.process.mm.map.get();
    let mut m = map.lock();
    if word != 0 && m.first_hole(start, end).is_some() {
        return Err(Errno::EFAULT);
    }
    if m.over_count(0, Some((start, end)), map_limit) {
        return Err(Errno::ENOMEM);
    }
    m.update(start, end, |r| r.policy = word);
    Ok(0)
}

/// `get_mempolicy(mode, nodes, maxnode, addr, flags)`.
pub fn get_mempolicy(ctx: &mut ThreadContext) -> SysResult<u64> {
    let (mode_addr, nodes_addr, maxnode, addr, flags) =
        (ctx.arg(0), ctx.arg(1), ctx.arg(2), ctx.arg(3), ctx.arg(4));
    if nodes_addr != 0 && maxnode < 1 {
        return Err(Errno::EINVAL);
    }
    if flags & !(MPOL_F_NODE | MPOL_F_ADDR | MPOL_F_MEMS_ALLOWED) != 0 {
        return Err(Errno::EINVAL);
    }
    let (value, node0) = if flags & MPOL_F_MEMS_ALLOWED != 0 {
        if flags & (MPOL_F_NODE | MPOL_F_ADDR) != 0 {
            return Err(Errno::EINVAL);
        }
        (0, true)
    } else {
        let own = flags & MPOL_F_ADDR == 0;
        let word = if own {
            if addr != 0 {
                return Err(Errno::EINVAL);
            }
            ctx.thread.mm.policy.load(Ordering::Relaxed)
        } else {
            let map = ctx.process.mm.map.get();
            let m = map.lock();
            m.find(addr).ok_or(Errno::EFAULT)?.policy
        };
        let mode = word & !MPOL_MODE_FLAGS;
        let value = if flags & MPOL_F_NODE != 0 {
            let interleaves = mode == MPOL_INTERLEAVE || mode == MPOL_WEIGHTED_INTERLEAVE;
            if own && !interleaves {
                return Err(Errno::EINVAL);
            }
            0
        } else {
            word
        };
        (value, mode != MPOL_DEFAULT && mode != MPOL_LOCAL)
    };
    if mode_addr != 0 {
        ctx.space
            .write(mode_addr, &(value as i32).to_le_bytes())
            .map_err(|_| Errno::EFAULT)?;
    }
    if nodes_addr != 0 {
        // `maxnode - 1` bits rounded up to a word, with wrapping arithmetic.
        let copy = maxnode.wrapping_sub(1).wrapping_add(63) & !63;
        let copy = copy / 8;
        if copy > 8 {
            if copy > 4096 {
                return Err(Errno::EINVAL);
            }
            let zeros = vec![0u8; (copy - 8) as usize];
            ctx.space
                .write(nodes_addr + 8, &zeros)
                .map_err(|_| Errno::EFAULT)?;
        }
        let n = copy.min(8) as usize;
        if n > 0 {
            let word = u64::from(node0).to_le_bytes();
            ctx.space
                .write(nodes_addr, &word[..n])
                .map_err(|_| Errno::EFAULT)?;
        }
    }
    Ok(0)
}

#[cfg(test)]
#[path = "policy.test.rs"]
mod tests;
