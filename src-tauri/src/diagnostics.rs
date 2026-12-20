use crate::{config::AppConfig, icons::ServerStateKind, paths::PortablePaths, ports,
    server::ServerManager, win32_process};
use std::{fs, io::Write, path::PathBuf, sync::Arc};
use tauri::{AppHandle, State};

pub fn export(paths: &PortablePaths, prefix: &str, extension: &str, text: &str) -> Result<String, String> {
    let dir = paths.root.join("logs");
    paths.check_write(&dir)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let timestamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%f");
    let path = dir.join(format!("{prefix}-{timestamp}.{extension}"));
    let mut file = fs::OpenOptions::new().create_new(true).write(true).open(&path)
        .map_err(|e| e.to_string())?;
    file.write_all(text.as_bytes()).and_then(|_| file.sync_all()).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

pub(crate) fn redact(text: &str, cfg: &AppConfig) -> String {
    let mut result = text.to_string();
    let mut secrets = [cfg.downloads.hf_token.trim(), cfg.network.lan_api_key.trim()];
    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    for secret in secrets {
        if !secret.is_empty() { result = result.replace(secret, "[redacted]"); }
    }
    result
}

#[derive(serde::Serialize)]
pub struct Report {
    rows: Vec<(&'static str, String)>,
    text: String,
    path: Option<String>,
}

#[tauri::command]
pub async fn health_check(app: AppHandle, mgr: State<'_, Arc<ServerManager>>, save: bool) -> Result<Report, String> {
    let cfg = mgr.config_clone();
    let paths = &mgr.paths;
    let snapshot = mgr.snapshot(&app);
    let mut rows = Vec::new();
    for folder in ["logs", "cache", "llama-cpp-rocm"] {
        let path = paths.root.join(folder);
        let valid = path.is_dir() && paths.check_write(&path).is_ok();
        rows.push((if valid {"pass"} else {"fail"}, format!("Portable directory · {folder}")));
    }
    let models_dir = paths.resolve_path(&cfg.general.models_dir);
    let models_valid = models_dir.is_dir() && paths.check_models_dir(&models_dir, &cfg).is_ok();
    rows.push((if models_valid {"pass"} else {"fail"}, "Model storage directory · models".into()));
    match win32_process::get_disk_space(&paths.root) {
        Ok(info) => {
            let gb = info.free_bytes as f64 / 1073741824.;
            rows.push((if gb < 10. {"warn"} else {"pass"}, format!("Install drive · {gb:.1} GiB free")));
        }
        Err(_) => rows.push(("warn", "Free space unknown".into())),
    }
    for key in ["APPDATA", "LOCALAPPDATA"] {
        let found = std::env::var_os(key).map(|p| {
            let root = PathBuf::from(p);
            ["local.aiai.launcher", "AIAI Launcher", "aiai-launcher", "AIAI"].iter()
                .any(|name| root.join(name).exists())
        });
        let (level, msg) = match found {
            Some(true) => ("warn", "possible launcher data found"),
            Some(false) => ("pass", "no launcher directories detected"),
            None => ("warn", "unavailable"),
        };
        rows.push((level, format!("%{key}% · {msg}")));
    }
    // Never include TOML errors, raw config, launch arguments or log tails.
    match AppConfig::load_from_file(&paths.config_path) {
        Ok(disk) if paths.validate(&disk).is_ok() => {
            rows.push(("pass", "config.toml · valid".into()));
            for (id, model) in &disk.models {
                let p = paths.resolve_path(&model.model_path);
                rows.push((if p.is_file() {"pass"} else {"fail"}, format!("Model file · {id}")));
            }
        }
        _ => rows.push(("fail", "config.toml · invalid, missing or outside portable root".into())),
    }
    let complete = snapshot.models.iter().any(|m| m.id == snapshot.active_model_id
        && m.shard_count > 0 && m.shard_count == m.expected_shards
        && m.shard_paths.iter().all(|p| std::path::Path::new(p).is_file()));
    rows.push((if complete {"pass"} else {"fail"}, "Active model · complete shard set".into()));
    let exe = paths.resolve_path(&cfg.general.server_exe);
    rows.push((if exe.is_file() {"pass"} else {"fail"}, "ROCm · llama-server.exe".into()));
    let port = cfg.network.port;
    if matches!(snapshot.status, ServerStateKind::Ready | ServerStateKind::Generating) {
        rows.push(("pass", format!("Port {port} · managed server running")));
    } else if matches!(snapshot.status, ServerStateKind::Loading) {
        rows.push(("warn", format!("Port {port} · loading")));
    } else if let Some(reason) = ports::conflict(&cfg.network.host, port) {
        rows.push(("fail", reason));
    } else {
        rows.push(("pass", format!("Port {port} · available")));
    }
    let defender = match mgr.check_defender_exclusion().await.excluded {
        Some(true) => ("pass", "excluded"),
        Some(false) => ("warn", "not excluded"),
        None => ("warn", "unknown"),
    };
    rows.push((defender.0, format!("Defender · models directory {}", defender.1)));
    let mut text = format!("AiAi diagnostics · {}\n", chrono::Local::now().to_rfc3339());
    for (level, message) in &mut rows {
        *message = redact(message, &cfg);
        text.push_str(&format!("[{level}] {message}\n"));
    }
    let path = if save { Some(export(paths, "diagnostics", "txt", &text)?) } else { None };
    Ok(Report { rows, text, path })
}

#[test]
fn report_masks_tokens_and_empty_keys() {
    let mut cfg = AppConfig::default_for_root(&std::env::temp_dir());
    cfg.downloads.hf_token = "hf_private".into();
    cfg.network.lan_api_key = "private".into();
    assert_eq!(redact("hf_private private", &cfg), "[redacted] [redacted]");
    cfg.network.lan_api_key.clear();
    assert_eq!(redact("clean", &cfg), "clean");
}

#[test]
fn exports_are_confined_to_portable_logs() {
    let root = std::env::temp_dir().join(format!("export-{}",rand::random::<u64>()));
    fs::create_dir(&root).unwrap();
    let paths = PortablePaths::from_root(root.clone());
    let saved = export(&paths,"diagnostics","txt","safe").unwrap();
    assert_eq!(std::path::Path::new(&saved).parent().unwrap(),root.join("logs"));
    assert_eq!(fs::read_to_string(&saved).unwrap(),"safe");
    fs::remove_dir_all(root).unwrap();
}
