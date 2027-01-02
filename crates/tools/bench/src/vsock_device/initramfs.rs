//! A guest of one program: an initramfs whose first process it is, written as the kernel reads it
//! (`newc`).

/// A file of the archive.
struct Entry<'a> {
    name: &'a str,
    mode: u32,
    /// The device that a device node stands for.
    device: (u32, u32),
    data: &'a [u8],
}

fn padded(archive: &mut Vec<u8>) {
    archive.resize(archive.len().next_multiple_of(4), 0);
}

fn add(archive: &mut Vec<u8>, number: u32, entry: &Entry<'_>) {
    let (major, minor) = entry.device;
    archive.extend_from_slice(b"070701");
    let fields = [
        number,
        entry.mode,
        0, // the user
        0, // the group
        1, // the links
        0, // the time
        entry.data.len() as u32,
        0, // the device it lies on
        0,
        major,
        minor,
        entry.name.len() as u32 + 1,
        0, // the checksum, which this form has not
    ];
    for field in fields {
        archive.extend_from_slice(format!("{field:08x}").as_bytes());
    }
    archive.extend_from_slice(entry.name.as_bytes());
    archive.push(0);
    padded(archive);
    archive.extend_from_slice(entry.data);
    padded(archive);
}

/// The archive whose `/init` is `program`, a static one.
pub(crate) fn of(program: &[u8]) -> Vec<u8> {
    let directory = |name| Entry {
        name,
        mode: 0o040_755,
        device: (0, 0),
        data: &[],
    };
    let node = |name, minor, major| Entry {
        name,
        mode: 0o020_600,
        device: (major, minor),
        data: &[],
    };
    let init = Entry {
        name: "init",
        mode: 0o100_755,
        device: (0, 0),
        data: program,
    };
    let last = Entry {
        name: "TRAILER!!!",
        mode: 0,
        device: (0, 0),
        data: &[],
    };
    let mut archive = Vec::with_capacity(program.len() + 1_024);
    // The kernel opens the console for the first process, and the program's own start wants
    // `/dev/null` where there is no console.
    for (number, entry) in [
        directory("dev"),
        node("dev/console", 1, 5),
        node("dev/null", 3, 1),
        directory("proc"),
        init,
        last,
    ]
    .iter()
    .enumerate()
    {
        add(&mut archive, number as u32 + 1, entry);
    }
    archive
}

#[cfg(test)]
#[path = "initramfs.test.rs"]
mod tests;
