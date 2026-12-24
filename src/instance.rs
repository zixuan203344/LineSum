//! Windows single instance, scoped to the interactive logon session. No
//! background listener: the main window already has a native message pump.
use std::{
    io, ptr,
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{
            CloseHandle, HANDLE, HWND, LPARAM, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT,
        },
        System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject},
        UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, EnumWindows, GetPropW, GetWindowThreadProcessId,
            PostMessageW, RemovePropW, SetPropW, WM_APP,
        },
    },
    core::{PCWSTR, w},
};

pub(crate) const ACTIVATE: u32 = WM_APP + 0x4fd;
#[cfg(not(test))]
const ROOT: PCWSTR = w!("LineSum.zixuan203344.RootWindow.1");
#[cfg(test)]
const ROOT: PCWSTR = w!("LineSum.Tests.RootWindow.1");

/// Held by the creating thread until eframe has saved and torn down the app.
pub struct Instance(HANDLE);

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}

/// Return None when another instance accepted our activation request.
pub fn acquire_or_activate() -> io::Result<Option<Instance>> {
    #[cfg(not(test))]
    let name = w!("Local\\LineSum.zixuan203344.Session.1");
    #[cfg(test)]
    let name = w!("Local\\LineSum.Tests.Session.1");
    acquire(name, notify_window)
}

fn acquire(name: PCWSTR, mut notify: impl FnMut() -> bool) -> io::Result<Option<Instance>> {
    // An existing handle is not proof of ownership during shutdown.
    let handle = unsafe { CreateMutexW(ptr::null(), 0, name) };
    if handle.is_null() {
        let error = io::Error::last_os_error();
        return if notify() { Ok(None) } else { Err(error) };
    }
    let start = Instant::now();
    let mut wait = 0;
    let result = loop {
        match unsafe { WaitForSingleObject(handle, wait) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED => return Ok(Some(Instance(handle))),
            WAIT_TIMEOUT if notify() => break Ok(None),
            WAIT_TIMEOUT if start.elapsed() < Duration::from_secs(8) => {
                // Only a simultaneous second launch waits for the first HWND.
                wait = 30;
            }
            WAIT_TIMEOUT => {
                break Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "已有实例尚未就绪。",
                ));
            }
            _ => break Err(io::Error::last_os_error()),
        }
    };
    unsafe {
        CloseHandle(handle);
    }
    result
}

// Only mark the main HWND after its subclass is ready. A matching title
// alone could also find settings windows or unrelated documents.
pub(crate) fn attach(hwnd: HWND) -> bool {
    unsafe { SetPropW(hwnd, ROOT, hwnd) != 0 }
}

pub(crate) fn detach(hwnd: HWND) {
    unsafe {
        RemovePropW(hwnd, ROOT);
    }
}

fn notify_window() -> bool {
    unsafe extern "system" fn find(hwnd: HWND, data: LPARAM) -> i32 {
        // EnumWindows is synchronous and includes hidden/minimized windows.
        unsafe {
            if GetPropW(hwnd, ROOT) == hwnd {
                *(data as *mut HWND) = hwnd;
                return 0;
            }
        }
        1
    }
    let mut target: HWND = ptr::null_mut();
    unsafe {
        EnumWindows(Some(find), (&raw mut target) as LPARAM);
        if target.is_null() {
            return false;
        }
        let mut pid = 0;
        if GetWindowThreadProcessId(target, &mut pid) == 0 || pid == 0 {
            return false;
        }
        // Transfer the foreground launcher's permission to the window's own
        // thread, which knows how to undo tray and edge hiding.
        AllowSetForegroundWindow(pid);
        PostMessageW(target, ACTIVATE, 0, 0) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secondary_launch_waits_for_the_window_and_never_owns_the_lock() {
        let name: Vec<u16> = format!("Local\\LineSum.test.{}\0", std::process::id())
            .encode_utf16()
            .collect();
        let first = acquire(name.as_ptr(), || unreachable!()).unwrap().unwrap();
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    let mut tries = 0;
                    let duplicate = acquire(name.as_ptr(), || {
                        tries += 1;
                        tries == 2
                    })
                    .unwrap();
                    assert!(duplicate.is_none());
                    assert_eq!(tries, 2);
                })
                .join()
                .unwrap();
        });
        drop(first);
        assert!(acquire(name.as_ptr(), || unreachable!()).unwrap().is_some());
    }
}
