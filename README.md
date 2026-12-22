# AutoEQ

**AutoEQ** is a native Windows desktop application in Rust (Edition 2024) that detects the track currently playing in **Spotify Desktop** (via Windows GSMTC) and automatically applies an appropriate 10-band equalization curve through **Equalizer APO**.

To allow cross-platform development and source-level testing before building Windows executables or installers, AutoEQ cleanly separates platform-agnostic logic from Windows-only APIs (`#[cfg(target_os = "windows")]`) and includes a ready-to-run **Docker + noVNC** development environment with simulated media/audio backends and a **Local Audio File DSP Tester**.

## Highlights
- **Zero Spotify Credentials Required**: Uses Windows Global System Media Transport Controls (GSMTC) events locally on Windows, and an interactive `SimulatedMediaSource` inside Linux/Docker containers.
- **Multi-Level Smart Classification**: Distinguishes songs even by the same artist (e.g., *Metallica — Master of Puppets* → Thrash Metal vs *Metallica — Nothing Else Matters* → Acoustic Rock) with transparent explanations and confidence scores.
- **Safe Equalizer APO Integration**: Backs up existing `config.txt` before adding an explicit `Include: autoeq.txt` hook, writes `GraphicEQ` curves atomically, calculates preamp headroom to prevent clipping, and restores neutral EQ on bypass/pause/exit.
- **Local Audio File DSP Tester**: Load `.wav` files (or generate calibrated test tones) to run the real 10-band biquad IIR cascade and `rustfft` spectral analyzer in-container, verify RMS/peak/headroom, and export processed WAV files.
- **38+ Conservative Presets**: Stored in editable TOML files under `assets/presets/`, with JSON/TOML import & export, A/B comparison, and per-track/album/artist/genre/device overrides in SQLite.
- **Studio Dark UI**: Built with `egui`/`eframe` using a custom anthracite, emerald, and cyan theme.

## Workspace Layout
- `crates/core`: Shared models, 10-band geometry, modes, traits (`AudioBackend`, `MediaSource`, `MetadataProvider`)
- `crates/dsp`: Biquad IIR cascade, frequency response, headroom compensation, interpolation, `rustfft` analyzer
- `crates/presets`: 38+ built-in TOML presets + JSON/TOML import/export
- `crates/metadata`: Title normalization, curated rules, optional rate-limited MusicBrainz/Last.fm providers
- `crates/classifier`: 8-level priority classification engine
- `crates/database`: Local SQLite persistence (`rusqlite` bundled)
- `crates/spotify`: Windows GSMTC listener (`#[cfg(target_os = "windows")]`) + `SimulatedMediaSource`
- `crates/audio`: Equalizer APO & WASAPI devices (`#[cfg(target_os = "windows")]`) + `SimulatedAudioBackend` + `LocalFileDspProcessor`
- `crates/platform_windows`: Windows single-instance mutex, tray & autostart (`#[cfg(target_os = "windows")]`) + portable XDG/container implementation
- `crates/ui`: Custom `egui`/`eframe` desktop interface
- `crates/app`: Main binary (`autoeq`)

---

## Container Development & noVNC Quickstart (Docker)

### 1. Build and Start the Container
```powershell
docker compose up --build -d
```

### 2. Open the GUI via noVNC
Open your browser at:
```text
http://localhost:6080/vnc.html
```
Click **Connect** (no password required).

### 3. Run Tests & Lints Inside the Container
```powershell
docker compose exec autoeq-dev cargo fmt --check
docker compose exec autoeq-dev cargo clippy --workspace --all-targets
docker compose exec autoeq-dev cargo test --workspace
```

### 4. Launch the AutoEQ Desktop UI Inside noVNC
```powershell
docker compose exec autoeq-dev cargo run -p autoeq
```
Or start the container with auto-launch enabled:
```powershell
$env:AUTOEQ_AUTORUN="1"; docker compose up -d
```

### 5. VS Code Dev Container
Open the folder in VS Code and select **Reopen in Container** (`.devcontainer/devcontainer.json`). Port `6080` forwards automatically.

### 6. Testing the DSP Engine with Local Audio Files
Inside the container (or on Windows):
- Open the **Audio Devices** or **Equalizer** view in AutoEQ, or use the **Local File DSP Tester** panel in **Diagnostics** / **Equalizer** to select a `.wav` file (or generate a test signal), process it through the active 10-band biquad EQ curve + headroom compensator, inspect real pre/post RMS, peak, and FFT spectrum frames, and write a processed `.wav` file.
- You can also place `.wav` files in a `samples/` directory in the workspace; it is mounted directly at `/workspace/samples` inside the container.

---

## Windows Native Check / Test
```powershell
cargo check --workspace
cargo test --workspace
```
*(Windows release binary and installer packaging are intentionally deferred until explicitly requested.)*

## Documentation
- [ARCHITECTURE.md](ARCHITECTURE.md)
- [ROADMAP.md](ROADMAP.md)
- [docs/IMPLEMENTATION_PLAN.md](docs/IMPLEMENTATION_PLAN.md)
- [docs/FEATURE_CHECKLIST.md](docs/FEATURE_CHECKLIST.md)
# Projecto-mixer
