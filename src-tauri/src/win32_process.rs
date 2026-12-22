use std::collections::BTreeSet;
use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::Dialogs::{
    CommDlgExtendedError, GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
    TranslateMessage, MSG, SW_SHOWNORMAL, WM_ENDSESSION, WM_QUERYENDSESSION, WNDCLASSW,
    WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};

use crate::config::BrowserConfig;

#[derive(Debug, Clone, Copy)]
pub struct DiskSpaceInfo {
    pub free_bytes: u64,
    pub total_bytes: u64,
}

static SHUTDOWN_CALLBACK: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Win32 Job Object guard with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
/// Ensures `llama-server.exe` is always terminated if the launcher exits or crashes.
pub struct JobGuard {
    handle: usize,
}

impl JobGuard {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let job = CreateJobObjectW(None, None)
                .map_err(|e| format!("CreateJobObjectW failed: {}", e))?;

            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

            SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const c_void,
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .map_err(|e| {
                let _ = CloseHandle(job);
                format!("SetInformationJobObject failed: {}", e)
            })?;

            Ok(Self {
                handle: job.0 as usize,
            })
        }
    }

    pub fn assign_process_handle(&self, raw_process_handle: *mut c_void) -> Result<(), String> {
        unsafe {
            let job = HANDLE(self.handle as *mut c_void);
            let proc = HANDLE(raw_process_handle);
            AssignProcessToJobObject(job, proc)
                .map_err(|e| format!("AssignProcessToJobObject failed: {}", e))
        }
    }

    pub fn terminate(&self) {
        unsafe {
            let job = HANDLE(self.handle as *mut c_void);
            let _ = TerminateJobObject(job, 1);
        }
    }
}

impl Drop for JobGuard {
    fn drop(&mut self) {
        unsafe {
            let job = HANDLE(self.handle as *mut c_void);
            let _ = CloseHandle(job);
        }
    }
}

/// Fast (<1 ms) zero-shell process scan using `CreateToolhelp32Snapshot`.
/// Returns the first matching watchlist process name (case-insensitive).
pub fn find_conflicting_process(watchlist: &[String]) -> Option<String> {
    if watchlist.is_empty() {
        return None;
    }

    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W::default();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;

        let mut matched: Option<String> = None;

        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe_name = String::from_utf16_lossy(&entry.szExeFile[..len]);

                if let Some(hit) = watchlist
                    .iter()
                    .find(|w| w.trim().eq_ignore_ascii_case(&exe_name))
                {
                    matched = Some(hit.clone());
                    break;
                }

                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }

        let _ = CloseHandle(snapshot);
        matched
    }
}

const SYSTEM_PROCESS_DENYLIST: &[&str] = &[
    "system",
    "system idle process",
    "registry",
    "memory compression",
    "idle",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "services.exe",
    "lsass.exe",
    "lsm.exe",
    "winlogon.exe",
    "fontdrvhost.exe",
    "dwm.exe",
    "conhost.exe",
    "sihost.exe",
    "taskhostw.exe",
    "ctfmon.exe",
    "runtimebroker.exe",
    "searchindexer.exe",
    "searchhost.exe",
    "startmenuexperiencehost.exe",
    "shellexperiencehost.exe",
    "securityhealthservice.exe",
    "securityhealthsystray.exe",
    "msmpeng.exe",
    "nissrv.exe",
    "wmiprvse.exe",
    "spoolsv.exe",
    "dllhost.exe",
    "audiodg.exe",
    "svchost.exe",
    "explorer.exe",
    "dashost.exe",
    "wuauclt.exe",
    "trustedinstaller.exe",
    "tiworker.exe",
    "sppsvc.exe",
    "smartscreen.exe",
    "applicationframehost.exe",
    "textinputhost.exe",
    "lockapp.exe",
    "backgroundtaskhost.exe",
    "aiai-launcher.exe",
    "llama-server.exe",
    "msedgewebview2.exe",
];

/// Lists running user-facing executable names using `CreateToolhelp32Snapshot`,
/// deduplicated case-insensitively, sorted alphabetically, and excluding Windows system
/// and launcher processes.
pub fn list_running_user_processes() -> Vec<String> {
    let mut seen_lower = BTreeSet::<String>::new();
    let mut results = Vec::<String>::new();

    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return results;
        };
        let mut entry = PROCESSENTRY32W::default();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;

        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let exe_name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                let lower = exe_name.trim().to_lowercase();

                if !lower.is_empty()
                    && lower.ends_with(".exe")
                    && !SYSTEM_PROCESS_DENYLIST.contains(&lower.as_str())
                    && seen_lower.insert(lower)
                {
                    results.push(exe_name);
                }

                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }

        let _ = CloseHandle(snapshot);
    }

    results.sort_by_key(|a| a.to_lowercase());
    results
}

/// Query free and total disk space for the volume containing `path` using Win32 `GetDiskFreeSpaceExW`.
pub fn get_disk_space(path: &Path) -> Result<DiskSpaceInfo, String> {
    let mut probe = path.to_path_buf();
    while !probe.exists() {
        if let Some(parent) = probe.parent() {
            if parent == probe {
                break;
            }
            probe = parent.to_path_buf();
        } else {
            break;
        }
    }

    let wide: Vec<u16> = probe
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let mut free_available: u64 = 0;
    let mut total_bytes: u64 = 0;

    unsafe {
        GetDiskFreeSpaceExW(
            PCWSTR(wide.as_ptr()),
            Some(&mut free_available),
            Some(&mut total_bytes),
            None,
        )
        .map_err(|e| format!("GetDiskFreeSpaceExW failed for {}: {}", probe.display(), e))?;
    }

    Ok(DiskSpaceInfo {
        free_bytes: free_available,
        total_bytes,
    })
}

/// Native Win32 file picker filtered to `*.gguf`.
/// Passes `hwnd_owner` (the Dashboard HWND when available) so the dialog stays on top.
pub fn pick_gguf_file(hwnd_owner: Option<isize>, initial_dir: Option<&Path>) -> Result<Option<String>, String> {
    let filter: Vec<u16> = "GGUF Files (*.gguf)\0*.gguf\0All Files (*.*)\0*.*\0\0"
        .encode_utf16()
        .collect();
    let title: Vec<u16> = "Select GGUF File\0".encode_utf16().collect();
    let mut file_buf = vec![0u16; 32768];

    let init_dir_wide: Option<Vec<u16>> = initial_dir.filter(|p| p.exists()).map(|p| {
        p.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    });

    let mut ofn = OPENFILENAMEW::default();
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = HWND(hwnd_owner.unwrap_or(0) as *mut c_void);
    ofn.lpstrFilter = PCWSTR(filter.as_ptr());
    ofn.lpstrFile = PWSTR(file_buf.as_mut_ptr());
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = PCWSTR(title.as_ptr());
    if let Some(ref dir) = init_dir_wide {
        ofn.lpstrInitialDir = PCWSTR(dir.as_ptr());
    }
    ofn.Flags = OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;

    unsafe {
        if GetOpenFileNameW(&mut ofn).as_bool() {
            let len = file_buf
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(file_buf.len());
            let selected = String::from_utf16_lossy(&file_buf[..len]);
            Ok((!selected.is_empty()).then_some(selected))
        } else {
            let code = CommDlgExtendedError().0;
            if code == 0 {
                Ok(None)
            } else {
                Err(format!("Windows could not open the GGUF picker (0x{code:X})."))
            }
        }
    }
}

unsafe extern "system" fn shutdown_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_QUERYENDSESSION => LRESULT(1), // Never block Windows logoff/shutdown
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                if let Some(cb) = SHUTDOWN_CALLBACK.get() {
                    cb();
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Spawns a lightweight OS thread with an invisible **top-level** Win32 window so
/// Windows delivers `WM_QUERYENDSESSION` / `WM_ENDSESSION` even when dormant in the tray
/// with zero WebView2 windows open.
pub fn spawn_shutdown_listener<F>(on_shutdown: F)
where
    F: Fn() + Send + Sync + 'static,
{
    let _ = SHUTDOWN_CALLBACK.set(Box::new(on_shutdown));

    let _ = std::thread::Builder::new()
        .name("aiai-shutdown-listener".to_string())
        .spawn(|| unsafe {
            let Ok(hinstance) = GetModuleHandleW(None) else {
                return;
            };
            let class_name = w!("AIAI_Launcher_Shutdown_Class_v1");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(shutdown_wndproc),
                hInstance: hinstance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let Ok(_hwnd) = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class_name,
                w!("AIAI_Shutdown"),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                None,
                None,
                hinstance,
                None,
            ) else {
                return;
            };

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
}

/// Detect installed Chromium-based browser for `--app=` mode:
/// override_path -> Edge -> Chrome -> Brave.
pub fn detect_chromium(override_path: &str) -> Option<PathBuf> {
    let trimmed = override_path.trim();
    if !trimmed.is_empty() {
        let p = PathBuf::from(trimmed);
        if p.is_file() {
            return Some(p);
        }
    }

    let local_app_data = std::env::var("LOCALAPPDATA").unwrap_or_default();
    let mut candidates = vec![
        PathBuf::from(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
        PathBuf::from(r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"),
        PathBuf::from(r"C:\Program Files\Google\Chrome\Application\chrome.exe"),
        PathBuf::from(r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe"),
        PathBuf::from(r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe"),
    ];

    if !local_app_data.is_empty() {
        let base = PathBuf::from(local_app_data);
        candidates.push(base.join(r"Google\Chrome\Application\chrome.exe"));
        candidates.push(base.join(r"BraveSoftware\Brave-Browser\Application\brave.exe"));
    }

    candidates.into_iter().find(|p| p.is_file())
}

/// Always opens `http://127.0.0.1:<port>` locally even when `host = "0.0.0.0"`.
/// In `app_mode` (strict portable mode), validates and uses `<root>\cache\browser`
/// and refuses to silently fall back to the default C: browser profile.
/// When `app_mode` is false, delegates storage to the user's default system browser.
pub fn open_web_ui(
    browser: &BrowserConfig,
    port: u16,
    paths: &crate::paths::PortablePaths,
) -> Result<(), String> {
    let url = format!("http://127.0.0.1:{}", port);

    if browser.app_mode {
        let profile_dir = paths.root.join("cache").join("browser");
        paths.check_write(&profile_dir)?;
        let chromium = detect_chromium(&browser.chromium_path).ok_or_else(|| {
            format!(
                "App mode requires a Chromium browser (Edge/Chrome/Brave) to isolate profile data under {}.",
                profile_dir.display()
            )
        })?;
        std::fs::create_dir_all(&profile_dir)
            .map_err(|e| format!("Failed to create portable browser profile: {}", e))?;
        Command::new(&chromium)
            .arg(format!("--user-data-dir={}", profile_dir.display()))
            .arg(format!("--app={}", url))
            .spawn()
            .map_err(|e| format!("Failed to launch {}: {}", chromium.display(), e))?;
        return Ok(());
    }

    open_target_in_shell(&url)
}

/// Open a file or folder in its default Windows application / Explorer via `ShellExecuteW`.
pub fn open_path_in_shell(path: &Path) -> Result<(), String> {
    open_target_in_shell(&path.to_string_lossy())
}

fn open_target_in_shell(target: &str) -> Result<(), String> {
    let wide: Vec<u16> = std::ffi::OsStr::new(target)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let res = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
        if (res.0 as isize) <= 32 {
            return Err(format!(
                "ShellExecuteW failed for '{}' (code {})",
                target, res.0 as isize
            ));
        }
    }
    Ok(())
}
