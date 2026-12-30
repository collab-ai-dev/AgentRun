//! What the integration tests share: a driver whose devices are files, a remote process
//! started over a directory, and a client of the remote channel.

#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]

use agentrun_ublk::BlockFile;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use agentrun_identity::{SandboxId, TenantId};
use agentrun_node_channel::remote::v1::{self as wire, answer, request};
use agentrun_remote::backing::{
    BackingDriver, BackingsSettings, ExpectedVmm, OpenContext, PresentedDevice, ServedBacking,
};
use agentrun_remote::channel::PeerCheck;
use agentrun_remote::channel::frames::{FrameReader, write_frame};
use agentrun_remote::channel::protocol::request_envelope;
use agentrun_remote::channel::server::ChannelSettings;
use agentrun_remote::process::{ProcessParts, RemoteProcess, bind_socket};
use agentrun_remote::records::RecordVersion;
use agentrun_remote::records::backing::{
    BackingDevices, DeviceRecord, DeviceShapeRecord, MemoryBackingSpec, MemoryDeviceSpec, Playback,
    RootfsBackingSpec,
};
use agentrun_remote::service::ServiceParts;
use agentrun_remote::{Backings, RemoteError, Result};
use parking_lot::{Condvar, Mutex};
use prost::Message;
use tokio::net::UnixStream;

pub fn sandbox() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

pub fn tenant() -> TenantId {
    TenantId::parse("t0a1b2c3").unwrap()
}

/// What the driver did.
#[derive(Debug, Default)]
pub struct DriverLog {
    /// Each open: its backing and the device it resumed.
    pub opened: Vec<(u64, Option<u32>)>,
    pub closed: Vec<u32>,
    pub left: Vec<u32>,
    pub vmms: Vec<ExpectedVmm>,
}

/// A driver whose devices are files under a directory; a device outlives the process that
/// served it, as a started ublk device does.
#[derive(Debug)]
pub struct FileDriver {
    dir: PathBuf,
    next: AtomicU32,
    pub log: Arc<Mutex<DriverLog>>,
    /// Devices a replacement cannot take back.
    pub lost: Mutex<Vec<u32>>,
    /// Takeovers wait until this opens.
    pub gate: Arc<(Mutex<bool>, Condvar)>,
}

impl FileDriver {
    pub fn new(dir: &Path, first_device: u32) -> Arc<Self> {
        std::fs::create_dir_all(dir).unwrap();
        Arc::new(FileDriver {
            dir: dir.to_path_buf(),
            next: AtomicU32::new(first_device),
            log: Arc::new(Mutex::new(DriverLog::default())),
            lost: Mutex::new(Vec::new()),
            gate: Arc::new((Mutex::new(true), Condvar::new())),
        })
    }

    /// Takeovers wait from now on until [`FileDriver::open_gate`].
    pub fn close_gate(&self) {
        *self.gate.0.lock() = false;
    }

    pub fn open_gate(&self) {
        *self.gate.0.lock() = true;
        self.gate.1.notify_all();
    }

    fn open(&self, ctx: OpenContext) -> Result<Box<dyn ServedBacking>> {
        // A device's name here is its ID.
        let resumed = ctx.resume.as_ref().map(|devices| {
            let name = devices.device.as_ref().unwrap();
            name.parse::<u32>().unwrap()
        });
        let device_id = match resumed {
            Some(device) => {
                let (open, wake) = &*self.gate;
                let mut open = open.lock();
                while !*open {
                    wake.wait(&mut open);
                }
                drop(open);
                if self.lost.lock().contains(&device) {
                    return Err(RemoteError::refused(
                        format!("device {device} cannot be taken back"),
                        false,
                    ));
                }
                device
            }
            None => self.next.fetch_add(1, Ordering::Relaxed),
        };
        let path = self.dir.join(format!("ublkb{device_id}"));
        if ctx.resume.is_none() {
            std::fs::write(&path, format!("the bytes of device {device_id}")).unwrap();
        }
        self.log.lock().opened.push((ctx.backing, resumed));
        Ok(Box::new(FileDevice {
            record: DeviceRecord {
                version: RecordVersion::CURRENT,
                device_id,
                shape: DeviceShapeRecord {
                    queues: 4,
                    queue_depth: 64,
                    max_io_bytes: 256 << 10,
                },
                size: 1 << 30,
                mark: 1,
                disk_sequence: u64::from(device_id) + 1,
            },
            path,
            log: Arc::clone(&self.log),
            ctx,
        }))
    }
}

impl BackingDriver for FileDriver {
    fn open_memory(
        &self,
        _spec: &MemoryBackingSpec,
        ctx: OpenContext,
    ) -> Result<Box<dyn ServedBacking>> {
        self.open(ctx)
    }

    fn open_rootfs(
        &self,
        _spec: &RootfsBackingSpec,
        ctx: OpenContext,
    ) -> Result<Box<dyn ServedBacking>> {
        self.open(ctx)
    }

    fn device_recovery(&self) -> Option<wire::DeviceRecovery> {
        Some(wire::DeviceRecovery::ReattachWorker)
    }
}

#[derive(Debug)]
struct FileDevice {
    record: DeviceRecord,
    path: PathBuf,
    log: Arc<Mutex<DriverLog>>,
    ctx: OpenContext,
}

impl ServedBacking for FileDevice {
    fn device(&self) -> Option<PresentedDevice> {
        Some(PresentedDevice {
            record: self.record.clone(),
            block_device: self.path.clone(),
            part_map: None,
            base_device: None,
        })
    }

    fn descriptor(&self) -> Result<Option<BlockFile>> {
        Ok(Some(BlockFile::hold(
            std::fs::File::open(&self.path).unwrap(),
        )))
    }

    fn expect_vmm(&self, vmm: ExpectedVmm) -> Result<()> {
        self.log.lock().vmms.push(vmm);
        self.ctx.liveness.add(1);
        self.ctx.records.publish(
            "pager.armed.json",
            &serde_json::json!({"version": {"major": 1, "minor": 0}, "vmm": vmm.pid}),
        )
    }

    fn flush_reads(&self) -> Result<()> {
        Ok(())
    }

    fn devices(&self) -> BackingDevices {
        BackingDevices {
            device: Some(self.record.device_id.to_string()),
            ..BackingDevices::default()
        }
    }

    fn close(self: Box<Self>) -> Result<()> {
        self.log.lock().closed.push(self.record.device_id);
        let _ = std::fs::remove_file(&self.path);
        Ok(())
    }

    fn leave(self: Box<Self>) {
        self.log.lock().left.push(self.record.device_id);
    }
}

/// A remote process serving `system` on `socket` through `driver`.
pub async fn start(
    system: &Path,
    socket: &Path,
    driver: Arc<FileDriver>,
    pid: i32,
) -> RemoteProcess {
    let backings = Backings::new(
        driver as Arc<dyn BackingDriver>,
        BackingsSettings {
            system_dir: system.to_path_buf(),
            pid,
            start_time: 1000 + pid as u64,
            read_admission: None,
            liveness_interval: Duration::from_millis(20),
        },
    );
    let listener = bind_socket(socket).unwrap();
    let uid = rustix::process::getuid().as_raw();
    let mut channel = ChannelSettings::new(PeerCheck::only(uid));
    channel.beat = Duration::from_millis(50);
    RemoteProcess::start(
        ProcessParts {
            service: ServiceParts {
                pid,
                start_time: 1000 + pid as u64,
                backings,
                engine: None,
                fills: None,
                publications: None,
                origin: None,
                imports: None,
                stock: None,
            },
            channel,
            provider: None,
            members: None,
            admission: None,
            discovery: None,
            inventory_dirs: Vec::new(),
            inventory_documents: Vec::new(),
            inventory_roots: Vec::new(),
            measured: Vec::new(),
            measure_every: Duration::from_secs(5),
            decoded: None,
            floor: None,
        },
        listener,
        || {},
    )
    .await
    .unwrap()
}

/// One connection of the remote channel, as the control process holds it.
pub struct Client {
    pub stream: UnixStream,
    pub reader: FrameReader,
}

impl Client {
    pub async fn connect(socket: &Path) -> Client {
        Client {
            stream: UnixStream::connect(socket).await.unwrap(),
            reader: FrameReader::new(),
        }
    }

    pub async fn send(&mut self, request: request::Request) {
        write_frame(&self.stream, &request_envelope(request), None)
            .await
            .unwrap();
    }

    pub async fn send_raw(&mut self, message: &impl Message) {
        write_frame(&self.stream, message, None).await.unwrap();
    }

    pub async fn answer(&mut self) -> Option<answer::Answer> {
        let frame = tokio::time::timeout(
            Duration::from_secs(10),
            self.reader.read_frame(&self.stream),
        )
        .await
        .unwrap()
        .unwrap()?;
        let answer = wire::Answer::decode(frame.as_slice()).unwrap();
        assert_eq!(answer.version, Some(wire::Version { major: 1, minor: 1 }));
        answer.answer
    }

    /// Reads the handoff bytes of a backing's connection: one for each record published.
    pub async fn handoff_byte(&mut self) -> Option<u8> {
        let mut byte = [0u8; 1];
        loop {
            self.stream.readable().await.unwrap();
            match self.stream.try_read(&mut byte) {
                Ok(0) => return None,
                Ok(_) => return Some(byte[0]),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(_) => return None,
            }
        }
    }
}

/// Asks one request on a connection of its own and answers its answer.
pub async fn ask(socket: &Path, request: request::Request) -> answer::Answer {
    let mut client = Client::connect(socket).await;
    client.send(request).await;
    client.answer().await.unwrap()
}

pub fn memory_spec(system: &Path, execution: u64, incarnation: &str) -> MemoryBackingSpec {
    let state_dir = system
        .join("memory-backings")
        .join(format!("{}-{execution}", sandbox()));
    MemoryBackingSpec {
        version: RecordVersion::CURRENT,
        read_admission: None,
        sandbox: sandbox(),
        execution,
        incarnation: incarnation.into(),
        manifest: "{}".into(),
        source: "origin".into(),
        tenant_id: tenant(),
        artifact: None,
        grants: Vec::new(),
        listener_path: state_dir.join("pager.sock"),
        state_dir,
        prefetch_pages: 64,
        fault_deadline_ms: 30_000,
        take_over: None,
        device: Some(MemoryDeviceSpec {
            queues: 4,
            queue_depth: 64,
            max_io_bytes: 256 << 10,
            part: None,
            base: None,
        }),
        playback: Playback::Off,
        playback_install: None,
        playback_budget_pages: 0,
    }
}

pub fn root_spec(system: &Path, execution: u64, incarnation: &str) -> RootfsBackingSpec {
    let dir = system
        .join("root-backings")
        .join(format!("{}-{execution}", sandbox()));
    RootfsBackingSpec {
        version: RecordVersion::CURRENT,
        read_admission: None,
        sandbox: sandbox(),
        execution,
        incarnation: incarnation.into(),
        manifest: "{}".into(),
        source: "origin".into(),
        tenant_id: tenant(),
        artifact: None,
        grants: Vec::new(),
        owner_path: dir.join("owner.json"),
        playback_budget_bytes: 0,
        boot_hint: Vec::new(),
        held_base: None,
        lowers: Vec::new(),
        image_reads: None,
        device_root: None,
    }
}
