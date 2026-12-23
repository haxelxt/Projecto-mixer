use crate::TrayAction;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::w;
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};

/// Named Win32 mutex preventing multiple simultaneous AutoEQ instances.
pub struct SingleInstanceGuard {
    handle: HANDLE,
}

// SAFETY: Win32 mutex handle is closed once on Drop.
unsafe impl Send for SingleInstanceGuard {}
unsafe impl Sync for SingleInstanceGuard {}

impl SingleInstanceGuard {
    pub fn acquire(_data_dir: &std::path::Path) -> Result<Self, String> {
        // SAFETY: Valid static UTF-16 mutex name; handle checked for error & closed on Drop.
        unsafe {
            let handle = CreateMutexW(None, false, w!("Local\\AutoEQ_SingleInstance_Mutex"))
                .map_err(|e| format!("CreateMutexW failed: {e}"))?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                return Err("Rickroll AutoEQ is already running.".to_string());
            }
            Ok(Self { handle })
        }
    }
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            // SAFETY: Handle was returned by CreateMutexW and has not been closed yet.
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "AutoEQ";

pub fn is_autostart_enabled() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_KEY, KEY_READ)
        .and_then(|k| k.get_value::<String, _>(RUN_VALUE))
        .is_ok()
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey_with_flags(RUN_KEY, KEY_WRITE)
        .map_err(|e| e.to_string())?;
    if enabled {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        key.set_value(RUN_VALUE, &format!("\"{}\"", exe.display()))
            .map_err(|e| e.to_string())?;
    } else {
        let _ = key.delete_value(RUN_VALUE);
    }
    Ok(())
}

pub struct TrayController {
    _tray: TrayIcon,
    show_id: MenuId,
    bypass_id: MenuId,
    quit_id: MenuId,
}

impl TrayController {
    pub fn create() -> Option<Self> {
        let menu = Menu::new();
        let show_item = MenuItem::new("Show Rickroll AutoEQ", true, None);
        let bypass_item = MenuItem::new("Toggle Bypass", true, None);
        let quit_item = MenuItem::new("Quit Rickroll AutoEQ", true, None);

        let show_id = show_item.id().clone();
        let bypass_id = bypass_item.id().clone();
        let quit_id = quit_item.id().clone();

        let _ = menu.append(&show_item);
        let _ = menu.append(&bypass_item);
        let _ = menu.append(&quit_item);

        let icon = Icon::from_resource(1, Some((32, 32)))
            .ok()
            .or_else(build_emerald_icon)?;
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Rickroll AutoEQ")
            .with_icon(icon)
            .build()
            .ok()?;

        Some(Self {
            _tray: tray,
            show_id,
            bypass_id,
            quit_id,
        })
    }

    pub fn poll_actions(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            if ev.id == self.show_id {
                actions.push(TrayAction::ShowWindow);
            } else if ev.id == self.bypass_id {
                actions.push(TrayAction::ToggleBypass);
            } else if ev.id == self.quit_id {
                actions.push(TrayAction::Quit);
            }
        }
        actions
    }
}

fn build_emerald_icon() -> Option<Icon> {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];
    let center = (size as f32 - 1.0) / 2.0;
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = (y * size + x) * 4;
            if dist <= 14.5 {
                let inner_ring = (8.0..=11.0).contains(&dist);
                if inner_ring || dist <= 4.0 {
                    rgba[idx] = 16;
                    rgba[idx + 1] = 185;
                    rgba[idx + 2] = 129;
                    rgba[idx + 3] = 255;
                } else {
                    rgba[idx] = 18;
                    rgba[idx + 1] = 22;
                    rgba[idx + 2] = 28;
                    rgba[idx + 3] = 255;
                }
            }
        }
    }
    Icon::from_rgba(rgba, size as u32, size as u32).ok()
}
