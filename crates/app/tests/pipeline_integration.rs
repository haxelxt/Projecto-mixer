#![allow(clippy::expect_used, clippy::unwrap_used)]

use autoeq_audio::{
    SimulatedAudioBackend, TestSignalKind, generate_test_wav, process_wav_with_curve,
};
use autoeq_classifier::ClassifierEngine;
use autoeq_core::{AudioBackend, MediaSource, PlaybackStatus};
use autoeq_database::Database;
use autoeq_presets::PresetLibrary;
use autoeq_spotify::{SimulatedMediaSource, demo_playlist};

#[tokio::test]
async fn end_to_end_simulated_pipeline_switches_curves_and_processes_audio() {
    let temp_dir = std::env::temp_dir().join("autoeq_integration_test");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let presets = PresetLibrary::load_with_builtins(None);
    assert!(presets.all().len() >= 38);

    let playlist = demo_playlist();
    let (media, ctrl) = SimulatedMediaSource::new(playlist[0].clone());
    let backend = SimulatedAudioBackend::new(&temp_dir);
    let status = backend.setup_integration().await.unwrap();
    assert!(status.is_simulated && status.active && status.eq_apo_include_configured);
    let apo_file = temp_dir.join("simulated_autoeq_apo.txt");
    let neutral = std::fs::read_to_string(&apo_file).unwrap();
    let classifier = ClassifierEngine::new();
    let db = Database::open_in_memory().unwrap();

    // 1. Metallica - Master of Puppets -> Thrash Metal
    let track1 = media.current_track().await.unwrap();
    let cls1 = classifier.classify(&track1, &db.list_overrides().unwrap(), None, None, &presets);
    assert_eq!(cls1.preset_id, "thrash_metal");
    let curve1 = presets.get(&cls1.preset_id).unwrap().to_eq_curve(Some(0.8));
    backend.apply_curve(&curve1).await.unwrap();

    let content1 = std::fs::read_to_string(&apo_file).unwrap();
    assert_ne!(content1, neutral);
    assert!(content1.contains("GraphicEQ:"));

    // 2. Metallica - Nothing Else Matters -> Acoustic
    ctrl.set_track_async(playlist[1].clone()).await;
    let track2 = media.current_track().await.unwrap();
    let cls2 = classifier.classify(&track2, &[], None, None, &presets);
    assert_eq!(cls2.preset_id, "acoustic");
    let curve2 = presets.get(&cls2.preset_id).unwrap().to_eq_curve(Some(0.8));
    backend.apply_curve(&curve2).await.unwrap();
    let content2 = std::fs::read_to_string(&apo_file).unwrap();
    assert_ne!(content1, content2);
    backend.restore_neutral().await.unwrap();
    assert_eq!(std::fs::read_to_string(&apo_file).unwrap(), neutral);

    // 3. Process local test WAV with DSP engine
    let in_wav = temp_dir.join("music_sim.wav");
    let out_wav = temp_dir.join("music_sim_eq.wav");
    generate_test_wav(&in_wav, TestSignalKind::MultiBandMusicSim, 0.5).unwrap();
    let report = process_wav_with_curve(&in_wav, Some(&out_wav), &curve2).unwrap();
    assert_eq!(report.metrics.clipped_samples, 0);
    assert!(report.post_spectrum.available);
    assert_eq!(track2.playback_status, PlaybackStatus::Playing);

    let _ = std::fs::remove_dir_all(&temp_dir);
}
