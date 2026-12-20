#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use aiai_launcher_lib::config::AppConfig;
use aiai_launcher_lib::paths::PortablePaths;
use aiai_launcher_lib::single_instance::{
    is_external_server_healthy, SingleInstanceGuard, SingleInstanceResult,
};
use aiai_launcher_lib::win32_process;

fn main() {
    let paths = PortablePaths::from_root(std::path::PathBuf::from(r"E:\AIAI"));
    let temp = paths.root.join("cache/tmp");
    if paths.check_write(&temp).is_err()
        || paths.check_write(&paths.webview_data_dir).is_err()
        || std::fs::create_dir_all(&temp).is_err()
    {
        return;
    }
    for key in [
        "TEMP",
        "TMP",
        "TMPDIR",
        "AMD_COMGR_CACHE_DIR",
        "HIP_CACHE_PATH",
    ] {
        std::env::set_var(key, &temp);
    }

    // Strict portability: redirect WebView2 user data to E:\AIAI\cache\webview2 BEFORE Tauri init
    let _ = std::fs::create_dir_all(&paths.webview_data_dir);
    std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", &paths.webview_data_dir);

    // 1. Single-instance Win32 Named Mutex + Wake Event
    let guard = match SingleInstanceGuard::acquire() {
        Ok(SingleInstanceResult::Primary(g)) => g,
        Ok(SingleInstanceResult::SecondarySignaled) => {
            std::process::exit(0);
        }
        Err(_) => {
            std::process::exit(1);
        }
    };

    // 2. Load or auto-generate portable config.toml
    let config = match AppConfig::load_or_create(&paths) {
        Ok(cfg) => cfg,
        Err(_) => AppConfig::default_for_root(&paths.root),
    };

    if paths.validate(&config).is_err() {
        return;
    }
    let logs_dir = paths.resolve_path(&config.general.logs_dir);
    let cache_dir = paths.resolve_path(&config.general.cache_dir);
    let _ = paths.ensure_dirs(&logs_dir, &cache_dir);

    // 3. External port guard: if an unmanaged llama-server is already healthy on port, open Web UI & exit
    if is_external_server_healthy(config.network.port, config.active_api_key()) {
        let _ = win32_process::open_web_ui(&config.browser, config.network.port);
        std::process::exit(0);
    }

    let cli_dormant = std::env::args().any(|a| a.eq_ignore_ascii_case("--dormant"));

    aiai_launcher_lib::run(paths, config, guard, cli_dormant);
}
