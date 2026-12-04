//! Executions over Win32: `CreateProcessW` with the command line and environment block the
//! crate builds, three pipes whose child ends are the only handles inherited, and atomic
//! assignment to a job object at creation. The job kills on close and on an unhandled
//! exception; when the execution's own process exits, the job ends what it left.

use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::marker::PhantomData;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use std::sync::Arc;

use parking_lot::Mutex;
use windows_sys::Win32::Foundation::{
    HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::JobObjects::{
    CreateJobObjectW, JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, GetExitCodeProcess, INFINITE, InitializeProcThreadAttributeList,
    LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_JOB_LIST, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOEXW,
    STARTUPINFOW, UpdateProcThreadAttribute, WaitForSingleObject,
};

use super::owned;
use crate::command_line::{command_line, environment_block, merged_environment, wide};
use crate::platform::{LaunchSpec, ProcessControl, SpawnError, Spawned};
use crate::refusal::{internal, io as io_refusal};

/// The exit code a killed execution reports.
const KILLED: u32 = 1;

/// A pipe: the parent's end and the child's inheritable end.
#[allow(unsafe_code)]
fn pipe(child_reads: bool) -> io::Result<(OwnedHandle, OwnedHandle)> {
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let mut read: HANDLE = null_mut();
    let mut write: HANDLE = null_mut();
    // SAFETY: both out pointers are valid locals and the attributes outlive the call.
    if unsafe { CreatePipe(&mut read, &mut write, &attributes, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let read = owned(read)?;
    let write = owned(write)?;
    let (parent, child) = if child_reads {
        (write, read)
    } else {
        (read, write)
    };
    // SAFETY: `parent` is a valid handle this process owns; only its inherit flag changes.
    if unsafe { SetHandleInformation(parent.as_raw_handle(), HANDLE_FLAG_INHERIT, 0) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((parent, child))
}

/// A job that kills its processes when it closes or one of them faults unhandled.
#[allow(unsafe_code)]
fn job() -> io::Result<OwnedHandle> {
    // SAFETY: no security attributes and no name: an anonymous job this process owns.
    let job = owned(unsafe { CreateJobObjectW(null(), null()) })?;
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags =
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION;
    // SAFETY: `limits` is the structure the information class names, passed with its size.
    let set = unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast::<c_void>(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    };
    if set == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

/// A process-and-thread attribute list whose values borrow from `'a`.
struct AttributeList<'a> {
    buffer: Vec<u64>,
    values: PhantomData<&'a ()>,
}

impl<'a> AttributeList<'a> {
    #[allow(unsafe_code)]
    fn new(count: u32) -> io::Result<AttributeList<'a>> {
        let mut size = 0usize;
        // SAFETY: a null list only asks for the size of a list of `count` attributes; this call
        // is expected to fail.
        unsafe { InitializeProcThreadAttributeList(null_mut(), count, 0, &mut size) };
        let mut buffer = vec![0u64; size.div_ceil(8).max(1)];
        // SAFETY: the buffer holds at least `size` bytes, aligned for the list.
        let initialized = unsafe {
            InitializeProcThreadAttributeList(buffer.as_mut_ptr().cast(), count, 0, &mut size)
        };
        if initialized == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(AttributeList {
            buffer,
            values: PhantomData,
        })
    }

    fn as_list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.buffer.as_mut_ptr().cast()
    }

    /// Sets `attribute` to `value`, which the list borrows until it is dropped.
    #[allow(unsafe_code)]
    fn set(&mut self, attribute: u32, value: &'a [HANDLE]) -> io::Result<()> {
        let list = self.as_list();
        // SAFETY: the list was initialized; `value` is a live array of handles of the size
        // passed, and the lifetime keeps it alive while the list holds it.
        let updated = unsafe {
            UpdateProcThreadAttribute(
                list,
                0,
                attribute as usize,
                value.as_ptr().cast::<c_void>(),
                size_of_val(value),
                null_mut(),
                null(),
            )
        };
        if updated == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl Drop for AttributeList<'_> {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        let list = self.as_list();
        // SAFETY: the list was initialized in `new` and is deleted once.
        unsafe { DeleteProcThreadAttributeList(list) };
    }
}

/// An execution's process and job.
struct JobControl {
    process: OwnedHandle,
    job: Mutex<Option<OwnedHandle>>,
}

impl ProcessControl for JobControl {
    #[allow(unsafe_code)]
    fn kill(&self) -> io::Result<()> {
        let job = self.job.lock();
        let Some(job) = job.as_ref() else {
            return Ok(());
        };
        // SAFETY: the job handle is open while the lock holds it.
        if unsafe { TerminateJobObject(job.as_raw_handle(), KILLED) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    #[allow(unsafe_code)]
    fn wait(&self) -> io::Result<u32> {
        let process = self.process.as_raw_handle();
        // SAFETY: the process handle is open for the life of `self`.
        if unsafe { WaitForSingleObject(process, INFINITE) } != WAIT_OBJECT_0 {
            return Err(io::Error::last_os_error());
        }
        let mut code = 0u32;
        // SAFETY: as above; `code` is a valid out pointer.
        if unsafe { GetExitCodeProcess(process, &mut code) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(code)
    }

    fn end_descendants(&self) {
        let _ = self.kill();
        // Closing the job ends anything it still holds.
        drop(self.job.lock().take());
    }
}

/// Starts an execution.
#[allow(unsafe_code)]
pub fn spawn(spec: &LaunchSpec) -> Result<Spawned, SpawnError> {
    let refused = |action: &str, error: io::Error| SpawnError::refused(io_refusal(action, &error));
    let program = spec
        .argv
        .first()
        .map(|program| wide(program))
        .ok_or_else(|| SpawnError::refused(internal("an execution names its program")))?;
    let mut line = command_line(&spec.argv).map_err(SpawnError::refused)?;
    let base = std::env::vars_os().map(|(name, value)| {
        (
            name.to_string_lossy().into_owned(),
            value.to_string_lossy().into_owned(),
        )
    });
    let environment = environment_block(&merged_environment(base, spec.env.as_ref()));
    let cwd = spec.cwd.as_deref().map(wide);
    let (stdin, child_stdin) = pipe(true).map_err(|e| refused("create the input pipe", e))?;
    let (stdout, child_stdout) = pipe(false).map_err(|e| refused("create the output pipe", e))?;
    let (stderr, child_stderr) = pipe(false).map_err(|e| refused("create the error pipe", e))?;
    let job = job().map_err(|e| refused("create the job object", e))?;
    let inherited = [
        child_stdin.as_raw_handle(),
        child_stdout.as_raw_handle(),
        child_stderr.as_raw_handle(),
    ];
    let jobs = [job.as_raw_handle()];
    let mut attributes =
        AttributeList::new(2).map_err(|e| refused("create the attribute list", e))?;
    attributes
        .set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &inherited)
        .map_err(|e| refused("name the inherited handles", e))?;
    attributes
        .set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs)
        .map_err(|e| refused("name the job", e))?;
    let mut startup = STARTUPINFOEXW::default();
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = inherited[0];
    startup.StartupInfo.hStdOutput = inherited[1];
    startup.StartupInfo.hStdError = inherited[2];
    startup.lpAttributeList = attributes.as_list();
    let mut info = PROCESS_INFORMATION::default();
    let cwd_ptr = cwd.as_ref().map_or(null(), |cwd| cwd.as_ptr());
    // SAFETY: every pointer is to a live local that outlives the call: the NUL-ended program,
    // the mutable command line, the environment block ended by two NULs, the directory, and the
    // extended startup information whose attribute list borrows the handle and job arrays.
    let created = unsafe {
        CreateProcessW(
            program.as_ptr(),
            line.as_mut_ptr(),
            null(),
            null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_NO_WINDOW,
            environment.as_ptr().cast::<c_void>(),
            cwd_ptr,
            (&raw const startup).cast::<STARTUPINFOW>(),
            &mut info,
        )
    };
    drop(attributes);
    if created == 0 {
        return Err(refused("start the program", io::Error::last_os_error()));
    }
    // The child holds its ends now.
    drop((child_stdin, child_stdout, child_stderr));
    let _thread = owned(info.hThread);
    let process = owned(info.hProcess).map_err(|error| SpawnError {
        error: io_refusal("hold the started process", &error),
        indeterminate: true,
    })?;
    Ok(Spawned {
        pid: info.dwProcessId,
        stdin: Box::new(File::from(stdin)),
        stdout: Box::new(File::from(stdout)),
        stderr: Box::new(File::from(stderr)),
        control: Arc::new(JobControl {
            process,
            job: Mutex::new(Some(job)),
        }),
    })
}
