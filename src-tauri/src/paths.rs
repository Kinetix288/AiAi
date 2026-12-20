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
    pub const RUNTIME_DIR_NAME: &'static str = "llama-cpp-rocm";

    /// Returns true if `path` exists and is a symlink or Windows reparse point (e.g. junction).
    pub fn is_link_or_reparse(path: &Path) -> bool {
        let Ok(meta) = std::fs::symlink_metadata(path) else {
            return false;
        };
        if meta.file_type().is_symlink() {
            return true;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
            if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                return true;
            }
        }
        false
    }

    /// Normalize a path for case-insensitive Windows comparison, stripping `\\?\` prefix.
    pub fn normalized_key(path: &Path) -> String {
        let s = path.to_string_lossy();
        s.strip_prefix(r"\\?\").unwrap_or(&s).to_lowercase()
    }

    pub fn check_write(&self, path: &Path) -> Result<(), String> {
        if Self::is_link_or_reparse(&self.root) {
            return Err("Portable root must not be a symbolic link or junction".into());
        }
        let root = self.root.canonicalize().map_err(|e| e.to_string())?;
        if !path.starts_with(&self.root)
            || path
                .components()
                .any(|p| p == std::path::Component::ParentDir)
        {
            return Err("Destination outside portable folder".into());
        }
        for anc in path.ancestors() {
            if !anc.starts_with(&self.root) {
                break;
            }
            if anc.exists() || std::fs::symlink_metadata(anc).is_ok() {
                if Self::is_link_or_reparse(anc) {
                    return Err("Destination contains a symbolic link or junction".into());
                }
            }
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

    /// Validates that `cfg.general.server_exe` lives directly inside the dedicated
    /// portable runtime folder (`<root>\llama-cpp-rocm`), with no links/junctions
    /// and no overlap with `root`, `models_dir`, `logs_dir`, or `cache_dir`.
    pub fn validate_runtime_dir(&self, cfg: &crate::config::AppConfig) -> Result<PathBuf, String> {
        let server_exe = self.resolve_path(&cfg.general.server_exe);
        let install_dir = server_exe
            .parent()
            .map(|p| p.to_path_buf())
            .ok_or_else(|| "Invalid server_exe path".to_string())?;
        let models_dir = self.resolve_path(&cfg.general.models_dir);
        let logs_dir = self.resolve_path(&cfg.general.logs_dir);
        let cache_dir = self.resolve_path(&cfg.general.cache_dir);

        self.check_write(&server_exe)?;
        self.check_write(&install_dir)?;

        if Self::is_link_or_reparse(&server_exe) {
            return Err("server_exe must not be a symbolic link or reparse point".into());
        }

        let protected = [models_dir.as_path(), logs_dir.as_path(), cache_dir.as_path()];
        crate::rocm_updater::validate_install_dir(&self.root, &install_dir, &protected)
    }

    /// Validates a model storage directory, which may live on a separate drive
    /// outside the portable install root, as long as it contains no `..` traversal,
    /// is not a symlink/junction, and does not overlap launcher-owned directories.
    pub fn check_models_dir(&self, models_dir: &Path, cfg: &crate::config::AppConfig) -> Result<(), String> {
        if !models_dir.is_absolute()
            || models_dir
                .components()
                .any(|c| c == std::path::Component::ParentDir)
        {
            return Err("Model storage directory must be an absolute path without '..'".into());
        }
        if Self::is_link_or_reparse(models_dir) {
            return Err("Model storage directory must not be a symbolic link or junction".into());
        }
        let m_key = Self::normalized_key(models_dir);
        let protected = [
            self.resolve_path(&cfg.general.logs_dir),
            self.resolve_path(&cfg.general.cache_dir),
            self.root.join(Self::RUNTIME_DIR_NAME),
        ];
        for p in protected {
            let p_key = Self::normalized_key(&p);
            let overlaps = m_key == p_key
                || m_key.starts_with(&format!("{p_key}\\"))
                || p_key.starts_with(&format!("{m_key}\\"))
                || m_key.starts_with(&format!("{p_key}/"))
                || p_key.starts_with(&format!("{m_key}/"));
            if overlaps {
                return Err(format!(
                    "Model storage directory overlaps launcher folder '{}'",
                    p.display()
                ));
            }
        }
        Ok(())
    }

    pub fn validate(&self, cfg: &crate::config::AppConfig) -> Result<(), String> {
        for p in [
            &cfg.general.logs_dir,
            &cfg.general.cache_dir,
            &cfg.general.server_exe,
        ] {
            self.check_write(&self.resolve_path(p))?
        }
        self.check_models_dir(&self.resolve_path(&cfg.general.models_dir), cfg)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aiai_paths_{}_{}", name, nanos));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rejects_external_absolute_paths_and_parent_traversal() {
        let base = temp_dir("abs");
        let root = base.join("portable");
        let outside = base.join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        let paths = PortablePaths::from_root(root.clone());
        assert!(paths.check_write(&root.join("cache").join("slots")).is_ok());
        assert!(paths.check_write(&outside.join("slots")).is_err());
        assert!(paths.check_write(&root.join("cache").join("..").join("outside")).is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn allows_external_models_dir_but_rejects_overlap_with_launcher_dirs() {
        let base = temp_dir("ext_models");
        let root = base.join("app");
        let ext_models = base.join("models_drive");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&ext_models).unwrap();

        let paths = PortablePaths::from_root(root.clone());
        let mut cfg = crate::config::AppConfig::default_for_root(&root);
        cfg.general.models_dir = ext_models.to_string_lossy().into_owned();
        assert!(paths.validate(&cfg).is_ok());

        // Must reject overlapping cache, logs, or runtime directory
        cfg.general.models_dir = root.join("cache").to_string_lossy().into_owned();
        assert!(paths.validate(&cfg).is_err());

        cfg.general.models_dir = root.join("llama-cpp-rocm").to_string_lossy().into_owned();
        assert!(paths.validate(&cfg).is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(windows)]
    #[test]
    fn rejects_junction_redirecting_slots_outside_root() {
        let base = temp_dir("junction");
        let root = base.join("portable");
        let outside = base.join("outside");
        let cache = root.join("cache");
        let slots_link = cache.join("slots");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::create_dir_all(&outside).unwrap();

        let status = std::process::Command::new("cmd")
            .args([
                "/c",
                "mklink",
                "/J",
                &slots_link.to_string_lossy(),
                &outside.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(status.success(), "mklink /J failed");

        let paths = PortablePaths::from_root(root.clone());
        assert!(paths.check_write(&slots_link).is_err());
        assert!(paths.check_write(&slots_link.join("slot0.bin")).is_err());

        let _ = std::fs::remove_dir(&slots_link);
        let _ = std::fs::remove_dir_all(&base);
    }
}
