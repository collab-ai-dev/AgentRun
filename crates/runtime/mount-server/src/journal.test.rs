use super::*;

fn upload(blob: u64) -> Entry {
    Entry::Upload {
        blob,
        replaces: true,
        etag: Some("\"tag\"".into()),
        after: None,
        moved: false,
    }
}

fn owes(cache: &Path) -> Entries {
    match read(cache, "boot-1").unwrap() {
        Found::Owes(entries) => entries,
        Found::Distrusted(why) => panic!("{why}"),
    }
}

fn whole(entries: &Entries) -> Vec<(String, Entry)> {
    entries
        .iter()
        .map(|(k, e)| (k.clone(), e.clone()))
        .collect()
}

#[test]
fn the_last_line_of_a_key_is_its_entry_and_an_empty_journal_is_no_file() {
    let dir = tempfile::tempdir().unwrap();
    assert!(owes(dir.path()).is_empty());
    let mut journal = Journal::new(dir.path(), "boot-1");
    let mut entries = Entries::new();
    let mut set = |entries: &mut Entries, key: &str, entry: Option<Entry>| {
        match &entry {
            Some(entry) => entries.insert(key.into(), entry.clone()),
            None => entries.remove(key),
        };
        let changed = [(key.to_owned(), entry)];
        journal
            .record(&changed, entries.len(), || whole(entries))
            .unwrap();
        assert_eq!(&owes(dir.path()), &*entries);
    };
    set(&mut entries, "a", Some(upload(1)));
    set(&mut entries, "b/", Some(Entry::Marker));
    let delete = Entry::Delete {
        etag: None,
        after: Some(1),
    };
    set(&mut entries, "c", Some(delete));
    set(&mut entries, "a", Some(upload(2)));
    set(&mut entries, "b/", None);
    // A name with a line's end in it is one line.
    set(&mut entries, "d\ne\"", Some(upload(3)));
    for key in ["a", "c", "d\ne\""] {
        set(&mut entries, key, None);
    }
    assert!(!dir.path().join(FILE).exists());
}

#[test]
fn a_journal_that_outgrew_its_entries_is_written_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut journal = Journal::new(dir.path(), "boot-1");
    let mut entries = Entries::new();
    let mut longest = 0;
    for blob in 0..5 * SPARE_LINES as u64 {
        entries.insert("k".into(), upload(blob));
        journal
            .record(&whole(&entries).map_some(), 1, || whole(&entries))
            .unwrap();
        longest = longest.max(journal.lines);
    }
    assert_eq!(owes(dir.path()), entries);
    assert!(longest <= SPARE_LINES + 2, "{longest}");
}

trait MapSome {
    fn map_some(self) -> Vec<(String, Option<Entry>)>;
}

impl MapSome for Vec<(String, Entry)> {
    fn map_some(self) -> Vec<(String, Option<Entry>)> {
        self.into_iter().map(|(k, e)| (k, Some(e))).collect()
    }
}

#[test]
fn a_torn_end_is_dropped_and_any_other_damage_or_boot_is_distrusted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE);
    let mut journal = Journal::new(dir.path(), "boot-1");
    let entries: Entries = [("a".into(), upload(1)), ("b".into(), upload(2))].into();
    journal.record(&[], 2, || whole(&entries)).unwrap();
    let good = fs::read(&path).unwrap();
    // The daemon died in a write.
    let mut torn = good.clone();
    torn.extend_from_slice(b"{\"key\":\"c\",\"ent");
    fs::write(&path, &torn).unwrap();
    assert_eq!(owes(dir.path()), entries);
    let distrusted = |bytes: &[u8], boot: &str| {
        fs::write(&path, bytes).unwrap();
        matches!(read(dir.path(), boot).unwrap(), Found::Distrusted(_))
    };
    assert!(distrusted(&good, "boot-2"), "the host started again");
    assert!(distrusted(b"", "boot-1"), "an empty file is no journal");
    assert!(distrusted(&good[..5], "boot-1"));
    let mut hole = good.clone();
    let middle = good.iter().position(|b| *b == b'\n').unwrap() + 3;
    hole[middle..middle + 4].fill(0);
    assert!(distrusted(&hole, "boot-1"));
    assert!(!distrusted(&good, "boot-1"));
}

#[test]
fn a_write_that_fails_says_so_and_the_next_one_writes_the_whole() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let mut journal = Journal::new(&cache, "boot-1");
    let entries: Entries = [("a".into(), upload(1))].into();
    assert!(journal.record(&[], 1, || whole(&entries)).is_err());
    fs::create_dir(&cache).unwrap();
    journal.record(&[], 1, || whole(&entries)).unwrap();
    assert_eq!(owes(&cache), entries);
}
