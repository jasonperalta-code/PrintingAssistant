use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Portable pointer file stored beside the executable (never in `%APPDATA%`) remembering
/// which user-specified destination folder was chosen.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceSettings {
    /// User-specified root destination directory for all exported presets, custom brand profiles,
    /// high-yield calibration `.3mf` plates, empirical test logs, OrcaSlicer plugins, and occasional camera stills.
    pub destination_dir: PathBuf,
    /// Optional Bambu Lab P1S LAN IP address for occasional single-frame chamber stills (port 6000).
    pub p1s_lan_ip: String,
    /// Optional 8-character Bambu Lab P1S LAN Access Code (from P1S screen -> WLAN).
    pub p1s_access_code: String,
    /// Minimum interval in minutes between occasional milestone stills (never continuous video; >= 5 min).
    pub occasional_still_interval_minutes: u32,
}

impl Default for WorkspaceSettings {
    fn default() -> Self {
        Self {
            destination_dir: default_portable_destination_dir(),
            p1s_lan_ip: String::new(),
            p1s_access_code: String::new(),
            occasional_still_interval_minutes: 10,
        }
    }
}

/// Resolves a portable default folder (`./PrintingAssistant_Output` next to the executable or current working dir)
/// instead of `%APPDATA%`, and respects `PA_DESTINATION_DIR` if set.
pub fn default_portable_destination_dir() -> PathBuf {
    if let Ok(custom) = env::var("PA_DESTINATION_DIR")
        && !custom.trim().is_empty()
    {
        return PathBuf::from(custom);
    }
    if let Ok(exe) = env::current_exe()
        && let Some(parent) = exe.parent()
    {
        // During `cargo test` / `target/debug`, keep output tidy inside current dir rather than `target/debug/deps`
        let p_str = parent.to_string_lossy();
        if !p_str.contains("target/debug") && !p_str.contains("target\\debug") {
            return parent.join("PrintingAssistant_Output");
        }
    }
    env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("PrintingAssistant_Output")
}

fn portable_settings_file_path() -> PathBuf {
    if let Ok(exe) = env::current_exe()
        && let Some(parent) = exe.parent()
    {
        let p_str = parent.to_string_lossy();
        if !p_str.contains("target/debug") && !p_str.contains("target\\debug") {
            return parent.join("printing_assistant_workspace.json");
        }
    }
    env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("printing_assistant_workspace.json")
}

impl WorkspaceSettings {
    pub fn load() -> Self {
        let p = portable_settings_file_path();
        if let Ok(raw) = fs::read_to_string(&p)
            && let Ok(mut parsed) = serde_json::from_str::<Self>(&raw)
        {
            parsed.occasional_still_interval_minutes =
                parsed.occasional_still_interval_minutes.max(5);
            return parsed;
        }
        Self::default()
    }

    pub fn save(&self) -> Result<PathBuf> {
        let p = portable_settings_file_path();
        if let Some(parent) = p.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)
            .context("Failed serializing portable workspace settings")?;
        fs::write(&p, text)?;
        Ok(p)
    }

    pub fn with_override_dir(mut self, dir: Option<&Path>) -> Self {
        if let Some(d) = dir {
            self.destination_dir = d.to_path_buf();
        }
        self
    }

    pub fn brands_file(&self) -> PathBuf {
        self.destination_dir.join("brands").join("custom_brands.json")
    }

    pub fn calibration_dir(&self) -> PathBuf {
        self.destination_dir.join("calibration_suite")
    }

    pub fn calibration_log_file(&self) -> PathBuf {
        self.calibration_dir().join("empirical_test_points.json")
    }

    pub fn camera_stills_dir(&self) -> PathBuf {
        self.destination_dir.join("camera_stills")
    }

    pub fn slicer_presets_dir(&self, slicer_folder_name: &str) -> PathBuf {
        // If the user explicitly pointed `destination_dir` directly at a folder that already contains
        // `process` and `filament` subfolders (e.g. a custom slicer user profile directory), write directly there!
        if self.destination_dir.join("process").is_dir()
            || self.destination_dir.join("filament").is_dir()
        {
            return self.destination_dir.clone();
        }
        self.destination_dir
            .join("presets")
            .join(slicer_folder_name)
    }

    pub fn orca_plugins_dir(&self) -> PathBuf {
        if self
            .destination_dir
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("orca_plugins"))
            .unwrap_or(false)
        {
            return self.destination_dir.clone();
        }
        self.destination_dir.join("orca_plugins")
    }
}
