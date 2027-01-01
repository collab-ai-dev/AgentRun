#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;

use super::*;

const MIB: u64 = 1 << 20;

/// A workload's cgroup: what it caches, and the CPU time it used.
#[derive(Default)]
struct Guest {
    now: Mutex<Duration>,
    cpu: Mutex<Duration>,
    /// What the reclaiming thread used of it.
    own: Mutex<Duration>,
    names: Mutex<u64>,
    files: Mutex<u64>,
    /// The bytes the kernel still reclaims; none is all of them.
    gives: Mutex<Option<u64>>,
    /// The CPU time that the workload uses over each part.
    works: Mutex<Duration>,
    refuses: AtomicBool,
    no_file: AtomicBool,
    silent: AtomicBool,
    reads: Mutex<u32>,
    writes: Mutex<Vec<String>>,
}

impl ReclaimSystem for Guest {
    fn sync(&self) -> io::Result<()> {
        Ok(())
    }

    fn read(&self, path: &Path) -> io::Result<String> {
        *self.reads.lock() += 1;
        match path.to_str().unwrap() {
            "/user/cpu.stat" => Ok(format!(
                "usage_usec {}\nuser_usec 1\n",
                self.cpu.lock().as_micros()
            )),
            "/user/memory.stat" if self.silent.load(Ordering::Relaxed) => {
                Ok("anon 4096\nfile 8192\n".to_owned())
            }
            "/user/memory.stat" => {
                let files = *self.files.lock();
                Ok(format!(
                    "anon 4096\nfile {}\nactive_file {}\ninactive_file {}\nslab_reclaimable {}\nslab 7\n",
                    files + 900 * MIB,
                    files / 4,
                    files - files / 4,
                    self.names.lock()
                ))
            }
            "/user/memory.reclaim" if self.no_file.load(Ordering::Relaxed) => {
                Err(io::ErrorKind::NotFound.into())
            }
            // It only takes writes.
            "/user/memory.reclaim" => Err(io::ErrorKind::InvalidInput.into()),
            _ => Err(io::ErrorKind::NotFound.into()),
        }
    }

    fn write(&self, path: &Path, text: &str) -> io::Result<()> {
        let name = path.file_name().unwrap().to_str().unwrap();
        self.writes.lock().push(format!("{name}={text}"));
        // Each write takes the reclaiming thread a while.
        let took = Duration::from_millis(5);
        *self.now.lock() += took;
        *self.own.lock() += took;
        *self.cpu.lock() += took + *self.works.lock();
        if name == "drop_caches" {
            *self.names.lock() /= 10;
            return Ok(());
        }
        if self.refuses.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut gives = self.gives.lock();
        let part = gives.map_or(PART, |left| left.min(PART));
        *self.files.lock() -= part;
        if let Some(left) = gives.as_mut() {
            *left -= part;
        }
        if part < PART {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        Ok(())
    }

    fn mount_table(&self) -> io::Result<String> {
        Ok(String::new())
    }

    fn size(&self, _point: &str) -> io::Result<u64> {
        Ok(0)
    }

    fn trim(&self, _point: &str, _start: u64, _length: u64, _minimum: u64) -> io::Result<u64> {
        Ok(0)
    }
}

impl IdleClock for Guest {
    fn now(&self) -> Duration {
        *self.now.lock()
    }

    fn own_cpu(&self) -> Duration {
        *self.own.lock()
    }
}

impl Guest {
    fn pass(&self, secs: u64) {
        *self.now.lock() += Duration::from_secs(secs);
    }

    fn work(&self, millis: u64) {
        *self.cpu.lock() += Duration::from_millis(millis);
    }

    fn hold(&self, names: u64, files: u64) {
        *self.names.lock() = names * MIB;
        *self.files.lock() = files * MIB;
    }

    fn taken(&self) -> Vec<String> {
        std::mem::take(&mut self.writes.lock())
    }
}

fn caches() -> (Arc<Guest>, IdleCaches) {
    let guest = Arc::new(Guest::default());
    let paths = IdlePaths {
        drop_caches: "/proc/sys/vm/drop_caches".into(),
        ..IdlePaths::of(Path::new("/user"))
    };
    let caches = IdleCaches::new(
        Arc::clone(&guest) as Arc<dyn ReclaimSystem>,
        Arc::clone(&guest) as Arc<dyn IdleClock>,
        paths,
    );
    (guest, caches)
}

const ASKED: IdleReclaim = IdleReclaim {
    after_secs: 30,
    min_growth_mib: 32,
    max_cpu_millicores: 50,
};

/// A guest that was told `ASKED` while it held `names` and `files`, and was looked at once.
fn told(names: u64, files: u64) -> (Arc<Guest>, IdleCaches) {
    let (guest, caches) = caches();
    guest.hold(names, files);
    caches.tell(ASKED).unwrap();
    assert_eq!(caches.look_now().unwrap(), Looked::First);
    (guest, caches)
}

#[test]
fn a_guest_never_told_reads_nothing() {
    let (guest, caches) = caches();
    guest.hold(500, 500);
    guest.pass(3_600);
    assert_eq!(caches.look_now().unwrap(), Looked::Off);
    assert_eq!(caches.look(), None);
    assert_eq!(*guest.reads.lock(), 0);
}

#[test]
fn what_grew_goes_once_the_workload_rested_and_what_was_there_stays() {
    let (guest, caches) = told(10, 100);
    guest.hold(200, 260);
    guest.work(5_000);
    guest.pass(10);
    assert_eq!(caches.look_now().unwrap(), Looked::Worked);
    for _ in 0..2 {
        guest.pass(10);
        assert_eq!(caches.look_now().unwrap(), Looked::Rests);
    }
    guest.pass(10);
    let looked = caches.look_now().unwrap();
    let Looked::Reclaimed { before, after } = looked else {
        panic!("{looked:?}");
    };
    assert_eq!((before.names, before.files), (200 * MIB, 260 * MIB));
    // The names all at once, the files in whole parts down to what was there.
    assert_eq!((after.names, after.files), (20 * MIB, 100 * MIB));
    let mut writes = vec!["drop_caches=2".to_owned()];
    writes.extend(vec!["memory.reclaim=16777216 swappiness=0".to_owned(); 10]);
    assert_eq!(guest.taken(), writes);
    // The rest starts anew, and so does the growth.
    guest.pass(10);
    assert_eq!(caches.look_now().unwrap(), Looked::Rests);
    guest.pass(20);
    assert_eq!(caches.look_now().unwrap(), Looked::Small);
    assert!(guest.taken().is_empty());
}

#[test]
fn growth_counts_from_the_least_of_each() {
    let (guest, caches) = told(100, 100);
    // The workload deleted files: fewer names and pages are the new floor, each by itself.
    guest.hold(40, 100);
    guest.pass(10);
    assert_eq!(caches.look_now().unwrap(), Looked::Rests);
    guest.hold(100, 70);
    guest.pass(10);
    assert_eq!(caches.look_now().unwrap(), Looked::Rests);
    // 60 MiB of names above their floor, and no page above its own.
    guest.pass(10);
    assert!(matches!(
        caches.look_now().unwrap(),
        Looked::Reclaimed { .. }
    ));
    assert_eq!(guest.taken(), ["drop_caches=2"]);
}

#[test]
fn light_work_is_rest_and_more_is_not() {
    let (guest, caches) = told(0, 0);
    guest.hold(100, 0);
    // 50 millicores are half a second in ten.
    guest.work(500);
    guest.pass(10);
    assert_eq!(caches.look_now().unwrap(), Looked::Rests);
    guest.work(501);
    guest.pass(10);
    assert_eq!(caches.look_now().unwrap(), Looked::Worked);
}

#[test]
fn a_kernel_that_gives_no_more_and_a_workload_that_goes_on_end_it() {
    let (guest, caches) = told(0, 0);
    guest.hold(0, 200);
    *guest.gives.lock() = Some(40 * MIB);
    guest.pass(30);
    let looked = caches.look_now().unwrap();
    let Looked::Reclaimed { after, .. } = looked else {
        panic!("{looked:?}");
    };
    assert_eq!(after.files, 160 * MIB, "no error, and no further ask");
    assert_eq!(guest.taken().len(), 1 + 3);

    let (guest, caches) = told(0, 0);
    guest.hold(0, 200);
    *guest.works.lock() = Duration::from_millis(8);
    guest.pass(30);
    assert!(matches!(
        caches.look_now().unwrap(),
        Looked::Reclaimed { .. }
    ));
    assert_eq!(guest.taken().len(), 1 + 1, "it ends for the workload");
}

#[test]
fn a_refused_reclaim_is_not_tried_again_at_every_look() {
    let (guest, caches) = told(0, 0);
    guest.hold(0, 200);
    guest.refuses.store(true, Ordering::Relaxed);
    guest.pass(30);
    assert_eq!(caches.look(), Some(LOOK));
    assert_eq!(guest.taken().len(), 2);
    guest.pass(60);
    assert_eq!(caches.look_now().unwrap(), Looked::Small);
    assert!(guest.taken().is_empty());
}

#[test]
fn a_restored_guest_starts_over_and_zero_ends_it() {
    let (guest, caches) = told(0, 0);
    guest.hold(100, 100);
    guest.pass(60);
    // Told again before the look: what it holds now is its floor, and its rest begins.
    caches.tell(ASKED).unwrap();
    assert_eq!(caches.look_now().unwrap(), Looked::First);
    guest.pass(30);
    assert_eq!(caches.look_now().unwrap(), Looked::Small);
    caches.tell(IdleReclaim::OFF).unwrap();
    guest.hold(900, 900);
    guest.pass(600);
    assert_eq!(caches.look_now().unwrap(), Looked::Off);
    assert!(guest.taken().is_empty());
}

#[test]
fn a_short_rest_is_looked_for_more_often() {
    let (_guest, caches) = caches();
    caches
        .tell(IdleReclaim {
            after_secs: 2,
            ..ASKED
        })
        .unwrap();
    assert_eq!(caches.look(), Some(Duration::from_secs(2)));
    caches.tell(ASKED).unwrap();
    assert_eq!(caches.look(), Some(LOOK));
}

#[test]
fn a_kernel_that_reclaims_from_no_cgroup_refuses_the_request() {
    let (guest, caches) = told(0, 0);
    guest.no_file.store(true, Ordering::Relaxed);
    caches
        .tell(IdleReclaim {
            after_secs: 5,
            ..ASKED
        })
        .unwrap_err();
    // What it was told before stands, and never is no request.
    assert_eq!(caches.state.lock().when, ASKED);
    caches.tell(IdleReclaim::OFF).unwrap();
}

#[test]
fn a_statistic_that_is_missing_changes_nothing() {
    let (guest, caches) = told(0, 0);
    guest.hold(100, 100);
    guest.silent.store(true, Ordering::Relaxed);
    guest.pass(30);
    caches.look_now().unwrap_err();
    assert!(guest.taken().is_empty());
    guest.silent.store(false, Ordering::Relaxed);
    assert!(matches!(
        caches.look_now().unwrap(),
        Looked::Reclaimed { .. }
    ));
}

/// Needs Linux with cgroup v2 and root: a workload in a cgroup of its own makes names, pages of a
/// file and memory of its own, and rests.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs root; makes a cgroup and drops the host's unused names"]
fn a_workload_that_rested_gives_its_caches_back() {
    let group = std::path::PathBuf::from(format!(
        "/sys/fs/cgroup/agentrun-idle-{}",
        std::process::id()
    ));
    std::fs::create_dir(&group).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let caches = IdleCaches::new(
        Arc::new(crate::reclaim::KernelReclaim),
        Arc::new(KernelClock),
        IdlePaths::of(&group),
    );
    caches
        .tell(IdleReclaim {
            after_secs: 2,
            ..ASKED
        })
        .unwrap();
    assert_eq!(caches.look_now().unwrap(), Looked::First);
    let script = "echo $$ > $1/cgroup.procs; cd $2; \
                  for i in $(seq 60000); do : > f$i; done; \
                  head -c 268435456 /dev/zero > big; sync; cat big > /dev/null; \
                  exec sleep 600";
    let mut workload = std::process::Command::new("bash")
        .args(["-c", script, "bash"])
        .arg(&group)
        .arg(dir.path())
        .spawn()
        .unwrap();
    let give_up = std::time::Instant::now() + Duration::from_secs(120);
    let looked = loop {
        std::thread::sleep(Duration::from_secs(2));
        let looked = caches.look_now().unwrap();
        if matches!(looked, Looked::Reclaimed { .. }) || std::time::Instant::now() > give_up {
            break looked;
        }
    };
    workload.kill().unwrap();
    workload.wait().unwrap();
    let _ = std::fs::remove_dir(&group);
    let Looked::Reclaimed { before, after } = looked else {
        panic!("{looked:?}");
    };
    eprintln!("{before:?} {after:?}");
    let sum = |cached: Cached| cached.names + cached.files;
    assert!(sum(after) * 10 < sum(before) * 3, "{before:?} {after:?}");
}
