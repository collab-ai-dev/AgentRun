use super::*;
use crate::fs::trees::{Node as ViewNode, Tree, Trees};
use crate::io::file::{O_RDONLY, O_RDWR, O_WRONLY};
use crate::pseudo::trees::PseudoTrees;
use crate::sys::nr;
use crate::testhost::io::{call, io_world, open_tree, peek, poke};

const BUF: u64 = 0x60_0000;

fn cat(ctx: &mut ThreadContext, inner: &[u8]) -> String {
    let fd = open_tree(ctx, Tree::Proc, inner, O_RDONLY)
        .unwrap_or_else(|e| panic!("{}: {e}", String::from_utf8_lossy(inner)));
    let n = call(ctx, nr::READ, &[fd as u64, BUF, 65_536]).unwrap();
    String::from_utf8(peek(ctx, BUF, n as usize)).unwrap()
}

fn put(ctx: &mut ThreadContext, inner: &[u8], text: &[u8]) -> SysResult<u64> {
    let fd = open_tree(ctx, Tree::Proc, inner, O_WRONLY)?;
    poke(ctx, BUF, text);
    call(ctx, nr::WRITE, &[fd as u64, BUF, text.len() as u64])
}

fn names(ctx: &mut ThreadContext, inner: &[u8]) -> Vec<String> {
    let dir = open_tree(ctx, Tree::Proc, inner, O_RDONLY).unwrap();
    let n = call(ctx, nr::GETDENTS64, &[dir as u64, BUF, 65_536]).unwrap() as usize;
    let b = peek(ctx, BUF, n);
    let mut out = Vec::new();
    let mut at = 0;
    while at < n {
        let reclen = usize::from(u16::from_ne_bytes([b[at + 16], b[at + 17]]));
        let name = &b[at + 19..at + reclen];
        let end = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        let name = String::from_utf8_lossy(&name[..end]).into_owned();
        if name != "." && name != ".." {
            out.push(name);
        }
        at += reclen;
    }
    out
}

#[test]
fn the_ipc_limits_and_the_computed_values() {
    let (_world, mut ctx) = io_world();
    assert_eq!(cat(&mut ctx, b"/sys/kernel/msgmax"), "8192\n");
    assert_eq!(
        cat(&mut ctx, b"/sys/kernel/sem"),
        "32000\t1024000000\t500\t32000\n"
    );
    assert_eq!(cat(&mut ctx, b"/sys/kernel/shmmni"), "4096\n");
    assert_eq!(cat(&mut ctx, b"/sys/fs/aio-nr"), "0\n");
    let uuid = cat(&mut ctx, b"/sys/kernel/random/uuid");
    assert_eq!(uuid.len(), 37);
    assert_eq!(&uuid[14..15], "4");
    assert!(matches!(&uuid[19..20], "8" | "9" | "a" | "b"));
    assert_ne!(uuid, cat(&mut ctx, b"/sys/kernel/random/uuid"));
    assert_eq!(
        cat(&mut ctx, b"/sys/net/ipv4/ping_group_range"),
        "0\t2147483647\n"
    );
    let file_nr = cat(&mut ctx, b"/sys/fs/file-nr");
    let fields: Vec<&str> = file_nr.trim_end().split('\t').collect();
    assert_eq!(fields.len(), 3);
    assert_eq!(fields[1], "0");
    assert_eq!(fields[2], "9223372036854775807");
    // Read-only: no capability opens them for writing.
    assert_eq!(
        open_tree(
            &mut ctx,
            Tree::Proc,
            b"/sys/net/ipv4/ping_group_range",
            O_WRONLY
        )
        .map(|_| ()),
        Err(Errno::EACCES)
    );
    assert_eq!(
        open_tree(&mut ctx, Tree::Proc, b"/sys/vm/overcommit_memory", O_WRONLY).map(|_| ()),
        Err(Errno::EACCES)
    );
}

#[test]
fn guest_sysctls_pass_through() {
    let (_world, mut ctx) = io_world();
    assert_eq!(cat(&mut ctx, b"/sys/kernel/threads-max"), "1000\n");
    assert_eq!(cat(&mut ctx, b"/sys/net/core/somaxconn"), "4096\n");
    // A guest directory below `net` is an empty directory; a name of another alphabet is none.
    let ViewNode::Plain(conf) = PseudoTrees
        .lookup(&ctx, Tree::Proc, b"/sys/net/ipv4/conf")
        .unwrap()
    else {
        panic!("a directory");
    };
    assert!(conf.is_dir());
    assert!(names(&mut ctx, b"/sys/net/ipv4/conf").is_empty());
    assert_eq!(
        PseudoTrees
            .lookup(&ctx, Tree::Proc, b"/sys/net/ipv4/a b")
            .map(|_| ()),
        Err(Errno::ENOENT)
    );
    assert_eq!(
        names(&mut ctx, b"/sys/net"),
        ["core", "ipv4", "ipv6", "unix"]
    );
    assert!(names(&mut ctx, b"/sys/kernel/random").contains(&"boot_id".to_owned()));
    assert!(names(&mut ctx, b"/sys/fs/inotify").contains(&"max_user_watches".to_owned()));
}

#[test]
fn the_key_limits_and_the_user_namespaces_limit_are_written() {
    let (_world, mut ctx) = io_world();
    assert_eq!(cat(&mut ctx, b"/sys/kernel/keys/maxkeys"), "200\n");
    assert_eq!(put(&mut ctx, b"/sys/kernel/keys/maxkeys", b"300 x"), Ok(5));
    assert_eq!(cat(&mut ctx, b"/sys/kernel/keys/maxkeys"), "300\n");
    // At least 1 for a count, at least 0 for a time.
    assert_eq!(
        put(&mut ctx, b"/sys/kernel/keys/maxkeys", b"0"),
        Err(Errno::EINVAL)
    );
    assert_eq!(put(&mut ctx, b"/sys/kernel/keys/gc_delay", b"0"), Ok(1));
    // The sentry's bound of live user namespaces, until a write.
    assert_eq!(cat(&mut ctx, b"/sys/user/max_user_namespaces"), "1024\n");
    assert_eq!(
        put(&mut ctx, b"/sys/user/max_user_namespaces", b" 7\n"),
        Ok(3)
    );
    assert_eq!(cat(&mut ctx, b"/sys/user/max_user_namespaces"), "7\n");
    assert_eq!(
        put(&mut ctx, b"/sys/user/max_user_namespaces", b"7 8"),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        put(&mut ctx, b"/sys/user/max_user_namespaces", b"-1"),
        Err(Errno::EINVAL)
    );
    // An effective uid other than 0 opens none of them.
    let creds = crate::task::Credentials::for_spawn(1000, 1000, &[], None, false, None).unwrap();
    drop(ctx.thread.creds.commit(Arc::new(creds)));
    assert_eq!(
        open_tree(&mut ctx, Tree::Proc, b"/sys/kernel/keys/maxkeys", O_RDWR).map(|_| ()),
        Err(Errno::EACCES)
    );
    assert_eq!(
        open_tree(
            &mut ctx,
            Tree::Proc,
            b"/sys/user/max_user_namespaces",
            O_WRONLY
        )
        .map(|_| ()),
        Err(Errno::EACCES)
    );
    assert_eq!(
        open_tree(&mut ctx, Tree::Proc, b"/sys/kernel/hostname", O_WRONLY).map(|_| ()),
        Err(Errno::EACCES)
    );
}

#[test]
fn the_host_name_is_the_readers_uts_namespaces() {
    let (_world, mut ctx) = io_world();
    assert_eq!(put(&mut ctx, b"/sys/kernel/hostname", b"box\nrest"), Ok(8));
    assert_eq!(cat(&mut ctx, b"/sys/kernel/hostname"), "box\n");
    let (host, _) = crate::proc::ns::uts_names(&ctx.kernel, &ctx.thread);
    assert_eq!(host, b"box");
    // A name set through the call shows in the file.
    crate::proc::ns::set_uts_name(&ctx.kernel, &ctx.thread, false, b"example".to_vec());
    assert_eq!(cat(&mut ctx, b"/sys/kernel/domainname"), "example\n");
}

#[test]
fn a_uuid_is_of_version_4() {
    assert_eq!(
        uuid_text([0xff; 16]),
        "ffffffff-ffff-4fff-bfff-ffffffffffff\n"
    );
    assert_eq!(uuid_text([0; 16]), "00000000-0000-4000-8000-000000000000\n");
}

#[test]
fn proc_pressure_shows_the_guests_files() {
    let (_world, mut ctx) = io_world();
    assert_eq!(names(&mut ctx, b"/pressure"), ["cpu", "io", "memory"]);
    assert!(cat(&mut ctx, b"/pressure/cpu").starts_with("some avg10="));
    assert_eq!(
        PseudoTrees
            .lookup(&ctx, Tree::Proc, b"/pressure/irq")
            .map(|_| ()),
        Err(Errno::ENOENT)
    );
    let root = names(&mut ctx, b"/");
    let at = root.iter().position(|n| n == "pressure").unwrap();
    assert_eq!(root[at - 1], "softirqs");
    assert_eq!(root[at + 1], "modules");
}
