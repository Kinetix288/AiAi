use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DefenderCheckResult {
    /// `Some(true)` = excluded, `Some(false)` = not excluded, `None` = unknown (e.g. non-admin)
    pub excluded: Option<bool>,
    pub permission_denied: bool,
    pub models_dir: String,
    pub command: String,
    pub message: String,
}

fn normalize_win_path(p: &str) -> String {
    p.trim()
        .trim_matches('"')
        .trim_matches('\'')
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

pub fn is_path_covered_by_exclusions(models_dir: &str, exclusions: &[String]) -> bool {
    let target = normalize_win_path(models_dir);
    if target.is_empty() {
        return false;
    }

    exclusions.iter().any(|ex| {
        let norm = normalize_win_path(ex);
        if norm.is_empty() {
            return false;
        }
        target == norm || target.starts_with(&format!("{}\\", norm))
    })
}

/// Non-intrusive check for whether `models_dir` is excluded from Windows Defender real-time scanning.
/// Handles non-admin permission errors gracefully.
pub async fn check_defender_exclusion(models_dir: &Path) -> DefenderCheckResult {
    let models_str = models_dir.to_string_lossy().into_owned();
    let command = format!(
        "Add-MpPreference -ExclusionPath '{}'",
        models_str.replace('\'', "''")
    );
    let models_clone = models_str.clone();
    let cmd_clone = command.clone();

    tokio::task::spawn_blocking(move || {
        let output = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "(Get-MpPreference).ExclusionPath",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output();

        match output {
            Ok(out) if out.status.success() => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                let stderr = String::from_utf8_lossy(&out.stderr);
                let combined_err = stderr.to_lowercase();

                if combined_err.contains("permission")
                    || combined_err.contains("access")
                    || combined_err.contains("denied")
                {
                    return DefenderCheckResult {
                        excluded: None,
                        permission_denied: true,
                        models_dir: models_clone,
                        command: cmd_clone,
                        message: "Run PowerShell as Administrator to exclude your models folder from Windows Defender for faster GGUF loading.".to_string(),
                    };
                }

                let paths: Vec<String> = stdout
                    .lines()
                    .map(|l| l.trim().to_string())
                    .filter(|l| !l.is_empty())
                    .collect();

                if paths.is_empty() {
                    // Non-admin Windows 11 often returns empty output from Get-MpPreference
                    return DefenderCheckResult {
                        excluded: None,
                        permission_denied: true,
                        models_dir: models_clone,
                        command: cmd_clone,
                        message: "Could not verify Windows Defender exclusions without Admin rights. Adding an exclusion for your models folder speeds up 25 GB GGUF cold loads.".to_string(),
                    };
                }

                if is_path_covered_by_exclusions(&models_clone, &paths) {
                    DefenderCheckResult {
                        excluded: Some(true),
                        permission_denied: false,
                        models_dir: models_clone,
                        command: cmd_clone,
                        message: "Models folder is excluded from Windows Defender real-time scanning.".to_string(),
                    }
                } else {
                    DefenderCheckResult {
                        excluded: Some(false),
                        permission_denied: false,
                        models_dir: models_clone,
                        command: cmd_clone,
                        message: "Your models folder is not excluded from Windows Defender. Adding an exclusion avoids real-time scanning overhead on large GGUF shards.".to_string(),
                    }
                }
            }
            _ => DefenderCheckResult {
                excluded: None,
                permission_denied: true,
                models_dir: models_clone,
                command: cmd_clone,
                message: "Could not query Windows Defender preferences (requires Administrator). You can optionally add an exclusion for faster model loads.".to_string(),
            },
        }
    })
    .await
    .unwrap_or(DefenderCheckResult {
        excluded: None,
        permission_denied: true,
        models_dir: models_str,
        command,
        message: "Windows Defender check unavailable.".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_exact_or_parent_exclusion_paths() {
        let ex = vec![r"E:\AIAI".to_string(), r"D:\Games\".to_string()];
        assert!(is_path_covered_by_exclusions(r"E:\AIAI\models", &ex));
        assert!(is_path_covered_by_exclusions(r"e:/aiai/models/", &ex));
        assert!(!is_path_covered_by_exclusions(r"E:\AIAI2\models", &ex));
    }
}
