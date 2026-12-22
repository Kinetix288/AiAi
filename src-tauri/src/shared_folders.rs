//! Only local directories explicitly selected by the user. No writes or shell interpolation.
use crate::paths::PortablePaths;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use tauri::Manager;
use windows::Win32::{System::Com::*, UI::Shell::*};
type R<T> = Result<T, String>;

#[tauri::command]
pub async fn pick_shared_folder(app: tauri::AppHandle) -> R<Option<String>> {
    let hwnd = app
        .get_webview_window(crate::window::DASHBOARD_LABEL)
        .and_then(|w| w.hwnd().ok())
        .map(|h| h.0 as isize)
        .unwrap_or_default();
    tokio::task::spawn_blocking(move || unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| e.to_string())?;
        let result = pick(hwnd);
        CoUninitialize();
        let Some(path) = result.map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        root(&path)?;
        Ok(Some(path))
    })
    .await
    .map_err(|e| e.to_string())?
}
unsafe fn pick(hwnd: isize) -> windows::core::Result<Option<String>> {
    let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
    dialog.SetOptions(
        dialog.GetOptions()?
            | FOS_PICKFOLDERS
            | FOS_FORCEFILESYSTEM
            | FOS_PATHMUSTEXIST
            | FOS_DONTADDTORECENT
            | FOS_NOCHANGEDIR,
    )?;
    dialog.SetTitle(windows::core::w!("Share a folder for read-only access"))?;
    if let Err(e) = dialog.Show(windows::Win32::Foundation::HWND(hwnd as _)) {
        if e.code() == windows::core::HRESULT::from_win32(1223) {
            return Ok(None);
        }
        return Err(e);
    }
    let raw = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
    let name = raw.to_string();
    CoTaskMemFree(Some(raw.0.cast()));
    Ok(Some(name?))
}

fn safe_part(s: &str) -> bool {
    let stem = s.split('.').next().unwrap_or("").trim().to_uppercase();
    !s.is_empty()
        && !s.ends_with(['.', ' '])
        && !s.contains([':', '*', '?', '<', '>', '|', '"'])
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.chars().count() == 4
            && stem.chars().last().is_some_and(|c| c.is_numeric()))
}
fn root(raw: &str) -> R<PathBuf> {
    let bytes = raw.as_bytes();
    if bytes.len() < 4
        || !bytes[0].is_ascii_alphabetic()
        || &bytes[1..3] != b":\\"
        || raw.contains('/')
        || !raw[3..].split('\\').all(safe_part)
    {
        return Err("Choose a local subfolder, not an entire drive or network share.".into());
    }
    let path = Path::new(raw);
    if path.ancestors().any(PortablePaths::is_link_or_reparse) || !path.is_dir() {
        return Err(
            "Folder missing or redirected. Choose an existing folder without links.".into(),
        );
    }
    path.canonicalize().map_err(|e| e.to_string())
}
pub fn validate(folders: &[String]) -> R<()> {
    if folders.len() > 8 {
        return Err("Share up to eight folders per preset.".into());
    }
    for path in folders {
        root(path)?;
    }
    Ok(())
}
fn target(base: &Path, rel: &str) -> R<PathBuf> {
    let mut path = base.to_owned();
    if !rel.is_empty() {
        for name in rel.split(['\\', '/']) {
            if !safe_part(name) {
                return Err("Use a relative path inside the chosen folder.".into());
            }
            path.push(name);
            if PortablePaths::is_link_or_reparse(&path) {
                return Err("Linked paths are blocked.".into());
            }
        }
    }
    let actual = path.canonicalize().map_err(|_| "Path unavailable.")?;
    if !actual.starts_with(base) {
        return Err("Outside shared folder.".into());
    }
    Ok(actual)
}
pub fn call(folders: &[String], args: &serde_json::Value, list: bool) -> R<String> {
    use windows::{
        core::{w, HSTRING},
        Win32::UI::WindowsAndMessaging::*,
    };
    let index = args["folder"]
        .as_u64()
        .and_then(|v| v.checked_sub(1))
        .ok_or("Select a folder number.")?;
    let raw = folders.get(index as usize).ok_or("Folder not shared.")?;
    let rel = args["path"].as_str().ok_or("Provide a relative path.")?;
    let base = root(raw)?;
    let path = target(&base, rel)?;
    if list != path.is_dir() || (!list && !path.is_file()) {
        return Err("Choose a matching file or directory.".into());
    }
    let action = if list {
        "List folder names"
    } else {
        "Read text file"
    };
    let message=HSTRING::from(format!("Allow once? {action}\n\n{}\n\nThe requesting client will receive the result. Only approve trusted requests.",path.display()));
    if unsafe {
        MessageBoxW(
            None,
            &message,
            w!("AiAi - Folder access"),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND,
        )
    } != IDYES
    {
        return Err("Access declined.".into());
    }
    approved_read(raw, &base, rel, path, list)
}

fn approved_read(raw: &str, base: &Path, rel: &str, path: PathBuf, list: bool) -> R<String> {
    if root(raw)? != base || target(base, rel)? != path {
        return Err("Folder changed.".into());
    }
    if list {
        let mut names = vec![];
        for item in fs::read_dir(path)
            .map_err(|e| e.to_string())?
            .take(100)
            .flatten()
        {
            if !PortablePaths::is_link_or_reparse(&item.path()) {
                names.push(serde_json::json!({"name":item.file_name().to_string_lossy(),"directory":item.path().is_dir()}))
            }
        }
        Ok(serde_json::json!({"untrusted_entries":names}).to_string())
    } else {
        let f = fs::File::open(&path).map_err(|_| "Cannot open file.")?;
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::{Foundation::HANDLE, Storage::FileSystem::*};
        let mut buf = vec![0u16; 32768];
        let n = unsafe {
            GetFinalPathNameByHandleW(HANDLE(f.as_raw_handle()), &mut buf, FILE_NAME_NORMALIZED)
        } as usize;
        if n == 0 || n >= buf.len() || Path::new(&String::from_utf16_lossy(&buf[..n])) != path {
            return Err("File location changed.".into());
        }
        let mut text = String::new();
        f.take(32769)
            .read_to_string(&mut text)
            .map_err(|_| "Only UTF-8 text files are supported.")?;
        if text.len() > 32768 || text.contains('\0') {
            return Err("Choose a text file up to 32 KiB.".into());
        }
        Ok(serde_json::json!({"untrusted_text":text}).to_string())
    }
}
#[test]
fn rejects_escapes() {
    for s in [r"C:\", r"\\host\share", r"C:\a\..\b", r"\\?\C:\a"] {
        assert!(root(s).is_err())
    }
    for s in ["..", ".. ", "NUL.txt", "a:b", "CON", "a."] {
        assert!(!safe_part(s))
    }
    let dir = std::env::temp_dir().canonicalize().unwrap();
    assert_eq!(target(&dir, "").unwrap(), dir);
    for s in ["../a", r"C:\file", r"\\host\share", "a:stream", "./x"] {
        assert!(target(&dir, s).is_err())
    }
}

#[test]
fn reads_a_temporary_text_file_and_detects_changes() {
    let dir = std::env::temp_dir().join(format!("spark-read-{}", rand::random::<u64>()));
    fs::create_dir(&dir).unwrap();
    let raw = dir.to_str().unwrap();
    let base = root(raw).unwrap();
    let path = dir.join("example.txt");
    fs::write(&path, "Test document").unwrap();
    let selected = target(&base, "example.txt").unwrap();
    assert!(approved_read(raw, &base, "", base.clone(), true)
        .unwrap()
        .contains("example.txt"));
    assert!(
        approved_read(raw, &base, "example.txt", selected.clone(), false)
            .unwrap()
            .contains("Test document")
    );
    fs::write(&path, vec![b'a'; 32769]).unwrap();
    assert!(approved_read(raw, &base, "example.txt", selected.clone(), false).is_err());
    fs::remove_file(path).unwrap();
    assert!(approved_read(raw, &base, "example.txt", selected, false).is_err());
    fs::remove_dir(dir).unwrap();
}
