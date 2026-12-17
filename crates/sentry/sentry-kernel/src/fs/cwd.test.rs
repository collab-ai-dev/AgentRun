use super::*;
use crate::fs::types::{O_DIRECTORY, O_RDONLY};
use crate::sys::nr;
use crate::testhost::fs::{Caller, FsLog};

fn world() -> Caller {
    Caller::new(|fs, dev| {
        fs.dir(dev, b"usr", 0o755);
        fs.dir(dev, b"usr/lib", 0o755);
        fs.file(dev, b"usr/lib/libc.so", b"ELF", 0o755);
        fs.link(dev, b"lib", b"usr/lib");
        fs.dir(dev, b"jail", 0o755);
        fs.dir(dev, b"jail/etc", 0o755);
        fs.file(dev, b"jail/etc/hosts", b"", 0o644);
        fs.dir(dev, b"secret", 0o700);
        fs.file(dev, b"f", b"", 0o644);
    })
}

#[test]
fn chdir_stores_a_path_with_no_link() {
    let mut c = world();
    assert_eq!(c.path_call(nr::CHDIR, b"/lib", &[]), Ok(0));
    assert_eq!(c.getcwd(), Ok(b"/usr/lib".to_vec()));
    assert!(c.stat(b"libc.so").is_ok());
    assert_eq!(c.path_call(nr::CHDIR, b"..", &[]), Ok(0));
    assert_eq!(c.getcwd(), Ok(b"/usr".to_vec()));
    assert_eq!(c.path_call(nr::CHDIR, b"/f", &[]), Err(Errno::ENOTDIR));
    assert_eq!(c.path_call(nr::CHDIR, b"/nothing", &[]), Err(Errno::ENOENT));
    assert_eq!(c.path_call(nr::CHDIR, b"", &[]), Err(Errno::ENOENT));
    c.become_user(1000, 1000);
    assert_eq!(c.path_call(nr::CHDIR, b"/secret", &[]), Err(Errno::EACCES));
}

#[test]
fn fchdir_takes_the_files_path() {
    let mut c = world();
    let d = c
        .open(b"/jail/etc", O_RDONLY | O_DIRECTORY, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.call(nr::FCHDIR, &[d as u64]), Ok(0));
    assert_eq!(c.getcwd(), Ok(b"/jail/etc".to_vec()));
    assert!(c.stat(b"hosts").is_ok());
    let f = c.open(b"/f", O_RDONLY, 0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.call(nr::FCHDIR, &[f as u64]), Err(Errno::ENOTDIR));
    assert_eq!(c.call(nr::FCHDIR, &[99]), Err(Errno::EBADF));
}

#[test]
fn getcwd_rules() {
    let mut c = world();
    let buf = c.alloc(16);
    assert_eq!(c.call(nr::GETCWD, &[buf, 1]), Err(Errno::ERANGE));
    assert_eq!(c.call(nr::GETCWD, &[buf, 2]), Ok(2));
    assert_eq!(c.read(buf, 2), b"/\0");
    // A removed directory answers ENOENT.
    assert_eq!(c.path_call(nr::MKDIR, b"/gone", &[0o755]), Ok(0));
    assert_eq!(c.path_call(nr::CHDIR, b"/gone", &[]), Ok(0));
    assert_eq!(c.getcwd(), Ok(b"/gone".to_vec()));
    assert_eq!(c.path_call(nr::RMDIR, b"/gone", &[]), Ok(0));
    assert_eq!(c.getcwd(), Err(Errno::ENOENT));
    assert_eq!(c.getcwd(), Err(Errno::ENOENT));
}

#[test]
fn umask_swaps_the_mask() {
    let mut c = world();
    assert_eq!(c.call(nr::UMASK, &[0o7077]), Ok(0o022));
    assert_eq!(c.call(nr::UMASK, &[0o022]), Ok(0o077));
}

#[test]
fn chroot_sets_the_walks_floor() {
    let mut c = world();
    assert_eq!(c.path_call(nr::CHROOT, b"/f", &[]), Err(Errno::ENOTDIR));
    assert_eq!(c.path_call(nr::CHROOT, b"/jail", &[]), Ok(0));
    assert!(c.stat(b"/etc/hosts").is_ok());
    assert_eq!(c.stat(b"/usr").map(|_| ()), Err(Errno::ENOENT));
    assert!(c.stat(b"/../../etc/hosts").is_ok());
    // The working directory stayed outside the root.
    assert_eq!(c.getcwd(), Ok(b"(unreachable)/".to_vec()));
    assert_eq!(c.path_call(nr::CHDIR, b"/etc", &[]), Ok(0));
    assert_eq!(c.getcwd(), Ok(b"/etc".to_vec()));
    c.become_user(1000, 1000);
    assert_eq!(c.path_call(nr::CHROOT, b"/", &[]), Err(Errno::EPERM));
}

#[test]
fn a_shared_context_shows_a_change_at_the_next_call() {
    let mut c = world();
    let part = c.ctx.thread.fs.for_clone(true, true);
    let copy = c.ctx.thread.fs.for_clone(true, false);
    assert_eq!(c.path_call(nr::CHDIR, b"/usr", &[]), Ok(0));
    assert_eq!(part.context.get().cwd(), b"/usr");
    assert_eq!(copy.context.get().cwd(), b"/");
    assert_eq!(c.call(nr::UMASK, &[0o077]), Ok(0o022));
    assert_eq!(part.context.get().umask(), 0o077);
    assert_eq!(copy.context.get().umask(), 0o022);
    assert!(std::sync::Arc::ptr_eq(&part.files.get(), &copy.files.get()));
    let alone = c.ctx.thread.fs.for_clone(false, true);
    assert!(!std::sync::Arc::ptr_eq(
        &alone.files.get(),
        &part.files.get()
    ));
    assert_eq!(shown_cwd(b"/a/b", Some(b"/a")), b"/b");
    assert_eq!(shown_cwd(b"/a", Some(b"/a")), b"/");
    assert_eq!(shown_cwd(b"/x", Some(b"/a")), b"(unreachable)/x");
}

#[test]
fn a_working_directory_deeper_than_a_path_is_reached_one_name_at_a_time() {
    let mut c = world();
    let name = vec![b'n'; 50];
    let mut expected: Vec<u8> = Vec::new();
    for step in 0..100 {
        c.fs().clear_log();
        assert_eq!(c.path_call(nr::MKDIR, &name, &[0o755]), Ok(0), "{step}");
        assert_eq!(c.path_call(nr::CHDIR, &name, &[]), Ok(0), "{step}");
        expected.push(b'/');
        expected.extend_from_slice(&name);
        // The host is asked for one name below the working directory, never the whole path.
        let longest = c
            .fs()
            .log()
            .iter()
            .filter_map(|e| match e {
                FsLog::Open(_, p, ..)
                | FsLog::Stat(_, p, ..)
                | FsLog::Readlink(_, p)
                | FsLog::Access(_, p, _) => Some(p.len()),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        assert!(longest <= name.len() + 2, "{step}: {longest}");
        if expected.len() <= 4096 {
            assert_eq!(c.getcwd(), Ok(expected.clone()), "{step}");
        }
    }
    assert_eq!(c.getcwd(), Err(Errno::ENAMETOOLONG));
    assert_eq!(c.path_call(nr::MKDIR, b"below", &[0o755]), Ok(0));
    assert!(c.stat(b"below").is_ok_and(|s| s.is_dir()));
    assert_eq!(c.path_call(nr::CHDIR, b"below", &[]), Ok(0));
    assert_eq!(c.path_call(nr::CHDIR, b"..", &[]), Ok(0));
    assert!(c.stat(b"below").is_ok());
}

#[test]
fn a_path_from_the_root_follows_a_root_another_user_of_the_context_set() {
    let mut c = world();
    let part = c.ctx.thread.fs.for_clone(true, true);
    assert_eq!(c.stat(b"/etc/hosts").map(|_| ()), Err(Errno::ENOENT));
    // Another thread of the shared context changes the root: the next absolute path sees it.
    part.context
        .get()
        .update(|s| s.root = Some(std::sync::Arc::from(&b"/jail"[..])));
    assert!(c.stat(b"/etc/hosts").is_ok());
    assert_eq!(c.stat(b"/usr").map(|_| ()), Err(Errno::ENOENT));
}
