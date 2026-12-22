//! Read option metadata from the installed llama-server. No shell is involved.
use crate::server::ServerManager;
use std::{ffi::OsString, process::Stdio, sync::Arc, time::Duration};

#[tauri::command]
pub async fn launch_help(mgr: tauri::State<'_, Arc<ServerManager>>) -> Result<String, String> {
    let cfg = mgr.config_clone();
    let dir = mgr.paths.validate_runtime_dir(&cfg)?;
    let exe = mgr.paths.resolve_path(&cfg.general.server_exe);
    if !exe
        .file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case("llama-server.exe"))
        || !exe.is_file()
    {
        return Err("Select an installed llama-server.exe to see its options.".into());
    }
    let mut command = tokio::process::Command::new(exe);
    command
        .current_dir(dir)
        .arg("--help")
        .stdin(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x08000000);
    let output = tokio::time::timeout(Duration::from_secs(12), command.output())
        .await
        .map_err(|_| "Reading server options timed out.")?
        .map_err(|_| "Could not start llama-server --help.")?;
    if !output.status.success() {
        return Err("The installed server did not return launch options.".into());
    }
    for bytes in [output.stdout, output.stderr] {
        let text = String::from_utf8_lossy(&bytes);
        if text.len() <= 1024 * 1024 && text.contains("--model") && text.contains("--host") {
            return Ok(crate::diagnostics::redact(&text, &cfg));
        }
    }
    Err("This runtime has an unfamiliar help format. Use the command editor.".into())
}

// Apply to effective arguments, including custom arguments and saved profiles.
pub fn tool_policy(args: &[OsString]) -> Result<bool, String> {
    let mut local = false;
    let mut unsafe_network = false;
    let mut tools = false;
    for (i, arg) in args.iter().enumerate() {
        let word = arg.to_str().unwrap_or_default();
        let (key, value) = word.split_once('=').unwrap_or_else(|| {
            (
                word,
                args.get(i + 1).and_then(|a| a.to_str()).unwrap_or_default(),
            )
        });
        match key.replace('_',"-").as_str() {
            "--tools" => tools = true,
            "--agent" | "-ag" => return Err("Use Launch options to choose individual tools instead of enabling the agent proxy.".into()),
            "--host" => {
                local = matches!(value, "localhost"|"127.0.0.1"|"::1");
                unsafe_network |= !local;
            }
            "--cors-origins" if value != "localhost" => unsafe_network = true,
            "--connect"|"--connect-code"|"--allow-unauthenticated-tools"|"--ui-mcp-proxy-allow-private-urls" => unsafe_network = true,
            _ => {}
        }
    }
    if tools && (!local || unsafe_network) {
        return Err("PC tools require localhost. Turn off LAN access, tunnels, private proxies and custom origins, or disable tools.".into());
    }
    Ok(tools)
}

#[cfg(windows)]
pub async fn confirm_preset(from: &str, to: &str) -> bool {
    use windows::{
        core::{w, HSTRING},
        Win32::UI::WindowsAndMessaging::{
            MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO,
        },
    };
    let message = format!(
        "Switch from {from:?} to {to:?} and restart llama-server?\n\nThis interrupts any response in progress and reloads the model. Choose No to keep the current session."
    );
    tokio::task::spawn_blocking(move || unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message),
            w!("AiAi - Confirm preset change"),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND,
        ) == IDYES
    })
    .await
    .unwrap_or(false)
}

#[cfg(not(windows))]
pub async fn confirm_preset(_: &str, _: &str) -> bool {
    false
}

#[cfg(windows)]
pub async fn confirm_tools() -> bool {
    use windows::{
        core::w,
        Win32::UI::WindowsAndMessaging::{
            MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONWARNING, MB_SETFOREGROUND, MB_YESNO,
        },
    };
    tokio::task::spawn_blocking(|| unsafe {
        MessageBoxW(None,
            w!("Allow the selected llama-server tools for this session?\n\nLocal clients can call these tools directly. Shell access can run commands and modify files with your Windows permissions. This is not a sandbox. Only allow trusted clients and prompts."),
            w!("AiAi - Local tool access"), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND) == IDYES
    }).await.unwrap_or(false)
}

#[cfg(not(windows))]
pub async fn confirm_tools() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    fn policy(args: &str) -> Result<bool, String> {
        tool_policy(
            &args
                .split_whitespace()
                .map(OsString::from)
                .collect::<Vec<_>>(),
        )
    }
    #[test]
    fn tools_require_an_explicit_loopback_listener() {
        assert!(!policy("--host 0.0.0.0 --jinja").unwrap());
        assert!(policy("--host=127.0.0.1 --tools exec_shell_command").unwrap());
        assert!(policy("--host ::1 --tools=read_file").unwrap());
        for args in [
            "--tools all",
            "--host 0.0.0.0 --tools=exec_shell_command",
            "--host localhost --agent",
            "--host localhost -ag",
            "--host localhost --tools all --connect",
            "--host localhost --tools all --cors_origins=*",
            "--host localhost --allow-unauthenticated-tools --tools read_file",
        ] {
            assert!(policy(args).is_err(), "{args}");
        }
    }
}
