//! The devpts instances: the first (`/dev/pts`), and one for each mount of `devpts`, each with its
//! own options and numbering. A mount holds its instance alive; the registry keeps each by its
//! number in the sentry only while something holds it.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Weak};

use super::pty::{Devpts, Hangups, Options};
use crate::context::ThreadContext;
use crate::fs::trees::Tree;
use crate::fs::view::Source;
use crate::lock::Lock;
use crate::map::{FastMap, fast_map};
use crate::platform::{Errno, SysResult};

/// The instances a mount made, by number (the first is number 0 and lives in `kernel.pseudo`).
#[derive(Debug)]
pub struct Instances {
    made: Lock<FastMap<u32, Weak<Devpts>>>,
    next: AtomicU32,
}

impl Default for Instances {
    fn default() -> Instances {
        Instances {
            made: Lock::with_class(fast_map(), "pseudo::devpts instances"),
            next: AtomicU32::new(1),
        }
    }
}

impl Instances {
    /// A new instance of `options`: its number and the instance, which the mount holds. The
    /// numbers of instances nothing holds any longer are forgotten first.
    pub fn make(&self, options: Options, hangups: &Arc<Hangups>) -> (u32, Arc<Devpts>) {
        let mut made = self.made.lock();
        made.retain(|_, d| d.strong_count() > 0);
        let mut n = self.next.fetch_add(1, Ordering::Relaxed);
        while n == 0 || made.contains_key(&n) {
            n = self.next.fetch_add(1, Ordering::Relaxed);
        }
        // The number first, so the instance records its own.
        let devpts = Devpts::new(n, options, Arc::clone(hangups));
        made.insert(n, Arc::downgrade(&devpts));
        (n, devpts)
    }

    fn get(&self, n: u32) -> Option<Arc<Devpts>> {
        self.made.lock().get(&n).and_then(Weak::upgrade)
    }
}

/// The instance of number `n`: 0 the first; another while a mount holds it, else `ENOENT`.
pub fn instance(ctx: &ThreadContext, n: u32) -> SysResult<Arc<Devpts>> {
    if n == 0 {
        return Ok(Arc::clone(&ctx.kernel.pseudo.devpts));
    }
    ctx.kernel.pseudo.instances.get(n).ok_or(Errno::ENOENT)
}

/// A `devpts` mount's options: `uid` and `gid` name IDs of the caller's user namespace (`EINVAL`
/// where it maps none); a bad key or value `EINVAL`.
pub fn mount_options(ctx: &ThreadContext, data: &[u8]) -> SysResult<Options> {
    let mut options = Options::parse(&generic_dropped(data))?;
    if let Some(uid) = options.uid {
        options.uid = Some(crate::proc::userns::uid_in(ctx, uid)?);
    }
    if let Some(gid) = options.gid {
        options.gid = Some(crate::proc::userns::gid_in(ctx, gid)?);
    }
    Ok(options)
}

/// The generic options of every filesystem's data, which a devpts instance keeps no part of.
fn generic_dropped(data: &[u8]) -> Vec<u8> {
    let generic = |o: &[u8]| {
        crate::fs::mount::GENERIC_TAKEN
            .iter()
            .any(|g| g.as_bytes() == o)
    };
    let kept: Vec<&[u8]> = data
        .split(|&b| b == b',')
        .filter(|o| !o.is_empty() && !generic(o))
        .collect();
    kept.join(&b","[..])
}

/// The instance a mount of `devpts` with `data` makes: its tree and the instance to hold.
pub fn new_mount(ctx: &ThreadContext, data: &[u8]) -> SysResult<(Tree, Arc<Devpts>)> {
    let options = mount_options(ctx, data)?;
    let pseudo = &ctx.kernel.pseudo;
    let (n, devpts) = pseudo.instances.make(options, &pseudo.hangups);
    Ok((Tree::Devpts(n), devpts))
}

/// The instance `/dev/ptmx` of the `/dev` mounted at `dev` opens: the instance mounted at the
/// `pts` beside it in the caller's view (the last such mount), else the first.
pub fn beside(ctx: &ThreadContext, dev: &[u8]) -> u32 {
    let mut pts = dev.to_vec();
    if pts.last() != Some(&b'/') {
        pts.push(b'/');
    }
    pts.extend_from_slice(b"pts");
    let view = ctx.thread.fs.context.get().state().view.clone();
    view.mounts()
        .iter()
        .rev()
        .find_map(|m| match &m.source {
            Source::Tree {
                tree: Tree::Devpts(n),
                inner,
            } if *m.path == *pts && **inner == *b"/" => Some(*n),
            _ => None,
        })
        .unwrap_or(0)
}

/// The path of the `/dev` tree's root that the caller's view mounts last, for [`beside`].
pub fn dev_mount_path(ctx: &ThreadContext) -> Option<Arc<[u8]>> {
    let view = ctx.thread.fs.context.get().state().view.clone();
    view.mounts().iter().rev().find_map(|m| match &m.source {
        Source::Tree {
            tree: Tree::Dev,
            inner,
        } if **inner == *b"/" => Some(Arc::clone(&m.path)),
        _ => None,
    })
}

#[cfg(test)]
#[path = "devpts.test.rs"]
mod tests;
