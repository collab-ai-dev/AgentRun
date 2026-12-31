#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io;
use std::path::Path;

use super::*;

const MIB: u64 = 1 << 20;
const PAGE: u64 = 4096;

/// A guest of two CPUs whose lists give back an eighth with each refresh.
struct Fake {
    /// Bytes on the lists of each CPU.
    lists: Mutex<[u64; 2]>,
    /// Ticks of user, nice, system, idle, I/O wait, interrupt, soft interrupt and stolen time.
    ticks: Mutex<[u64; 8]>,
    fraction: Mutex<String>,
    /// Every write: the file's name and the text.
    writes: Mutex<Vec<(String, String)>>,
    /// Whether a refresh is refused, and whether it takes nothing.
    refuses: bool,
    stuck: bool,
}

impl Default for Fake {
    fn default() -> Self {
        Fake {
            lists: Mutex::new([60 * MIB, 40 * MIB]),
            ticks: Mutex::default(),
            fraction: Mutex::new("0\n".to_owned()),
            writes: Mutex::default(),
            refuses: false,
            stuck: false,
        }
    }
}

impl ReclaimSystem for Fake {
    fn sync(&self) -> io::Result<()> {
        Ok(())
    }

    fn read(&self, path: &Path) -> io::Result<String> {
        match path.to_str().unwrap() {
            "/stat" => {
                let ticks = self.ticks.lock().map(|ticks| ticks.to_string()).join(" ");
                Ok(format!(
                    "cpu  {ticks} 0 0\ncpu0 1 1 1 1 1 1 1 1 0 0\nintr 9\n"
                ))
            }
            "/fraction" => Ok(self.fraction.lock().clone()),
            "/zoneinfo" => {
                let [first, second] = self.lists.lock().map(|bytes| bytes / PAGE);
                // A list in two zones: the numbers of all of them count.
                Ok(format!(
                    "Node 0, zone    DMA32\n  pages free     98304\n        count_of 7\n  pagesets\n    \
                     cpu: 0\n              count:    {}\n              high:     5\n    cpu: 1\n              \
                     count:    0\n  vm stats threshold: 12\nNode 0, zone   Normal\n  pagesets\n    cpu: 0\n              \
                     count:    10\n    cpu: 1\n              count:    {second}\n",
                    first - 10
                ))
            }
            _ => Err(io::ErrorKind::NotFound.into()),
        }
    }

    fn write(&self, path: &Path, text: &str) -> io::Result<()> {
        let name = path.to_str().unwrap().trim_start_matches('/').to_owned();
        if name == "fraction" {
            *self.fraction.lock() = format!("{text}\n");
        } else if self.refuses {
            return Err(io::ErrorKind::PermissionDenied.into());
        } else if !self.stuck {
            assert_eq!(
                *self.fraction.lock(),
                "1000000\n",
                "a refresh under no floor"
            );
            for bytes in self.lists.lock().iter_mut() {
                *bytes -= (*bytes / 8).min(8 * MIB);
            }
        }
        self.writes.lock().push((name, text.to_owned()));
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

fn lists(fake: Fake) -> (Arc<Fake>, FreeLists) {
    let fake = Arc::new(fake);
    let paths = FreeListPaths {
        stat: "/stat".into(),
        zoneinfo: "/zoneinfo".into(),
        fraction: "/fraction".into(),
        refresh: "/refresh".into(),
    };
    let lists = FreeLists::new(Arc::clone(&fake) as Arc<dyn ReclaimSystem>, paths, PAGE);
    (fake, lists)
}

fn secs(secs: u64) -> Duration {
    Duration::from_secs(secs)
}

#[test]
fn a_guest_that_rested_empties_its_lists_and_leaves_no_cap() {
    let (fake, lists) = lists(Fake::default());
    assert_eq!(lists.look_at(secs(10)).unwrap(), Looked::First);
    fake.ticks.lock()[0] += 499;
    let looked = lists.look_at(secs(20)).unwrap();
    let Looked::Emptied { before, after } = looked else {
        panic!("{looked:?}");
    };
    assert_eq!(before, 100 * MIB);
    assert!(after < 4 * MIB, "{after}");
    assert_eq!(*fake.fraction.lock(), "0\n");
    // The next look finds too little to be worth it, and writes nothing.
    let writes = fake.writes.lock().len();
    assert_eq!(lists.look_at(secs(30)).unwrap(), Looked::Small);
    assert_eq!(fake.writes.lock().len(), writes);
}

#[test]
fn a_guest_at_work_is_left_alone() {
    let (fake, lists) = lists(Fake::default());
    lists.look_at(secs(10)).unwrap();
    // Half of one CPU over ten seconds.
    fake.ticks.lock()[2] += 500;
    assert_eq!(lists.look_at(secs(20)).unwrap(), Looked::Worked);
    assert!(fake.writes.lock().is_empty());
    // It is what was used since the last look that counts, not since the start.
    assert!(matches!(
        lists.look_at(secs(30)).unwrap(),
        Looked::Emptied { .. }
    ));
}

#[test]
fn work_is_neither_idle_nor_waiting_nor_stolen() {
    let of = |at: usize| {
        let mut ticks = [0u64; 8];
        ticks[at] = 7;
        used_ticks(&format!(
            "cpu  {}\n",
            ticks.map(|t| t.to_string()).join(" ")
        ))
        .unwrap()
    };
    assert_eq!(std::array::from_fn(of), [7, 7, 7, 0, 0, 7, 7, 0]);
    assert_eq!(used_ticks("cpu0 1 2 3 4 5 6 7\n"), None);
    assert_eq!(used_ticks("cpu  1 2 3\n"), None);
}

#[test]
fn a_cap_of_the_tenant_s_stays_the_tenant_s() {
    let (fake, lists) = lists(Fake::default());
    *fake.fraction.lock() = "8\n".to_owned();
    lists.look_at(secs(10)).unwrap();
    assert_eq!(lists.look_at(secs(20)).unwrap(), Looked::Capped);
    assert!(fake.writes.lock().is_empty());
}

#[test]
fn a_refused_refresh_still_sets_the_floor_back() {
    let (fake, lists) = lists(Fake {
        refuses: true,
        ..Fake::default()
    });
    lists.look_at(secs(10)).unwrap();
    lists.look_at(secs(20)).unwrap_err();
    assert_eq!(*fake.fraction.lock(), "0\n");
}

#[test]
fn lists_that_do_not_shrink_end_the_look() {
    let (fake, lists) = lists(Fake {
        stuck: true,
        ..Fake::default()
    });
    lists.look_at(secs(10)).unwrap();
    let kept = 100 * MIB;
    assert_eq!(
        lists.look_at(secs(20)).unwrap(),
        Looked::Emptied {
            before: kept,
            after: kept
        }
    );
    // One round of refreshes, between the floor's two writes.
    assert_eq!(fake.writes.lock().len(), 8 + 2);
    assert_eq!(*fake.fraction.lock(), "0\n");
}

/// An operator who says never must reach a guest that waits for its next look.
#[tokio::test(start_paused = true)]
async fn another_interval_counts_at_once_and_never_is_no_interval() {
    let (_, lists) = lists(Fake::default());
    let lists = Arc::new(lists);
    let began = tokio::time::Instant::now();
    lists.due().await;
    assert_eq!(began.elapsed(), secs(10));
    lists.look_every(0);
    let waiting = tokio::spawn({
        let lists = Arc::clone(&lists);
        async move { lists.due().await }
    });
    tokio::time::sleep(secs(3_600)).await;
    assert!(!waiting.is_finished());
    lists.look_every(60);
    let told = tokio::time::Instant::now();
    waiting.await.unwrap();
    assert_eq!(told.elapsed(), secs(60));
}

#[test]
fn a_file_that_names_no_cpu_is_an_error() {
    assert_eq!(held_pages("Node 0, zone DMA\n  pages free 3\n"), None);
    assert_eq!(
        held_pages("    cpu: 3\n              count:    9\n"),
        Some((9, 4))
    );
}

/// Needs Linux and root, and changes the host it runs on for a moment: one thread for each CPU
/// takes and gives back memory page by page, which fills the lists; a look empties them.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs root; lowers the floor of the host's free lists for some milliseconds"]
fn the_lists_of_a_resting_kernel_are_emptied_and_uncapped() {
    let lists = FreeLists::new(
        Arc::new(crate::reclaim::KernelReclaim),
        FreeListPaths::of_guest(),
        PAGE,
    );
    let began = std::time::Instant::now();
    let cpus = std::thread::available_parallelism().unwrap().get();
    std::thread::scope(|scope| {
        for _ in 0..cpus {
            scope.spawn(|| {
                for _ in 0..4 {
                    let memory = vec![1u8; 32 * MIB as usize];
                    std::hint::black_box(&memory);
                }
            });
        }
    });
    lists.look_at(began.elapsed()).unwrap();
    std::thread::sleep(secs(3));
    let looked = lists.look_at(began.elapsed()).unwrap();
    eprintln!("{looked:?} in {:?}", began.elapsed());
    if let Looked::Emptied { before, after } = looked {
        assert!(after < before, "{looked:?}");
    }
    let fraction = std::fs::read_to_string(FreeListPaths::of_guest().fraction).unwrap();
    assert_eq!(fraction.trim(), "0");
}
