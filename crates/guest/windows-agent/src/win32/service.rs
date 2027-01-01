//! The service: the dispatcher and its status, the listeners bound within `LISTEN_TIMEOUT` with
//! rising checkpoints, the accept loops with the host CID check, and the installation.
//!
//! A stop is heard from the start on. It wakes the accept threads, ends the executions and then
//! reports the service stopped, so that a stopped service has done all it does. A listener that
//! breaks ends the service with its error: a service that nobody can reach must not look as if it
//! runs.

use std::ffi::c_void;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::ptr::{null, null_mut};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_guest_wire::transport::{AGENT_PORT, FORWARD_PORT, MANAGEMENT_PORT};
use parking_lot::{Condvar, Mutex};
use windows_sys::Win32::Foundation::{
    ERROR_CALL_NOT_IMPLEMENTED, ERROR_SERVICE_SPECIFIC_ERROR, NO_ERROR,
};
use windows_sys::Win32::Networking::WinSock::WSAETIMEDOUT;
use windows_sys::Win32::System::IO::CancelSynchronousIo;
use windows_sys::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, CloseServiceHandle, CreateServiceW,
    OpenSCManagerW, OpenServiceW, QueryServiceStatus, RegisterServiceCtrlHandlerExW, SC_HANDLE,
    SC_MANAGER_CONNECT, SC_MANAGER_CREATE_SERVICE, SERVICE_ACCEPT_SHUTDOWN, SERVICE_ACCEPT_STOP,
    SERVICE_ALL_ACCESS, SERVICE_AUTO_START, SERVICE_CONFIG_FAILURE_ACTIONS,
    SERVICE_CONTINUE_PENDING, SERVICE_CONTROL_INTERROGATE, SERVICE_CONTROL_SHUTDOWN,
    SERVICE_CONTROL_STOP, SERVICE_ERROR_NORMAL, SERVICE_FAILURE_ACTIONSW, SERVICE_PAUSE_PENDING,
    SERVICE_PAUSED, SERVICE_RUNNING, SERVICE_START_PENDING, SERVICE_STATUS, SERVICE_STATUS_HANDLE,
    SERVICE_STOP_PENDING, SERVICE_STOPPED, SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS,
    SetServiceStatus, StartServiceCtrlDispatcherW,
};
use windows_sys::core::PWSTR;

use super::vsock::{VsockListener, VsockStream, provider_family, startup};
use super::{WindowsPlatform, note, system};
use crate::bounds::Bounds;
use crate::command_line::wide;
use crate::error::{Error, ListenSnafu, ListenTimeoutSnafu, system as system_error};
use crate::forward::{dial, serve_forward};
use crate::listen::{
    Disposition, StartupClock, StartupError, WAIT_HINT, accept_disposition, accept_pause,
    bind_with_retry,
};
use crate::profile::Port;
use crate::server::Agent;
use crate::service::{
    DISPLAY_NAME, InstallStep, SERVICE_NAME, ServiceState, binary_path, install_step,
};
use crate::transport::Transport;

/// The service's status handle, once registered.
static STATUS: OnceLock<usize> = OnceLock::new();

/// Whether the service stops, and what tells the thread that waits for it. It is held while a
/// status goes to the manager: a start that is being stopped never reports that it goes on.
static STOPPING: Mutex<bool> = Mutex::new(false);
static STOP_ASKED: Condvar = Condvar::new();

/// How long the accept threads have to end after a stop, within the wait the manager is asked for.
const STOP_DEADLINE: Duration = Duration::from_secs(40);

/// How often a thread that still accepts is woken: a call before it waits wakes nothing.
const WAKE_EVERY: Duration = Duration::from_millis(10);

/// Reports the service's state to the manager; `failure` is a stopped service's own error.
#[allow(unsafe_code)]
fn report(state: u32, failure: Option<u32>, checkpoint: u32, wait_hint: Duration) {
    let Some(&handle) = STATUS.get() else {
        return;
    };
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        // A start waits for the vsock device for up to two minutes: it too can be stopped.
        dwControlsAccepted: if matches!(state, SERVICE_START_PENDING | SERVICE_RUNNING) {
            SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN
        } else {
            0
        },
        dwWin32ExitCode: failure.map_or(NO_ERROR, |_| ERROR_SERVICE_SPECIFIC_ERROR),
        dwServiceSpecificExitCode: failure.unwrap_or(0),
        dwCheckPoint: checkpoint,
        dwWaitHint: u32::try_from(wait_hint.as_millis()).unwrap_or(u32::MAX),
    };
    // SAFETY: the handle came from the registration and stays valid for the process; the
    // status outlives the call.
    unsafe { SetServiceStatus(handle as SERVICE_STATUS_HANDLE, &status) };
}

/// Reports that the service still starts or runs, unless it was asked to stop.
fn report_alive(state: u32, checkpoint: u32, wait_hint: Duration) {
    let stopping = STOPPING.lock();
    if !*stopping {
        report(state, None, checkpoint, wait_hint);
    }
}

/// Asks the service to stop, and tells the manager so.
fn stop() {
    let mut stopping = STOPPING.lock();
    if !*stopping {
        *stopping = true;
        report(SERVICE_STOP_PENDING, None, 1, WAIT_HINT);
        STOP_ASKED.notify_all();
    }
}

fn is_stopping() -> bool {
    *STOPPING.lock()
}

/// The manager's control requests.
extern "system" fn control(
    control: u32,
    _event_type: u32,
    _event_data: *mut c_void,
    _context: *mut c_void,
) -> u32 {
    match control {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
            stop();
            NO_ERROR
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR,
        _ => ERROR_CALL_NOT_IMPLEMENTED,
    }
}

/// The code by which a service that failed says why: the last Winsock error, where one ended it.
fn failure_code(error: &Error) -> u32 {
    match error {
        Error::Listen { code, .. } | Error::ListenTimeout { code, .. } if *code != 0 => {
            code.cast_unsigned()
        }
        _ => 1,
    }
}

/// The service's entry, which the dispatcher calls on its own thread.
#[allow(unsafe_code)]
extern "system" fn service_main(_count: u32, _arguments: *mut PWSTR) {
    let name = wide(SERVICE_NAME);
    // SAFETY: the name is NUL-ended and outlives the call; the handler is a static function.
    let handle = unsafe { RegisterServiceCtrlHandlerExW(name.as_ptr(), Some(control), null()) };
    if handle.is_null() {
        return;
    }
    let _ = STATUS.set(handle as usize);
    report_alive(SERVICE_START_PENDING, 1, WAIT_HINT);
    let clock = ServiceClock {
        started: Instant::now(),
    };
    let served = serve(&clock, || {
        report_alive(SERVICE_RUNNING, 0, Duration::ZERO);
    });
    let failure = served.err().map(|error| {
        note(&format!("the service failed: {error}"));
        failure_code(&error)
    });
    report(SERVICE_STOPPED, failure, 0, Duration::ZERO);
}

/// Runs the service under the service control manager until it is stopped.
#[allow(unsafe_code)]
pub fn run() -> Result<(), Error> {
    let mut name = wide(SERVICE_NAME);
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: name.as_mut_ptr(),
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW {
            lpServiceName: null_mut(),
            lpServiceProc: None,
        },
    ];
    // SAFETY: the table ends with a null entry; it and the name live until the dispatcher
    // returns, which is when the service stopped.
    if unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } == 0 {
        return Err(system_error("start the service dispatcher")(
            io::Error::last_os_error(),
        ));
    }
    Ok(())
}

/// Runs the agent in the foreground, as the native agent tests do.
pub fn run_foreground() -> Result<(), Error> {
    let clock = ServiceClock {
        started: Instant::now(),
    };
    serve(&clock, || note("listening"))
}

struct ServiceClock {
    started: Instant,
}

impl StartupClock for ServiceClock {
    fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    fn sleep(&self, pause: Duration) {
        std::thread::sleep(pause);
    }

    fn checkpoint(&self, number: u32, wait_hint: Duration) {
        report_alive(SERVICE_START_PENDING, number, wait_hint);
    }

    fn is_stopping(&self) -> bool {
        is_stopping()
    }
}

/// Binds the listeners and serves until the service stops.
fn serve(clock: &ServiceClock, ready: impl FnOnce()) -> Result<(), Error> {
    let bounds = Bounds::DEFAULT;
    let bound = bind_with_retry(&bounds, clock, || {
        startup()?;
        let family = provider_family();
        // An attempt that fails drops what it bound before the next.
        let work = VsockListener::bind(family, AGENT_PORT)?;
        let forward = VsockListener::bind(family, FORWARD_PORT)?;
        let management = VsockListener::bind(family, MANAGEMENT_PORT)?;
        Ok([Arc::new(work), Arc::new(forward), Arc::new(management)])
    });
    let listeners = match bound {
        Ok(listeners) => listeners,
        Err(StartupError::Stopped) => return Ok(()),
        Err(StartupError::Fatal(failure)) => {
            return ListenSnafu {
                action: failure.action,
                code: failure.code,
            }
            .fail();
        }
        Err(StartupError::TimedOut(failure)) => {
            return ListenTimeoutSnafu {
                seconds: bounds.listen_timeout.as_secs(),
                action: failure.action,
                code: failure.code,
            }
            .fail();
        }
    };
    let agent = Agent::new(WindowsPlatform, bounds);
    agent.mark_ready();
    ready();
    let ports = [Some(Port::Agent), None, Some(Port::Management)];
    let mut threads = Vec::new();
    for (listener, port) in listeners.iter().zip(ports) {
        let agent = agent.clone();
        let listener = Arc::clone(listener);
        let thread = std::thread::Builder::new()
            .name("agentrun-accept".to_string())
            .stack_size(bounds.thread_stack)
            .spawn(move || {
                let ended = accept_loop(&agent, &listener, port);
                // One that ended by its listener ends the others.
                stop();
                ended
            })
            .map_err(system_error("start an accept thread"))?;
        threads.push(thread);
    }
    {
        let mut stopping = STOPPING.lock();
        while !*stopping {
            STOP_ASKED.wait(&mut stopping);
        }
    }
    for listener in &listeners {
        listener.close();
    }
    agent.end_executions();
    end_accepts(threads)
}

/// Waits for the accept threads of a service that stops, waking each that still waits for a
/// connection. Answers the error that ended one, if one did.
#[allow(unsafe_code)]
fn end_accepts(threads: Vec<JoinHandle<Result<(), i32>>>) -> Result<(), Error> {
    let asked = Instant::now();
    loop {
        let waiting: Vec<_> = threads.iter().filter(|t| !t.is_finished()).collect();
        if waiting.is_empty() {
            break;
        }
        if asked.elapsed() >= STOP_DEADLINE {
            return ListenSnafu {
                action: "end the accepts",
                code: WSAETIMEDOUT,
            }
            .fail();
        }
        for thread in waiting {
            // SAFETY: the handle is of a thread not joined yet; the call only ends its pending
            // synchronous I/O, and answers an error where it has none.
            unsafe { CancelSynchronousIo(thread.as_raw_handle()) };
        }
        std::thread::sleep(WAKE_EVERY);
    }
    for thread in threads {
        if let Ok(Err(code)) = thread.join() {
            return ListenSnafu {
                action: "accept a connection",
                code,
            }
            .fail();
        }
    }
    Ok(())
}

/// Accepts connections from the host until the service stops, or the listener is gone, which
/// answers its error; a forward when `port` is none.
fn accept_loop(
    agent: &Agent<WindowsPlatform>,
    listener: &VsockListener,
    port: Option<Port>,
) -> Result<(), i32> {
    let bounds = *agent.bounds();
    let mut failures: u32 = 0;
    loop {
        let accepted = listener.accept(bounds.io_timeout);
        if is_stopping() {
            return Ok(());
        }
        let (stream, peer) = match accepted {
            Ok(accepted) => {
                failures = 0;
                accepted
            }
            Err(code) if accept_disposition(code) == Disposition::Fatal => return Err(code),
            Err(code) => {
                failures = failures.saturating_add(1);
                if failures.is_power_of_two() {
                    super::note(&format!(
                        "no connection could be accepted {failures} times in a row: error {code}"
                    ));
                }
                std::thread::sleep(accept_pause(failures));
                continue;
            }
        };
        // Reachability is the agent's whole trust boundary: only the host is served.
        if !peer.is_some_and(|peer| peer.is_host()) {
            stream.close();
            continue;
        }
        let accepted_uptime_us = system::uptime_us();
        if stream.set_write_deadline(Some(bounds.io_timeout)).is_err() {
            stream.close();
            continue;
        }
        let stream: Arc<VsockStream> = Arc::new(stream);
        let agent = agent.clone();
        let spawned = match port {
            Some(port) => {
                let Some(slot) = agent.admit_connection(port) else {
                    stream.close();
                    continue;
                };
                let stream = Arc::clone(&stream);
                std::thread::Builder::new()
                    .name("agentrun-connection".to_string())
                    .stack_size(bounds.thread_stack)
                    .spawn(move || agent.serve(stream, port, slot, accepted_uptime_us))
            }
            None => {
                let slot = agent.admit_forward();
                let refusal = agent.forward_refusal(slot.as_ref());
                let stream = Arc::clone(&stream);
                std::thread::Builder::new()
                    .name("agentrun-forward".to_string())
                    .stack_size(bounds.thread_stack)
                    .spawn(move || {
                        serve_forward(stream, refusal, bounds.io_timeout, dial);
                        drop(slot);
                    })
            }
        };
        if spawned.is_err() {
            stream.close();
        }
    }
}

/// A service manager handle, closed once.
struct ScHandle(SC_HANDLE);

impl Drop for ScHandle {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the handle came from the manager and is closed once.
        unsafe { CloseServiceHandle(self.0) };
    }
}

fn state_of(state: u32) -> ServiceState {
    match state {
        SERVICE_STOPPED => ServiceState::Stopped,
        SERVICE_START_PENDING => ServiceState::StartPending,
        SERVICE_STOP_PENDING => ServiceState::StopPending,
        SERVICE_CONTINUE_PENDING => ServiceState::ContinuePending,
        SERVICE_PAUSE_PENDING => ServiceState::PausePending,
        SERVICE_PAUSED => ServiceState::Paused,
        _ => ServiceState::Running,
    }
}

/// Installs the service, or updates a stopped one; refuses a running one.
#[allow(unsafe_code)]
pub fn install() -> Result<(), Error> {
    let failed = |action: &str| system_error(action)(io::Error::last_os_error());
    // SAFETY: the local manager's active database; null names are the defaults.
    let manager = unsafe {
        OpenSCManagerW(
            null(),
            null(),
            SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE,
        )
    };
    if manager.is_null() {
        return Err(failed("open the service manager"));
    }
    let manager = ScHandle(manager);
    let name = wide(SERVICE_NAME);
    let display = wide(DISPLAY_NAME);
    let binary = wide(&binary_path());
    // The account is always named: a null one would leave what the service had, and an image's
    // own may be another. The local system has no password.
    let account = wide("LocalSystem");
    let password = wide("");
    // SAFETY: the name is NUL-ended; a missing service answers null.
    let existing = unsafe { OpenServiceW(manager.0, name.as_ptr(), SERVICE_ALL_ACCESS) };
    let existing = (!existing.is_null()).then(|| ScHandle(existing));
    let state = match &existing {
        None => None,
        Some(service) => {
            let mut status = SERVICE_STATUS::default();
            // SAFETY: the service is open and `status` is a valid out pointer.
            if unsafe { QueryServiceStatus(service.0, &mut status) } == 0 {
                return Err(failed("read the service's state"));
            }
            Some(state_of(status.dwCurrentState))
        }
    };
    let service = match (install_step(state)?, existing) {
        (InstallStep::Update, Some(service)) => {
            // SAFETY: the service is open; every string is NUL-ended or null (unchanged).
            let changed = unsafe {
                ChangeServiceConfigW(
                    service.0,
                    SERVICE_WIN32_OWN_PROCESS,
                    SERVICE_AUTO_START,
                    SERVICE_ERROR_NORMAL,
                    binary.as_ptr(),
                    null(),
                    null_mut(),
                    null(),
                    account.as_ptr(),
                    password.as_ptr(),
                    display.as_ptr(),
                )
            };
            if changed == 0 {
                return Err(failed("update the service"));
            }
            service
        }
        _ => {
            // SAFETY: the manager is open; every string is NUL-ended or null.
            let created = unsafe {
                CreateServiceW(
                    manager.0,
                    name.as_ptr(),
                    display.as_ptr(),
                    SERVICE_ALL_ACCESS,
                    SERVICE_WIN32_OWN_PROCESS,
                    SERVICE_AUTO_START,
                    SERVICE_ERROR_NORMAL,
                    binary.as_ptr(),
                    null(),
                    null_mut(),
                    null(),
                    account.as_ptr(),
                    password.as_ptr(),
                )
            };
            if created.is_null() {
                return Err(failed("create the service"));
            }
            ScHandle(created)
        }
    };
    // No failure actions: a crash is not restarted.
    let actions = SERVICE_FAILURE_ACTIONSW {
        dwResetPeriod: 0,
        lpRebootMsg: null_mut(),
        lpCommand: null_mut(),
        cActions: 0,
        lpsaActions: null_mut(),
    };
    // SAFETY: the service is open; the structure the level names outlives the call.
    let set = unsafe {
        ChangeServiceConfig2W(
            service.0,
            SERVICE_CONFIG_FAILURE_ACTIONS,
            (&raw const actions).cast(),
        )
    };
    if set == 0 {
        return Err(failed("clear the service's failure actions"));
    }
    Ok(())
}
