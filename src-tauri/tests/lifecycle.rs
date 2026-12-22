//! Opt-in Windows test. Uses a fresh offline CPU model, no dashboard or live profile.
use aiai_launcher_lib::{
    config::AppConfig, icons::ServerStateKind, paths::PortablePaths, server::ServerManager,
};
use std::{env, fs, net::TcpListener, process::Command, sync::Arc, time::Duration};

// Exercise the private command directly without exporting it from the application.
use aiai_launcher_lib::{paths, window};
#[path = "../src/shared_folders.rs"]
#[allow(dead_code)]
mod shared_folders;

async fn ready(m: &ServerManager, app: &tauri::AppHandle) {
    for _ in 0..100 {
        let s = m.snapshot(app);
        if s.status == ServerStateKind::Ready && !s.pending_settings && !s.restart_queued {
            return;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let s = m.snapshot(app);
    panic!("Not ready: {:?} {:?}", s.status, s.last_status_note);
}

#[test]
#[ignore = "Requires AIAI_TEST_RUNTIME pointing to a standalone llama-server and Node"]
fn lifecycle() {
    let mode = env::var("AIAI_TEST_DIALOGS").unwrap_or_default();
    let dialogs = matches!(mode.as_str(), "1" | "presets");
    let exe = env::var("AIAI_TEST_RUNTIME").unwrap();
    assert!(std::path::Path::new(&exe).is_absolute());
    let root = env::temp_dir().join(format!("AiAi lifecycle {}", std::process::id()));
    fs::create_dir(&root).unwrap();
    for dir in ["models", "logs", "cache"] {
        fs::create_dir(root.join(dir)).unwrap();
    }
    for (key, _) in env::vars_os() {
        let name = key.to_string_lossy().to_uppercase();
        if name.starts_with("LLAMA_") || name.starts_with("AIAI_") {
            env::remove_var(key);
        }
    }
    for name in [
        "AIAI_ROOT",
        "LLAMA_CACHE",
        "HIP_CACHE_PATH",
        "AMD_COMGR_CACHE_DIR",
        "HF_HOME",
        "WEBVIEW2_USER_DATA_FOLDER",
    ] {
        env::set_var(name, &root);
    }
    for name in ["HTTP_PROXY", "HTTPS_PROXY"] {
        env::set_var(name, "http://127.0.0.1:1");
    }
    env::set_var("NO_PROXY", "127.0.0.1,localhost");
    let file = root.join("models/fixture.gguf");
    assert!(Command::new("node")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([
            "--input-type=module",
            "-e",
            "import {writeFixture} from '../tests/fixture-gguf.mjs';writeFixture(process.argv[1])"
        ])
        .arg(&file)
        .status()
        .unwrap()
        .success());
    let paths = PortablePaths::from_root(root.clone());
    let mut cfg = AppConfig::default_for_root(&root);
    cfg.general.server_exe = exe;
    cfg.ergonomics.idle_unload_minutes = 0;
    cfg.ergonomics.gpu_conflict_watchlist.clear();
    cfg.network.host = "127.0.0.1".into();
    cfg.network.port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let id = cfg.active.model.clone();
    let profile = cfg.models.get_mut(&id).unwrap();
    profile.model_path = file.to_string_lossy().into_owned();
    profile.alias = "fixture".into();
    profile.display_name = "Offline test".into();
    profile.hf_repo.clear();
    profile.base_args =
        "--offline --no-webui --device none -ngl 0 -c 1024 -np 1 --threads 1 --metrics"
            .split_whitespace()
            .map(String::from)
            .collect();
    for p in profile.presets.values_mut() {
        p.args.clear()
    }
    if dialogs {
        profile.presets.insert(
            "Cancel test - click NO".into(),
            profile.presets["direct"].clone(),
        );
    }
    let mut edited = profile.clone();
    edited.base_args.extend(["--temp".into(), "0.1".into()]);
    cfg.save_atomic(&paths.config_path).unwrap();
    let app = tauri::Builder::default()
        .any_thread()
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .build(tauri::generate_context!())
        .unwrap();
    let h = app.handle();
    let history = paths.benchmarks_path.clone();
    let m = Arc::new(ServerManager::new(paths, cfg));
    tauri::async_runtime::block_on(async {
        if mode == "1" {
            println!("Select a temporary folder. Only the path is validated.");
            let dir = shared_folders::pick_shared_folder(h.clone())
                .await
                .unwrap()
                .expect("Picker cancelled");
            shared_folders::validate(&[dir]).unwrap();
            println!("PASS native folder picker");
        }
        m.start_server(h.clone(), false, false).await.unwrap();
        ready(&m, h).await;
        let result = m.run_speed_test(h.clone()).await.unwrap();
        assert!(result.predicted_tokens > 0);
        m.save_model_profile(h, id, edited).unwrap();
        assert!(m.snapshot(h).pending_settings);
        assert!(m.run_speed_test(h.clone()).await.is_err());
        m.queue_restart(h, true).unwrap();
        assert!(m.snapshot(h).restart_queued);
        m.queue_restart(h, false).unwrap();
        tokio::time::sleep(Duration::from_secs(11)).await;
        let s = m.snapshot(h);
        assert!(s.pending_settings && !s.restart_queued && s.status == ServerStateKind::Ready);
        m.queue_restart(h, true).unwrap();
        ready(&m, h).await;
        if dialogs {
            println!("Choose No to keep Balanced");
            m.switch_preset(h.clone(), "Cancel test - click NO".into())
                .await
                .unwrap();
            let state = m.snapshot(h);
            assert_eq!(state.active_preset, "balanced");
            assert_eq!(state.status, ServerStateKind::Ready);
            println!("PASS cancellation. Choose Yes to apply Direct.");
            m.switch_preset(h.clone(), "direct".into()).await.unwrap();
            assert_eq!(m.snapshot(h).active_preset, "direct");
        } else {
            m.unload_with_note(h, None).await;
            assert_eq!(m.snapshot(h).status, ServerStateKind::Sleeping);
            m.switch_preset(h.clone(), "direct".into()).await.unwrap();
            m.start_server(h.clone(), false, false).await.unwrap();
        }
        ready(&m, h).await;
        let direct = m.run_speed_test(h.clone()).await.unwrap();
        m.unload_with_note(h, None).await;
        assert_eq!(direct.preset, "direct");
        let saved = aiai_launcher_lib::benchmark::BenchmarkHistory::load(&history);
        assert_eq!(saved.entries.len(), 2);
        for (row, name) in saved.entries.iter().zip(["balanced", "direct"]) {
            assert_eq!(row.preset, name);
            assert!(row.gen_tps > 0.0 && row.prefill_tps > 0.0);
        }
    });
    fs::remove_dir_all(root).unwrap();
}
