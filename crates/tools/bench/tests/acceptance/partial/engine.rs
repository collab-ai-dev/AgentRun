//! v05.partial-writes cases (a), (b), (c) and (f), at the copy-on-write engine with a real process
//! death. A guest reaches none of them: every drive advertises 4096-byte blocks, so the guest never
//! issues (a) or (f); the guest holds no unmounted writable raw drive; and a kill point compiled
//! into the engine would put a call on every guest write.
//!
//! For each case and each `k` the acceptance binary runs again as a child
//! (`AGENTRUN_ACCEPTANCE_V05_STEP=<case>:<k>`, its disk under `AGENTRUN_ACCEPTANCE_V05_DIR`). The
//! child's I/O wrapper sends it `SIGKILL` before its k-th write, punch, allocate or sync, or right
//! after the change when it makes fewer calls; `k` 0 runs the change whole and records its calls.
//! After each death the parent reopens the writer and checks every block's owner and every byte
//! against what the completed calls decided, then finishes the change and, for (a) and (b),
//! compares the sealed file with the worked example's vector.
//!
//! The disk is V05's: 1 MiB (256 blocks, `payload_offset` 12288) over a raw base of `0x11`, and
//! for (b) a sealed parent that owns blocks 0 and 1 as `data` over `0x5a`. Offsets 4196 and 100
//! are not sector-aligned and no virtio-blk request carries them: the engine refuses them with the
//! disk unchanged, and each change then runs at the first sector offset of the same block, which
//! keeps its shape: (a) 512 bytes at 4096 + 512, (f) 4096 bytes at 512, both edges partial.

use std::fs::File;
use std::os::unix::fs::{MetadataExt as _, symlink};
use std::os::unix::process::ExitStatusExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use agentrun_cow::delta::{
    BLOCK, DeltaHeader, DeltaLayout, FlushPolicy, ParentKind, PartKind, PayloadCache,
};
use agentrun_cow::{
    CowEngine, EngineError, EngineOptions, EngineRequest, FileIo, FileRole, IoFactory, Ownership,
    PositionalIo,
};
use parking_lot::Mutex;

/// The case and the call a child dies before.
const STEP: &str = "AGENTRUN_ACCEPTANCE_V05_STEP";
/// The directory of the child's disk.
const DIR: &str = "AGENTRUN_ACCEPTANCE_V05_DIR";

const SIZE: u64 = 1 << 20;
const B: u64 = BLOCK;
const B_LEN: usize = BLOCK as usize;
/// Every byte of the raw base of (a), (c) and (f).
const BASE_BYTE: u8 = 0x11;
/// Every byte of (b)'s parent and of the base under it.
const PARENT_BYTE: u8 = 0x5a;
/// Every byte of the block (c)'s writer owns before its zero.
const OWN_BYTE: u8 = 0x77;
/// The bytes (a) writes.
const WRITTEN: u8 = 0xAB;
/// (a)'s write: its sector-aligned offset and length, inside block 1.
const A_AT: u64 = B + 512;
const A_LEN: u64 = 512;
/// (f)'s zero: 4096 bytes at 512, over blocks 0 and 1.
const F_AT: u64 = 512;
const F_LEN: u64 = B;
/// The block (c)'s zero runs on.
const C_BLOCK: u64 = 2;

const BASE: &str = "base.raw";
const PARENT: &str = "parent.delta";
const WRITER: &str = "drive.cow";
const DRIVE: &str = "drive";
/// The calls a whole run of a change made, one per line.
const CALLS: &str = "calls";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Case {
    /// A partial write over an inherited block.
    A,
    /// A discard over a sealed parent's data.
    B,
    /// A zero over the writer's own data.
    C,
    /// A zero whose edges are partial blocks.
    F,
}

impl Case {
    const ALL: [Case; 4] = [Case::A, Case::B, Case::C, Case::F];

    const fn name(self) -> &'static str {
        match self {
            Case::A => "a",
            Case::B => "b",
            Case::C => "c",
            Case::F => "f",
        }
    }

    fn parse(name: &str) -> Option<Case> {
        Case::ALL.into_iter().find(|case| case.name() == name)
    }

    /// The byte every block below the writer holds.
    const fn below(self) -> u8 {
        match self {
            Case::B => PARENT_BYTE,
            _ => BASE_BYTE,
        }
    }

    /// The change the child runs, then a flush.
    fn change(self, engine: &mut CowEngine) -> Result<(), String> {
        match self {
            Case::A => engine.write(A_AT, &[WRITTEN; A_LEN as usize]).map(drop),
            Case::B => engine.discard(0, 2 * B).map(drop),
            Case::C => engine.discard(C_BLOCK * B, B).map(drop),
            Case::F => engine
                .execute(EngineRequest::WriteZeroes {
                    offset: F_AT,
                    len: F_LEN,
                })
                .map(drop),
        }
        .map_err(|error| format!("({}) the change: {error}", self.name()))?;
        engine
            .flush()
            .map_err(|error| format!("({}) the flush: {error}", self.name()))
    }

    /// The request at the case's unaligned offset, which the engine must refuse.
    fn unaligned(self, engine: &mut CowEngine) -> Option<Result<u64, EngineError>> {
        match self {
            Case::A => Some(engine.write(4196, &[WRITTEN; 512])),
            Case::F => Some(engine.execute(EngineRequest::WriteZeroes {
                offset: 100,
                len: B,
            })),
            Case::B | Case::C => None,
        }
    }
}

/// A call the engine made on one of its files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Write,
    Punch,
    Allocate,
    Sync,
}

impl Kind {
    const fn name(self) -> &'static str {
        match self {
            Kind::Write => "write",
            Kind::Punch => "punch",
            Kind::Allocate => "allocate",
            Kind::Sync => "sync",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Call {
    kind: Kind,
    offset: u64,
    len: u64,
    /// A write's first byte: a map write's ownership.
    first: Option<u8>,
}

impl Call {
    fn line(&self) -> String {
        let first = self
            .first
            .map_or_else(|| "-".to_owned(), |byte| byte.to_string());
        format!("{} {} {} {first}", self.kind.name(), self.offset, self.len)
    }

    fn parse(line: &str) -> Option<Call> {
        let mut words = line.split_whitespace();
        let kind = match words.next()? {
            "write" => Kind::Write,
            "punch" => Kind::Punch,
            "allocate" => Kind::Allocate,
            "sync" => Kind::Sync,
            _ => return None,
        };
        let offset = words.next()?.parse().ok()?;
        let len = words.next()?.parse().ok()?;
        let first = match words.next()? {
            "-" => None,
            byte => Some(byte.parse().ok()?),
        };
        Some(Call {
            kind,
            offset,
            len,
            first,
        })
    }

    /// The payload blocks the call's file range covers.
    fn payload_blocks(&self, layout: &DeltaLayout) -> std::ops::Range<u64> {
        if self.offset < layout.payload_offset {
            return 0..0;
        }
        let start = (self.offset - layout.payload_offset) / B;
        let end = (self.offset + self.len - layout.payload_offset).div_ceil(B);
        start..end
    }

    /// Whether the call writes block `block`'s payload.
    fn writes_payload_of(&self, layout: &DeltaLayout, block: u64) -> bool {
        self.kind == Kind::Write && self.payload_blocks(layout).contains(&block)
    }

    /// Whether the call punches block `block`'s payload.
    fn punches(&self, layout: &DeltaLayout, block: u64) -> bool {
        self.kind == Kind::Punch && self.payload_blocks(layout).contains(&block)
    }

    /// Whether the call writes block `block`'s map byte as `owner`.
    fn maps(&self, layout: &DeltaLayout, block: u64, owner: Ownership) -> bool {
        let map = layout.map_offset()..layout.crc_offset();
        self.kind == Kind::Write
            && map.contains(&self.offset)
            && (self.offset - layout.map_offset()..self.offset - layout.map_offset() + self.len)
                .contains(&block)
            && self.first == Some(owner.as_byte())
    }
}

/// The child's count of its calls: it dies before call `kill_before` (1-based; 0 never).
#[derive(Debug, Default)]
struct Counter {
    armed: AtomicBool,
    kill_before: u64,
    calls: AtomicU64,
    log: Mutex<Vec<Call>>,
}

impl Counter {
    fn before(&self, call: Call) {
        if !self.armed.load(Ordering::Acquire) {
            return;
        }
        let n = self.calls.fetch_add(1, Ordering::AcqRel) + 1;
        if n == self.kill_before {
            die();
        }
        self.log.lock().push(call);
    }
}

/// A `SIGKILL` of this process: nothing after it runs, as in a VMM the host killed.
fn die() -> ! {
    let _ = rustix::process::kill_process(rustix::process::getpid(), rustix::process::Signal::KILL);
    std::process::abort()
}

/// The child's I/O: each call counted, and the child killed before its k-th.
#[derive(Debug)]
struct Counted {
    inner: PositionalIo,
    counter: Arc<Counter>,
}

impl FileIo for Counted {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
        self.inner.read_at(buf, offset)
    }

    fn write_at(&self, buf: &[u8], offset: u64) -> std::io::Result<usize> {
        self.counter.before(Call {
            kind: Kind::Write,
            offset,
            len: buf.len() as u64,
            first: buf.first().copied(),
        });
        self.inner.write_at(buf, offset)
    }

    fn punch_hole(&self, offset: u64, len: u64) -> std::io::Result<()> {
        self.counter.before(Call {
            kind: Kind::Punch,
            offset,
            len,
            first: None,
        });
        self.inner.punch_hole(offset, len)
    }

    fn allocate(&self, offset: u64, len: u64) -> std::io::Result<()> {
        self.counter.before(Call {
            kind: Kind::Allocate,
            offset,
            len,
            first: None,
        });
        self.inner.allocate(offset, len)
    }

    fn sync_data(&self) -> std::io::Result<()> {
        self.counter.before(Call {
            kind: Kind::Sync,
            offset: 0,
            len: 0,
            first: None,
        });
        self.inner.sync_data()
    }
}

#[derive(Debug)]
struct CountingFactory(Arc<Counter>);

impl IoFactory for CountingFactory {
    fn wrap(&self, file: File, _role: FileRole) -> Arc<dyn FileIo> {
        Arc::new(Counted {
            inner: PositionalIo::new(file),
            counter: self.0.clone(),
        })
    }
}

/// In a child the harness started for a step: runs the step and answers its exit code; `None`
/// in every other run of the binary.
pub fn step_from_env() -> Option<i32> {
    let step = std::env::var(STEP).ok()?;
    Some(match run_step(&step) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("v05 step {step}: {error}");
            1
        }
    })
}

fn run_step(step: &str) -> Result<(), String> {
    let (case, k) = step.split_once(':').ok_or("a step is `<case>:<k>`")?;
    let case = Case::parse(case).ok_or_else(|| format!("no case `{case}`"))?;
    let kill_before: u64 = k.parse().map_err(|_| format!("k `{k}` is no number"))?;
    let dir = PathBuf::from(std::env::var(DIR).map_err(|_| format!("{DIR} is not set"))?);
    let counter = Arc::new(Counter {
        kill_before,
        ..Counter::default()
    });
    let mut engine = CowEngine::open(
        &dir.join(DRIVE),
        EngineOptions {
            factory: Arc::new(CountingFactory(counter.clone())),
            ..EngineOptions::default()
        },
    )
    .map_err(|error| format!("open the writer: {error}"))?;
    counter.armed.store(true, Ordering::Release);
    case.change(&mut engine)?;
    if kill_before > 0 {
        // Fewer calls than k: the death comes after the change's last call.
        die();
    }
    counter.armed.store(false, Ordering::Release);
    let lines: Vec<String> = counter.log.lock().iter().map(Call::line).collect();
    std::fs::write(dir.join(CALLS), lines.join("\n"))
        .map_err(|error| format!("record the calls: {error}"))
}

fn writer_header(parent_kind: ParentKind, parent: &str) -> DeltaHeader {
    DeltaHeader {
        size: SIZE,
        sealed: false,
        parent_kind,
        parent_name: parent.to_owned(),
        flush_policy: FlushPolicy::Order,
        payload_cache: PayloadCache::Direct,
        level: 0,
        part_kind: PartKind::Payload,
        allocate_ahead: 0,
        rebase: false,
        remote: None,
    }
}

fn open(path: &Path) -> Result<CowEngine, String> {
    CowEngine::open(path, EngineOptions::default())
        .map_err(|error| format!("open {}: {error}", path.display()))
}

/// Lays V05's disk out for `case` in `dir`, afresh.
fn lay_out(dir: &Path, case: Case) -> Result<(), String> {
    let io = |what: &str| {
        let what = what.to_owned();
        move |error: std::io::Error| format!("{what}: {error}")
    };
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(io("the disk's directory"))?;
    std::fs::write(dir.join(BASE), vec![case.below(); SIZE as usize]).map_err(io("the base"))?;
    let new_delta = |name: &str, header: &DeltaHeader| {
        agentrun_cow::file::create_delta(&dir.join(name), header)
            .map(drop)
            .map_err(|error| format!("create {name}: {error}"))
    };
    if case == Case::B {
        // The sealed parent: a delta over the base that owns blocks 0 and 1 as data.
        new_delta(PARENT, &writer_header(ParentKind::RawFile, BASE))?;
        let link = dir.join("parent-drive");
        symlink(dir.join(PARENT), &link).map_err(io("link the parent"))?;
        let mut parent = open(&link)?;
        parent
            .write(0, &[PARENT_BYTE; 2 * B_LEN])
            .map_err(|error| format!("write the parent: {error}"))?;
        parent
            .seal()
            .map_err(|error| format!("seal the parent: {error}"))?;
        drop(parent);
        std::fs::remove_file(&link).map_err(io("unlink the parent"))?;
        // The chain index a writer over a sealed parent attaches: the parent owns blocks 0 and
        // 1, the base the rest.
        let inode = std::fs::metadata(dir.join(PARENT))
            .map_err(io("stat the parent"))?
            .ino();
        let mut owners = vec![0u8; DeltaLayout::new(SIZE).blocks as usize];
        owners[..2].fill(1);
        let index = agentrun_cow::ChainIndex::encode(SIZE, &[inode], &owners)
            .map_err(|error| format!("encode the parent's chain index: {error}"))?;
        std::fs::write(dir.join(format!("{PARENT}.index")), index)
            .map_err(io("write the parent's chain index"))?;
        new_delta(WRITER, &writer_header(ParentKind::SealedDelta, PARENT))?;
    } else {
        new_delta(WRITER, &writer_header(ParentKind::RawFile, BASE))?;
    }
    symlink(dir.join(WRITER), dir.join(DRIVE)).map_err(io("link the writer"))?;
    if case == Case::C {
        let mut engine = open(&dir.join(DRIVE))?;
        engine
            .write(C_BLOCK * B, &[OWN_BYTE; B_LEN])
            .map_err(|error| format!("(c) the writer's own data: {error}"))?;
        engine
            .flush()
            .map_err(|error| format!("(c) flush the writer's own data: {error}"))?;
    }
    Ok(())
}

/// What a reopen of the writer must read: each block's owner, and every byte.
struct Expected {
    owners: Vec<Ownership>,
    image: Vec<u8>,
}

/// What `done`, the calls of `case`'s change that completed, decided.
fn expected(case: Case, done: &[Call]) -> Expected {
    let layout = DeltaLayout::new(SIZE);
    let blocks = layout.blocks as usize;
    let mut owners = vec![Ownership::Inherit; blocks];
    let mut image = vec![case.below(); SIZE as usize];
    // A data write is decided by its payload's write, or by its map write where the map
    // records data writes too.
    let data_decided = |block: u64| {
        done.iter().any(|call| {
            if agentrun_cow::file::RECORDS_DATA {
                call.maps(&layout, block, Ownership::Data)
            } else {
                call.writes_payload_of(&layout, block)
            }
        })
    };
    let span = |block: u64| (block * B) as usize..((block + 1) * B) as usize;
    match case {
        Case::A => {
            if data_decided(1) {
                owners[1] = Ownership::Data;
                image[A_AT as usize..(A_AT + A_LEN) as usize].fill(WRITTEN);
            }
        }
        Case::B => {
            for block in 0..2 {
                if done
                    .iter()
                    .any(|call| call.maps(&layout, block, Ownership::Zero))
                {
                    owners[block as usize] = Ownership::Zero;
                    image[span(block)].fill(0);
                }
            }
        }
        Case::C => {
            // Owned before the change; zero once its payload is punched. A death between the
            // map write and the punch leaves the allocation, which the rebuild reads as data:
            // the zero was never acknowledged.
            if done.iter().any(|call| call.punches(&layout, C_BLOCK)) {
                owners[C_BLOCK as usize] = Ownership::Zero;
                image[span(C_BLOCK)].fill(0);
            } else {
                owners[C_BLOCK as usize] = Ownership::Data;
                image[span(C_BLOCK)].fill(OWN_BYTE);
            }
        }
        Case::F => {
            for block in 0..2 {
                if data_decided(block) {
                    owners[block as usize] = Ownership::Data;
                    let range = span(block);
                    let start = range.start.max(F_AT as usize);
                    let end = range.end.min((F_AT + F_LEN) as usize);
                    image[start..end].fill(0);
                }
            }
        }
    }
    Expected { owners, image }
}

/// Reopens the writer and checks it reads what `done` decided.
fn check(dir: &Path, case: Case, when: &str, done: &[Call]) -> Result<CowEngine, String> {
    let name = case.name();
    let mut engine = open(&dir.join(DRIVE))?;
    let want = expected(case, done);
    for (block, owner) in want.owners.iter().enumerate() {
        let got = engine.ownership(block as u64);
        if got != *owner {
            return Err(format!(
                "({name}) {when}: block {block} is {got:?}, not {owner:?}"
            ));
        }
    }
    let mut image = vec![0u8; SIZE as usize];
    engine
        .read(0, &mut image)
        .map_err(|error| format!("({name}) {when}: the read: {error}"))?;
    if let Some(at) = image.iter().zip(&want.image).position(|(a, b)| a != b) {
        return Err(format!(
            "({name}) {when}: byte {at} reads {:#04x}, not {:#04x}",
            image[at], want.image[at]
        ));
    }
    Ok(engine)
}

/// The vector of a worked example, assembled: its segments over zeros.
fn vector_file(name: &str) -> Result<Vec<u8>, String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/vectors/disk")
        .join(name);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let vector: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{name}: {e}"))?;
    let length = vector["file_length"].as_u64().ok_or("no file_length")?;
    let mut file = vec![0u8; length as usize];
    for segment in vector["segments"].as_array().ok_or("no segments")? {
        let offset = segment["offset"]
            .as_u64()
            .ok_or("a segment names no offset")? as usize;
        let bytes = hex::decode(segment["hex"].as_str().ok_or("a segment holds no hex")?)
            .map_err(|e| format!("{name}: {e}"))?;
        file.get_mut(offset..offset + bytes.len())
            .ok_or("a segment lies past the file")?
            .copy_from_slice(&bytes);
    }
    Ok(file)
}

/// Finishes `case`'s change on the reopened writer where its death left it unfinished, and
/// checks the finished disk; seals (a) and (b) and compares them with their vectors.
fn finish(
    dir: &Path,
    case: Case,
    when: &str,
    mut engine: CowEngine,
    done: &[Call],
    all: &[Call],
) -> Result<(), String> {
    let name = case.name();
    if done.len() < all.len() {
        case.change(&mut engine)?;
    }
    drop(engine);
    let engine = check(dir, case, &format!("{when}, finished"), all)?;
    let (vector, header_map_crcs) = match case {
        Case::A => ("partial-write.valid.json", true),
        Case::B => ("zero-over-data.valid.json", false),
        Case::C | Case::F => return Ok(()),
    };
    let mut engine = engine;
    engine
        .seal()
        .map_err(|error| format!("({name}) {when}: the seal: {error}"))?;
    drop(engine);
    let sealed =
        std::fs::read(dir.join(WRITER)).map_err(|e| format!("({name}) the sealed file: {e}"))?;
    let want = vector_file(vector)?;
    // (a) merges at another offset than the example's 4196: its payload differs, and its
    // header, map and map CRCs must not; (b) holds no payload and equals its example.
    let compared = if header_map_crcs {
        DeltaLayout::new(SIZE).payload_offset as usize
    } else {
        want.len()
    };
    if sealed.len() != want.len() {
        return Err(format!(
            "({name}) {when}: the sealed file is {} bytes, not {}",
            sealed.len(),
            want.len()
        ));
    }
    if let Some(at) = sealed[..compared]
        .iter()
        .zip(&want[..compared])
        .position(|(a, b)| a != b)
    {
        return Err(format!(
            "({name}) {when}: the sealed file differs from {vector} at byte {at}"
        ));
    }
    Ok(())
}

/// Runs `case`'s change in a child that dies before call `k`; answers its stderr on a wrong end.
fn child(dir: &Path, case: Case, k: u64) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("the acceptance binary: {e}"))?;
    let output = Command::new(exe)
        .env(STEP, format!("{}:{k}", case.name()))
        .env(DIR, dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("({}) start the child: {e}", case.name()))?;
    let ended = if k == 0 {
        output.status.success()
    } else {
        output.status.signal() == Some(rustix::process::Signal::KILL.as_raw())
    };
    if ended {
        Ok(())
    } else {
        Err(format!(
            "({}) the child of k {k} ended {}: {}",
            case.name(),
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

/// What a whole run of `case`'s change must have called.
fn check_calls(case: Case, calls: &[Call]) -> Result<(), String> {
    let layout = DeltaLayout::new(SIZE);
    let listed = || calls.iter().map(Call::line).collect::<Vec<_>>().join(", ");
    match case {
        Case::A if !agentrun_cow::file::RECORDS_DATA => {
            if !calls.iter().any(|call| call.writes_payload_of(&layout, 1)) {
                return Err(format!(
                    "(a) the change wrote no payload of block 1: {}",
                    listed()
                ));
            }
        }
        Case::A => {}
        Case::B => {
            let only = [Call {
                kind: Kind::Write,
                offset: layout.map_offset(),
                len: 2,
                first: Some(Ownership::Zero.as_byte()),
            }];
            if calls != only {
                return Err(format!(
                    "(b) the change's only call is not the 2-byte map write: {}",
                    listed()
                ));
            }
        }
        Case::C => {
            let mapped = calls
                .iter()
                .position(|call| call.maps(&layout, C_BLOCK, Ownership::Zero));
            let punched = calls.iter().position(|call| call.punches(&layout, C_BLOCK));
            match (mapped, punched) {
                (Some(map), Some(punch)) if map < punch => {}
                _ => {
                    return Err(format!(
                        "(c) the change does not write the map before it punches: {}",
                        listed()
                    ));
                }
            }
        }
        Case::F => {
            for block in 0..2 {
                if !agentrun_cow::file::RECORDS_DATA
                    && !calls
                        .iter()
                        .any(|call| call.writes_payload_of(&layout, block))
                {
                    return Err(format!(
                        "(f) the change wrote no payload of block {block}: {}",
                        listed()
                    ));
                }
            }
        }
    }
    Ok(())
}

/// One case: the refusal of its unaligned request, a whole run that lists its calls, then a
/// death before each call and one after the last.
fn run_case(dir: &Path, case: Case) -> Result<(), String> {
    let name = case.name();
    lay_out(dir, case)?;
    {
        let mut engine = open(&dir.join(DRIVE))?;
        if let Some(answer) = case.unaligned(&mut engine)
            && !matches!(answer, Err(EngineError::Request { .. }))
        {
            return Err(format!(
                "({name}) the request at an unaligned offset answered {answer:?}"
            ));
        }
    }
    check(dir, case, "after the unaligned request", &[])?;
    child(dir, case, 0)?;
    let text =
        std::fs::read_to_string(dir.join(CALLS)).map_err(|e| format!("({name}) the calls: {e}"))?;
    let calls: Vec<Call> = text.lines().filter_map(Call::parse).collect();
    check_calls(case, &calls)?;
    for k in 1..=calls.len() as u64 + 1 {
        lay_out(dir, case)?;
        child(dir, case, k)?;
        let done = &calls[..(k as usize - 1).min(calls.len())];
        let when = match calls.get(k as usize - 1) {
            Some(call) => format!("killed before {}", call.line()),
            None => "killed after the last call".to_owned(),
        };
        let engine = check(dir, case, &when, done)?;
        finish(dir, case, &when, engine, done, &calls)?;
    }
    Ok(())
}

/// Runs (a), (b), (c) and (f) on disks under `dir`; answers their faults.
pub fn cases(dir: &Path) -> Vec<String> {
    let faults: Vec<String> = Case::ALL
        .into_iter()
        .filter_map(|case| run_case(&dir.join(case.name()), case).err())
        .collect();
    let _ = std::fs::remove_dir_all(dir);
    faults
}
