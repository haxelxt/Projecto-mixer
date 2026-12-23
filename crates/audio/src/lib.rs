pub mod apo_format;
#[cfg(any(windows, test))]
mod clock_buffer;
#[cfg(target_os = "windows")]
pub mod eq_apo;
pub mod local_file_dsp;
pub mod simulated;
#[cfg(target_os = "windows")]
pub mod wasapi_devices;

#[cfg(target_os = "windows")]
pub use eq_apo::EqualizerApoBackend;
pub use local_file_dsp::{
    LocalFileDspReport, TestSignalKind, generate_test_wav, process_wav_with_curve,
};
pub use simulated::SimulatedAudioBackend;

#[cfg(windows)]
pub mod native;
