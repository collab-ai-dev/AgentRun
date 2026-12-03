use super::*;

#[test]
fn the_image_reads_its_own_headers() {
    let image = image().unwrap();
    let here = panic_frames as fn() -> String as usize as u64;
    assert!(image.base <= here);
    assert!(image.code.holds(here));
    assert!(image.tables.is_some());
    assert!(image.build_id.len().is_multiple_of(2));
}

#[test]
fn a_thread_gets_its_return_addresses_as_image_offsets() {
    let frames = std::thread::spawn(panic_frames).join().unwrap();
    assert!(frames.len() <= 512);
    let offsets: Vec<u64> = frames
        .split(',')
        .map(|f| u64::from_str_radix(f.strip_prefix("0x").unwrap(), 16).unwrap())
        .collect();
    // This function's caller and the thread's start beneath it.
    assert!(offsets.len() >= 3, "{frames}");
    let image = image().unwrap();
    for o in &offsets {
        assert!(image.code.holds(image.base + o), "{frames}");
    }
}

#[test]
fn the_frames_name_the_callers_by_the_binary_s_own_symbols() {
    let frames = std::thread::spawn(panic_frames).join().unwrap();
    let exe = std::fs::read("/proc/self/exe").unwrap();
    let elf = elf::ElfFile::parse(&exe, "the test binary").unwrap();
    let symbols = elf.symbols();
    if symbols.is_empty() {
        // A build whose profile strips the symbol table names nothing.
        return;
    }
    let first = elf::first_load(&elf.headers);
    let names: Vec<String> = frames
        .split(',')
        .map(|f| u64::from_str_radix(f.strip_prefix("0x").unwrap(), 16).unwrap())
        .filter_map(|o| symbols.lookup(first + o))
        .map(|(s, _)| agentrun_sentry_control::demangle::display(s.name))
        .collect();
    // The closure the thread runs is called from the standard library's short-backtrace
    // marker, beneath which the thread started.
    assert!(
        names.first().is_some_and(|n| n.contains("panic_frames")),
        "{frames} {names:?}"
    );
    assert!(
        names
            .iter()
            .any(|n| n.contains("__rust_begin_short_backtrace")),
        "{names:?}"
    );
    assert!(
        names.last().is_some_and(|n| n.ends_with("thread_start")),
        "{names:?}"
    );
}
