# AutoEQ — Development Roadmap

## Milestone 1 — Foundations (Completed in Phase 1)
- [x] Cargo Workspace (`edition = "2024"`) with modular crates
- [x] Core domain models (`TrackInfo`, `EqCurve`, `ClassificationResult`, `OperatingMode`, `AppConfig`)
- [x] Core traits (`AudioBackend`, `MediaSource`, `MetadataProvider`)
- [x] Structured logging with `tracing` + `tracing-subscriber`
- [x] AppData configuration persistence & unit tests

## Milestone 2 — Working MVP (Completed in Phase 1)
- [x] Windows GSMTC integration (`autoeq-spotify`) with event listeners + fallback polling, album cover loading, and edge-case handling
- [x] Equalizer APO backend (`autoeq-audio`): installation detection, safe `.autoeq.bak` backup, `Include:` integration, atomic `autoeq.txt` `GraphicEQ` + `Preamp` generation, neutral reset, and WASAPI endpoint enumeration
- [x] 10-band EQ (`31 Hz` to `16 kHz`, ±12 dB), preamp, clipping headroom compensation, intensity scaling (0–100%), A/B compare, JSON/TOML import & export
- [x] 38+ conservative musical presets in `assets/presets/*.toml`
- [x] Multi-level classifier (8 priority levels) with confidence & human-readable explanation
- [x] Custom-styled `egui`/`eframe` desktop GUI (dark anthracite + emerald/cyan palette, interactive curve, 10 vertical sliders, all sidebar views, honest `"Analisi non disponibile"` spectrum state + explicit Demo Mode)

## Milestone 3 — Classification & Persistence (Foundations Implemented, External Sync Expandable)
- [x] Local SQLite database (`rusqlite` bundled): track/album/artist/genre/device overrides, metadata cache, preference learning log, full JSON export & wipe
- [x] Track title normalization (remasters, live, acoustic, collaborations) & artist/track disambiguation
- [x] `MetadataProvider` implementations: local curated rules + optional rate-limited MusicBrainz & Last.fm clients
- [ ] Extended offline genre taxonomy dump import & batch library scanner

## Milestone 4 — Windows Desktop Experience (Core Implemented, Installer Pending)
- [x] Single-instance named mutex
- [x] AppData config/cache/log layout
- [x] System tray icon & minimize-to-background controls
- [x] Optional Windows autostart (`HKCU\...\Run`)
- [ ] Power/suspend/resume & default-device-change event watcher
- [ ] Keyboard shortcuts (global hotkeys for Bypass / Mode cycling)
- [ ] NSIS / WiX `.msi` Windows installer packaging (`installer/`)

## Milestone 5 — Advanced Independent Rust DSP Engine
- [ ] Virtual Audio Device routing for Spotify-only isolation (no kernel driver written from scratch; integrate virtual sink + WASAPI Capture -> Lock-free ring buffer -> 32-bit float stereo biquad IIR cascade -> WASAPI Render)
- [ ] 44.1 / 48 / 96 kHz sample rate negotiation & real-time level metering
- [ ] Real-time `rustfft` spectrum analyzer fed via lock-free ring buffer to UI
- [ ] Dynamic lookahead soft-limiter for zero-clipping guarantee

## Milestone 6 — Adaptive Intra-Track Intelligence
- [x] Real-time spectral centroid, band energy, spectral flux, RMS, crest factor, and silence detection
- [x] Hysteresis and attack/release smoothing with a configurable 0–12 dB adaptive limit (default ±4 dB)
- [ ] Local preference learning suggestions (detecting consistent user bass/treble bias per genre without overriding explicit rules)
- [ ] Optional ONNX Runtime (`ort`) local audio feature classifier
