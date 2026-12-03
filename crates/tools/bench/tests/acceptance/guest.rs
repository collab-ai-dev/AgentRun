//! The guests' workload: the agent core behind each simulated VM's agent port, over a platform
//! of host processes. The simulated backend's own agent answers readiness and the node's
//! lifecycle requests but runs no workload, so exec, file transfers and PTY sessions are served
//! by this mock behind the agent core's platform interface: commands run as processes of this
//! host and each VM's files live under a directory of its own, its `/`.
//!
//! What it answers for the node's lifecycle requests is what the simulated guest answers:
//! reclaim steps that ran, the CPUs and memory asked for, and a declared application running
//! (none is launched). Each guest holds a hook at each
//! point, which the agent core runs as it runs a template's; [`Controls`] make a hook fail or
//! hold, as a test double of the guest.

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_agent_core::{
    Agent, BoxFuture, DownloadSource, ExitInfo, GuestPlatform, LaunchKind, LaunchSpec,
    PlatformOperation, ProcessControl, ReadyEvidence, Signal, SpawnError, SpawnedProcess,
    UploadOpen, UploadSink,
};
use agentrun_agent_state::{AgentBounds, SeedPlan};
use agentrun_guest_wire::operations::{
    AgentRequest, AgentResponse, ApplicationPhase, ApplicationStatus, BootMarks,
    EnvironmentApplyMode, EnvironmentSnapshot, FileStatRequest, FileStatResponse, HookOutcome,
    ExecHookAction, Hook, HookAction, HookFailure, HookMode, HookPoint, MemoryMetricScope,
    MetricsResponse, OutputStream, ReclaimGuestResponse, ReclaimResult, ReclaimStepOutcome,
    RootfsState, RootfsTransport, SetHooksRequest, SetOnlineMemoryResponse,
    SetOnlineVcpusResponse, StartApplicationRequest,
};
use agentrun_guest_wire::{AgentError, AgentErrorCode};
use agentrun_identity::BackendId;
use agentrun_vmm_simulated::GuestWorkload;
use parking_lot::{Condvar, Mutex};

/// The test double's knobs, shared by every guest of a workload.
#[derive(Debug, Default)]
pub struct Controls {
    /// Hook points whose hook exits non-zero.
    pub failing_hooks: Mutex<Vec<HookPoint>>,
    /// A hook point whose hook does not answer until released.
    held_hook: Mutex<Option<(HookPoint, bool)>>,
    held_changed: Condvar,
    /// The hooks run, in order.
    pub hooks_run: Mutex<Vec<HookPoint>>,
}

impl Controls {
    /// Holds the next run of the hook at `point` until [`Controls::release_hook`].
    pub fn hold_hook(&self, point: HookPoint) {
        *self.held_hook.lock() = Some((point, false));
    }

    /// Waits until a held hook is reached.
    pub fn wait_hook_held(&self, timeout: Duration) -> bool {
        let mut held = self.held_hook.lock();
        let deadline = Instant::now() + timeout;
        while !matches!(*held, Some((_, true))) {
            if self
                .held_changed
                .wait_until(&mut held, deadline)
                .timed_out()
            {
                return false;
            }
        }
        true
    }

    /// Lets a held hook answer.
    pub fn release_hook(&self) {
        *self.held_hook.lock() = None;
        self.held_changed.notify_all();
    }

    /// Runs the hook at `point`: recorded, held where the controls hold it, and answered
    /// with whether it fails.
    fn run_hook(&self, point: HookPoint) -> HookOutcome {
        self.hooks_run.lock().push(point);
        {
            let mut held = self.held_hook.lock();
            if matches!(*held, Some((at, false)) if at == point) {
                *held = Some((point, true));
                self.held_changed.notify_all();
                while held.is_some() {
                    self.held_changed.wait(&mut held);
                }
            }
        }
        if self.failing_hooks.lock().contains(&point) {
            HookOutcome::Failed
        } else {
            HookOutcome::None
        }
    }
}

/// The program of the acceptance guest's hooks: its one argument names the point.
const HOOK_PROGRAM: &str = "acceptance-hook";

/// The hooks every acceptance guest holds: a sync hook at each point that fails only where the
/// controls say, so a failure is ignored.
fn acceptance_hooks() -> SetHooksRequest {
    let hook = |point: &str, timeout_ms: u32| Hook {
        action: HookAction::Exec(ExecHookAction {
            argv: vec![HOOK_PROGRAM.to_owned(), point.to_owned()],
        }),
        mode: HookMode::Sync,
        on_failure: HookFailure::Ignore,
        timeout_ms,
        on_expiry_abort: None,
    };
    SetHooksRequest {
        run_as: None,
        cwd: None,
        env: BTreeMap::new(),
        before_checkpoint: Some(hook("before_checkpoint", 600_000)),
        after_restore: Some(hook("after_restore", 60_000)),
    }
}

/// The workload: one agent per VM, on the guests' runtime.
#[derive(Debug)]
pub struct HostWorkload {
    root: PathBuf,
    runtime: tokio::runtime::Handle,
    agents: Mutex<HashMap<BackendId, Agent<HostGuest>>>,
    pub controls: Arc<Controls>,
}

impl HostWorkload {
    /// A workload whose guests' files live under `root`, serving on `runtime`.
    pub fn new(root: &Path, runtime: tokio::runtime::Handle) -> HostWorkload {
        HostWorkload {
            root: root.to_path_buf(),
            runtime,
            agents: Mutex::new(HashMap::new()),
            controls: Arc::default(),
        }
    }

    fn agent(&self, vm: BackendId) -> io::Result<Agent<HostGuest>> {
        let mut agents = self.agents.lock();
        if let Some(agent) = agents.get(&vm) {
            return Ok(agent.clone());
        }
        let root = self.root.join(vm.to_string());
        std::fs::create_dir_all(&root)?;
        let agent = Agent::new(
            Arc::new(HostGuest {
                root,
                booted: Instant::now(),
                controls: Arc::clone(&self.controls),
                environment: Mutex::new((
                    agentrun_identity::Uuid::now_v7().to_string(),
                    0,
                    BTreeMap::new(),
                )),
                application: Mutex::new(None),
            }),
            AgentBounds::DEFAULT,
        );
        // The guest holds a hook at each point, as a template's start hands them over; each
        // runs through the controls.
        agent
            .set_hooks(acceptance_hooks())
            .map_err(|error| io::Error::other(error.message))?;
        agents.insert(vm, agent.clone());
        Ok(agent)
    }
}

impl GuestWorkload for HostWorkload {
    fn serve_agent(&self, vm: BackendId, stream: UnixStream) {
        let Ok(agent) = self.agent(vm) else {
            return;
        };
        let Some(slot) = agent.admit_connection() else {
            return;
        };
        if stream.set_nonblocking(true).is_err() {
            return;
        }
        let guest = agent.platform().booted;
        self.runtime.spawn(async move {
            let Ok(stream) = tokio::net::UnixStream::from_std(stream) else {
                return;
            };
            let uptime = u64::try_from(guest.elapsed().as_micros()).unwrap_or(u64::MAX);
            agent.serve(stream, slot, uptime).await;
        });
    }
}

/// One guest: its `/` on the host, its boot, the shared knobs, and the sandbox environment its
/// agent holds (the run's epoch, the revision and the map).
#[derive(Debug)]
pub struct HostGuest {
    root: PathBuf,
    booted: Instant,
    controls: Arc<Controls>,
    environment: Mutex<(String, u64, BTreeMap<String, String>)>,
    /// The application a start declared and its generation: the double runs none, and answers
    /// it running.
    application: Mutex<Option<(StartApplicationRequest, u64)>>,
}

impl HostGuest {
    /// The application as the guest answers it: absent, or the declared one running.
    fn application_status(&self) -> ApplicationStatus {
        let environment = self.environment.lock();
        let (generation, phase) = match self.application.lock().as_ref() {
            Some((_, generation)) => (*generation, ApplicationPhase::Running),
            None => (0, ApplicationPhase::Absent),
        };
        ApplicationStatus {
            generation,
            phase,
            environment_epoch: environment.0.clone(),
            environment_revision: environment.1,
            execution_id: None,
            failure: None,
            operation_id: None,
        }
    }

    /// The host path of the guest's absolute path.
    fn host_path(&self, path: &str) -> Result<String, AgentError> {
        let relative = path.strip_prefix('/').ok_or_else(|| {
            agentrun_agent_core::refusal(
                AgentErrorCode::InvalidRequest,
                format!("{path} is not absolute"),
            )
        })?;
        let mapped = self.root.join(relative);
        if let Some(parent) = mapped.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        Ok(mapped.display().to_string())
    }

    fn answer(&self, request: AgentRequest) -> Result<AgentResponse, AgentError> {
        Ok(match request {
            AgentRequest::Probe => AgentResponse::Alive,
            AgentRequest::ReclaimGuest(reclaim) => {
                AgentResponse::GuestReclaimed(ReclaimGuestResponse {
                    steps: reclaim
                        .steps
                        .into_iter()
                        .map(|step| ReclaimStepOutcome {
                            step,
                            outcome: ReclaimResult::Ran,
                            elapsed_ms: 0,
                            bytes: None,
                        })
                        .collect(),
                })
            }
            AgentRequest::SetOnlineVcpus(vcpus) => {
                AgentResponse::OnlineVcpusSet(SetOnlineVcpusResponse {
                    online: vcpus.count,
                    possible: vcpus.count,
                })
            }
            AgentRequest::SetOnlineMemory(memory) => {
                AgentResponse::OnlineMemorySet(SetOnlineMemoryResponse {
                    plugged_mib: memory.plugged_mib,
                    reclaim_ranges: 0,
                })
            }
            // The environment as the agent keeps it: another run's epoch, a lower revision and
            // an equal revision with other values are refused.
            AgentRequest::SetEnvironment(set) => {
                let mut held = self.environment.lock();
                if set.epoch.as_ref().is_some_and(|epoch| *epoch != held.0) {
                    return Err(agentrun_agent_core::refusal(
                        AgentErrorCode::InvalidRequest,
                        "another guest run",
                    ));
                }
                let map = match set.mode {
                    EnvironmentApplyMode::Inherit => held.2.clone(),
                    EnvironmentApplyMode::Merge => {
                        let mut map = held.2.clone();
                        map.extend(set.env);
                        map
                    }
                    EnvironmentApplyMode::Replace => set.env,
                };
                let revision = match set.mode {
                    EnvironmentApplyMode::Inherit => held.1,
                    _ => set.revision.unwrap_or(held.1 + 1),
                };
                if revision < held.1 || (revision == held.1 && map != held.2) {
                    return Err(agentrun_agent_core::refusal(
                        AgentErrorCode::InvalidRequest,
                        "a revision the guest does not take",
                    ));
                }
                held.1 = revision;
                held.2 = map;
                AgentResponse::EnvironmentSet(EnvironmentSnapshot {
                    epoch: held.0.clone(),
                    revision: held.1,
                    env: held.2.clone(),
                    reader_gid: None,
                })
            }
            // The double runs no application: one a start declares is answered running, its
            // readiness the node's own probe.
            AgentRequest::StartApplication(request) => {
                let mut held = self.application.lock();
                match held.as_ref() {
                    Some((declared, _)) if *declared != request => {
                        return Err(agentrun_agent_core::refusal(
                            AgentErrorCode::Conflict,
                            "another application is declared",
                        ));
                    }
                    Some(_) => {}
                    None => *held = Some((request, 1)),
                }
                drop(held);
                AgentResponse::Application(self.application_status())
            }
            AgentRequest::RestartApplication(_) => {
                if let Some((_, generation)) = self.application.lock().as_mut() {
                    *generation += 1;
                }
                AgentResponse::Application(self.application_status())
            }
            AgentRequest::GetApplication => AgentResponse::Application(self.application_status()),
            AgentRequest::GetMetrics => AgentResponse::Metrics(MetricsResponse {
                load1_milli: 0,
                mem_available_bytes: 0,
                mem_total_bytes: 0,
                memory_scope: MemoryMetricScope::GuestVisibleNotHostResident,
                process_count: 1,
                uptime_us: u64::try_from(self.booted.elapsed().as_micros()).unwrap_or(u64::MAX),
                oom_kills: 0,
                recent_oom_kills: Vec::new(),
                supervised: Vec::new(),
                hooks: None,
            }),
            other => {
                return Err(agentrun_agent_core::unsupported(format!(
                    "the acceptance guest does not run `{}`",
                    other.operation()
                )));
            }
        })
    }
}

/// A started process of the guest.
struct HostProcess {
    pid: u32,
    child: Mutex<Option<tokio::process::Child>>,
    pty: Option<std::fs::File>,
}

impl ProcessControl for HostProcess {
    fn signal(&self, signal: Signal) -> io::Result<()> {
        let pid = rustix::process::Pid::from_raw(i32::try_from(self.pid).unwrap_or(i32::MAX))
            .ok_or_else(|| io::Error::other("no process"))?;
        let signal = match signal {
            Signal::Terminate => rustix::process::Signal::TERM,
            Signal::Kill => rustix::process::Signal::KILL,
        };
        rustix::process::kill_process(pid, signal).map_err(io::Error::from)
    }

    fn resize(&self, rows: u16, columns: u16) -> io::Result<()> {
        let Some(pty) = &self.pty else {
            return Err(io::Error::other("no PTY"));
        };
        rustix::termios::tcsetwinsize(
            pty,
            rustix::termios::Winsize {
                ws_row: rows,
                ws_col: columns,
                ws_xpixel: 0,
                ws_ypixel: 0,
            },
        )
        .map_err(io::Error::from)
    }

    fn exited(&self) -> BoxFuture<ExitInfo> {
        let child = self.child.lock().take();
        Box::pin(async move {
            let Some(mut child) = child else {
                return ExitInfo {
                    code: -1,
                    setup_error: Some("waited twice".to_owned()),
                };
            };
            match child.wait().await {
                Ok(status) => {
                    use std::os::unix::process::ExitStatusExt as _;
                    let code = status
                        .code()
                        .map(i64::from)
                        .or_else(|| status.signal().map(|signal| 128 + i64::from(signal)))
                        .unwrap_or(-1);
                    ExitInfo {
                        code,
                        setup_error: None,
                    }
                }
                Err(error) => ExitInfo {
                    code: -1,
                    setup_error: Some(error.to_string()),
                },
            }
        })
    }

    fn reap(&self) {}
}

fn refused(error: impl std::fmt::Display) -> SpawnError {
    SpawnError::refused(agentrun_agent_core::refusal(
        AgentErrorCode::NotFound,
        error.to_string(),
    ))
}

fn pty_pair(rows: u16, columns: u16) -> io::Result<(std::fs::File, std::fs::File)> {
    use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY)?;
    grantpt(&master)?;
    unlockpt(&master)?;
    let name = ptsname(&master, Vec::new())?;
    let slave = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(name.to_string_lossy().as_ref())?;
    let master = std::fs::File::from(master);
    rustix::termios::tcsetwinsize(
        &master,
        rustix::termios::Winsize {
            ws_row: rows,
            ws_col: columns,
            ws_xpixel: 0,
            ws_ypixel: 0,
        },
    )?;
    Ok((master, slave))
}

impl GuestPlatform for HostGuest {
    fn build(&self) -> String {
        "agentrun-acceptance-guest/1".to_owned()
    }

    fn ready_evidence(&self) -> ReadyEvidence {
        ReadyEvidence {
            boot: BootMarks {
                agent_start_uptime_us: 0,
                ready_uptime_us: 0,
            },
            rootfs: RootfsState {
                transport: RootfsTransport::Block,
                device: "vda".to_owned(),
                source: "/dev/vda".to_owned(),
                filesystem: "ext4".to_owned(),
                read_only: false,
                dax: false,
                lower: None,
            },
            vm_generation_device: false,
            hooks: None,
        }
    }

    fn uptime_us(&self) -> u64 {
        u64::try_from(self.booted.elapsed().as_micros()).unwrap_or(u64::MAX)
    }

    fn take_seed(&self, _plan: &SeedPlan) -> Result<(), AgentError> {
        Ok(())
    }

    fn spawn(&self, spec: LaunchSpec) -> BoxFuture<Result<SpawnedProcess, SpawnError>> {
        let root = self.root.clone();
        let controls = Arc::clone(&self.controls);
        Box::pin(async move {
            let mut spec = spec;
            // A hook of the acceptance guest: the controls decide, then a shell exits as told.
            if let [program, point] = spec.argv.as_slice()
                && program == HOOK_PROGRAM
            {
                let point = match point.as_str() {
                    "before_checkpoint" => HookPoint::BeforeCheckpoint,
                    _ => HookPoint::AfterRestore,
                };
                let outcome = tokio::task::spawn_blocking(move || controls.run_hook(point))
                    .await
                    .map_err(refused)?;
                let code = if outcome == HookOutcome::Failed { 1 } else { 0 };
                spec.argv = vec!["/bin/sh".into(), "-c".into(), format!("exit {code}")];
            }
            let Some((program, arguments)) = spec.argv.split_first() else {
                return Err(refused("an empty argv"));
            };
            let mut command = tokio::process::Command::new(program);
            command.args(arguments);
            command.env("HOME", &root);
            for (name, value) in &spec.env {
                command.env(name, value);
            }
            let cwd = match &spec.cwd {
                Some(cwd) => root.join(cwd.trim_start_matches('/')),
                None => root.clone(),
            };
            let _ = std::fs::create_dir_all(&cwd);
            command.current_dir(cwd);
            command.kill_on_drop(false);
            match spec.kind {
                LaunchKind::Pipes => {
                    command
                        .stdin(Stdio::piped())
                        .stdout(Stdio::piped())
                        .stderr(Stdio::piped());
                    let mut child = command.spawn().map_err(refused)?;
                    let pid = child.id().unwrap_or(0);
                    let input = child
                        .stdin
                        .take()
                        .map(|stdin| Box::new(stdin) as agentrun_agent_core::ProcessInput);
                    let mut outputs: Vec<(OutputStream, agentrun_agent_core::ProcessOutput)> =
                        Vec::new();
                    if let Some(stdout) = child.stdout.take() {
                        outputs.push((OutputStream::Stdout, Box::new(stdout)));
                    }
                    if let Some(stderr) = child.stderr.take() {
                        outputs.push((OutputStream::Stderr, Box::new(stderr)));
                    }
                    Ok(SpawnedProcess {
                        pid,
                        input,
                        outputs,
                        control: Box::new(HostProcess {
                            pid,
                            child: Mutex::new(Some(child)),
                            pty: None,
                        }),
                    })
                }
                LaunchKind::Pty { rows, columns } => {
                    let (master, slave) = pty_pair(rows, columns).map_err(refused)?;
                    let stdin = slave.try_clone().map_err(refused)?;
                    let stdout = slave.try_clone().map_err(refused)?;
                    command
                        .stdin(Stdio::from(stdin))
                        .stdout(Stdio::from(stdout))
                        .stderr(Stdio::from(slave));
                    let child = command.spawn().map_err(refused)?;
                    let pid = child.id().unwrap_or(0);
                    let reader = master.try_clone().map_err(refused)?;
                    let writer = master.try_clone().map_err(refused)?;
                    Ok(SpawnedProcess {
                        pid,
                        input: Some(Box::new(tokio::fs::File::from_std(writer))),
                        outputs: vec![(
                            OutputStream::Pty,
                            Box::new(tokio::fs::File::from_std(reader)),
                        )],
                        control: Box::new(HostProcess {
                            pid,
                            child: Mutex::new(Some(child)),
                            pty: Some(master),
                        }),
                    })
                }
            }
        })
    }

    fn open_upload(&self, open: &UploadOpen) -> Result<Box<dyn UploadSink>, AgentError> {
        let mut mapped = open.clone();
        mapped.path = self.host_path(&open.path)?;
        agentrun_agent_core::files::open_upload(&mapped)
    }

    fn open_download(&self, path: &str) -> Result<(Box<dyn DownloadSource>, u64), AgentError> {
        agentrun_agent_core::files::open_download(&self.host_path(path)?)
    }

    fn stat(&self, request: &FileStatRequest) -> Result<FileStatResponse, AgentError> {
        let mut mapped = request.clone();
        mapped.path = self.host_path(&request.path)?;
        agentrun_agent_core::files::stat(&mapped)
    }

    fn operate(
        &self,
        operation: PlatformOperation,
    ) -> BoxFuture<Result<AgentResponse, AgentError>> {
        let answer = self.answer(operation.request);
        Box::pin(async move { answer })
    }

    fn operate_blocking(&self, operation: PlatformOperation) -> Result<AgentResponse, AgentError> {
        self.answer(operation.request)
    }
}
