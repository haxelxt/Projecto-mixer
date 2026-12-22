use crate::TrayAction;
use std::path::PathBuf;

pub struct SingleInstanceGuard {
    lock_path: PathBuf,
}

impl SingleInstanceGuard {
    pub fn acquire(data_dir: &std::path::Path) -> Result<Self, String> {
        let _ = std::fs::create_dir_all(data_dir);
        let lock_path = data_dir.join("autoeq.instance.lock");
        std::fs::write(&lock_path, format!("{}", std::process::id()))
            .map_err(|e| format!("Failed to write lockfile: {e}"))?;
        Ok(Self { lock_path })
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.lock_path);
    }
}

pub fn is_autostart_enabled() -> bool {
    false
}

pub fn set_autostart(_enabled: bool) -> Result<(), String> {
    tracing::info!("Autostart registry setting is Windows-only; skipped in container/POSIX mode.");
    Ok(())
}

pub struct TrayController;

impl TrayController {
    pub fn create() -> Option<Self> {
        tracing::info!("System tray disabled in container/POSIX mode.");
        None
    }

    pub fn poll_actions(&self) -> Vec<TrayAction> {
        Vec::new()
    }
}
