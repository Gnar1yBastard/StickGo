//! Starting ffmpeg and ffprobe.

use std::path::Path;
use std::process::{Child, Command};

/// A command for a background tool: on Windows it opens no console window.
pub fn command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
    }
    command
}

/// Ties a started tool to the life of this process. Windows would otherwise
/// leave it running, and its file locked, if we crash or are ended from the
/// Task Manager. A failure is ignored: cancelling still kills the child.
#[cfg(windows)]
pub fn adopt(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::*;

    // Never closed on purpose: Windows closes it when the process ends, and
    // that is what kills the children.
    static JOB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let job = *JOB.get_or_init(|| {
        // SAFETY: no name and default security; the structure is plain data,
        // zero is a valid value of it, and its size is passed with it.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if !job.is_null() {
                let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    std::mem::size_of_val(&limits) as u32,
                );
            }
            job as usize
        }
    });
    if job != 0 {
        // SAFETY: both handles are open, the child's is owned by `child`.
        unsafe {
            AssignProcessToJobObject(job as _, child.as_raw_handle() as _);
        }
    }
}

#[cfg(not(windows))]
pub fn adopt(_child: &Child) {}
