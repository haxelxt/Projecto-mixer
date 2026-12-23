use autoeq_core::{AdaptiveConfig, AdaptiveWindow, EQ_FREQUENCIES, EqCurve};
use autoeq_dsp::{TenBandEqProcessor, adaptive::AdaptiveEngine, features::FeatureAnalyzer};
use std::time::Instant;

fn adaptive() -> EqCurve {
    EqCurve {
        adaptive_level: true,
        ..EqCurve::flat()
    }
}

#[test]
fn adaptive_bass_recovery_preserves_level_across_packets() {
    let rate = 48_000;
    let signal = |bass: f32| AdaptiveWindow {
        rate,
        captured_at: Instant::now(),
        samples: std::array::from_fn(|i| {
            EQ_FREQUENCIES
                .iter()
                .map(|hz| {
                    let bin = (hz * 8192.0 / rate as f32).round();
                    let weight = if *hz <= 125.0 { bass } else { 1.0 };
                    0.06 * weight * (std::f32::consts::TAU * bin * i as f32 / 8192.0).sin()
                })
                .sum()
        }),
    };
    let original = signal(1.0);
    let reduced = signal(10_f32.powf(-12.0 / 20.0));
    let mut fft = FeatureAnalyzer::default();
    let mut engine = AdaptiveEngine::default();
    let cfg = AdaptiveConfig::default();
    let first = fft.analyze(&original);
    for _ in 0..80 {
        engine.observe(first, &cfg);
    }
    let mut base = EqCurve::flat();
    base.bands_db = [1.2, 1.85, 0.9, -0.4, -0.5, 0.0, 0.3, 0.3, 1.0, 0.9];
    let mut old = TenBandEqProcessor::new(rate as f32);
    let mut live = TenBandEqProcessor::new(rate as f32);
    let mut before = 0.0;
    let mut after = 0.0;
    for _ in 0..12 {
        engine.observe(fft.analyze(&reduced), &cfg);
        let mut curve = engine.compose(&base, &cfg);
        old.transition_curve(&curve);
        curve.adaptive_level = true;
        live.transition_curve(&curve);
        let mut audio: Vec<_> = reduced
            .samples
            .iter()
            .cycle()
            .take(12000)
            .flat_map(|x| [*x, *x])
            .collect();
        let mut reference = audio.clone();
        old.process_stereo_interleaved(&mut reference[..2400]);
        let m = old.process_stereo_interleaved(&mut reference[2400..]);
        before = m.output_rms_dbfs - m.input_rms_dbfs;
        for packet in audio[..2400].chunks_mut(128) {
            live.process_stereo_interleaved(packet);
        }
        let m = live.process_stereo_interleaved(&mut audio[2400..]);
        assert_eq!(m.clipped_samples, 0);
        after = m.output_rms_dbfs - m.input_rms_dbfs;
    }
    println!("Bass -12 dB: static {before:+.2} dB RMS, Adaptive {after:+.2} dB RMS vs bypass");
    assert!(before < -4.0 && after.abs() < 0.7);
}

#[test]
fn matches_boosts_and_cuts_without_cancelling_trim() {
    for rate in [32000, 44100, 48000, 96000, 192000] {
        for band in [6.0, -3.0, 0.0] {
            let mut curve = adaptive();
            curve.intensity = 1.0;
            curve.bands_db[5] = band;
            curve.preamp_db = -2.0;
            let mut dsp = TenBandEqProcessor::new(rate as f32);
            dsp.update_curve(&curve);
            let mut tone: Vec<_> = (0..rate)
                .flat_map(|i| {
                    let x = 0.2 * (std::f32::consts::TAU * 1000.0 * i as f32 / rate as f32).sin();
                    [x, -x]
                })
                .collect();
            let (start, end) = tone.split_at_mut(rate);
            for packet in start.chunks_mut(256) {
                dsp.process_stereo_interleaved(packet);
            }
            let m = dsp.process_stereo_interleaved(end);
            assert!(
                (m.output_rms_dbfs - m.input_rms_dbfs + 2.0).abs() < 0.1,
                "{rate} Hz: {m:?}"
            );
            assert!(tone.as_chunks::<2>().0.iter().all(|s| s[0] == -s[1]));
        }
    }
}

#[test]
fn limiter_links_stereo_releases_and_resets_on_bypass() {
    let mut dsp = TenBandEqProcessor::new(48000.0);
    let mut curve = adaptive();
    curve.auto_headroom = false;
    dsp.update_curve(&curve);
    let mut spike = [2.0, -0.5, 0.25, 0.0];
    let metrics = dsp.process_stereo_interleaved(&mut spike);
    assert_eq!(metrics.clipped_samples, 0);
    assert!((spike[0] - 0.99).abs() < 1e-6);
    assert_eq!(spike[0], -4.0 * spike[1]);
    assert!(spike[2] < 0.13);
    let mut tail = [0.25, -0.25].repeat(48000);
    dsp.process_stereo_interleaved(&mut tail);
    assert!((tail[95998] - 0.25).abs() < 0.001);
    dsp.process_stereo_interleaved(&mut [3.0, 0.0]);
    curve.bypass = true;
    dsp.update_curve(&curve);
    let mut dry = [1.1, -0.8];
    dsp.process_stereo_interleaved(&mut dry);
    assert_eq!(dry, [1.1, -0.8]);
    dsp.update_curve(&adaptive());
    let mut quiet = [0.25, -0.25];
    dsp.process_stereo_interleaved(&mut quiet);
    assert_eq!(quiet, [0.25, -0.25]);
}

#[test]
fn hot_transitions_are_bounded_and_silence_releases_gain() {
    let mut dsp = TenBandEqProcessor::new(48000.0);
    let mut curve = adaptive();
    curve.intensity = 1.0;
    for boost in [12.0, -12.0, 12.0] {
        curve.bands_db.fill(boost);
        dsp.transition_curve(&curve);
        let mut audio: Vec<_> = (0..12000)
            .flat_map(|i| {
                let x = 0.96 * (std::f32::consts::TAU * 62.0 * i as f32 / 48000.0).sin();
                [x, x * 0.25]
            })
            .collect();
        let m = dsp.process_stereo_interleaved(&mut audio);
        assert_eq!(m.clipped_samples, 0);
        assert!(audio.iter().all(|x| x.is_finite() && x.abs() <= 0.99001));
    }
    let mut silence = vec![0.0; 48000 * 4];
    let m = dsp.process_stereo_interleaved(&mut silence);
    assert!(m.applied_preamp_db.abs() < 0.02, "{m:?}");
    assert!(silence[96000..].iter().all(|x| x.abs() < 1e-6));
}
