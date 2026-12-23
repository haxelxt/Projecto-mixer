#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use autoeq_audio::SimulatedAudioBackend;
use autoeq_core::{ClassificationOrigin as Origin, OverrideScope as Scope};
use autoeq_spotify::SimulatedMediaSource;
use std::sync::mpsc::{Receiver, channel};
use tokio::sync::mpsc::unbounded_channel;

fn song(title: &str) -> TrackInfo {
    TrackInfo {
        artist: "Metallica".into(),
        title: title.into(),
        album: "Test album".into(),
        playback_status: PlaybackStatus::Playing,
        ..Default::default()
    }
}

fn binding(scope: Scope, key: &str, gain: f32) -> UserOverride {
    let mut c = EqCurve::flat();
    c.bands_db[0] = gain;
    UserOverride {
        scope,
        match_key: key.into(),
        display_label: key.into(),
        preset_id: Some("rock".into()),
        custom_curve: Some(c),
        updated_at: String::new(),
    }
}

#[test]
fn shared_preset_ids_never_select_another_binding() {
    let lib = PresetLibrary::load_with_builtins(None);
    let cl = ClassifierEngine::new();
    let a = song("Master of Puppets");
    let b = song("The Unforgiven");
    let other = binding(Scope::Track, &a.canonical_key(), 9.);
    let resolve = |t: &TrackInfo, ovs: &[UserOverride]| {
        let r = cl.classify(t, ovs, None, None, &lib);
        playback::resolve_curve(&r, &lib).bands_db[0]
    };
    assert_eq!(resolve(&b, std::slice::from_ref(&other)), resolve(&b, &[]));
    for (scope, key) in [
        (Scope::Track, b.canonical_key()),
        (Scope::Album, "test album".into()),
        (Scope::Artist, "metallica".into()),
    ] {
        let t = if scope == Scope::Artist {
            song("Unnamed")
        } else {
            b.clone()
        };
        let mut own = binding(scope, &key, -8.);
        assert_eq!(resolve(&t, &[other.clone(), own.clone()]), -8.);
        own.preset_id = None;
        assert_eq!(resolve(&t, &[other.clone(), own]), -8.);
    }
    let live = song("Master of Puppets - Live");
    assert_eq!(resolve(&live, std::slice::from_ref(&other)), 9.);
    assert_eq!(
        resolve(
            &live,
            &[other, binding(Scope::Track, &live.canonical_key(), 7.)]
        ),
        7.
    );
}

#[test]
fn output_uses_stable_id_then_legacy_route_and_respects_specific_bindings() {
    let lib = PresetLibrary::load_with_builtins(None);
    let cl = ClassifierEngine::new();
    let t = song("The Unforgiven");
    let mut ovs = vec![binding(Scope::Device, "hdmi -> phones", 4.)];
    let select = |ovs: &[UserOverride], output: &str, route: &str| {
        let mut result = cl.local_context(&t, ovs, &lib);
        autoeq_classifier::apply_context_overrides(
            &mut result,
            &t,
            ovs,
            &lib,
            Some(output),
            Some(route),
        );
        result.custom_curve.map(|c| c.bands_db[0])
    };
    assert_eq!(select(&ovs, "ABC", "HDMI -> Phones"), Some(4.));
    ovs.push(binding(Scope::Device, "abc", 5.));
    assert_eq!(select(&ovs, "ABC", "HDMI -> Phones"), Some(5.));
    assert_eq!(select(&ovs, "BCD", "HDMI -> Desk"), None);
    ovs.push(binding(Scope::Genre, "rock", 6.));
    assert_eq!(select(&ovs, "ABC", "HDMI -> Phones"), Some(6.));
    ovs.push(binding(Scope::Track, &t.canonical_key(), 7.));
    assert_eq!(select(&ovs, "ABC", "HDMI -> Phones"), Some(7.));
    assert_eq!(
        cl.classify(&t, &ovs[..3], None, None, &lib).origin,
        Origin::UserGenreOverride
    );
}

async fn wait_for(rx: &Receiver<Event>, mut matches: impl FnMut(Event) -> bool) {
    tokio::time::timeout(Duration::from_millis(500), async {
        loop {
            if rx.try_iter().any(&mut matches) {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("UI command blocked by media polling");
}

#[tokio::test]
async fn controls_wake_worker_and_bypass_is_never_stored_in_a_binding() {
    let p = std::env::temp_dir().join(format!("autoeq-worker-{}", std::process::id()));
    std::fs::create_dir(&p).unwrap();
    let cfg_file = p.join("settings.toml");
    let paths = AppPaths {
        config_dir: p.clone(),
        data_dir: p.clone(),
        cache_dir: p.clone(),
        logs_dir: p.clone(),
        user_presets_dir: p.clone(),
        config_file: cfg_file.clone(),
        database_file: p.join("db.sqlite"),
    };
    let cfg = AppConfig {
        mode: OperatingMode::Manual,
        global_enabled: false,
        collect_metadata: false,
        ..Default::default()
    };
    let (tx, rx) = unbounded_channel();
    let (events, out) = channel();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let t = song("The Unforgiven");
    let (media, ctrl) = SimulatedMediaSource::new(t.clone());
    let h = tokio::spawn(run_background_worker(
        paths,
        cfg,
        PresetLibrary::load_with_builtins(None),
        db.clone(),
        vec![],
        Arc::new(media),
        None,
        vec![],
        Arc::new(SimulatedAudioBackend::new(&p)),
        rx,
        events,
    ));
    let state = |bypass: bool| move |e| matches!(e,Event::TrackUpdated{track,applied_curve,..} if track.playback_status==PlaybackStatus::Playing && applied_curve.bypass==bypass);
    wait_for(&out, state(true)).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let start = std::time::Instant::now();
    tx.send(UiCommand::SetGlobalEnabled(true)).unwrap();
    wait_for(&out, state(false)).await;
    println!("EQ ON received after {:?}", start.elapsed());
    tx.send(UiCommand::SetGlobalEnabled(false)).unwrap();
    wait_for(&out, state(true)).await;
    let mut c = EqCurve::flat();
    c.bands_db[0] = 6.;
    tx.send(UiCommand::UpdateCurve(c.clone())).unwrap();
    wait_for(
        &out,
        |e| matches!(e,Event::TrackUpdated{applied_curve:a,..} if a.bands_db[0]==6. && a.bypass),
    )
    .await;
    tx.send(UiCommand::SelectPreset("rock".into())).unwrap();
    wait_for(&out, |e| matches!(e,Event::ManualCurve(a) if a.bypass)).await;
    tx.send(UiCommand::SetGlobalEnabled(true)).unwrap();
    wait_for(&out, state(false)).await;
    ctrl.set_track_async(TrackInfo {
        playback_status: PlaybackStatus::Paused,
        ..t.clone()
    })
    .await;
    wait_for(&out,|e|matches!(e,Event::TrackUpdated{track,applied_curve,..} if track.playback_status==PlaybackStatus::Paused && applied_curve.bypass)).await;
    ctrl.set_track_async(t.clone()).await;
    wait_for(&out, state(false)).await;
    tx.send(UiCommand::SetMode(OperatingMode::Adaptive))
        .unwrap();
    wait_for(
        &out,
        |e| matches!(e, Event::TrackUpdated { applied_curve, .. } if applied_curve.adaptive_level),
    )
    .await;
    tx.send(UiCommand::SetGlobalEnabled(false)).unwrap();
    wait_for(&out, |e| matches!(e, Event::TrackUpdated { applied_curve, .. } if applied_curve.bypass && !applied_curve.adaptive_level)).await;
    tx.send(UiCommand::SetGlobalEnabled(true)).unwrap();
    wait_for(
        &out,
        |e| matches!(e, Event::TrackUpdated { applied_curve, .. } if applied_curve.adaptive_level),
    )
    .await;
    tx.send(UiCommand::SetMode(OperatingMode::Auto)).unwrap();
    wait_for(&out, |e| matches!(e, Event::TrackUpdated { applied_curve, .. } if !applied_curve.adaptive_level && !applied_curve.bypass)).await;
    c.bypass = true;
    c.adaptive_level = true;
    tx.send(UiCommand::SaveOverride {
        artist: t.artist,
        title: t.title,
        genre: "Rock".into(),
        scope: Scope::Genre,
        match_key: "rock".into(),
        display_label: "Rock".into(),
        preset_id: None,
        custom_curve: Some(c),
    })
    .unwrap();
    wait_for(&out,|e|matches!(e,Event::TrackUpdated{classification,applied_curve:a,..} if classification.origin==Origin::UserGenreOverride && a.bands_db[0]==6. && !a.bypass)).await;
    assert!(
        !db.list_overrides().unwrap()[0]
            .custom_curve
            .as_ref()
            .unwrap()
            .bypass
    );
    let history = db.list_preference_events().unwrap();
    assert!(
        !db.list_overrides().unwrap()[0]
            .custom_curve
            .as_ref()
            .unwrap()
            .adaptive_level
    );
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].band_deltas[0], 6.);
    assert_eq!(history[0].title, "The Unforgiven");
    tx.send(UiCommand::WipePersonalData).unwrap();
    wait_for(&out,|e|matches!(e,Event::OverridesUpdated{overrides,preference_events} if overrides.is_empty() && preference_events.is_empty())).await;
    drop(tx);
    h.await.unwrap();
    assert_eq!(
        AppConfig::load_or_default(&cfg_file).mode,
        OperatingMode::Auto
    );
    std::fs::remove_file(cfg_file).unwrap();
    std::fs::remove_file(p.join("simulated_autoeq_apo.txt")).unwrap();
    std::fs::remove_dir(p).unwrap();
}

#[derive(Default)]
struct TestDevices {
    output: std::sync::Mutex<String>,
    active: std::sync::Mutex<Option<String>>,
}

#[async_trait::async_trait]
impl AudioBackend for TestDevices {
    fn name(&self) -> &str {
        "test devices"
    }

    async fn list_devices(&self) -> autoeq_core::Result<Vec<AudioDeviceInfo>> {
        let output = self.output.lock().unwrap();
        Ok(["monitor", "headphones", "speakers"]
            .iter()
            .map(|&id| AudioDeviceInfo {
                id: id.into(),
                name: id.into(),
                is_default: *output == id,
                channels: 2,
                sample_rate_hz: 48000,
                apo_hooked: false,
            })
            .collect())
    }

    async fn route_audio(&self, source: Option<String>) -> autoeq_core::Result<BackendStatus> {
        *self.active.lock().unwrap() = source.map(|s| {
            let output = self.output.lock().unwrap().clone();
            assert_eq!(s, "monitor");
            assert_ne!(s, output);
            output
        });
        self.inspect_status().await
    }

    async fn inspect_status(&self) -> autoeq_core::Result<BackendStatus> {
        let id = self.active.lock().unwrap().clone();
        Ok(BackendStatus {
            active: id.is_some(),
            active_output_id: id,
            ..Default::default()
        })
    }
    async fn apply_curve(&self, _: &EqCurve) -> autoeq_core::Result<()> {
        Ok(())
    }
    async fn restore_neutral(&self) -> autoeq_core::Result<()> {
        Ok(())
    }
    async fn setup_integration(&self) -> autoeq_core::Result<BackendStatus> {
        self.inspect_status().await
    }
}

#[tokio::test]
async fn restores_source_reconnects_and_respects_explicit_stop() {
    let p = std::env::temp_dir().join(format!("autoeq-route-{}", std::process::id()));
    std::fs::create_dir(&p).unwrap();
    let file = p.join("settings.toml");
    let paths = AppPaths {
        config_dir: p.clone(),
        data_dir: p.clone(),
        cache_dir: p.clone(),
        logs_dir: p.clone(),
        user_presets_dir: p.clone(),
        config_file: file.clone(),
        database_file: p.join("db.sqlite"),
    };
    let devices = Arc::new(TestDevices::default());
    *devices.output.lock().unwrap() = "headphones".into();
    let start = || {
        let mut cfg = AppConfig::load_or_default(&file);
        cfg.collect_metadata = false;
        let (tx, rx) = unbounded_channel();
        let (events, out) = channel();
        let (media, _) = SimulatedMediaSource::new(song("The Unforgiven"));
        let h = tokio::spawn(run_background_worker(
            paths.clone(),
            cfg,
            PresetLibrary::load_with_builtins(None),
            Arc::new(Database::open_in_memory().unwrap()),
            vec![],
            Arc::new(media),
            None,
            vec![],
            devices.clone(),
            rx,
            events,
        ));
        (tx, out, h)
    };
    let route = |id: Option<&'static str>, preferred: &'static str| {
        move |e| {
            matches!(e,
        Event::BackendUpdated{status,preferred_device_id,..} if status.active_output_id.as_deref()==id && preferred_device_id==preferred)
        }
    };
    let (tx, events, h) = start();
    wait_for(&events, route(None, "")).await;
    tx.send(UiCommand::RouteAudio(Some("monitor".into())))
        .unwrap();
    wait_for(&events, route(Some("headphones"), "monitor")).await;
    drop(tx);
    h.await.unwrap();
    *devices.active.lock().unwrap() = None;
    let (tx, events, h) = start();
    wait_for(&events, route(Some("headphones"), "monitor")).await;
    for (out, expected) in [
        ("speakers", Some("speakers")),
        ("monitor", None),
        ("headphones", Some("headphones")),
    ] {
        *devices.output.lock().unwrap() = out.into();
        tx.send(UiCommand::RefreshBackend).unwrap();
        wait_for(&events, route(expected, "monitor")).await;
    }
    tx.send(UiCommand::RouteAudio(None)).unwrap();
    wait_for(&events, route(None, "")).await;
    drop(tx);
    h.await.unwrap();
    assert!(
        AppConfig::load_or_default(&file)
            .preferred_device_id
            .is_empty()
    );
    std::fs::remove_file(file).unwrap();
    std::fs::remove_dir(p).unwrap();
}
