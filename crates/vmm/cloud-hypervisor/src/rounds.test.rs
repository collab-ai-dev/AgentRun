use super::*;

fn range(gpa: u64, length: u64, host: u64) -> SavedRange {
    SavedRange { gpa, length, host }
}

#[test]
fn a_set_round_trips_and_refuses_disorder() {
    let runs = vec![
        SetRun {
            offset: 0,
            length: 4096,
        },
        SetRun {
            offset: 8192,
            length: 8192,
        },
    ];
    assert_eq!(decode_set(&encode_set(&runs)).unwrap(), runs);
    assert_eq!(pages(&runs), 3);
    assert!(decode_set(&[0u8; 15]).is_err());
    let backwards = [runs[1], runs[0]];
    assert!(decode_set(&encode_set(&backwards)).is_err());
    let empty = [SetRun {
        offset: 0,
        length: 0,
    }];
    assert!(decode_set(&encode_set(&empty)).is_err());
}

#[test]
fn a_copy_splits_where_a_run_crosses_ranges() {
    let ranges = [
        range(0, 8192, 0x1000_0000),
        range(1 << 32, 8192, 0x2000_0000),
    ];
    let runs = [SetRun {
        offset: 4096,
        length: 8192,
    }];
    assert_eq!(
        plan_copy(&ranges, &runs).unwrap(),
        vec![
            CopyPiece {
                offset: 4096,
                host: 0x1000_1000,
                length: 4096
            },
            CopyPiece {
                offset: 8192,
                host: 0x2000_0000,
                length: 4096
            },
        ]
    );
    let outside = [SetRun {
        offset: 16384,
        length: 4096,
    }];
    assert!(plan_copy(&ranges, &outside).is_err());
}

#[test]
fn the_rounds_hold_their_sets_until_given_back() {
    let mut rounds = MemoryRounds::default();
    assert!(rounds.first());
    assert_eq!(rounds.next_set_name(), "00000001.set");
    assert_eq!(rounds.took("/r/00000001.set".into()), 1);
    assert_eq!(rounds.next_set_name(), "00000002.set");
    assert_eq!(rounds.took("/r/00000002.set".into()), 2);
    rounds.given_back_first(1);
    assert_eq!(rounds.held().len(), 1);
    // A set that is no round is held and given back with them, and counts no round.
    rounds.hold("/r/00000003.set".into());
    assert_eq!(rounds.held().len(), 2);
    assert_eq!(rounds.taken(), 2);
    rounds.given_back();
    assert!(rounds.held().is_empty());
    assert_eq!(rounds.taken(), 2);
    // A name is never given twice, though every set went back.
    assert_eq!(rounds.next_set_name(), "00000003.set");
    assert_eq!(set_name(3), "00000003.set");
}

#[test]
fn an_adoption_finds_the_journal_s_sets_oldest_first() {
    use std::os::unix::fs::PermissionsExt;

    let run_dir = tempfile::tempdir().unwrap();
    // No journal yet: an empty one.
    assert!(read_journal(run_dir.path()).unwrap().is_empty());
    let journal = journal(run_dir.path()).unwrap();
    assert_eq!(journal, run_dir.path().join(JOURNAL_DIR));
    assert_eq!(
        fs::metadata(&journal).unwrap().permissions().mode() & 0o777,
        0o700
    );
    // Made once; asked again it is the same directory.
    assert_eq!(super::journal(run_dir.path()).unwrap(), journal);
    for name in [
        "00000010.set",
        "00000002.set",
        "00000009.set",
        "diff",
        "00000003.tmp",
    ] {
        fs::write(journal.join(name), b"").unwrap();
    }
    let sets = read_journal(run_dir.path()).unwrap();
    assert_eq!(
        sets,
        vec![
            journal.join("00000002.set"),
            journal.join("00000009.set"),
            journal.join("00000010.set"),
        ],
        "by number, not by name, and only sets"
    );
    // The adopted VM holds every set as a round, and names no set it found again.
    let mut rounds = MemoryRounds::of_journal(sets.clone());
    assert_eq!(rounds.taken(), 3);
    assert!(!rounds.first());
    assert_eq!(rounds.held(), sets.as_slice());
    assert_eq!(rounds.next_set_name(), "00000011.set");
    let mut none = MemoryRounds::of_journal(Vec::new());
    assert!(none.first());
    assert_eq!(none.next_set_name(), "00000001.set");
    // A journal that cannot be read is an error, never an empty journal.
    let other = tempfile::tempdir().unwrap();
    fs::write(other.path().join(JOURNAL_DIR), b"not a directory").unwrap();
    assert!(read_journal(other.path()).is_err());
}

#[test]
fn a_file_s_set_is_its_data_runs_in_whole_pages() {
    use std::os::unix::fs::FileExt;

    let dir = tempfile::tempdir().unwrap();
    // A file wholly data, not a whole number of pages: its last page is whole in the set.
    let data = dir.path().join("data");
    fs::write(&data, vec![1u8; 10_000]).unwrap();
    let file = File::open(&data).unwrap();
    assert_eq!(
        runs_of_file(&file, 0..u64::MAX, "test").unwrap(),
        vec![SetRun {
            offset: 0,
            length: 12_288
        }]
    );
    // An empty file names nothing.
    let empty = dir.path().join("empty");
    File::create(&empty).unwrap().set_len(64 << 10).unwrap();
    let runs = runs_of_file(&File::open(&empty).unwrap(), 0..u64::MAX, "test").unwrap();
    assert!(
        runs.is_empty()
            || runs
                == vec![SetRun {
                    offset: 0,
                    length: 64 << 10
                }],
        "{runs:?}"
    );
    // A sparse file names its written pages: exactly, where the filesystem shows its holes; a
    // superset of whole pages, ordered and apart, where it does not.
    let sparse = dir.path().join("sparse");
    let file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&sparse)
        .unwrap();
    file.set_len(64 << 10).unwrap();
    file.write_all_at(&[7u8; 4], 4096).unwrap();
    file.write_all_at(&[7u8; 4096 + 10], 16_384).unwrap();
    let runs = runs_of_file(&file, 0..u64::MAX, "test").unwrap();
    let mut end = 0u64;
    for run in &runs {
        assert_eq!(run.offset % PAGE_BYTES, 0, "{runs:?}");
        assert_eq!(run.length % PAGE_BYTES, 0, "{runs:?}");
        assert!(run.length > 0 && (end == 0 || run.offset > end), "{runs:?}");
        end = run.offset + run.length;
    }
    assert!(end <= 64 << 10);
    let covers = |page: u64| {
        runs.iter()
            .any(|run| run.offset <= page && page + PAGE_BYTES <= run.offset + run.length)
    };
    assert!(covers(4096) && covers(16_384) && covers(20_480), "{runs:?}");
    let shows_holes = DataExtents::collect(&file, 0..64 << 10).unwrap().len() > 1;
    if shows_holes {
        assert_eq!(
            runs,
            vec![
                SetRun {
                    offset: 4096,
                    length: 4096
                },
                SetRun {
                    offset: 16_384,
                    length: 8192
                },
            ]
        );
    }
    // The set the runs encode is one the VMM reads back.
    assert_eq!(decode_set(&encode_set(&runs)).unwrap(), runs);
}
