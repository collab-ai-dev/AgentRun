//! Block devices that this process serves through the kernel's `ublk` driver, as the remote process
//! serves disks and memory.
//!
//! - `start`: a device added and started.
//! - `random`: 4 KiB read past the page cache, far from the read before.
//! - `row`: the largest transfer of a device read past the page cache, one after another.
//! - `touch`: a page of a mapped device touched for the first time, as a restored guest touches its
//!   memory; the device's read-ahead brings its neighbours.
//! - `stop`: a device stopped and deleted.
//!
//! Every byte read is compared with what the device serves. The devices go with this process,
//! however it ends.

#[derive(Clone, Debug, clap::Args)]
pub struct Args {
    /// The devices that are started, and stopped at the end.
    #[arg(long, default_value_t = 8)]
    pub devices: usize,
    /// The starts, and the stops, that run at once.
    #[arg(long, default_value_t = 4)]
    pub at_once: usize,
    /// The size of a device, in MiB.
    #[arg(long, default_value_t = 256)]
    pub device_mib: u64,
    /// The queues of a device (`remote_memory.device_queues`, `remote_block.device.queues`).
    #[arg(long, default_value_t = 4)]
    pub queues: u16,
    /// The requests that a queue holds (`remote_block.device.queue_depth`).
    #[arg(long, default_value_t = 64)]
    pub queue_depth: u16,
    /// The largest transfer, in KiB (`remote_block.device.max_io_bytes`).
    #[arg(long, default_value_t = 256)]
    pub max_io_kib: u32,
    /// The threads that serve the queues of all devices (`remote.device_ring_threads`).
    #[arg(long, default_value_t = 64)]
    pub ring_threads: usize,
    /// The threads that make the reads which wait (`remote.device_io_threads`).
    #[arg(long, default_value_t = 64)]
    pub io_threads: usize,
    /// How long the bytes of a request take to come, in microseconds. At 0 the thread of the queue
    /// has them, as it has those of a cache.
    #[arg(long, default_value_t = 0)]
    pub delay_us: u64,
    /// The read-ahead of a device, in KiB (`remote.memory_read_ahead_kib`,
    /// `remote.image_read_ahead_kib`).
    #[arg(long, default_value_t = 128)]
    pub read_ahead_kib: u64,
    /// The reads of each step.
    #[arg(long, default_value_t = 8_192)]
    pub reads: usize,
    /// The threads that read at once. Each number of them reads a device of its own.
    #[arg(long, value_delimiter = ',', default_values_t = [1usize, 8])]
    pub threads: Vec<usize>,
}

#[cfg(not(target_os = "linux"))]
pub fn run(_args: &Args) -> agentrun_bench::levels::error::Result<Vec<crate::cell::Cell>> {
    crate::cell::fail("the devices", "this system has no ublk driver")
}

#[cfg(target_os = "linux")]
pub use linux::run;

#[cfg(target_os = "linux")]
mod linux {
    use std::fs::{File, OpenOptions};
    use std::os::unix::fs::{FileExt, OpenOptionsExt};
    use std::sync::Arc;
    use std::time::Duration;

    use agentrun_artifact_format::PAGE_SIZE;
    use agentrun_bench::levels::error::{Result, UsageSnafu};
    use agentrun_error::BoxError;
    use agentrun_ublk::{
        BackendSlot, BlockBacking, ControlCommands, ControlThread, DeviceCapabilities, DeviceMark,
        DeviceShape, DeviceTurns, DiskShape, HeldReadAhead, QueueThread, ReadPool, RingThreads,
        ServedDevice, SystemClock, add_device, delete_device,
    };
    use parking_lot::Mutex;
    use snafu::ensure;

    use super::Args;
    use crate::cell::{Cell, Named, fail, together};
    use crate::mapping::Mapping;

    /// An odd number with which the pages of a device are all visited, each far from the last.
    const STRIDE: u64 = 2_654_435_761;
    const PAGE: usize = PAGE_SIZE as usize;

    /// Fills `buf` with what every device holds at `offset`, a multiple of 8.
    fn bytes_at(offset: u64, buf: &mut [u8]) {
        for (at, word) in (offset / 8..).zip(buf.chunks_mut(8)) {
            let value = (at + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15).to_le_bytes();
            word.copy_from_slice(&value[..word.len()]);
        }
    }

    fn check(offset: u64, read: &[u8], wanted: &mut [u8]) -> Result<()> {
        bytes_at(offset, wanted);
        if read == wanted {
            return Ok(());
        }
        fail("a read", format!("wrong bytes at {offset}"))
    }

    /// What a device serves: the bytes that its offset gives, at once or after a delay.
    struct Computed {
        size: u64,
        delay: Duration,
    }

    impl BlockBacking for Computed {
        fn size(&self) -> u64 {
            self.size
        }

        fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<(), BoxError> {
            std::thread::sleep(self.delay);
            bytes_at(offset, buf);
            Ok(())
        }

        fn read_now(&self, offset: u64, buf: &mut [u8]) -> std::result::Result<bool, BoxError> {
            if !self.delay.is_zero() {
                return Ok(false);
            }
            bytes_at(offset, buf);
            Ok(true)
        }
    }

    /// The driver, as the remote process uses it.
    struct Host {
        control: ControlThread,
        caps: DeviceCapabilities,
        rings: RingThreads,
        turns: Arc<DeviceTurns>,
        disk: DiskShape,
        delay: Duration,
    }

    impl Host {
        fn open(args: &Args) -> Result<Host> {
            let disk = DiskShape {
                device: DeviceShape {
                    queues: args.queues,
                    queue_depth: args.queue_depth,
                    max_io_bytes: args.max_io_kib << 10,
                },
                size: args.device_mib << 20,
                block_size: PAGE_SIZE as u32,
                read_only: true,
                discard: false,
            };
            disk.validate().named("the devices' shape")?;
            let control = ControlThread::spawn(None).named("the ublk driver")?;
            let features = (control
                .features()
                .map_err(std::io::Error::from_raw_os_error))
            .named("the ublk driver's features")?;
            let caps = DeviceCapabilities {
                features,
                // No other process takes these devices over.
                worker_recovery: false,
                user_copy: true,
                update_size: false,
                cachestat: false,
            };
            let pool = ReadPool::start(args.io_threads).named("the threads that wait")?;
            let rings = RingThreads::start(args.ring_threads, move |n| {
                QueueThread::spawn(format!("ublk-ring-{n}"), Arc::clone(&pool))
            })
            .named("the threads of the queues")?;
            Ok(Host {
                control,
                caps,
                rings,
                turns: DeviceTurns::new(),
                disk,
                delay: Duration::from_micros(args.delay_us),
            })
        }

        fn start(&self) -> Result<ServedDevice> {
            let mark = DeviceMark::mint().named("a device's mark")?;
            let flags = self.caps.add_flags();
            let info = add_device(&self.control, self.disk.device, flags, mark)
                .named("a device's addition")?;
            let backend = Arc::new(BackendSlot::bound(Box::new(Computed {
                size: self.disk.size,
                delay: self.delay,
            })));
            let started = ServedDevice::bring_up(
                &self.control,
                &SystemClock,
                &self.turns,
                &self.rings,
                &self.caps,
                info,
                self.disk,
                backend,
            );
            match started {
                Ok((device, _)) => Ok(device),
                Err(unmade) => {
                    match unmade.device {
                        Some(device) => self.stop(device)?,
                        None => delete_device(&self.control, info.dev_id).named("a deletion")?,
                    }
                    Err(unmade.error).named("a device's start")
                }
            }
        }

        fn stop(&self, device: ServedDevice) -> Result<()> {
            device
                .take_down(&self.control, &SystemClock, &self.turns, || ())
                .named("a device's stop")
                .map(drop)
        }
    }

    pub fn run(args: &Args) -> Result<Vec<Cell>> {
        ensure!(
            args.devices >= args.threads.len() && !args.threads.contains(&0),
            UsageSnafu {
                message: "--devices gives each number of --threads a device of its own, and a \
                          number of threads is at least 1"
            }
        );
        ensure!(
            args.device_mib > 0 && args.reads > 0 && args.at_once > 0,
            UsageSnafu {
                message: "--device-mib, --reads and --at-once are at least 1"
            }
        );
        let host = Host::open(args)?;
        let running = Mutex::new(Vec::new());
        let mut cells = Vec::new();
        let ran = started_and_read(&host, args, &running, &mut cells);
        // Whatever became of the reads, each device that started is stopped.
        let count = running.lock().len();
        let stopped = together(args.at_once, count, |_| {
            let device = running.lock().pop();
            device.map_or(Ok(()), |device| host.stop(device))
        });
        ran?;
        let (each, all) = stopped?;
        cells.push(Cell::of("stop", args.at_once, &each, all));
        Ok(cells)
    }

    fn started_and_read(
        host: &Host,
        args: &Args,
        running: &Mutex<Vec<ServedDevice>>,
        cells: &mut Vec<Cell>,
    ) -> Result<()> {
        let (each, all) = together(args.at_once, args.devices, |_| {
            let device = host.start()?;
            running.lock().push(device);
            Ok(())
        })?;
        cells.push(Cell::of("start", args.at_once, &each, all));
        let devices: Vec<(u32, String)> = (running.lock().iter())
            .map(|device| (device.dev_id(), device.block_path()))
            .collect();
        for (&threads, (dev_id, path)) in args.threads.iter().zip(devices) {
            read(args, threads, dev_id, &path, cells)?;
        }
        Ok(())
    }

    /// Reads device `dev_id` at `path` by `threads` threads in each way.
    fn read(
        args: &Args,
        threads: usize,
        dev_id: u32,
        path: &str,
        cells: &mut Vec<Cell>,
    ) -> Result<()> {
        let size = args.device_mib << 20;
        let pages = size / PAGE_SIZE;
        let direct = OpenOptions::new()
            .read(true)
            .custom_flags(rustix::fs::OFlags::DIRECT.bits() as i32)
            .open(path)
            .named("a device's open")?;

        let (each, all) = together(threads, args.reads, |number| {
            let page = (number as u64).wrapping_mul(STRIDE) % pages;
            read_direct(&direct, page * PAGE_SIZE, PAGE)
        })?;
        cells.push(Cell::of("random", threads, &each, all).moving(PAGE_SIZE));

        let transfer = (u64::from(args.max_io_kib) << 10).min(size);
        let (each, all) = together(threads, (args.reads / 8).max(1), |number| {
            let offset = number as u64 % (size / transfer) * transfer;
            read_direct(&direct, offset, transfer as usize)
        })?;
        cells.push(Cell::of("row", threads, &each, all).moving(transfer));
        drop(direct);

        // The kernel's own read-ahead of a new disk is another, so each device is given its own.
        let ahead = HeldReadAhead::hold(dev_id, (args.read_ahead_kib << 10) / 512)
            .named("a device's read-ahead")?;
        ahead.set().named("a device's read-ahead")?;
        let file = File::open(path).named("a device's open")?;
        let mapping = Mapping::of(&file, size as usize)?;
        let touches = args.reads.min(pages as usize);
        let (each, all) = together(threads, touches, |number| {
            let page = (number as u64).wrapping_mul(STRIDE) % pages;
            let (mut read, mut wanted) = ([0u8; PAGE], [0u8; PAGE]);
            mapping.read_page(page, &mut read)?;
            check(page * PAGE_SIZE, &read, &mut wanted)
        })?;
        cells.push(Cell::of("touch", threads, &each, all).moving(PAGE_SIZE));
        Ok(())
    }

    /// Reads `length` bytes at `offset` past the page cache, which asks for a buffer that begins
    /// at a page.
    fn read_direct(device: &File, offset: u64, length: usize) -> Result<()> {
        let mut room = vec![0u8; length + PAGE];
        let from = room.as_ptr().align_offset(PAGE);
        let Some(buf) = room.get_mut(from..from + length) else {
            return fail("a read", "no buffer of whole pages");
        };
        device.read_exact_at(buf, offset).named("a read")?;
        check(offset, buf, &mut vec![0u8; length])
    }
}
