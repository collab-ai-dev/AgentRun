use super::{BoundSettings, MemoryBound, MemoryLoad, ThreadBound};

#[test]
fn blocking_threads_default_to_the_permit_classes_and_refuse_fewer() {
    let settings = BoundSettings::default();
    // 64 waiting reads + 32 + 16 + 4 + 32 + 32 peer serves + 32 + 4, plus 8.
    assert_eq!(settings.default_blocking_threads(), 224);
    assert_eq!(settings.blocking_threads().unwrap(), 224);
    let more = BoundSettings {
        blocking_threads: 300,
        ..settings
    };
    assert_eq!(more.blocking_threads().unwrap(), 300);
    let fewer = BoundSettings {
        blocking_threads: 100,
        ..settings
    };
    assert!(fewer.blocking_threads().is_err());
}

#[test]
fn the_thread_bound_sums_its_terms_and_checks_the_host() {
    let bound = ThreadBound::of(&BoundSettings::default()).unwrap();
    // 16 + 224 + 18 + 128 + 64 + 64 + 1 + 1 + 5 + 6 + 3 + 64 + 4 + 40 + 32 + 128.
    assert_eq!(bound.total(), 798);
    assert!(bound.check(&[("kernel.pid_max".into(), 4_194_304)]).is_ok());
    let error = bound.check(&[("pids.max".into(), 400)]).unwrap_err();
    assert!(error.to_string().contains("start is refused"), "{error}");
    let zero_rings = BoundSettings {
        device_ring_threads: 0,
        ..BoundSettings::default()
    };
    assert_eq!(
        ThreadBound::of(&zero_rings).unwrap().total(),
        798,
        "0 rings means 64"
    );
}

#[test]
fn the_memory_bound_is_a_sum_of_bounded_terms() {
    let bound = MemoryBound::of(
        &BoundSettings::default(),
        MemoryLoad {
            device_queue_bytes: 0,
            open_compressed_generations: 10,
        },
    )
    .unwrap();
    let mib = 1u64 << 20;
    let term = |name: &str| {
        bound
            .terms
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, b)| *b)
            .unwrap()
    };
    assert_eq!(term("decoded block cache"), 128 * mib);
    assert_eq!(term("background requests in flight"), 512 * mib);
    assert_eq!(
        term("first windows of guests' requests in flight"),
        256 * mib
    );
    // Four steps at once, each with a window of four frames, decoded and encoded.
    assert_eq!(term("frame pool for a handoff"), 4 * 4 * 64 * 1024 * 2);
    assert_eq!(term("decoded memory frames"), 10 * 8 * 64 * 1024);
    assert_eq!(term("thread stacks"), 798 * 2 * mib);
    assert_eq!(term("buffers of memory-device reads that wait"), 256 * mib);
    assert_eq!(
        bound.total(),
        bound.terms.iter().map(|(_, b)| b).sum::<u64>()
    );
    assert!(bound.total() > 4 * 1024 * mib);
}
