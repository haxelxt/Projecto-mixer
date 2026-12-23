use autoeq_audio::{LocalFileDspReport, TestSignalKind};
use autoeq_core::{
    AppConfig, AudioDeviceInfo, BackendStatus, ClassificationResult, EqCurve, OperatingMode,
    OverrideScope, SpectrumSnapshot, TrackInfo, UserOverride,
};
use autoeq_database::PreferenceEvent;
use autoeq_presets::Preset;
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavTab {
    Dashboard,
    Equalizer,
    Presets,
    Artists,
    Library,
    Devices,
    Settings,
    Diagnostics,
    Bob,
}

impl NavTab {
    pub const ALL: [Self; 9] = [
        Self::Dashboard,
        Self::Equalizer,
        Self::Presets,
        Self::Artists,
        Self::Library,
        Self::Devices,
        Self::Settings,
        Self::Diagnostics,
        Self::Bob,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dashboard => "Dashboard",
            Self::Equalizer => "Equalizer",
            Self::Presets => "Presets",
            Self::Artists => "Artists",
            Self::Library => "Music Library",
            Self::Devices => "Audio Devices",
            Self::Settings => "Settings",
            Self::Diagnostics => "Diagnostics",
            Self::Bob => "BoB",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbSlot {
    A,
    B,
}

/// Commands dispatched from UI to the background runtime.
#[derive(Debug, Clone)]
pub enum AppCommand {
    TestMusicBrainz,
    UpdateCurve(EqCurve),
    EditManual(EqCurve),
    SetMode(OperatingMode),
    SetGlobalEnabled(bool),
    SelectPreset(String),
    SaveUserPreset(Preset),
    SaveOverride {
        artist: String,
        title: String,
        genre: String,
        scope: OverrideScope,
        match_key: String,
        display_label: String,
        preset_id: Option<String>,
        custom_curve: Option<EqCurve>,
    },
    DeleteOverride {
        scope: OverrideScope,
        match_key: String,
    },
    ImportPresetPath(std::path::PathBuf),
    ExportPresetPath {
        preset: Preset,
        path: std::path::PathBuf,
    },
    RouteAudio(Option<String>),
    RestoreNeutral,
    RefreshBackend,
    UpdateConfig(AppConfig),
    ExportPersonalData(std::path::PathBuf),
    WipePersonalData,
    SimulatedSelectTrack(usize),
    RunLocalFileDsp {
        input_path: std::path::PathBuf,
        output_path: Option<std::path::PathBuf>,
    },
    GenerateAndRunTestWav {
        kind: TestSignalKind,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct AdaptiveView {
    pub base: EqCurve,
    pub applied: EqCurve,
    pub status: &'static str,
    pub centroid_hz: Option<f32>,
}

/// Events published by the background runtime to update UI state.
#[derive(Debug, Clone)]
pub enum UiEvent {
    AdaptiveUpdated(Option<AdaptiveView>),
    AgentStatus(String),
    MusicBrainzTest(String),
    TrackUpdated {
        track: TrackInfo,
        classification: ClassificationResult,
        applied_curve: EqCurve,
    },
    ManualCurve(EqCurve),
    BackendUpdated {
        preferred_device_id: String,
        status: BackendStatus,
        devices: Vec<AudioDeviceInfo>,
        apo_preview: String,
    },
    PresetsUpdated(Vec<Preset>),
    OverridesUpdated {
        overrides: Vec<UserOverride>,
        preference_events: Vec<PreferenceEvent>,
    },
    LocalDspCompleted(LocalFileDspReport),
    LogLine(String),
    Toast {
        message: String,
        is_error: bool,
    },
}

/// Holds transient UI state plus latest snapshots from the backend.
pub struct UiState {
    pub adaptive: Option<AdaptiveView>,
    pub active_tab: NavTab,
    pub config: AppConfig,
    pub lastfm_key_draft: Option<String>,
    pub mb_test: String,
    pub agent_status: String,
    pub track: TrackInfo,
    pub classification: ClassificationResult,
    pub curve_a: EqCurve,
    pub curve_b: EqCurve,
    pub active_slot: AbSlot,
    pub backend_status: BackendStatus,
    pub devices: Vec<AudioDeviceInfo>,
    pub presets: Vec<Preset>,
    pub overrides: Vec<UserOverride>,
    pub preference_events: Vec<PreferenceEvent>,
    pub spectrum: SpectrumSnapshot,
    pub apo_preview: String,
    pub logs: VecDeque<String>,
    pub toast: Option<(String, bool, std::time::Instant)>,
    pub preset_search: String,
    pub artist_search: String,
    pub save_modal_open: bool,
    pub save_preset_name: String,
    pub save_override_scope: OverrideScope,
    pub wizard_open: bool,
    pub is_simulated_media: bool,
    pub sim_playlist_labels: Vec<String>,
    pub local_wav_input: String,
    pub local_wav_output: String,
    pub local_dsp_report: Option<LocalFileDspReport>,
    pub test_signal_kind: TestSignalKind,
    pub demo_phase: f32,
}

impl UiState {
    pub fn active_curve(&self) -> &EqCurve {
        match self.active_slot {
            AbSlot::A => &self.curve_a,
            AbSlot::B => &self.curve_b,
        }
    }

    pub fn active_curve_mut(&mut self) -> &mut EqCurve {
        match self.active_slot {
            AbSlot::A => &mut self.curve_a,
            AbSlot::B => &mut self.curve_b,
        }
    }

    pub fn push_log(&mut self, line: String) {
        if self.logs.len() >= 250 {
            self.logs.pop_front();
        }
        self.logs.push_back(line);
    }
}
