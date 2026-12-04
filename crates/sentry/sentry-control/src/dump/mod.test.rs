use std::collections::HashMap;
use std::io;

use super::*;
use crate::testelf::{Func, Spec, build};

const BIAS: u64 = 0x5555_0000;
const WORD: u64 = BIAS + 0x3810;

#[derive(Default)]
struct Fake {
    files: HashMap<String, Vec<u8>>,
    links: HashMap<String, String>,
    ids: HashMap<String, (u64, u64)>,
    mem: Vec<(u64, Vec<u8>)>,
}

fn missing() -> io::Error {
    io::Error::from(io::ErrorKind::NotFound)
}

impl Source for Fake {
    fn read(&self, path: &str) -> io::Result<Vec<u8>> {
        self.files.get(path).cloned().ok_or_else(missing)
    }

    fn read_link(&self, path: &str) -> io::Result<Vec<u8>> {
        self.links
            .get(path)
            .map(|s| s.as_bytes().to_vec())
            .ok_or_else(missing)
    }

    fn file_id(&self, path: &str) -> io::Result<(u64, u64)> {
        self.ids.get(path).copied().ok_or_else(missing)
    }

    fn read_at(&self, _path: &str, offset: u64, buf: &mut [u8]) -> io::Result<usize> {
        for (start, bytes) in &self.mem {
            let end = start + bytes.len() as u64;
            if *start <= offset && offset + buf.len() as u64 <= end {
                let at = (offset - start) as usize;
                buf.copy_from_slice(&bytes[at..at + buf.len()]);
                return Ok(buf.len());
            }
        }
        Err(io::Error::from_raw_os_error(5))
    }

    fn numbers(&self, path: &str) -> io::Result<Vec<i32>> {
        let prefix = if path.is_empty() {
            String::new()
        } else {
            format!("{path}/")
        };
        let mut out: Vec<i32> = self
            .files
            .keys()
            .filter_map(|k| k.strip_prefix(&prefix)?.split('/').next()?.parse().ok())
            .collect();
        out.sort_unstable();
        out.dedup();
        Ok(out)
    }
}

const RUN: &str = "_ZN15agentrun_sentry6worker3run17h0123456789abcdefE";
const CONTENDED: &str = "_ZN3std3sys4sync5mutex5futex5Mutex14lock_contended17h0123456789abcdefE";
const WAIT: &str = "_ZN3std3sys3pal4unix5futex10futex_wait17h0123456789abcdefE";
const TABLE: &str = "_ZN15agentrun_sentry5TABLE17h0123456789abcdefE";

fn sentry_spec(symtab: bool, id: u8) -> Spec {
    let mut code = vec![0x90; 0x700];
    for at in [0x410, 0x120, 0x220] {
        code[at..at + 5].copy_from_slice(&[0xe8, 0, 0, 0, 0]);
    }
    code[0x300..0x302].copy_from_slice(&[0x0f, 0x05]);
    let sub = vec![0x44, 0x0e, 0x20];
    Spec {
        code: vec![(0x1000, code)],
        funcs: vec![
            Func {
                name: CONTENDED,
                start: 0x1100,
                len: 0x100,
                program: sub.clone(),
            },
            Func {
                name: WAIT,
                start: 0x1200,
                len: 0x100,
                program: sub.clone(),
            },
            Func {
                name: "syscall",
                start: 0x1300,
                len: 0x10,
                program: vec![],
            },
            Func {
                name: RUN,
                start: 0x1400,
                len: 0x100,
                program: sub,
            },
        ],
        objects: vec![(TABLE, 0x3800, 0x40)],
        build_id: Some(vec![id; 20]),
        symtab,
        personality: false,
    }
}

fn stat(tid: i32, comm: &str, state: &str, ticks: (u64, u64)) -> Vec<u8> {
    format!(
        "{tid} ({comm}) {state} 100 1 1 0 -1 0 0 0 0 0 {} {} 0 0 20 0 1 0 1 0 0\n",
        ticks.0, ticks.1
    )
    .into_bytes()
}

/// A stack at `sp` whose words, from `sp` up, are `words` at the given offsets.
fn stack(sp: u64, words: &[(u64, u64)]) -> (u64, Vec<u8>) {
    let start = sp & !0xfff;
    let mut bytes = vec![0u8; 0x2000];
    for (off, w) in words {
        let i = (sp + off - start) as usize;
        bytes[i..i + 8].copy_from_slice(&w.to_le_bytes());
    }
    (start, bytes)
}

fn blocked(sp: u64) -> (u64, Vec<u8>) {
    stack(
        sp,
        &[
            (0, BIAS + 0x1225),
            (0x20, BIAS + 0x1125),
            (0x40, BIAS + 0x1415),
        ],
    )
}

fn sentry(exe: Vec<u8>) -> Fake {
    let mut f = Fake::default();
    let file = |f: &mut Fake, k: &str, v: &[u8]| {
        f.files.insert(k.to_owned(), v.to_vec());
    };
    // The waiter 100, its sentry 101 and the sentry's broker 102.
    file(&mut f, "100/task/100/children", b"101 102\n");
    file(&mut f, "101/cmdline", b"agentrun-sentry\0--confine\0/r\0");
    file(
        &mut f,
        "102/cmdline",
        b"agentrun-sentry\0--netns-broker\x003\0",
    );
    for p in ["100", "101", "102"] {
        f.ids.insert(format!("{p}/exe"), (64768, 12));
    }
    f.links
        .insert("101/exe".to_owned(), "/tools/agentrun-sentry".to_owned());
    file(&mut f, "101/exe", &exe);
    file(
        &mut f,
        "101/maps",
        b"55550000-55551000 r--p 00000000 fd:00 12  /tools/agentrun-sentry
55551000-55554000 r-xp 00001000 fd:00 12  /tools/agentrun-sentry
7ffb0000-7ffb2000 rw-p 00000000 00:00 0
7ffc0000-7ffc2000 rw-p 00000000 00:00 0
7ffd0000-7ffd2000 rw-p 00000000 00:00 0  [stack]
",
    );
    let futex = format!("202 {WORD:#x} 0x80 0x2 0x0 0x0 0x0");
    let threads: [Task<'_>; 5] = [
        (
            101,
            "agentrun-sentry",
            "S",
            (5, 7),
            format!("{futex} 0x7ffd1000 {:#x}", BIAS + 0x1302),
        ),
        (103, "worker", "R", (0, 0), "running".to_owned()),
        (
            104,
            "worker",
            "S",
            (1, 0),
            format!("{futex} 0x7ffc1000 {:#x}", BIAS + 0x1302),
        ),
        (
            105,
            "poller",
            "S",
            (0, 0),
            format!("7 0x1 0x1 0x0 0x0 0x0 0x0 0x1000 {:#x}", BIAS + 0x1302),
        ),
        (
            106,
            "lost",
            "S",
            (0, 0),
            format!("7 0x1 0x1 0x0 0x0 0x0 0x0 0x7ffb1000 {:#x}", BIAS + 0x1600),
        ),
    ];
    for (tid, comm, state, ticks, call) in threads {
        file(
            &mut f,
            &format!("101/task/{tid}/stat"),
            &stat(tid, comm, state, ticks),
        );
        file(&mut f, &format!("101/task/{tid}/syscall"), call.as_bytes());
        let ns = if tid == 103 {
            "103\t7"
        } else {
            &tid.to_string()
        };
        file(
            &mut f,
            &format!("101/task/{tid}/status"),
            format!("Name:\t{comm}\nNSpid:\t{ns}\n").as_bytes(),
        );
    }
    file(
        &mut f,
        "101/task/101/stack",
        b"[<0>] futex_wait_queue+0x60/0x90\n[<0>] __x64_sys_futex+0x5e/0x1d0\n",
    );
    f.mem.push(blocked(0x7ffd_1000));
    f.mem.push(blocked(0x7ffc_1000));
    f.mem.push(stack(0x7ffb_1000, &[(0, BIAS + 0x1415)]));
    f
}

fn tenant() -> ThreadInfo {
    ThreadInfo {
        pid: 1,
        tid: 1,
        host_tid: 7,
        comm: "sh".to_owned(),
        in_application: false,
        waiting: true,
        call: Some(61),
        enters: 3,
    }
}

/// A thread of the fake: ID, name, state, ticks and its `syscall` line.
type Task<'a> = (i32, &'a str, &'a str, (u64, u64), String);

const BLOCKED_FRAMES: &str = "  frame +0x1225 std::sys::pal::unix::futex::futex_wait+0x25
  frame +0x1125 std::sys::sync::mutex::futex::Mutex::lock_contended+0x25
  frame +0x1415 agentrun_sentry::worker::run+0x15
";

#[test]
fn a_sentry_with_threads_blocked_on_a_static_mutex() {
    let exe = build(&sentry_spec(true, 0xab));
    let f = sentry(exe);
    let text = dump(&f, 100, &[tenant()], None).unwrap();
    let want = format!(
        "sentry 101 binary /tools/agentrun-sentry build-id {id} base 0x55550000

thread 101 agentrun-sentry state S cpu 120 ms host-call 202 futex 0x55553810 pc +0x1302 syscall+0x2
  kernel futex_wait_queue+0x60/0x90
  kernel __x64_sys_futex+0x5e/0x1d0
{BLOCKED_FRAMES}
thread 103 worker sentry-tid 7 state R cpu 0 ms running
  tenant pid 1 tid 1 sh waiting for the tenant call 61

thread 104 worker state S cpu 10 ms host-call 202 futex 0x55553810 pc +0x1302 syscall+0x2
{BLOCKED_FRAMES}
thread 105 poller state S cpu 0 ms host-call 7 pc +0x1302 syscall+0x2
  (the stack cannot be read)

thread 106 lost state S cpu 0 ms host-call 7 pc +0x1600
  frame +0x1415 agentrun_sentry::worker::run+0x15
  scan +0x1415 agentrun_sentry::worker::run+0x15

locks waited for
lock 0x55553810 agentrun_sentry::TABLE+0x10: 2 threads
  thread 101 from agentrun_sentry::worker::run
  thread 104 from agentrun_sentry::worker::run
",
        id = "ab".repeat(20)
    );
    assert_eq!(text, want);
}

#[test]
fn a_binary_with_no_symbol_table_prints_offsets() {
    let f = sentry(build(&sentry_spec(false, 0xab)));
    let text = dump(&f, 101, &[], None).unwrap();
    let first = text.lines().next().unwrap();
    assert!(first.ends_with("base 0x55550000 (no symbols)"), "{first}");
    assert!(text.contains("\n  frame +0x1225\n  frame +0x1125\n  frame +0x1415\n"));
    // With no names, no lock is known.
    assert!(text.ends_with("locks waited for\n"));
}

#[test]
fn symbols_from_a_file_of_the_same_build() {
    let f = sentry(build(&sentry_spec(false, 0xab)));
    let symbols = build(&sentry_spec(true, 0xab));
    let text = dump(&f, 101, &[], Some(&symbols)).unwrap();
    assert!(!text.lines().next().unwrap().contains("(no symbols)"));
    assert!(text.contains(BLOCKED_FRAMES));
    let other = build(&sentry_spec(true, 0xcd));
    let e = dump(&f, 101, &[], Some(&other)).unwrap_err();
    assert!(matches!(e, Error::SymbolsBuildId { .. }), "{e}");
}

#[test]
fn a_process_with_no_image_mapping_is_refused() {
    let mut f = sentry(build(&sentry_spec(true, 1)));
    f.files.insert("101/maps".to_owned(), b"".to_vec());
    assert!(matches!(
        dump(&f, 101, &[], None).unwrap_err(),
        Error::NoImage { .. }
    ));
    f.files.remove("101/exe");
    assert!(matches!(
        dump(&f, 101, &[], None).unwrap_err(),
        Error::DumpRead { .. }
    ));
}

#[test]
fn the_waiter_names_its_one_sentry_child() {
    let f = sentry(Vec::new());
    assert_eq!(resolve(&f, 100), 101);
    // The sentry names itself.
    assert_eq!(resolve(&f, 101), 101);
    // Where the kernel keeps no children list, the parents of every process.
    let mut g = sentry(Vec::new());
    g.files.remove("100/task/100/children");
    g.files
        .insert("101/stat".to_owned(), stat(101, "a (b) c", "S", (0, 0)));
    g.files.insert(
        "102/stat".to_owned(),
        stat(102, "agentrun-sentry", "S", (0, 0)),
    );
    assert_eq!(resolve(&g, 100), 101);
    // Two candidates: the pid itself.
    let mut h = sentry(Vec::new());
    h.files
        .insert("102/cmdline".to_owned(), b"agentrun-sentry\0".to_vec());
    assert_eq!(resolve(&h, 100), 100);
    // Another executable is no sentry.
    let mut i = sentry(Vec::new());
    i.ids.insert("101/exe".to_owned(), (1, 1));
    assert_eq!(resolve(&i, 100), 100);
}

#[test]
fn tenant_places() {
    let mut t = tenant();
    assert_eq!(tenant_place(&t), "waiting for the tenant");
    t.in_application = true;
    assert_eq!(tenant_place(&t), "in its application");
    t.in_application = false;
    t.waiting = false;
    assert_eq!(tenant_place(&t), "in the sentry");
}

#[test]
fn lock_code_names() {
    assert!(is_contended_lock(
        "std::sys::sync::mutex::futex::Mutex::lock_contended"
    ));
    assert!(is_contended_lock(
        "std::sys::sync::rwlock::futex::RwLock::write_contended"
    ));
    assert!(!is_contended_lock("app::lock_contended"));
    assert!(is_lock_code("std::sys::pal::unix::futex::futex_wait"));
    assert!(is_lock_code("<std::sync::poison::mutex::Mutex<T>>::lock"));
    assert!(!is_lock_code("agentrun_sentry::worker::run"));
}

#[cfg(not(target_os = "linux"))]
#[test]
fn another_host_refuses_the_dump() {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let e = run(&DumpOptions::default(), &mut out, &mut err).unwrap_err();
    assert!(matches!(e, Error::Unsupported { .. }));
}
