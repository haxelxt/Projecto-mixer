# AutoEQ — Software Architecture

## 1. Overview
AutoEQ is a native Windows desktop application written in Rust (Edition 2024) that automatically detects music playing in Spotify Desktop and applies an appropriate, smooth, clipping-safe 10-band equalization curve.

The architecture strictly separates:
- **UI Presentation (`autoeq-ui`)**: `egui`/`eframe` dark-themed studio UI running on the main thread at up to 60 FPS (with reduced repainting when idle/minimized).
- **Application Orchestration (`autoeq`)**: Connects background async services (GSMTC media monitor, metadata resolution, audio backend writer, system tray) to the UI via bounded/non-blocking message channels.
- **Core Domain & Traits (`autoeq-core`)**: Shared data models, 10-band EQ geometry (`31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000 Hz`), operating modes (`Manual`, `Auto`, `Adaptive`, `Personal`, `Bypass`), and traits (`AudioBackend`, `MediaSource`, `MetadataProvider`).
- **DSP Engine (`autoeq-dsp`)**: Pure Rust biquad peaking filters, exact magnitude frequency response calculation, headroom/clipping compensation, A/B & smooth preset interpolation, and FFT spectrum analysis scaffold (`rustfft`).
- **Preset Library (`autoeq-presets`)**: 38+ built-in conservative presets stored in TOML (`assets/presets/`), plus JSON/TOML import/export.
- **Metadata & Classification (`autoeq-metadata`, `autoeq-classifier`)**: 8-level priority resolver with confidence scoring, track normalization (remasters, live, acoustic, collaborations), curated local rules, and optional rate-limited MusicBrainz/Last.fm lookup.
- **Persistence (`autoeq-database`)**: Local SQLite (`rusqlite`, bundled) storing user overrides (track/album/artist/genre/device), metadata cache, and local preference history with full export/delete controls.
- **Spotify Detection (`autoeq-spotify`)**: Windows Global System Media Transport Controls (GSMTC) via `windows-rs` (`Windows::Media::Control`), event-driven with low-frequency fallback polling.
- **Audio Backend (`autoeq-audio`)**: `AudioBackend` trait with:
  - Phase 1: `EqualizerApoBackend` (registry + file detection, non-destructive `config.txt` backup, dedicated `Include: autoeq.txt`, atomic file writes, WASAPI endpoint enumeration via `IMMDeviceEnumerator`).
  - Phase 2 (Milestone 5): Independent Rust WASAPI + Virtual Audio Device DSP engine (lock-free ring buffers, 32-bit float stereo biquad cascade, zero allocations on the real-time audio thread).
- **Windows Integration (`autoeq-platform-windows`)**: Single-instance named mutex, AppData path resolution, autostart registry toggle (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`), and system tray integration.

## 2. Crate Dependency Graph

```text
                ┌─────────────────────┐
                │     autoeq (app)    │
                └──────────┬──────────┘
       ┌─────────┬─────────┼─────────┬──────────┐
       ▼         ▼         ▼         ▼          ▼
  autoeq-ui  autoeq-   autoeq-   autoeq-    autoeq-
             spotify   audio     database   platform-windows
       │         │         │         │
       └────┬────┴────┬────┴────┬────┘
            ▼         ▼         ▼
       autoeq-dsp  autoeq-   autoeq-
                   presets   classifier
                      │         │
                      └────┬────┘
                           ▼
                    autoeq-metadata
                           │
                           ▼
                      autoeq-core
```

## 3. Threading & Concurrency Model
- **Main Thread (UI + Win32 Tray)**: Runs `eframe::run_native`. Never performs disk I/O, network requests, SQLite queries, or COM waits inside `App::update`. Receives `UiEvent` snapshots from the runtime and dispatches `AppCommand` messages over `std::sync::mpsc`.
- **Tokio Async Runtime (Background Worker)**:
  - Subscribes to Windows GSMTC events (`SessionsChanged`, `CurrentSessionChanged`, `MediaPropertiesChanged`, `PlaybackInfoChanged`, `TimelinePropertiesChanged`) and uses a conservative fallback timer (2s) only for timeline progression/recovery.
  - Resolves track classifications against SQLite cache -> curated rules -> optional external providers (strictly rate-limited: MusicBrainz <= 1 req/s with mandatory `User-Agent`, Last.fm <= 2 req/s).
  - Writes EQ changes to the active `AudioBackend` with debouncing and smooth transition interpolation.
- **Future Real-Time Audio Thread (Milestone 5)**: Dedicated MMCSS-prioritized OS thread (`Pro Audio`) using lock-free SPSC ring buffers (`rtrb` / `ringbuf`). Strictly forbids heap allocations, locks, network, filesystem, DB access, or synchronous logging.

## 4. Technical Risks & Mitigations

| Risk | Impact | Mitigation |
| :--- | :--- | :--- |
| **Equalizer APO `C:\Program Files\EqualizerAPO\config` write permissions** | Standard non-admin processes may receive `Access Denied` when modifying `config.txt` or `autoeq.txt` under Program Files. | Detect permissions explicitly before writing; never run permanently as Admin; guide user via First-Run Wizard & Diagnostics (granting write ACL on the config folder or placing `autoeq.txt` in a user-writable `%AppData%` path included once). |
| **Equalizer APO affects system-wide output on the selected endpoint** | All apps on that audio device receive the EQ, not only Spotify. | Surface a clear banner/warning in Audio Devices & Wizard; pause/restore neutral curve automatically when Spotify pauses or closes. |
| **Spotify Web API restrictions (Nov 2024+)** | `GET /v1/audio-features` and `/v1/audio-analysis` return `403 Forbidden` for new/dev-mode Spotify apps. | Zero dependency on Spotify Web API for core functionality. Local GSMTC + curated DB + MusicBrainz/Last.fm + future local FFT analysis cover classification without restricted endpoints. |
| **GSMTC metadata quirks (ads, podcasts, Spotify Connect, remasters)** | Misclassification or stale curves during ads/podcasts or remote playback. | Normalize titles (`- Remastered`, `(Live)`, `feat.`), detect non-music/advertisement states (empty artist/short duration/podcast heuristics), and apply neutral/voice-safe fallback. |
| **EQ clipping & loudness bias** | Boosting bands without headroom causes digital clipping and false "sounds better because louder" bias. | Compute true cascade peak gain across 20 Hz–20 kHz, apply automatic preamp headroom compensation, and limit default preset excursions to ±3 dB. |
| **WASAPI loopback vs per-app processing (Milestone 5)** | WASAPI loopback captures mixed output; it cannot intercept and replace Spotify's audio stream alone. | Milestone 5 routes Spotify to a virtual audio device (or Windows per-app audio endpoint routing) -> WASAPI Capture -> Lock-free Rust Biquad DSP -> WASAPI Render to physical hardware. |
