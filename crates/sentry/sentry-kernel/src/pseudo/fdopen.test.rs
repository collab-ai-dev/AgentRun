use crate::fs::types::{O_RDONLY, O_RDWR};
use crate::sys::nr;
use crate::testhost::fs::Caller;

fn world() -> Caller {
    Caller::new(|fs, dev| {
        fs.dir(dev, b"tmp", 0o777);
        fs.file(dev, b"tmp/f", b"abc", 0o644);
    })
}

#[test]
fn an_fd_link_of_a_regular_file_opens_it_again_with_its_own_offset() {
    let mut c = world();
    let f = c.open(b"/tmp/f", O_RDWR, 0).unwrap();
    // The name goes; the descriptor still opens its file, as a new open file of its own.
    assert_eq!(c.path_call(nr::UNLINK, b"/tmp/f", &[]), Ok(0));
    let again = c
        .open(format!("/proc/self/fd/{f}").as_bytes(), O_RDONLY, 0)
        .unwrap();
    assert_ne!(again, f);
    let a = crate::fs::fd::file(&mut c.ctx, f).unwrap();
    let b = crate::fs::fd::file(&mut c.ctx, again).unwrap();
    assert!(!std::sync::Arc::ptr_eq(&a, &b));
    assert_ne!(a.raw(), b.raw());
    assert_eq!((a.mount, a.id.ino), (b.mount, b.id.ino));
    let (content, _) = c.fs().content(b.raw().unwrap()).unwrap();
    assert_eq!(content, b"abc");
}
