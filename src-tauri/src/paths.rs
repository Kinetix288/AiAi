use std::io;
use std::path::{Path, PathBuf};

/// Resolved portable directory layout rooted at `E:\AIAI\` (or `AIAI_ROOT` override).
/// Never uses `C:\Users\...\AppData`.
#[derive(Debug, Clone)]
pub struct PortablePaths {
    pub root: PathBuf,
    pub window_state: PathBuf,
    pub config_path: PathBuf,
    pub webview_data_dir: PathBuf,
    pub hash_cache_path: PathBuf,
    pub benchmarks_path: PathBuf,
}

impl PortablePaths {
    /// Resolve the portable root using:
    /// 1. `AIAI_ROOT` environment variable (if set and non-empty)
    /// 2. In debug builds, `E:\AIAI` if it exists
    /// 3. Directory of the current executable
    /// 4. Fallback to current working directory
    pub fn resolve() -> Self {
        let root = if let Ok(env_root) = std::env::var("AIAI_ROOT") {
            let trimmed = env_root.trim();
            if !trimmed.is_empty() {
                PathBuf::from(trimmed)
            } else {
                Self::default_root()
            }
        } else {
            Self::default_root()
        };

        Self::from_root(root)
    }

    fn default_root() -> PathBuf {
        #[cfg(debug_assertions)]
        {
            let dev_default = PathBuf::from(r"E:\AIAI");
            if dev_default.exists() {
                return dev_default;
            }
        }

        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("."))
    }

    pub fn from_root(root: PathBuf) -> Self {
        let config_path = root.join("config.toml");
        let cache_dir = root.join("cache");
        let webview_data_dir = cache_dir.join("webview2");
        let hash_cache_path = cache_dir.join("file_hashes.json");
        let benchmarks_path = cache_dir.join("benchmarks.json");

        Self {
            root,
            window_state: cache_dir.join("window_state.json"),
            config_path,
            webview_data_dir,
            hash_cache_path,
            benchmarks_path,
        }
    }

    /// Resolve a path string from `config.toml`; relative paths are anchored to `self.root`.
    pub fn resolve_path(&self, raw: &str) -> PathBuf {
        let p = Path::new(raw);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            self.root.join(p)
        }
    }

    /// Ensure `logs/`, `cache/`, and `cache/webview2/` exist.
    pub fn ensure_dirs(&self, logs_dir: &Path, cache_dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(logs_dir)?;
        std::fs::create_dir_all(cache_dir)?;
        std::fs::create_dir_all(cache_dir.join("webview2"))?;
        std::fs::create_dir_all(&self.webview_data_dir)?;
        Ok(())
    }
}

impl PortablePaths {
    pub fn check_write(&self, path: &Path) -> Result<(), String> {
        let root = self.root.canonicalize().map_err(|e| e.to_string())?;
        if !path.starts_with(&self.root)
            || path
                .components()
                .any(|p| p == std::path::Component::ParentDir)
        {
            return Err("Destination outside portable folder".into());
        }
        let ancestor = path
            .ancestors()
            .find(|p| p.exists())
            .ok_or("Missing root")?;
        if !ancestor
            .canonicalize()
            .map_err(|e| e.to_string())?
            .starts_with(root)
        {
            return Err("Destination links outside portable folder".into());
        }
        Ok(())
    }
    pub fn validate(&self, cfg: &crate::config::AppConfig) -> Result<(), String> {
        for p in [
            &cfg.general.logs_dir,
            &cfg.general.cache_dir,
            &cfg.general.models_dir,
            &cfg.general.server_exe,
        ] {
            self.check_write(&self.resolve_path(p))?
        }
        Ok(())
    }
}
