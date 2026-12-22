# AutoEQ — Detailed Implementation Plan

## Phase 1: Workspace & Core Domain (Milestone 1)
1. Create root `Cargo.toml` defining the workspace members and shared dependency versions (`edition = "2024"`).
2. Implement `crates/core`:
   - `EQ_FREQUENCIES`: `[31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0]`.
   - `EqCurve` with 10 band gains (`[-12.0, +12.0]`), `preamp_db`, `intensity` (`0.0..=1.0`), `bypass`, and `auto_headroom` toggle.
   - `OperatingMode`: `Manual`, `Auto`, `Adaptive`, `Personal`, `Bypass`.
   - `TrackInfo`, `PlaybackStatus`, `MediaSessionState` (handling Spotify closed/paused/ads/podcasts/Connect/missing metadata).
   - `ClassificationResult` with `primary_genre`, `secondary_genres`, `confidence`, `source`, `preset_id`, and `reason`.
   - Traits: `AudioBackend`, `MediaSource`, `MetadataProvider`.

## Phase 2: DSP, Presets, Metadata, Classifier & SQLite (Milestones 2 & 3 Core)
1. `crates/dsp`:
   - Exact Audio EQ Cookbook peaking biquad coefficients (`Q = 1.414` for 1-octave spacing) and complex frequency response evaluation $H(e^{j\omega})$.
   - `compute_curve_response(curve, sample_rate, num_points)` returning dB curve for rendering AND computing worst-case peak boost for clipping prevention.
   - `apply_intensity_and_compensation(curve)`: scales band gains by `intensity`, computes headroom offset, and applies preamp safely.
   - `interpolate_curves(from, to, t)` for smooth 1–3s transitions.
   - `SpectralAnalyzer` struct wrapping `rustfft` (ready for Milestone 5 real audio frames).
2. `crates/presets`:
   - Embed & load 38+ TOML presets in `assets/presets/`:
     `flat`, `rock`, `classic_rock`, `hard_rock`, `alternative_rock`, `progressive_rock`, `metal`, `heavy_metal`, `thrash_metal`, `black_metal`, `death_metal`, `metalcore`, `punk`, `grunge`, `pop`, `indie`, `hip_hop`, `rap`, `trap`, `electronic`, `edm`, `house`, `techno`, `drum_and_bass`, `dubstep`, `jazz`, `blues`, `funk`, `soul`, `r_and_b`, `classical`, `orchestral`, `acoustic`, `vocal`, `ambient`, `lo_fi`, `reggae`, `country`.
   - All automatic presets keep conservative gains mostly within `[-3.0, +3.0]` dB and specify recommended intensity & preamp.
   - JSON & TOML import/export helpers.
3. `crates/metadata` & `crates/classifier`:
   - Title normalizer stripping `(Remastered 2011)`, `- Live at ...`, `[Acoustic]`, `feat. ...` while flagging `is_acoustic`, `is_live`, `is_remaster`.
   - Curated built-in knowledge base covering reference tracks (`Metallica - Master of Puppets`, `Metallica - Nothing Else Matters`, `Daft Punk - One More Time`, `Adele - Hello`, `Pink Floyd - Comfortably Numb`, plus broad artist/genre mappings).
   - Optional async `MusicBrainzProvider` (with `AutoEQ/0.1.0` User-Agent & 1 req/sec limiter) and `LastFmProvider` (opt-in API key, 2 req/sec limiter).
   - 8-level priority resolver in `ClassifierEngine`:
     1. User track override
     2. User album override
     3. Specific song match
     4. User artist override
     5. Subgenre match
     6. Genre match
     7. Local audio analysis (unavailable until M5/M6)
     8. Neutral fallback (`flat`)
4. `crates/database`:
   - SQLite schema (`user_overrides`, `metadata_cache`, `preference_events`) with `rusqlite` bundled.
   - Full export to JSON and full wipe ("Delete all personal data").

## Phase 3: Windows Integrations (Spotify GSMTC, Equalizer APO, Tray)
1. `crates/spotify`:
   - `GsmtcWatcher` using `windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager`.
   - Filters Spotify sessions (`SourceAppUserModelId` containing `spotify`, case-insensitive) while reporting multi-session diagnostics.
   - Subscribes to `SessionsChanged`, `CurrentSessionChanged`, `MediaPropertiesChanged`, `PlaybackInfoChanged`, `TimelinePropertiesChanged` via `TypedEventHandler` pushing signals over an async channel.
   - Extracts title, artist, album, playback status, timeline position/duration, and album cover image bytes (`IRandomAccessStreamWithContentType` -> `DataReader`).
   - Classifies podcasts/ads/empty metadata safely.
2. `crates/audio`:
   - `EqualizerApoBackend`:
     - Inspects `HKLM\SOFTWARE\EqualizerAPO` (`ConfigPath`, `InstallPath`, `Child APO's`) and fallback `C:\Program Files\EqualizerAPO\config`.
     - Checks write permissions before modifying anything; never touches `config.txt` without explicit user action (`install_include_hook`) which creates `config.txt.autoeq.bak` first.
     - Atomically writes `autoeq.txt` with `Preamp: <val> dB` and `GraphicEQ: 31 <g>; 62 <g>; ...; 16000 <g>` (or `0` across all bands when Bypassed/Paused).
   - `enumerate_audio_devices()` via `IMMDeviceEnumerator` + `PKEY_Device_FriendlyName`.
3. `crates/platform_windows`:
   - Single-instance mutex (`Local\AutoEQ_SingleInstance_Mutex`).
   - AppData paths (`%APPDATA%\AutoEQ`, `%LOCALAPPDATA%\AutoEQ`).
   - System tray icon (`tray-icon`) with Show/Hide, Toggle Bypass, Quit.
   - Autostart toggle in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.

## Phase 4: Custom Studio UI & Wiring (`crates/ui`, `crates/app`)
1. Implement custom `egui`/`eframe` dark anthracite (`#101216`, `#171A21`) theme with emerald (`#10B981`) & cyan (`#06B6D4`) accents, vector-drawn icons/sliders, and smooth animations.
2. Build all 8 views: `Dashboard`, `Equalizer`, `Presets`, `Artists`, `Music Library`, `Audio Devices`, `Settings`, `Diagnostics`.
3. Wire First-Run Setup Wizard modal when Equalizer APO is detected without the `Include: autoeq.txt` hook or when permissions need attention.
4. Keep `Adaptive` mode visibly disabled with tooltip `"Disponibile dalla Milestone 6"` and show `"Analisi non disponibile"` in the spectrum analyzer unless explicit Demo Mode is turned on by the user.

## Phase 5: Verification
1. `cargo fmt --check`
2. `cargo clippy --workspace --all-targets`
3. `cargo test --workspace` (unit + integration tests covering DSP response, clipping headroom, preset loading, 8-level classification priority, SQLite CRUD/export/wipe, Equalizer APO file generation & backup safety).
4. `cargo build --workspace` and headless/startup sanity check.
