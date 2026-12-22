#[cfg(not(target_os = "windows"))]
mod portable_impl;
#[cfg(target_os = "windows")]
mod windows_impl;

use directories::ProjectDirs;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub user_presets_dir: PathBuf,
    pub config_file: PathBuf,
    pub database_file: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Self {
        let (config_dir, data_dir, cache_dir) =
            if let Some(proj) = ProjectDirs::from("com", "AutoEQ", "AutoEQ") {
                (
                    proj.config_dir().to_path_buf(),
                    proj.data_local_dir().to_path_buf(),
                    proj.cache_dir().to_path_buf(),
                )
            } else {
                let fallback = std::env::temp_dir().join("AutoEQ");
                (fallback.clone(), fallback.clone(), fallback)
            };

        let logs_dir = data_dir.join("logs");
        let user_presets_dir = config_dir.join("presets");
        let config_file = config_dir.join("config.toml");
        let database_file = data_dir.join("autoeq.db");

        Self {
            config_dir,
            data_dir,
            cache_dir,
            logs_dir,
            user_presets_dir,
            config_file,
            database_file,
        }
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.config_dir)?;
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(&self.cache_dir)?;
        std::fs::create_dir_all(&self.logs_dir)?;
        std::fs::create_dir_all(&self.user_presets_dir)?;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    ShowWindow,
    ToggleBypass,
    Quit,
}

#[cfg(target_os = "windows")]
pub use windows_impl::{SingleInstanceGuard, TrayController, is_autostart_enabled, set_autostart};

#[cfg(not(target_os = "windows"))]
pub use portable_impl::{SingleInstanceGuard, TrayController, is_autostart_enabled, set_autostart};
