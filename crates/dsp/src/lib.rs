pub mod adaptive;
pub mod analyzer;
pub mod biquad;
pub mod curve;
pub mod features;
mod level;
pub mod processor;

pub use analyzer::SpectralAnalyzer;
pub use biquad::{BiquadCoeffs, BiquadState};
pub use curve::{
    compute_curve_response, compute_peak_gain_db, effective_gains_and_preamp, interpolate_curves,
    log_spaced_frequencies,
};
pub use processor::{DspMetrics, TenBandEqProcessor};

#[cfg(test)]
mod tests {
    use super::*;
    use autoeq_core::{EQ_FREQUENCIES, EqCurve};
    use std::f32::consts::PI;

    #[test]
    fn headroom_prevents_digital_clipping_on_boosted_curve() {
        let curve = EqCurve {
            bands_db: [6.0, 4.0, 0.0, 0.0, 0.0, 0.0, 4.0, 6.0, 2.0, 0.0],
            preamp_db: 0.0,
            intensity: 1.0,
            auto_headroom: true,
            clipping_protection: true,
            bypass: false,
            adaptive_level: false,
        };
        let (_gains, preamp) = effective_gains_and_preamp(&curve);
        assert!(preamp <= -5.5, "Expected negative headroom, got {preamp}");

        let mut proc = TenBandEqProcessor::new(48_000.0);
        proc.update_curve(&curve);
        let mut buf = vec![0.0_f32; 48_000 * 2];
        for (i, frame) in buf.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let t = i as f32 / 48_000.0;
            let s = 0.7 * (2.0 * PI * 31.0 * t).sin() + 0.2 * (2.0 * PI * 4000.0 * t).sin();
            frame[0] = s;
            frame[1] = s;
        }
        let metrics = proc.process_stereo_interleaved(&mut buf);
        assert_eq!(metrics.clipped_samples, 0);
        assert!(metrics.output_peak_dbfs <= 0.05);
    }

    #[test]
    fn bypass_produces_zero_gain_and_zero_preamp() {
        let curve = EqCurve {
            bands_db: [5.0; 10],
            preamp_db: 2.0,
            intensity: 1.0,
            auto_headroom: true,
            clipping_protection: true,
            bypass: true,
            adaptive_level: false,
        };
        let (gains, preamp) = effective_gains_and_preamp(&curve);
        assert_eq!(gains, [0.0; 10]);
        assert_eq!(preamp, 0.0);
        let mut processor = TenBandEqProcessor::new(48000.);
        processor.update_curve(&curve);
        let input = [1.0, -1.0, 0.25, -0.75];
        let mut output = input;
        processor.process_stereo_interleaved(&mut output);
        assert_eq!(input, output);
    }

    #[test]
    fn response_curve_peaks_near_boosted_band() {
        let mut curve = EqCurve::flat();
        curve.bands_db[5] = 4.0; // 1 kHz
        curve.intensity = 1.0;
        curve.auto_headroom = false;
        let resp = compute_curve_response(&curve, 48_000.0, &EQ_FREQUENCIES, false);
        assert!(resp[5] > 3.5);
        assert!(resp[0].abs() < 0.5);
    }

    #[test]
    fn spectral_analyzer_detects_1khz_tone() {
        let mut analyzer = SpectralAnalyzer::new();
        let samples: Vec<f32> = (0..2048)
            .map(|i| (2.0 * PI * 1000.0 * i as f32 / 48_000.0).sin() * 0.5)
            .collect();
        let snap = analyzer.analyze_mono(&samples, 48_000.0, "Unit Test Tone");
        assert!(snap.available);
        assert!(!snap.is_demo_data);
        let centroid = snap.spectral_centroid_hz.unwrap_or(0.0);
        assert!((centroid - 1000.0).abs() < 250.0, "Centroid was {centroid}");
    }
}
