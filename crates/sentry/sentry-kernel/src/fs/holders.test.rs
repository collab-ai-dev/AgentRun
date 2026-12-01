use super::*;
use crate::fs::types::O_RDONLY;
use crate::sys::nr;
use crate::testhost::fs::Caller;

fn world() -> Caller {
    Caller::new(|fs, dev| {
        fs.dir(dev, b"data", 0o755);
        fs.dir(dev, b"data/sub", 0o755);
        fs.file(dev, b"data/sub/f", b"x", 0o644);
        fs.dir(dev, b"datum", 0o755);
        fs.file(dev, b"datum/g", b"y", 0o644);
        fs.dir(dev, b"etc", 0o755);
    })
}

fn ids(c: &Caller, path: &[u8], limit: usize) -> Vec<i32> {
    holders(&c.world.kernel, path, limit)
        .iter()
        .map(|p| p.id())
        .collect()
}

#[test]
fn an_open_file_holds_its_path_and_every_path_above_it() {
    let mut c = world();
    let me = c.ctx.process.id();
    assert_eq!(ids(&c, b"/data", 8), Vec::<i32>::new());
    let fd = c.open(b"/data/sub/f", O_RDONLY, 0);
    assert!(fd.is_ok());
    assert_eq!(ids(&c, b"/data", 8), [me]);
    assert_eq!(ids(&c, b"/data/sub/f", 8), [me]);
    assert_eq!(ids(&c, b"/data/../data/sub/", 8), [me]);
    // A name that only starts the same holds nothing.
    assert_eq!(ids(&c, b"/dat", 8), Vec::<i32>::new());
    assert_eq!(ids(&c, b"/datum", 8), Vec::<i32>::new());
    assert_eq!(ids(&c, b"/data", 0), Vec::<i32>::new());
    // The close lets go.
    assert_eq!(c.call(nr::CLOSE, &[fd.unwrap_or(0) as u64]), Ok(0));
    assert_eq!(ids(&c, b"/data", 8), Vec::<i32>::new());
}

#[test]
fn the_working_directory_root_and_executable_hold_their_paths() {
    let mut c = world();
    let me = c.ctx.process.id();
    assert_eq!(c.path_call(nr::CHDIR, b"/datum", &[]), Ok(0));
    assert_eq!(ids(&c, b"/datum", 8), [me]);
    assert_eq!(c.path_call(nr::CHDIR, b"/", &[]), Ok(0));
    assert_eq!(ids(&c, b"/datum", 8), Vec::<i32>::new());
    assert_eq!(c.path_call(nr::CHROOT, b"/data/sub", &[]), Ok(0));
    assert_eq!(ids(&c, b"/data", 8), [me]);
    c.ctx.process.state.lock().exec.exe = b"/etc/prog".to_vec();
    assert_eq!(ids(&c, b"/etc", 8), [me]);
}
