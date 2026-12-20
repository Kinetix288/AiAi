use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use windows::core::w;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
    INFINITE,
};

pub enum SingleInstanceResult {
    Primary(SingleInstanceGuard),
    SecondarySignaled,
}

pub struct SingleInstanceGuard {
    mutex_handle: usize,
    wake_event_handle: usize,
    shutdown: Arc<AtomicBool>,
}

impl SingleInstanceGuard {
    /// Acquire the named Win32 single-instance mutex.
    /// If another instance is already running, signals its wake event and returns `SecondarySignaled`.
    pub fn acquire() -> Result<SingleInstanceResult, String> {
        unsafe {
            let mutex = CreateMutexW(None, false, w!("Local\\AIAI_Launcher_SingleInstance_v1"))
                .map_err(|e| format!("CreateMutexW failed: {}", e))?;

            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(mutex);
                if let Ok(event) = OpenEventW(
                    EVENT_MODIFY_STATE,
                    false,
                    w!("Local\\AIAI_Launcher_WakeEvent_v1"),
                ) {
                    let _ = SetEvent(event);
                    let _ = CloseHandle(event);
                }
                return Ok(SingleInstanceResult::SecondarySignaled);
            }

            let wake_event = CreateEventW(
                None,
                false,
                false,
                w!("Local\\AIAI_Launcher_WakeEvent_v1"),
            )
            .map_err(|e| {
                let _ = CloseHandle(mutex);
                format!("CreateEventW failed: {}", e)
            })?;

            Ok(SingleInstanceResult::Primary(Self {
                mutex_handle: mutex.0 as usize,
                wake_event_handle: wake_event.0 as usize,
                shutdown: Arc::new(AtomicBool::new(false)),
            }))
        }
    }

    /// Spawn a lightweight OS thread that listens for wake signals from secondary launches
    /// (e.g., user re-clicking the pinned taskbar `aiai-launcher.exe`).
    pub fn spawn_wake_listener<F>(&self, on_wake: F)
    where
        F: Fn() + Send + 'static,
    {
        let event_raw = self.wake_event_handle;
        let shutdown = Arc::clone(&self.shutdown);

        std::thread::Builder::new()
            .name("aiai-wake-listener".to_string())
            .spawn(move || unsafe {
                let handle = HANDLE(event_raw as *mut c_void);
                loop {
                    let wait = WaitForSingleObject(handle, INFINITE);
                    if shutdown.load(Ordering::SeqCst) {
                        break;
                    }
                    if wait == WAIT_OBJECT_0 {
                        on_wake();
                    } else {
                        break;
                    }
                }
            })
            .ok();
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        unsafe {
            let event = HANDLE(self.wake_event_handle as *mut c_void);
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
            let mutex = HANDLE(self.mutex_handle as *mut c_void);
            let _ = CloseHandle(mutex);
        }
    }
}
