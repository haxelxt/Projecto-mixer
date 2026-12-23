use autoeq_core::{AdaptiveConfig, AdaptiveWindow, EqCurve, ResponseSpeed};
use autoeq_dsp::{TenBandEqProcessor, adaptive::AdaptiveEngine, features::FeatureAnalyzer};
use std::time::Instant;

fn tone(rate: u32, hz: f32, gain: f32) -> AdaptiveWindow {
    AdaptiveWindow {
        rate,
        captured_at: Instant::now(),
        samples: std::array::from_fn(|i| {
            let phase = i as f32 * std::f32::consts::TAU / rate as f32;
            0.35 * ((phase * 1000.0).sin() + gain * (phase * hz).sin())
        }),
    }
}

#[test]
fn sustained_changes_reach_both_limits_without_drift() {
    let mut fft = FeatureAnalyzer::default();
    let mut cfg = AdaptiveConfig {
        max_gain_db: 12.0,
        strength: 1.0,
        speed: ResponseSpeed::Fast,
        ..Default::default()
    };
    let flat = EqCurve::flat();
    for rate in [44100, 48000, 96000] {
        for (freq, band) in [(62.0, 1), (8000.0, 8)] {
            let quiet = fft.analyze(&tone(rate, freq, 0.008));
            let loud = fft.analyze(&tone(rate, freq, 1.0));
            assert!(quiet.is_some() && loud.is_some());
            for (source, changed, expected) in [(quiet, loud, -12.0), (loud, quiet, 12.0)] {
                let mut engine = AdaptiveEngine::default();
                for _ in 0..80 {
                    engine.observe(source, &cfg);
                }
                assert_eq!(engine.compose(&flat, &cfg), flat);
                engine.observe(changed, &cfg);
                assert_eq!(engine.compose(&flat, &cfg), flat);
                for _ in 0..14 {
                    engine.observe(changed, &cfg);
                }
                let adjusted = engine.compose(&flat, &cfg);
                assert_eq!(
                    adjusted.bands_db[band], expected,
                    "rate {rate} frequency {freq}"
                );
                let mut base = flat.clone();
                base.bands_db[band] = expected * 0.75;
                assert_eq!(engine.compose(&base, &cfg).bands_db[band], expected);
                cfg.max_gain_db = 1.3;
                assert!((engine.compose(&flat, &cfg).bands_db[band].abs() - 1.3).abs() < 0.001);
                cfg.max_gain_db = 0.0;
                assert_eq!(engine.compose(&flat, &cfg), flat);
                cfg.max_gain_db = 12.0;
                cfg.strength = 0.0;
                assert_eq!(engine.compose(&flat, &cfg), flat);
                cfg.strength = 1.0;
                for _ in 0..120 {
                    engine.observe(changed, &cfg);
                }
                assert_eq!(engine.compose(&flat, &cfg), flat);
            }
        }
    }
}

#[test]
fn rejects_invalid_audio_and_volume_changes() {
    let mut fft = FeatureAnalyzer::default();
    let mut frame = tone(48000, 125.0, 0.4);
    let mut engine = AdaptiveEngine::default();
    let cfg = AdaptiveConfig::default();
    for _ in 0..30 {
        engine.observe(fft.analyze(&frame), &cfg);
    }
    for s in &mut frame.samples {
        *s *= 0.1;
    }
    for _ in 0..16 {
        engine.observe(fft.analyze(&frame), &cfg);
    }
    assert_eq!(engine.compose(&EqCurve::flat(), &cfg), EqCurve::flat());
    frame.samples.fill(0.0);
    assert!(fft.analyze(&frame).is_none());
    frame.samples[0] = f32::NAN;
    assert!(fft.analyze(&frame).is_none());
}

#[test]
fn transition_crossfades_preamp_and_keeps_stereo_finite() {
    for rate in [44100, 48000, 96000] {
        let mut processor = TenBandEqProcessor::new(rate as f32);
        let mut target = EqCurve {
            intensity: 1.0,
            preamp_db: -12.0,
            ..Default::default()
        };
        processor.transition_curve(&target);
        let mut stereo = vec![0.8; (rate / 8) * 2];
        processor.process_stereo_interleaved(&mut stereo);
        assert!((stereo[0] - 0.8).abs() < 1e-5);
        assert!(stereo.windows(2).all(|p| (p[1] - p[0]).abs() < 0.001));
        assert!(stereo[stereo.len() - 1] < 0.21);
        target.bands_db = [12.0; 10];
        processor.transition_curve(&target);
        let signal = tone(rate as u32, 62.0, 1.0);
        let mut audio: Vec<_> = signal.samples.iter().flat_map(|x| [*x, *x]).collect();
        let metrics = processor.process_stereo_interleaved(&mut audio);
        assert_eq!(metrics.clipped_samples, 0);
        assert!(audio.iter().all(|x| x.is_finite() && x.abs() <= 1.0));
    }
}
