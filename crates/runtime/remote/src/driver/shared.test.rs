use agentrun_artifact_format::MemoryChainDocument;
use agentrun_ublk::DeviceShape;

use super::device_key;
use crate::records::backing::DevicePart;
use crate::testkit::memory_chain;

fn shape() -> DeviceShape {
    DeviceShape {
        queues: 4,
        queue_depth: 64,
        max_io_bytes: 256 << 10,
    }
}

#[test]
fn a_device_key_covers_the_generations_it_presents_and_the_shape() {
    let chain = memory_chain(32);
    let document = MemoryChainDocument::decode(chain.text.as_bytes()).unwrap();
    let whole = device_key(&document, None, shape());
    assert_eq!(whole.len(), 32);
    assert!(
        whole
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    assert_eq!(
        whole,
        device_key(&document, None, shape()),
        "the key is a function"
    );
    let part = DevicePart {
        chain: "c".into(),
        first: 1,
        last: 1,
    };
    let top = device_key(&document, Some(&part), shape());
    assert_ne!(whole, top);
    let base = DevicePart {
        chain: "another chain names the same generation".into(),
        first: 0,
        last: 0,
    };
    // A part names its generations, not the chain that holds them.
    let mut renamed = base.clone();
    renamed.chain = "c".into();
    assert_eq!(
        device_key(&document, Some(&base), shape()),
        device_key(&document, Some(&renamed), shape())
    );
    let mut deeper = shape();
    deeper.queue_depth = 128;
    assert_ne!(whole, device_key(&document, None, deeper));
}

#[test]
fn the_device_below_a_part_is_the_whole_device_of_those_generations() {
    let chain = memory_chain(32);
    let document = MemoryChainDocument::decode(chain.text.as_bytes()).unwrap();
    let mut template = document.document().clone();
    template.generations.truncate(1);
    assert_eq!(
        super::below_key(&document, 1, shape()),
        device_key(&template, None, shape()),
        "a template's own device is the base of every part above it"
    );
    assert_ne!(
        super::below_key(&document, 1, shape()),
        device_key(&document, None, shape())
    );
}

fn member(backing: u64, place: crate::backing::OpenPlace) -> super::Member {
    let (waker, _) = crate::records::RecordWaker::new();
    let (events, _) = crate::backing::BackingEvents::new();
    super::Member {
        backing,
        records: crate::records::RecordDir::new(std::env::temp_dir(), waker),
        events,
        liveness: crate::backing::Liveness::new(),
        place,
        first: false,
    }
}

fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !done() {
        assert!(std::time::Instant::now() < deadline, "{what}");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_first_open_is_told_of_a_founding_in_progress_and_its_wait_ends_with_it() {
    let devices = std::sync::Arc::new(super::SharedDevices::default());
    assert!(devices.not_founding("k").is_ok());
    let (release, released) = std::sync::mpsc::channel::<()>();
    let founding = {
        let devices = std::sync::Arc::clone(&devices);
        std::thread::spawn(move || {
            devices
                .found_or_join(
                    "k",
                    member(1, crate::backing::OpenPlace::none()),
                    None,
                    || {
                        released.recv().unwrap();
                        Err(crate::error::RemoteError::refused(
                            "the founding failed",
                            true,
                        ))
                    },
                )
                .map(drop)
        })
    };
    until("the founding begins", || devices.founding("k"));
    let wait = match devices.not_founding("k") {
        Err(crate::error::RemoteError::FoundingElsewhere { wait, key, .. }) => {
            assert_eq!(key, "k");
            wait
        }
        other => panic!("a founding in progress is told: {other:?}"),
    };
    assert!(devices.not_founding("another key").is_ok());
    assert!(
        !wait
            .clone()
            .wait(std::time::Duration::from_millis(20))
            .await,
        "the founding still runs"
    );
    release.send(()).unwrap();
    assert!(founding.join().unwrap().is_err());
    assert!(
        wait.wait(std::time::Duration::from_secs(5)).await,
        "its end is told, founded or not"
    );
    assert!(devices.not_founding("k").is_ok());
}

#[test]
fn one_open_founds_a_key_at_a_time() {
    let devices = std::sync::Arc::new(super::SharedDevices::default());
    let running = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let most = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let opens: Vec<_> = (0..4)
        .map(|backing| {
            let (devices, running, most) = (
                std::sync::Arc::clone(&devices),
                std::sync::Arc::clone(&running),
                std::sync::Arc::clone(&most),
            );
            std::thread::spawn(move || {
                let _ = devices.found_or_join(
                    "k",
                    member(backing, crate::backing::OpenPlace::none()),
                    None,
                    || {
                        let now = running.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                        most.fetch_max(now, std::sync::atomic::Ordering::SeqCst);
                        std::thread::sleep(std::time::Duration::from_millis(20));
                        running.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                        Err(crate::error::RemoteError::refused("no device", true))
                    },
                );
            })
        })
        .collect();
    for open in opens {
        open.join().unwrap();
    }
    assert_eq!(most.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn a_founding_trades_its_block_file_place_where_a_founding_place_is_free() {
    let places = std::sync::Arc::new(tokio::sync::Semaphore::new(1));
    let foundings = std::sync::Arc::new(tokio::sync::Semaphore::new(1));
    let place = crate::backing::OpenPlace::block_file(
        std::sync::Arc::clone(&places).try_acquire_owned().unwrap(),
        foundings,
    );
    let devices = std::sync::Arc::new(super::SharedDevices::default());
    let trades = crate::metrics::METRICS
        .device_found_place_trades_total
        .value();
    let seen = std::sync::Arc::new(parking_lot::Mutex::new(None));
    let _ = devices.found_or_join("k", member(1, place.clone()), None, || {
        *seen.lock() = Some((place.traded(), places.available_permits()));
        Err(crate::error::RemoteError::refused("no device", true))
    });
    assert_eq!(
        *seen.lock(),
        Some((true, 1)),
        "the founding ran on a founding place, its block-file place back"
    );
    assert!(
        crate::metrics::METRICS
            .device_found_place_trades_total
            .value()
            > trades
    );
}

#[test]
fn a_first_open_of_a_device_being_founded_is_told_to_wait_for_it_and_a_reopen_waits_in_place() {
    let devices = std::sync::Arc::new(super::SharedDevices::default());
    let (release, released) = std::sync::mpsc::channel::<()>();
    let founding = {
        let devices = std::sync::Arc::clone(&devices);
        std::thread::spawn(move || {
            devices
                .found_or_join(
                    "k",
                    member(1, crate::backing::OpenPlace::none()),
                    None,
                    || {
                        released.recv().unwrap();
                        Err(crate::error::RemoteError::refused(
                            "the founding failed",
                            true,
                        ))
                    },
                )
                .map(drop)
        })
    };
    until("the founding begins", || devices.founding("k"));
    // A first open is told at the key's lock, founding nothing and waiting on nothing there.
    let first = super::Member {
        first: true,
        ..member(2, crate::backing::OpenPlace::none())
    };
    let told = devices
        .found_or_join(
            "k",
            first,
            None,
            || -> crate::error::Result<super::Founded> {
                panic!("a first open founds nothing while another open founds")
            },
        )
        .map(drop);
    assert!(
        matches!(
            told,
            Err(crate::error::RemoteError::FoundingElsewhere { .. })
        ),
        "a first open is told: {told:?}"
    );
    // A reopen waits in place for the key's lock, and founds once the founding ended.
    let founded = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reopen = {
        let (devices, founded) = (
            std::sync::Arc::clone(&devices),
            std::sync::Arc::clone(&founded),
        );
        std::thread::spawn(move || {
            devices
                .found_or_join(
                    "k",
                    member(3, crate::backing::OpenPlace::none()),
                    None,
                    || {
                        founded.store(true, std::sync::atomic::Ordering::SeqCst);
                        Err(crate::error::RemoteError::refused("no device", true))
                    },
                )
                .map(drop)
        })
    };
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(!reopen.is_finished(), "a reopen waits in place");
    release.send(()).unwrap();
    assert!(founding.join().unwrap().is_err());
    assert!(reopen.join().unwrap().is_err());
    assert!(
        founded.load(std::sync::atomic::Ordering::SeqCst),
        "the reopen founded once the founding ended"
    );
}
