use super::*;

fn id(ino: u64) -> FileId {
    FileId {
        kind: super::super::types::S_IFIFO,
        dev: 3,
        ino,
    }
}

#[test]
fn a_wait_sees_the_write_opens_of_its_own_fifo_since_it_began() {
    let f = Fifos::default();
    // A write open before the wait does not count, nor one of another FIFO.
    f.opened_for_write(&id(9));
    let wait = f.wait(&id(9));
    assert!(!f.written(&wait));
    f.opened_for_write(&id(10));
    assert!(!f.written(&wait));
    f.opened_for_write(&id(9));
    assert!(f.written(&wait));
    // A wait begun after that write open waits for the next one.
    let later = f.wait(&id(9));
    assert!(!f.written(&later));
    f.opened_for_write(&id(9));
    assert!(f.written(&later));
    assert!(f.written(&wait));
}

#[test]
fn a_fifo_nobody_waits_on_has_no_entry() {
    let f = Fifos::default();
    for _ in 0..10_000 {
        f.opened_for_write(&id(9));
    }
    assert!(f.waited.lock().is_empty());
    let a = f.wait(&id(9));
    let b = f.wait(&id(9));
    let c = f.wait(&id(10));
    assert_eq!(f.waited.lock().len(), 2);
    drop(a);
    assert_eq!(f.waited.lock().len(), 2);
    drop(b);
    drop(c);
    assert!(f.waited.lock().is_empty());
}
