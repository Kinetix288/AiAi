use std::collections::BTreeMap;
use std::path::Path;

use rand::RngCore;
use serde::{Deserialize, Serialize};

use crate::paths::PortablePaths;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppConfig {
    #[serde(default)]
    pub ui: Ui,
    #[serde(default)]
    pub downloads: Downloads,
    pub general: GeneralConfig,
    pub network: NetworkConfig,
    pub browser: BrowserConfig,
    pub ergonomics: ErgonomicsConfig,
    pub fallback: FallbackConfig,
    pub active: ActiveConfig,
    #[serde(default)]
    pub models: BTreeMap<String, ModelConfig>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum StartupMode {
    Dashboard,
    AutoLaunch,
    Dormant,
}

impl Default for StartupMode {
    fn default() -> Self {
        StartupMode::Dashboard
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GeneralConfig {
    pub server_exe: String,
    pub models_dir: String,
    pub logs_dir: String,
    pub cache_dir: String,
    #[serde(default = "default_max_logs")]
    pub max_logs: usize,
    #[serde(default = "default_hip_visible_devices")]
    pub hip_visible_devices: String,
    #[serde(default)]
    pub startup_mode: StartupMode,
    /// Legacy Phase 1 field kept for backwards-compatible deserialization only.
    #[serde(default, skip_serializing)]
    pub start_dormant: Option<bool>,
    #[serde(default = "default_vram_cooldown_ms")]
    pub vram_release_cooldown_ms: u64,
    #[serde(default)]
    pub kv_cache_persistence: bool,
    #[serde(default)]
    pub defender_check_dismissed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct NetworkConfig {
    #[serde(default = "default_host")]
    pub host: String,
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub lan_api_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BrowserConfig {
    #[serde(default = "default_true")]
    pub app_mode: bool,
    #[serde(default)]
    pub chromium_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ErgonomicsConfig {
    #[serde(default = "default_hotkey")]
    pub global_hotkey: String,
    #[serde(default = "default_idle_unload_minutes")]
    pub idle_unload_minutes: u64,
    #[serde(default = "default_watchlist")]
    pub gpu_conflict_watchlist: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FallbackConfig {
    #[serde(default = "default_oom_extra_args")]
    pub oom_extra_args: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ActiveConfig {
    pub model: String,
    pub preset: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<crate::memory::MemoryPlan>,
    #[serde(default)]
    pub preset_order: Vec<String>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub note: String,
    pub display_name: String,
    pub model_path: String,
    #[serde(default)]
    pub alias: String,
    #[serde(default)]
    pub hf_repo: String,
    #[serde(default)]
    pub base_args: Vec<String>,
    #[serde(default)]
    pub extra_args: Vec<String>,
    #[serde(default)]
    pub presets: BTreeMap<String, PresetConfig>,
    #[serde(default)]
    pub lora_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PresetConfig {
    #[serde(default,skip_serializing_if="crate::access::Access::absent")]
    pub access: crate::access::Access,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub lora_path: String,
}

fn default_max_logs() -> usize {
    5
}

fn default_hip_visible_devices() -> String {
    "0".to_string()
}

fn default_vram_cooldown_ms() -> u64 {
    1500
}

fn default_host() -> String {
    "127.0.0.1".to_string()
}

fn default_port() -> u16 {
    8080
}

fn default_true() -> bool {
    true
}

fn default_hotkey() -> String {
    "Ctrl+Alt+Q".to_string()
}

fn default_idle_unload_minutes() -> u64 {
    25
}

fn default_watchlist() -> Vec<String> {
    vec![
        "ArenaBreakoutInfinite.exe".to_string(),
        "Resolve.exe".to_string(),
        "ComfyUI.exe".to_string(),
    ]
}

fn default_oom_extra_args() -> Vec<String> {
    vec![
        "-ctk".to_string(),
        "q8_0".to_string(),
        "-ctv".to_string(),
        "q8_0".to_string(),
        "-c".to_string(),
        "16384".to_string(),
    ]
}

impl AppConfig {
    pub fn default_for_root(root: &Path) -> Self {
        let server_exe = root
            .join("llama-cpp-rocm")
            .join("llama-server.exe")
            .to_string_lossy()
            .into_owned();
        let models_dir = root.join("models").to_string_lossy().into_owned();
        let logs_dir = root.join("logs").to_string_lossy().into_owned();
        let cache_dir = root.join("cache").to_string_lossy().into_owned();
        let default_model_path = root
            .join("models")
            .join("qwen4-heretic-v3")
            .join("Qwen4-35B-A3B-Uncensored-Heretic-v3-GSQ-RCO-IQ3_XXS-00001-of-00002.gguf")
            .to_string_lossy()
            .into_owned();

        let mut presets = BTreeMap::new();
        presets.insert(
            "balanced".to_string(),
            PresetConfig {
                access: Default::default(),
                args: vec![
                    "-c".into(),
                    "32768".into(),
                    "--spec-type".into(),
                    "draft-mtp".into(),
                    "--spec-draft-n-max".into(),
                    "2".into(),
                ],
                lora_path: String::new(),
            },
        );
        presets.insert(
            "long_context".to_string(),
            PresetConfig {
                access: Default::default(),
                args: vec![
                    "-c".into(),
                    "65536".into(),
                    "-ctk".into(),
                    "q8_0".into(),
                    "-ctv".into(),
                    "q8_0".into(),
                ],
                lora_path: String::new(),
            },
        );
        presets.insert(
            "direct".to_string(),
            PresetConfig {
                access: Default::default(),
                args: vec![
                    "-c".into(),
                    "32768".into(),
                    "--spec-type".into(),
                    "draft-mtp".into(),
                    "--spec-draft-n-max".into(),
                    "2".into(),
                    "--no-reasoning-preserve".into(),
                ],
                lora_path: String::new(),
            },
        );

        let mut models = BTreeMap::new();
        models.insert(
            "qwen4-heretic-v3".to_string(),
            ModelConfig {
                memory: None,
                preset_order: Vec::new(),
                pinned: false,
                note: String::new(),
                display_name: "Qwen4-35B-A3B Heretic v3".to_string(),
                model_path: default_model_path,
                alias: "qwen4-heretic".to_string(),
                hf_repo: "OS-Software/Qwen4-35B-A3B-Uncensored-Heretic-v3-GGUF".to_string(),
                base_args: vec![
                    "--load-mode".into(),
                    "mmap".into(),
                    "--lazy-mode".into(),
                    "on".into(),
                    "-ngl".into(),
                    "99".into(),
                    "-fa".into(),
                    "on".into(),
                    "-np".into(),
                    "1".into(),
                    "--jinja".into(),
                    "--metrics".into(),
                    "--temp".into(),
                    "1.0".into(),
                    "--top-p".into(),
                    "0.95".into(),
                    "--top-k".into(),
                    "20".into(),
                    "--min-p".into(),
                    "0".into(),
                ],
                extra_args: Vec::new(),
                presets,
                lora_path: String::new(),
            },
        );

        Self {
            ui: Ui::default(),
            downloads: Downloads::default(),
            general: GeneralConfig {
                server_exe,
                models_dir,
                logs_dir,
                cache_dir,
                max_logs: default_max_logs(),
                hip_visible_devices: default_hip_visible_devices(),
                startup_mode: StartupMode::Dashboard,
                start_dormant: None,
                vram_release_cooldown_ms: default_vram_cooldown_ms(),
                kv_cache_persistence: false,
                defender_check_dismissed: false,
            },
            network: NetworkConfig {
                host: default_host(),
                port: default_port(),
                lan_api_key: String::new(),
            },
            browser: BrowserConfig {
                app_mode: true,
                chromium_path: String::new(),
            },
            ergonomics: ErgonomicsConfig {
                global_hotkey: default_hotkey(),
                idle_unload_minutes: default_idle_unload_minutes(),
                gpu_conflict_watchlist: default_watchlist(),
            },
            fallback: FallbackConfig {
                oom_extra_args: default_oom_extra_args(),
            },
            active: ActiveConfig {
                model: "qwen4-heretic-v3".to_string(),
                preset: "balanced".to_string(),
            },
            models,
        }
    }

    pub fn load_or_create(paths: &PortablePaths) -> Result<Self, String> {
        if paths.config_path.exists() {
            let (cfg, migrated) = Self::load_from_file_with_migration(&paths.config_path)?;
            if migrated {
                let _ = cfg.save_atomic(&paths.config_path);
            }
            Ok(cfg)
        } else {
            let mut cfg = Self::default_for_root(&paths.root);
            let marker = paths.root.join("cache").join("install_models_dir.txt");
            if paths.check_write(&marker).is_ok() {
                if let Ok(raw) = std::fs::read_to_string(&marker) {
                    let chosen = raw.trim().trim_start_matches('\u{feff}');
                    if !chosen.is_empty() {
                        let chosen_path = std::path::PathBuf::from(chosen);
                        if paths.check_models_dir(&chosen_path, &cfg).is_ok() {
                            cfg.general.models_dir = chosen.to_string();
                        }
                    }
                    let _ = std::fs::remove_file(&marker);
                }
            }
            cfg.save_atomic(&paths.config_path)?;
            Ok(cfg)
        }
    }

    pub fn load_from_file(path: &Path) -> Result<Self, String> {
        Self::load_from_file_with_migration(path).map(|(cfg, _)| cfg)
    }

    pub fn load_from_file_with_migration(path: &Path) -> Result<(Self, bool), String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read {}: {}", path.display(), e))?;
        let has_explicit_startup_mode = raw
            .lines()
            .any(|l| l.trim_start().starts_with("startup_mode"));

        let mut cfg = toml::from_str::<AppConfig>(&raw).map_err(|e| {
            let location = match e.span() {
                Some(span) => {
                    let prefix = &raw[..span.start.min(raw.len())];
                    let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
                    let col = prefix
                        .rsplit('\n')
                        .next()
                        .map(|s| s.chars().count() + 1)
                        .unwrap_or(1);
                    format!("at line {line}, column {col}")
                }
                None => "syntax or schema error".to_string(),
            };
            format!("Invalid TOML in {} ({location})", path.display())
        })?;

        let mut migrated = false;
        if let Some(legacy_dormant) = cfg.general.start_dormant.take() {
            if !has_explicit_startup_mode {
                cfg.general.startup_mode = if legacy_dormant {
                    StartupMode::Dormant
                } else {
                    StartupMode::Dashboard
                };
            }
            migrated = true;
        }

        Ok((cfg, migrated))
    }

    pub fn save_atomic(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create config directory: {}", e))?;
        }

        let serialized = toml::to_string_pretty(self)
            .map_err(|e| format!("Failed to serialize config.toml: {}", e))?;
        let tmp_path = path.with_extension("toml.tmp");

        std::fs::write(&tmp_path, serialized)
            .map_err(|e| format!("Failed to write {}: {}", tmp_path.display(), e))?;
        std::fs::rename(&tmp_path, path)
            .map_err(|e| format!("Failed to replace {}: {}", path.display(), e))?;

        Ok(())
    }

    pub fn is_lan_mode(&self) -> bool {
        self.network.host.trim() == "0.0.0.0"
    }

    /// Returns the effective Bearer token if LAN mode is active and a key is set.
    pub fn active_api_key(&self) -> Option<&str> {
        let key = self.network.lan_api_key.trim();
        if self.is_lan_mode() && !key.is_empty() {
            Some(key)
        } else {
            None
        }
    }
}

/// Generates a random LAN API key of the form `aiai_<32 lowercase hex chars>`.
pub fn generate_lan_api_key() -> String {
    let mut bytes = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut bytes);
    format!("aiai_{}", hex::encode(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aiai_test_{}_{}", name, nanos));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn default_config_round_trips_atomically() {
        let root = temp_dir("cfg_roundtrip");
        let paths = PortablePaths::from_root(root.clone());

        let created = AppConfig::load_or_create(&paths).expect("should create default config");
        assert!(paths.config_path.exists());
        assert_eq!(created.network.host, "127.0.0.1");
        assert_eq!(created.network.port, 8080);
        assert_eq!(created.active.model, "qwen4-heretic-v3");
        assert_eq!(created.active.preset, "balanced");
        assert!(created.models.contains_key("qwen4-heretic-v3"));
        assert!(!created.general.kv_cache_persistence);

        let reloaded = AppConfig::load_from_file(&paths.config_path).expect("should reload");
        assert_eq!(created, reloaded);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn lan_api_key_format_is_valid_and_unique() {
        let k1 = generate_lan_api_key();
        let k2 = generate_lan_api_key();
        assert!(k1.starts_with("aiai_"));
        assert_eq!(k1.len(), 5 + 32);
        assert!(k1[5..].chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(k1, k2);
    }

    #[test]
    fn migrates_legacy_start_dormant_to_startup_mode() {
        let root = temp_dir("cfg_migrate");
        let cfg_path = root.join("config.toml");

        let legacy_false = r#"
[general]
server_exe = 'E:\AIAI\llama-cpp-rocm\llama-server.exe'
models_dir = 'E:\AIAI\models'
logs_dir = 'E:\AIAI\logs'
cache_dir = 'E:\AIAI\cache'
start_dormant = false

[network]
host = "127.0.0.1"
port = 8080

[browser]
app_mode = true

[ergonomics]
global_hotkey = "Ctrl+Alt+Q"

[fallback]
oom_extra_args = ["-c", "16384"]

[active]
model = "qwen4-heretic-v3"
preset = "balanced"
"#;
        std::fs::write(&cfg_path, legacy_false).unwrap();
        let (cfg, migrated) = AppConfig::load_from_file_with_migration(&cfg_path).unwrap();
        assert!(migrated);
        assert_eq!(cfg.general.startup_mode, StartupMode::Dashboard);
        assert_eq!(cfg.general.start_dormant, None);

        let legacy_true = legacy_false.replace("start_dormant = false", "start_dormant = true");
        std::fs::write(&cfg_path, legacy_true).unwrap();
        let (cfg2, migrated2) = AppConfig::load_from_file_with_migration(&cfg_path).unwrap();
        assert!(migrated2);
        assert_eq!(cfg2.general.startup_mode, StartupMode::Dormant);

        // Explicit startup_mode takes precedence over legacy field
        let explicit = format!(
            "{}",
            legacy_false.replace(
                "start_dormant = false",
                "start_dormant = true\nstartup_mode = \"auto_launch\""
            )
        );
        std::fs::write(&cfg_path, explicit).unwrap();
        let (cfg3, _) = AppConfig::load_from_file_with_migration(&cfg_path).unwrap();
        assert_eq!(cfg3.general.startup_mode, StartupMode::AutoLaunch);

        let _ = std::fs::remove_dir_all(&root);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Ui {
    pub accent: String,
    pub scale: u8,
    pub notify_on_ready: bool,
}
impl Default for Ui {
    fn default() -> Self {
        Self {
            accent: "#FF4D1A".into(),
            scale: 100,
            notify_on_ready: false,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Downloads {
    pub download_connections: usize,
    pub download_bandwidth_mbps: u32,
    pub hf_token: String,
}
impl Default for Downloads {
    fn default() -> Self {
        Self {
            download_connections: 8,
            download_bandwidth_mbps: 0,
            hf_token: String::new(),
        }
    }
}
#[test]
fn snapshot_ui_roundtrip() {
    let dir = std::env::temp_dir().join(format!("ui-{}", rand::random::<u64>()));
    let mut cfg = AppConfig::default_for_root(&dir);
    cfg.ui.scale = 125;
    cfg.ui.accent = "#30D158".into();
    let backup = dir.join("cache/config.backup.toml");
    let live = dir.join("config.toml");
    cfg.save_atomic(&backup).unwrap();
    AppConfig::default_for_root(&dir)
        .save_atomic(&live)
        .unwrap();
    AppConfig::load_from_file(&backup)
        .unwrap()
        .save_atomic(&live)
        .unwrap();
    assert_eq!(cfg, AppConfig::load_from_file(&live).unwrap());
    std::fs::remove_dir_all(dir).unwrap();
}

impl ModelConfig {
    // Older TOML only has the map. Retain its stable order for unlisted entries.
    pub fn ordered_presets(&self) -> Vec<String> {
        let mut order = Vec::new();
        for name in self.preset_order.iter().chain(self.presets.keys()) {
            if self.presets.contains_key(name) && !order.contains(name) {
                order.push(name.clone());
            }
        }
        order
    }
}

#[test]
fn preset_order_handles_legacy_and_deleted_keys() {
    let mut m = AppConfig::default_for_root(&std::env::temp_dir()).models.into_values().next().unwrap();
    let mut names = m.ordered_presets();
    names.reverse();
    m.preset_order = vec!["missing".into(), names[0].clone(), names[0].clone()];
    let order = m.ordered_presets();
    assert_eq!(order.first(), names.first());
    assert_eq!(order.len(), m.presets.len());
    let saved = toml::to_string(&m).unwrap();
    assert_eq!(toml::from_str::<ModelConfig>(&saved).unwrap().ordered_presets(), order);
}

#[test]
fn load_or_create_applies_installer_models_dir_marker_once() {
    let dir = std::env::temp_dir().join(format!("aiai_inst_marker_{}", rand::random::<u64>()));
    let root = dir.join("app");
    let models = dir.join("big_models");
    let cache = root.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::create_dir_all(&models).unwrap();
    let marker = cache.join("install_models_dir.txt");
    std::fs::write(&marker, models.to_string_lossy().as_bytes()).unwrap();

    let paths = PortablePaths::from_root(root.clone());
    let cfg = AppConfig::load_or_create(&paths).unwrap();
    assert_eq!(cfg.general.models_dir, models.to_string_lossy());
    assert!(!marker.exists(), "one-time marker should be consumed");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn load_or_create_ignores_invalid_or_overlapping_installer_marker() {
    let dir = std::env::temp_dir().join(format!("aiai_inst_bad_marker_{}", rand::random::<u64>()));
    let root = dir.join("app");
    let cache = root.join("cache");
    std::fs::create_dir_all(&cache).unwrap();

    // 1. Overlapping cache directory -> falls back to default <root>\models and removes marker
    let marker = cache.join("install_models_dir.txt");
    std::fs::write(&marker, cache.to_string_lossy().as_bytes()).unwrap();
    let paths = PortablePaths::from_root(root.clone());
    let cfg = AppConfig::load_or_create(&paths).unwrap();
    assert_eq!(cfg.general.models_dir, root.join("models").to_string_lossy());
    assert!(!marker.exists(), "invalid marker must still be cleaned up");

    // 2. Relative/traversal marker after config.toml exists -> existing config is preserved
    std::fs::write(&marker, "..\\outside").unwrap();
    let cfg2 = AppConfig::load_or_create(&paths).unwrap();
    assert_eq!(cfg2.general.models_dir, root.join("models").to_string_lossy());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn malformed_toml_error_does_not_leak_secret_line() {
    let dir = std::env::temp_dir().join(format!("aiai_bad_toml_{}", rand::random::<u64>()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.toml");
    std::fs::write(
        &path,
        "[network]\nlan_api_key = \"DUMMY_SUPER_SECRET_12345\n",
    )
    .unwrap();
    let err = AppConfig::load_from_file(&path).unwrap_err();
    assert!(!err.contains("DUMMY_SUPER_SECRET_12345"), "leaked secret: {err}");
    assert!(err.contains("line 2"), "expected safe line number in: {err}");
    let _ = std::fs::remove_dir_all(&dir);
}
