# AutoEQ — Feature Checklist

## Core & Architecture
- [x] Cargo Workspace (Rust Edition 2024)
- [x] Modular crates (`core`, `dsp`, `presets`, `metadata`, `classifier`, `database`, `spotify`, `audio`, `platform_windows`, `ui`, `app`)
- [x] Trait abstractions (`AudioBackend`, `MediaSource`, `MetadataProvider`)
- [x] `tracing` structured diagnostics & ring-buffer log viewer in UI

## Spotify & Media Detection
- [x] Windows GSMTC detection (event-driven + fallback polling)
- [x] Title, Artist, Album, Album Cover, Playback Status, Position, Duration
- [x] Handling Spotify closed, paused, track change, missing metadata, podcasts, ads, multi-session, Spotify Connect heuristic
- [ ] Optional Spotify Web API PKCE (only non-restricted endpoints; Audio Features/Analysis unavailable since Nov 2024)

## Classification & Presets
- [x] 8-level priority classification engine with confidence & explanation
- [x] Track normalization (remaster, live, acoustic, feat.)
- [x] Reference tracks distinguished (Metallica Master of Puppets vs Nothing Else Matters, Daft Punk, Adele, Pink Floyd)
- [x] 38+ TOML presets in `assets/presets/`
- [x] JSON/TOML preset import & export
- [x] Optional MusicBrainz & Last.fm metadata providers (rate-limited, opt-in)
- [x] SQLite cache & user overrides (track, album, artist, genre, device)
- [x] Export & delete all personal data

## Audio & Equalizer
- [x] 10-band EQ (`31, 62, 125, 250, 500, 1k, 2k, 4k, 8k, 16k Hz`), ±12 dB
- [x] Preamp, Bypass, EQ Intensity (0–100%), Auto Headroom / Clipping Compensation, A/B Comparison
- [x] Equalizer APO detection, safe `.autoeq.bak` backup, explicit `Include:` hook, atomic `GraphicEQ` writes, neutral restore
- [x] Windows WASAPI audio device enumeration
- [ ] Independent Rust WASAPI + Virtual Device per-app DSP engine (Milestone 5)
- [x] Real-time FFT spectrum & adaptive intra-track EQ (Milestones 5–6)

## UI & Windows Desktop
- [x] Custom dark anthracite + emerald/cyan `egui`/`eframe` UI
- [x] Sidebar (8 views), Header, Now Playing, Interactive EQ Curve, 10 Custom Sliders, Bottom Control Bar
- [x] Honest `"Analisi non disponibile"` state + explicit Demo Mode toggle
- [x] Adaptive mode with adjustable strength, speed, region weights and base curve overlay
- [x] Single-instance mutex, AppData storage, System Tray, Optional Autostart
- [ ] Windows Installer (NSIS / WiX)
