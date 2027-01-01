use std::sync::atomic::{AtomicBool, Ordering};

use super::*;

/// Records each call in order, and answers as it is told.
#[derive(Default)]
struct Script {
    calls: Mutex<Vec<String>>,
    never_stops: AtomicBool,
    fails: Mutex<Option<&'static str>>,
    slow_mount: Mutex<Option<Duration>>,
}

impl Script {
    fn note(&self, call: &str) -> io::Result<()> {
        self.calls.lock().push(call.to_owned());
        match *self.fails.lock() {
            Some(name) if name == call => Err(io::ErrorKind::PermissionDenied.into()),
            _ => Ok(()),
        }
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut self.calls.lock())
    }
}

impl HoldSystem for Script {
    fn leave(&self) -> io::Result<()> {
        self.note("leave")
    }

    fn enter(&self) -> io::Result<()> {
        self.note("enter")
    }

    fn set_frozen(&self, frozen: bool) -> io::Result<()> {
        self.note(if frozen { "freeze" } else { "thaw" })
    }

    fn is_frozen(&self) -> io::Result<bool> {
        Ok(!self.never_stops.load(Ordering::SeqCst))
    }

    fn write_back(&self, path: &str) -> io::Result<()> {
        if let Some(slow) = *self.slow_mount.lock() {
            std::thread::sleep(slow);
        }
        self.note(path)
    }
}

fn hold() -> (Arc<Script>, Births, Arc<WorkloadHold>) {
    let script = Arc::new(Script::default());
    let births = Births::start().unwrap();
    let hold = WorkloadHold::new(Arc::clone(&script) as Arc<dyn HoldSystem>, births.clone());
    (script, births, Arc::new(hold))
}

fn request(paths: &[&str], budget_ms: u32) -> HoldWorkloadRequest {
    HoldWorkloadRequest {
        generation: 1,
        sync_paths: paths.iter().map(|path| (*path).to_owned()).collect(),
        budget_ms,
    }
}

/// Whether a birth asked for now happens within a moment.
fn is_born(births: &Births) -> bool {
    let (send, born) = std::sync::mpsc::channel();
    let asked = births.run(move || send.send(()));
    drop(asked);
    born.recv_timeout(Duration::from_millis(100)).is_ok()
}

#[test]
fn the_workload_stops_before_its_mounts_are_written_back_and_starts_after_the_thaw() {
    let (script, births, hold) = hold();
    let answer = hold.hold(&request(&["/data"], 5_000)).unwrap();
    assert_eq!(answer.synced, ["/data"]);
    assert_eq!(script.take(), ["leave", "freeze", "/data"]);
    assert!(hold.is_held() && hold.check_holds().held);
    assert!(!is_born(&births), "no process starts outside the cgroup");
    // An answer that was lost is asked for again.
    hold.hold(&request(&["/data"], 5_000)).unwrap();
    assert!(script.take().contains(&"/data".to_owned()));
    assert!(hold.is_held());

    assert!(hold.release().unwrap().released);
    assert_eq!(script.take(), ["thaw", "enter"]);
    assert!(is_born(&births));
    assert!(!hold.release().unwrap().released);
    assert!(script.take().is_empty(), "there was nothing to end");
}

/// The mounts end the hold of a restore; a restore that brings none does not stop the workload
/// for good, and its clock ends no later hold.
#[test]
fn a_hold_ends_by_itself_where_nothing_ends_it_before() {
    let (script, births, hold) = hold();
    let bound = Duration::from_millis(200);
    hold.release_within(bound).unwrap();
    hold.hold(&request(&["/data"], 5_000)).unwrap();
    std::thread::sleep(2 * bound);
    assert!(hold.is_held(), "nothing stood when it was asked");

    hold.release_within(bound).unwrap();
    assert!(hold.is_held(), "the mounts are to come");
    hold.release().unwrap();
    hold.hold(&request(&["/data"], 5_000)).unwrap();
    std::thread::sleep(2 * bound);
    assert!(hold.is_held(), "it was another hold's");

    script.take();
    hold.release_within(bound).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while hold.is_held() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(script.take(), ["thaw", "enter"]);
    assert!(is_born(&births));
}

#[test]
fn a_hold_that_fails_leaves_the_workload_running() {
    for (reason, retryable, set) in [
        ("cgroup", false, "leave"),
        ("cgroup", false, "freeze"),
        ("sync_failed", false, "/data"),
    ] {
        let (script, births, hold) = hold();
        *script.fails.lock() = Some(set);
        let error = hold.hold(&request(&["/data"], 5_000)).unwrap_err();
        assert!(error.message.starts_with(reason), "{set}: {error:?}");
        assert_eq!(error.retryable, retryable, "{set}");
        let calls = script.take();
        assert_eq!(calls[calls.len() - 2..], ["thaw", "enter"], "{set}");
        assert!(!hold.is_held() && is_born(&births), "{set}");
    }
}

#[test]
fn a_hold_answers_at_its_deadline() {
    let (script, births, hold) = hold();
    script.never_stops.store(true, Ordering::SeqCst);
    let error = hold.hold(&request(&["/data"], 30)).unwrap_err();
    assert!(error.message.starts_with("not_frozen") && error.retryable);
    script.never_stops.store(false, Ordering::SeqCst);

    // A server that is gone answers nothing for as long as the mount waits.
    *script.slow_mount.lock() = Some(Duration::from_secs(3));
    let asked = Instant::now();
    let error = hold.hold(&request(&["/data", "/more"], 30)).unwrap_err();
    assert!(error.message.starts_with("sync_overran") && error.retryable);
    assert!(asked.elapsed() < Duration::from_secs(2));
    assert!(!hold.is_held() && is_born(&births));

    // A start that takes long is waited for, and let be past the budget.
    let (send, ends) = std::sync::mpsc::channel::<()>();
    let (say, begun) = std::sync::mpsc::channel();
    let slow = births.run(move || {
        say.send(()).unwrap();
        ends.recv()
    });
    drop(slow);
    begun.recv().unwrap();
    script.take();
    let error = hold.hold(&request(&["/data"], 30)).unwrap_err();
    assert!(error.message.starts_with("births_busy") && error.retryable);
    let calls = script.take();
    assert!(!calls.contains(&"leave".to_owned()), "nothing was changed");
    assert!(is_born(&births), "the others start again");
    send.send(()).unwrap();
}

/// A thaw that fails leaves the agent outside the cgroup: a child born there would run outside
/// the workload's memory limit.
#[test]
fn an_end_that_fails_is_owed() {
    let (script, births, hold) = hold();
    hold.hold(&request(&["/data"], 5_000)).unwrap();
    for step in ["thaw", "enter"] {
        *script.fails.lock() = Some(step);
        assert!(hold.release().is_err(), "{step}");
        assert!(hold.is_held() && !is_born(&births), "{step}");
    }
    *script.fails.lock() = None;
    script.take();
    assert!(hold.release().unwrap().released);
    assert_eq!(script.take(), ["thaw", "enter"]);
    assert!(is_born(&births));
}

#[test]
fn the_kernel_s_files_are_written_as_it_reads_them() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("user")).unwrap();
    let system = KernelHold {
        root: root.path().to_owned(),
        places: crate::within::Places::root(),
    };
    let read = |name: &str| std::fs::read_to_string(root.path().join(name)).unwrap();
    system.leave().unwrap();
    assert_eq!(read("cgroup.procs"), "0");
    system.set_frozen(true).unwrap();
    assert_eq!(read("user/cgroup.freeze"), "1");
    for (events, frozen) in [
        ("populated 1\nfrozen 0\n", false),
        ("populated 1\nfrozen 1\n", true),
    ] {
        std::fs::write(root.path().join("user/cgroup.events"), events).unwrap();
        assert_eq!(system.is_frozen().unwrap(), frozen);
    }
    system.set_frozen(false).unwrap();
    assert_eq!(read("user/cgroup.freeze"), "0");
    system.enter().unwrap();
    assert_eq!(read("user/cgroup.procs"), "0");
    system.write_back(root.path().to_str().unwrap()).unwrap();
    assert!(system.write_back("/no/such/mount").is_err());
}
