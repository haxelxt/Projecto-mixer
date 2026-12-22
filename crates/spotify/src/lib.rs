#[cfg(target_os = "windows")]
pub mod gsmtc;
pub mod simulated;

#[cfg(target_os = "windows")]
pub use gsmtc::GsmtcMediaSource;
pub use simulated::{SimulatedMediaController, SimulatedMediaSource, demo_playlist};
