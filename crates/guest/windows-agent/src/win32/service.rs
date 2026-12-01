//! The service: the dispatcher and its status, the listeners bound within `LISTEN_TIMEOUT` with
//! rising checkpoints, the accept loops with the host CID check, and the installation.

use std::ffi::c_void;
use std::io;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use agentrun_guest_wire::transport::{AGENT_PORT, FORWARD_PORT, MANAGEMENT_PORT};
use parking_lot::Mutex;
use windows_sys::Win32::Foundation::{ERROR_CALL_NOT_IMPLEMENTED, NO_ERROR};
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
use crate::listen::{StartupClock, StartupError, bind_with_retry};
use crate::profile::Port;
use crate::server::Agent;
use crate::service::{
    DISPLAY_NAME, InstallStep, SERVICE_NAME, ServiceState, binary_path, install_step,
};
use crate::transport::Transport;

/// The service's status handle, once registered.
static STATUS: OnceLock<usize> = OnceLock::new();

/// Set when the manager asks the service to stop.
static STOPPING: AtomicBool = AtomicBool::new(false);

/// The listeners, which a stop closes to end the accept loops.
static LISTENERS: Mutex<Vec<Arc<VsockListener>>> = Mutex::new(Vec::new());

/// Reports the service's state to the manager.
#[allow(unsafe_code)]
fn report(state: u32, exit_code: u32, checkpoint: u32, wait_hint: Duration) {
    let Some(&handle) = STATUS.get() else {
        return;
    };
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: if state == SERVICE_RUNNING {
            SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN
        } else {
            0
        },
        dwWin32ExitCode: exit_code,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: checkpoint,
        dwWaitHint: u32::try_from(wait_hint.as_millis()).unwrap_or(u32::MAX),
    };
    // SAFETY: the handle came from the registration and stays valid for the process; the
    // status outlives the call.
    unsafe { SetServiceStatus(handle as SERVICE_STATUS_HANDLE, &status) };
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
            report(SERVICE_STOP_PENDING, NO_ERROR, 1, Duration::from_secs(5));
            stop();
            NO_ERROR
        }
        SERVICE_CONTROL_INTERROGATE => NO_ERROR,
        _ => ERROR_CALL_NOT_IMPLEMENTED,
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
    report(SERVICE_START_PENDING, NO_ERROR, 1, Duration::from_secs(3));
    let clock = ServiceClock {
        started: Instant::now(),
    };
    let served = serve(&clock, || {
        report(SERVICE_RUNNING, NO_ERROR, 0, Duration::ZERO);
    });
    let exit = match served {
        Ok(()) => NO_ERROR,
        Err(error) => {
            note(&format!("the service failed: {error}"));
            // ERROR_SERVICE_SPECIFIC_ERROR is not needed: any nonzero code says it failed.
            1
        }
    };
    report(SERVICE_STOPPED, exit, 0, Duration::ZERO);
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

/// Stops the service: the listeners close and the accept loops end.
pub fn stop() {
    STOPPING.store(true, Ordering::Release);
    for listener in LISTENERS.lock().iter() {
        listener.close();
    }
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
        report(SERVICE_START_PENDING, NO_ERROR, number, wait_hint);
    }
}

/// Binds the listeners and serves until the service stops.
fn serve(clock: &ServiceClock, ready: impl FnOnce()) -> Result<(), Error> {
    let bounds = Bounds::DEFAULT;
    let listeners = bind_with_retry(&bounds, clock, || {
        startup()?;
        let family = provider_family();
        // An attempt that fails drops what it bound before the next.
        let work = VsockListener::bind(family, AGENT_PORT)?;
        let forward = VsockListener::bind(family, FORWARD_PORT)?;
        let management = VsockListener::bind(family, MANAGEMENT_PORT)?;
        Ok([Arc::new(work), Arc::new(forward), Arc::new(management)])
    })
    .map_err(|error| match error {
        StartupError::Fatal(failure) => ListenSnafu {
            action: failure.action,
            code: failure.code,
        }
        .build(),
        StartupError::TimedOut(failure) => ListenTimeoutSnafu {
            seconds: bounds.listen_timeout.as_secs(),
            action: failure.action,
            code: failure.code,
        }
        .build(),
    })?;
    let agent = Agent::new(WindowsPlatform, bounds);
    agent.mark_ready();
    *LISTENERS.lock() = listeners.to_vec();
    ready();
    let [work, forward, management] = listeners;
    let loops = [
        (work, Some(Port::Agent)),
        (forward, None),
        (management, Some(Port::Management)),
    ];
    let mut threads = Vec::new();
    for (listener, port) in loops {
        let agent = agent.clone();
        let thread = std::thread::Builder::new()
            .name("agentrun-accept".to_string())
            .stack_size(bounds.thread_stack)
            .spawn(move || accept_loop(&agent, &listener, port))
            .map_err(system_error("start an accept thread"))?;
        threads.push(thread);
    }
    for thread in threads {
        let _ = thread.join();
    }
    Ok(())
}

/// Accepts connections from the host until the service stops; a forward when `port` is none.
fn accept_loop(agent: &Agent<WindowsPlatform>, listener: &VsockListener, port: Option<Port>) {
    let bounds = *agent.bounds();
    loop {
        let accepted = listener.accept(bounds.io_timeout);
        if STOPPING.load(Ordering::Acquire) {
            return;
        }
        let (stream, peer) = match accepted {
            Ok(accepted) => accepted,
            Err(_) => {
                std::thread::sleep(Duration::from_millis(100));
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
                let stream = Arc::clone(&stream);
                std::thread::Builder::new()
                    .name("agentrun-forward".to_string())
                    .stack_size(bounds.thread_stack)
                    .spawn(move || {
                        serve_forward(stream, slot.is_none(), bounds.io_timeout, dial);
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
            // SAFETY: the service is open; every string is NUL-ended or null (unchanged), and
            // a null account keeps LocalSystem.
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
                    null(),
                    null(),
                    display.as_ptr(),
                )
            };
            if changed == 0 {
                return Err(failed("update the service"));
            }
            service
        }
        _ => {
            // SAFETY: the manager is open; every string is NUL-ended or null; a null account
            // is LocalSystem.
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
                    null(),
                    null(),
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
