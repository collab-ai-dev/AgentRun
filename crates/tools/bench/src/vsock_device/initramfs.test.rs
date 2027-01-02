use super::of;

/// What an archive says of one file.
struct Found {
    name: String,
    mode: u32,
    device: (u32, u32),
    data: Vec<u8>,
}

/// The files of an archive, read as the kernel reads them.
fn read(mut archive: &[u8]) -> Vec<Found> {
    let mut entries = Vec::new();
    let whole = archive.len();
    loop {
        assert_eq!(&archive[..6], b"070701");
        assert_eq!(
            (whole - archive.len()) % 4,
            0,
            "a header lies at four bytes"
        );
        let field = |at: usize| {
            let text = std::str::from_utf8(&archive[6 + at * 8..14 + at * 8]).unwrap();
            u32::from_str_radix(text, 16).unwrap()
        };
        let (mode, size, name) = (field(1), field(6) as usize, field(11) as usize);
        let device = (field(9), field(10));
        let text = std::str::from_utf8(&archive[110..110 + name - 1]).unwrap();
        assert_eq!(archive[110 + name - 1], 0);
        let data = (110 + name).next_multiple_of(4);
        if text == "TRAILER!!!" {
            return entries;
        }
        entries.push(Found {
            name: text.to_owned(),
            mode,
            device,
            data: archive[data..data + size].to_vec(),
        });
        archive = &archive[(data + size).next_multiple_of(4)..];
    }
}

#[test]
fn the_archive_holds_the_program_and_what_its_start_needs() {
    for length in [0, 1, 4_096, 4_099] {
        let program = vec![7; length];
        let entries = read(&of(&program));
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["dev", "dev/console", "dev/null", "proc", "init"]);
        let of_node = |at: usize| (entries[at].mode, entries[at].device);
        assert_eq!(of_node(1), (0o020_600, (5, 1)));
        assert_eq!(of_node(2), (0o020_600, (1, 3)));
        assert_eq!(entries[4].mode, 0o100_755);
        assert_eq!(entries[4].data, program);
    }
}
