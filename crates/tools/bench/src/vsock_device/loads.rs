//! The loads: what guests put on a vsock device, one after the other on one guest. Each says what
//! moved, how long it took, how many interrupts the guest took and how many descriptors the VMM
//! held, and what was wrong.

use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use agentrun_bench::head::{Figures, Metrics};
use agentrun_bench::levels::error::Result;
use agentrun_bench::stats::Summary;
use clap::ValueEnum;
use serde::Serialize;

use crate::guest::{Ask, Counting, Counts, Guest, broken};
use crate::vmm::{PORT, Vmm, failed};

/// The connections that a device takes at once.
const DEVICE_TAKES: usize = 1_023;
/// How long a device has to let go of what a load left: a connection that one side ended is given
/// two seconds by the device itself.
const SETTLED: Duration = Duration::from_secs(10);
/// The bytes of a message of an echo.
const MESSAGE: usize = 64;
/// The threads that end streams at once.
const ENDING: usize = 32;

/// Moves the bytes of one stream and says how many.
type Mover = fn(&Guest, Ask) -> Result<u64>;

/// A load.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Load {
    /// One stream's messages, each answered before the next.
    Echo,
    /// A message on each of many streams, round after round.
    EchoMany,
    /// Messages on many streams that all reach the device at once.
    Burst,
    /// Many streams that stand, and then end.
    Stand,
    /// As many streams as the device takes, and one more.
    Limit,
    /// Bytes to the guest, over one stream and over four.
    Up,
    UpFour,
    /// Bytes from the guest, over one stream and over four.
    Down,
    DownFour,
    /// Messages beside four streams that move bytes both ways.
    Beside,
    /// Messages beside streams whose guest reads nothing for a time.
    Full,
    /// Streams that the host ends first, once it wrote all.
    HostEnds,
    /// Streams that the guest ends first; the host still writes.
    GuestEnds,
    /// Streams that the guest closes with the host's bytes unread.
    GuestCloses,
    /// Streams that the host closes while the guest writes.
    HostCloses,
    /// Dials of a port that nobody serves.
    Nobody,
}

/// How much of each load there is, and what it may cost.
#[derive(Clone, Debug, clap::Args)]
pub(crate) struct Plan {
    /// The loads to play, in this order; all of them where none is named.
    #[arg(long, value_enum, value_delimiter = ',')]
    pub(crate) loads: Vec<Load>,
    /// The streams of a load of many.
    #[arg(long, default_value_t = 256)]
    pub(crate) streams: usize,
    /// The messages of a stream.
    #[arg(long, default_value_t = 20)]
    pub(crate) rounds: usize,
    /// The MiB that a stream moves.
    #[arg(long, default_value_t = 64)]
    pub(crate) mib: u64,
    /// The longest that a message may take beside streams that move bytes or stand full.
    #[arg(long, default_value_t = 500)]
    pub(crate) slowest_ms: u64,
    /// The most interrupts for messages that reach the device at once on all streams.
    #[arg(long, default_value_t = 16)]
    pub(crate) burst_interrupts: u64,
}

impl Plan {
    pub(crate) fn loads(&self) -> Vec<Load> {
        if self.loads.is_empty() {
            return Load::value_variants().to_vec();
        }
        self.loads.clone()
    }
}

/// What a load did.
#[derive(Debug, Default)]
struct Did {
    streams: usize,
    bytes: u64,
    /// The time of each message, round or stream.
    each: Vec<Duration>,
    /// The interrupts, where not all of the load's count.
    interrupts: Option<(u64, u64)>,
    /// The most descriptors that the VMM held, where the load looked.
    descriptors: Option<usize>,
    wrong: Vec<String>,
}

impl Did {
    fn moved(streams: usize, bytes: u64, each: Vec<Duration>) -> Self {
        Did {
            streams,
            bytes,
            each,
            ..Did::default()
        }
    }

    fn within(mut self, slowest_ms: u64) -> Self {
        let slowest = self.each.iter().max().copied().unwrap_or_default();
        if slowest > Duration::from_millis(slowest_ms) {
            self.wrong.push(format!(
                "a message took {} ms, and {slowest_ms} are allowed",
                slowest.as_millis()
            ));
        }
        self
    }
}

/// What a load did, as the report tells it.
#[derive(Clone, Debug, Serialize)]
pub(crate) struct Told {
    pub(crate) load: Load,
    pub(crate) streams: usize,
    pub(crate) bytes: u64,
    pub(crate) millis: f64,
    /// The time of each message, round or stream, in microseconds.
    pub(crate) micros: Option<Summary>,
    /// The interrupts that the guest took for the device's receive queue.
    pub(crate) received_interrupts: u64,
    /// The interrupts that the guest took for the device's transmit queue.
    pub(crate) sent_interrupts: u64,
    /// The descriptors that the VMM held before the load.
    pub(crate) descriptors_before: usize,
    /// The most that it was seen to hold.
    pub(crate) descriptors_most: usize,
    /// What was not as it has to be; nothing where the load passed.
    pub(crate) wrong: Vec<String>,
}

impl Figures for Told {
    fn figures(&self, metrics: &mut Metrics) {
        let name = serde_json::to_value(self.load).unwrap_or_default();
        let name = name.as_str().unwrap_or_default();
        metrics.lower(format!("{name}/ms"), Some(self.millis), "ms");
        let interrupts = self.received_interrupts + self.sent_interrupts;
        metrics.lower(
            format!("{name}/interrupts"),
            Some(interrupts as f64),
            "interrupts",
        );
        let micros = self.micros.as_ref();
        metrics.lower(format!("{name}/p50"), micros.map(|of| of.p50), "us");
        metrics.lower(format!("{name}/max"), micros.map(|of| of.max), "us");
        if matches!(
            self.load,
            Load::Up | Load::UpFour | Load::Down | Load::DownFour
        ) {
            let mib = self.bytes as f64 / f64::from(1 << 20);
            metrics.higher(
                format!("{name}/mib_per_s"),
                Some(mib * 1e3 / self.millis),
                "MiB/s",
            );
        }
    }
}

/// Plays the loads of a plan on one guest.
pub(crate) struct Player<'a> {
    vmm: &'a mut Vmm,
    guest: Guest,
    counting: Counting,
    plan: &'a Plan,
}

fn io_failed(error: io::Error) -> agentrun_bench::levels::error::LevelsError {
    failed("a stream", error)
}

impl<'a> Player<'a> {
    /// A player on the guest of `vmm`, once it serves.
    pub(crate) fn on(vmm: &'a mut Vmm, plan: &'a Plan) -> Result<Self> {
        let guest = Guest::behind(vmm.socket());
        let counting = guest.once_up(vmm)?;
        Ok(Player {
            vmm,
            guest,
            counting,
            plan,
        })
    }

    /// Plays one load. A stream that fails is what was wrong with it; a VMM that ended ends the run.
    pub(crate) fn play(&mut self, load: Load) -> Result<Told> {
        let (before, descriptors) = self.at_rest()?;
        let began = Instant::now();
        let did = self.run(load);
        let millis = began.elapsed().as_secs_f64() * 1e3;
        if !self.vmm.runs() {
            return Err(failed("the VMM ended in a load", self.vmm.log()));
        }
        let mut did = did.unwrap_or_else(|error| Did {
            wrong: vec![error.to_string()],
            ..Did::default()
        });
        let after = self.counts()?;
        if let Err(left) = self.settle(descriptors) {
            did.wrong.push(left);
        }
        let (received, sent) = did.interrupts.unwrap_or_else(|| interrupts(before, after));
        let micros: Vec<f64> = did.each.iter().map(|one| one.as_secs_f64() * 1e6).collect();
        Ok(Told {
            load,
            streams: did.streams,
            bytes: did.bytes,
            millis,
            micros: Summary::of(&micros),
            received_interrupts: received,
            sent_interrupts: sent,
            descriptors_before: descriptors,
            descriptors_most: did.descriptors.unwrap_or(descriptors),
            wrong: did.wrong,
        })
    }

    fn counts(&mut self) -> Result<Counts> {
        let vmm = &self.vmm;
        self.counting.read().map_err(|error| {
            let said = vmm.log();
            let last: Vec<&str> = said.lines().rev().take(12).collect();
            let last = last.into_iter().rev().collect::<Vec<_>>().join(" | ");
            failed(
                "the guest's counts",
                format!("{error}; its console: {last}"),
            )
        })
    }

    fn at_rest(&mut self) -> Result<(Counts, usize)> {
        Ok((self.counts()?, self.vmm.descriptors()?))
    }

    /// Waits until the guest has no stream but the one that counts, and the VMM no descriptor more
    /// than `descriptors`; what is left after a time is the load's fault.
    fn settle(&mut self, descriptors: usize) -> std::result::Result<(), String> {
        let deadline = Instant::now() + SETTLED;
        loop {
            let (counts, held) = self.at_rest().map_err(|error| error.to_string())?;
            if counts.open <= 1 && held <= descriptors {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "{} s later the guest has {} streams open and the VMM {held} descriptors, \
                     {descriptors} before",
                    SETTLED.as_secs(),
                    counts.open - 1
                ));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn run(&mut self, load: Load) -> Result<Did> {
        let bytes = self.plan.mib << 20;
        match load {
            Load::Echo => self.echo(1, self.plan.rounds * 50),
            Load::EchoMany => self.echo(self.plan.streams, self.plan.rounds),
            Load::Burst => self.burst(),
            Load::Stand => self.stand(),
            Load::Limit => self.limit(),
            Load::Up => self.bulk(1, Ask::Up(bytes)),
            Load::UpFour => self.bulk(4, Ask::Up(bytes)),
            Load::Down => self.bulk(1, Ask::Down(bytes)),
            Load::DownFour => self.bulk(4, Ask::Down(bytes)),
            Load::Beside => self.beside(bytes),
            Load::Full => self.full(),
            Load::HostEnds => self.ended(host_ends),
            Load::GuestEnds => self.guest_ends(),
            Load::GuestCloses => self.ended(guest_closes),
            Load::HostCloses => self.ended(host_closes),
            Load::Nobody => self.ended(nobody),
        }
    }

    fn open(&self, streams: usize) -> Result<Vec<UnixStream>> {
        let mut open = Vec::with_capacity(streams);
        for _ in 0..streams {
            open.push(self.guest.ask(Ask::Echo).map_err(io_failed)?);
        }
        Ok(open)
    }

    fn echo(&self, streams: usize, rounds: usize) -> Result<Did> {
        let mut open = self.open(streams)?;
        let mut each = Vec::with_capacity(rounds);
        for _ in 0..rounds {
            each.push(round(&mut open).map_err(io_failed)?);
        }
        let bytes = 2 * (streams * rounds * MESSAGE) as u64;
        Ok(Did::moved(streams, bytes, each))
    }

    fn burst(&mut self) -> Result<Did> {
        let streams = self.plan.streams;
        let mut open = self.open(streams)?;
        // Each stream's thread in the guest stands in its read once it has answered.
        round(&mut open).map_err(io_failed)?;
        let before = self.counts()?;
        self.vmm
            .stopped(|| say(&mut open).map_err(io_failed))
            .and_then(|()| hear(&mut open).map_err(io_failed))?;
        let taken = interrupts(before, self.counts()?);
        let mut did = Did::moved(streams, 2 * (streams * MESSAGE) as u64, Vec::new());
        did.interrupts = Some(taken);
        if taken.0 > self.plan.burst_interrupts {
            did.wrong.push(format!(
                "{streams} messages that came at once took {} interrupts, and {} are allowed",
                taken.0, self.plan.burst_interrupts
            ));
        }
        Ok(did)
    }

    fn stand(&self) -> Result<Did> {
        let before = self.vmm.descriptors()?;
        let mut open = self.open(self.plan.streams)?;
        let each = vec![round(&mut open).map_err(io_failed)?];
        let held = self.vmm.descriptors()?;
        let bytes = 2 * (open.len() * MESSAGE) as u64;
        let mut did = Did::moved(open.len(), bytes, each);
        did.descriptors = Some(held);
        if held > before + open.len() {
            did.wrong.push(format!(
                "{} streams took {} descriptors",
                open.len(),
                held - before
            ));
        }
        Ok(did)
    }

    fn limit(&self) -> Result<Did> {
        // One is the stream that counts.
        let mut open = self.open(DEVICE_TAKES - 1)?;
        let mut did = Did::moved(open.len(), 0, Vec::new());
        did.descriptors = Some(self.vmm.descriptors()?);
        if self.guest.dial(PORT).map_err(io_failed)?.is_some() {
            did.wrong
                .push(format!("the device took more than {DEVICE_TAKES} streams"));
        }
        // Those that it has go on, and the place of one that ended is another's.
        round(&mut open).map_err(io_failed)?;
        open.truncate(DEVICE_TAKES - 2);
        let deadline = Instant::now() + SETTLED;
        while self.guest.dial(PORT).map_err(io_failed)?.is_none() {
            if Instant::now() >= deadline {
                did.wrong
                    .push("no stream came in the place of one that ended".to_owned());
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(did)
    }

    fn bulk(&self, streams: usize, ask: Ask) -> Result<Did> {
        let moved = std::thread::scope(|scope| {
            let movers: Vec<_> = (0..streams)
                .map(|_| scope.spawn(|| moves(&self.guest, ask)))
                .collect();
            joined(movers)
        })?;
        Ok(Did::moved(streams, moved.iter().sum(), Vec::new()))
    }

    /// Messages on one stream for as long as `others` are at work.
    fn beside_others(&self, others: &[(Ask, Mover)]) -> Result<Did> {
        let mut open = self.open(1)?;
        let (each, moved) = std::thread::scope(|scope| {
            let movers: Vec<_> = others
                .iter()
                .map(|&(ask, mover)| scope.spawn(move || mover(&self.guest, ask)))
                .collect();
            let mut each = Vec::new();
            while movers.iter().any(|mover| !mover.is_finished()) {
                each.push(round(&mut open).map_err(io_failed)?);
                std::thread::sleep(Duration::from_millis(1));
            }
            Ok((each, joined(movers)?))
        })?;
        let did = Did::moved(1 + others.len(), moved.iter().sum(), each);
        Ok(did.within(self.plan.slowest_ms))
    }

    fn beside(&self, bytes: u64) -> Result<Did> {
        self.beside_others(&[
            (Ask::Up(bytes), moves),
            (Ask::Down(bytes), moves),
            (Ask::Up(bytes), moves),
            (Ask::Down(bytes), moves),
        ])
    }

    fn full(&self) -> Result<Did> {
        let pausing: (Ask, Mover) = (Ask::Pause(1_000), fills);
        self.beside_others(&[pausing; 8])
    }

    /// Ends the plan's streams by `end`, some at once.
    fn ended(&self, end: fn(&Guest) -> Result<u64>) -> Result<Did> {
        let (streams, next) = (self.plan.streams, AtomicUsize::new(0));
        let told = std::thread::scope(|scope| {
            let enders: Vec<_> = (0..ENDING.min(streams))
                .map(|_| {
                    scope.spawn(|| {
                        let mut told = Vec::new();
                        while next.fetch_add(1, Ordering::Relaxed) < streams {
                            let began = Instant::now();
                            let bytes = end(&self.guest)?;
                            told.push((bytes, began.elapsed()));
                        }
                        Ok(told)
                    })
                })
                .collect();
            joined(enders)
        })?;
        let told = told.concat();
        let bytes = told.iter().map(|(bytes, _)| bytes).sum();
        let each = told.into_iter().map(|(_, took)| took).collect();
        Ok(Did::moved(streams, bytes, each))
    }

    fn guest_ends(&mut self) -> Result<Did> {
        let before = self.counts()?.late;
        let mut did = self.ended(guest_ends)?;
        let wanted = (self.plan.streams * MESSAGE) as u64;
        let deadline = Instant::now() + SETTLED;
        loop {
            let late = self.counts()?.late - before;
            if late == wanted {
                return Ok(did);
            }
            if Instant::now() >= deadline {
                did.wrong.push(format!(
                    "the guest got {late} of {wanted} bytes that were written after its end"
                ));
                return Ok(did);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// The interrupts between two counts.
fn interrupts(before: Counts, after: Counts) -> (u64, u64) {
    (after.received - before.received, after.sent - before.sent)
}

fn joined<T>(threads: Vec<std::thread::ScopedJoinHandle<'_, Result<T>>>) -> Result<Vec<T>> {
    threads
        .into_iter()
        .map(|thread| {
            thread
                .join()
                .unwrap_or_else(|_| Err(failed("a stream", "its thread panicked")))
        })
        .collect()
}

fn say(streams: &mut [UnixStream]) -> io::Result<()> {
    for stream in streams {
        stream.write_all(&[0x41; MESSAGE])?;
    }
    Ok(())
}

fn hear(streams: &mut [UnixStream]) -> io::Result<()> {
    for stream in streams {
        let mut back = [0; MESSAGE];
        stream.read_exact(&mut back)?;
        if back != [0x41; MESSAGE] {
            return Err(io::Error::other("another message came back"));
        }
    }
    Ok(())
}

/// A message on each of `streams` and back, and how long all of them took.
fn round(streams: &mut [UnixStream]) -> io::Result<Duration> {
    let began = Instant::now();
    say(streams)?;
    hear(streams)?;
    Ok(began.elapsed())
}

fn write(stream: &mut UnixStream, length: u64) -> io::Result<()> {
    let chunk = vec![0x42; 256 << 10];
    let mut left = length;
    while left > 0 {
        let now = left.min(chunk.len() as u64);
        stream.write_all(&chunk[..now as usize])?;
        left -= now;
    }
    Ok(())
}

/// The bytes until the guest's end of stream.
fn rest(stream: &mut UnixStream) -> io::Result<u64> {
    let mut buffer = vec![0; 256 << 10];
    let mut read = 0;
    loop {
        match stream.read(&mut buffer)? {
            0 => return Ok(read),
            more => read += more as u64,
        }
    }
}

fn number(stream: &mut UnixStream) -> io::Result<u64> {
    let mut bytes = [0; 8];
    stream.read_exact(&mut bytes)?;
    Ok(u64::from_le_bytes(bytes))
}

/// Refuses a stream of which `came` bytes came and `wanted` were written.
fn all(came: u64, wanted: u64) -> Result<u64> {
    if came == wanted {
        return Ok(came);
    }
    Err(failed("a stream", format!("{came} of {wanted} bytes came")))
}

/// Moves the bytes of `ask` over a stream of its own.
fn moves(guest: &Guest, ask: Ask) -> Result<u64> {
    let mut stream = guest.ask(ask).map_err(io_failed)?;
    match ask {
        Ask::Up(bytes) => {
            let came = write(&mut stream, bytes).and_then(|()| number(&mut stream));
            all(came.map_err(io_failed)?, bytes)
        }
        Ask::Down(bytes) => all(rest(&mut stream).map_err(io_failed)?, bytes),
        _ => Ok(0),
    }
}

/// Fills a stream that the guest does not read yet, and ends the host's side.
fn fills(guest: &Guest, ask: Ask) -> Result<u64> {
    /// More than every buffer on the way holds.
    const BYTES: u64 = 4 << 20;
    let mut stream = guest.ask(ask).map_err(io_failed)?;
    let came = write(&mut stream, BYTES)
        .and_then(|()| stream.shutdown(Shutdown::Write))
        .and_then(|()| number(&mut stream));
    all(came.map_err(io_failed)?, BYTES)
}

fn host_ends(guest: &Guest) -> Result<u64> {
    /// Less than the buffers on the way hold: nobody reads while it is written.
    const BYTES: u64 = 48 << 10;
    let mut stream = guest.ask(Ask::Echo).map_err(io_failed)?;
    let came = write(&mut stream, BYTES)
        .and_then(|()| stream.shutdown(Shutdown::Write))
        .and_then(|()| rest(&mut stream));
    all(came.map_err(io_failed)?, BYTES)
}

fn guest_ends(guest: &Guest) -> Result<u64> {
    const BYTES: u64 = 256 << 10;
    let mut stream = guest.ask(Ask::Down(BYTES)).map_err(io_failed)?;
    let came = rest(&mut stream).map_err(io_failed)?;
    stream.write_all(&[0x43; MESSAGE]).map_err(io_failed)?;
    all(came, BYTES)
}

fn guest_closes(guest: &Guest) -> Result<u64> {
    let mut stream = guest.ask(Ask::Close(2)).map_err(io_failed)?;
    let ended = write(&mut stream, 32 << 10).and_then(|()| rest(&mut stream));
    match ended {
        Err(error) if !broken(&error) => Err(io_failed(error)),
        _ => Ok(0),
    }
}

fn host_closes(guest: &Guest) -> Result<u64> {
    let mut stream = guest.ask(Ask::Down(16 << 20)).map_err(io_failed)?;
    let mut some = vec![0; 64 << 10];
    stream.read_exact(&mut some).map_err(io_failed)?;
    Ok(some.len() as u64)
}

fn nobody(guest: &Guest) -> Result<u64> {
    match guest.dial(PORT + 1).map_err(io_failed)? {
        None => Ok(0),
        Some(_) => Err(failed("a dial", "a port that nobody serves took it")),
    }
}

#[cfg(test)]
#[path = "loads.test.rs"]
mod tests;
