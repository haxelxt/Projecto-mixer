use autoeq_core::{AppConfig, ClassificationOrigin, ClassificationResult, EqCurve};
use autoeq_dsp::SpectralAnalyzer;

const WINDOWS: usize = 12;

/// One stable correction per song. Only aggregate pre-EQ levels are retained.
#[derive(Default)]
pub struct ListeningProfile {
    count: usize,
    levels: [f32; 10],
}

impl ListeningProfile {
    pub fn observe(
        &mut self,
        fft: &mut SpectralAnalyzer,
        windows: Vec<(u32, [f32; 2048])>,
    ) -> bool {
        if self.count == WINDOWS {
            return false;
        }
        for (rate, samples) in windows {
            let frame = fft.analyze_mono(&samples, rate as f32, "WASAPI");
            if !frame
                .rms_dbfs
                .is_some_and(|db| db.is_finite() && db > -55.0)
            {
                continue;
            }
            // Pool the 24 logarithmic FFT bands into the ten EQ octaves.
            let edges = [0, 2, 5, 8, 10, 13, 15, 18, 20, 23, 24];
            for (sum, pair) in self.levels.iter_mut().zip(edges.windows(2)) {
                let peak = frame.bands_normalized[pair[0]..pair[1]]
                    .iter()
                    .copied()
                    .fold(0.0, f32::max);
                *sum += peak * 72.0;
            }
            self.count += 1;
            if self.count == WINDOWS {
                return true;
            }
        }
        false
    }

    pub fn curve(&self, class: &mut ClassificationResult, cfg: &AppConfig) -> Option<EqCurve> {
        if self.count != WINDOWS || class.origin != ClassificationOrigin::NeutralFallback {
            return None;
        }
        let opts = &cfg.metadata_eq;
        let limit = opts.gain_limit_db();
        let mut curve = EqCurve {
            intensity: cfg.intensity,
            auto_headroom: cfg.auto_headroom,
            clipping_protection: cfg.clipping_protection,
            ..EqCurve::flat()
        };
        // Correct broad imbalances gently relative to a downward spectral slope.
        // Ignore missing bands instead of boosting inaudible noise.
        let reference = self.levels[2..7].iter().sum::<f32>() / (5 * WINDOWS) as f32;
        let weights = [
            opts.bass,
            opts.bass,
            opts.bass,
            opts.warmth,
            opts.warmth,
            opts.presence,
            opts.presence,
            opts.presence,
            opts.air,
            opts.air,
        ];
        for (i, gain) in curve.bands_db.iter_mut().enumerate() {
            let level = self.levels[i] / WINDOWS as f32;
            let target = reference + (4.0 - i as f32) * 2.5;
            if level > 6.0 && weights[i].is_finite() {
                *gain = ((target - level) * 0.12 * weights[i].clamp(0.0, 2.0)).clamp(-limit, limit);
            }
        }
        class.origin = ClassificationOrigin::LocalAudioAnalysis;
        class.is_conservative_fallback = false;
        class.preset_id.clear();
        class.preset_name = "Live EQ".into();
        class.reason = format!("12 pre-EQ audio windows / correction limited to +/-{limit:.1} dB");
        Some(curve.clamped())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn waits_for_signal_and_limits_correction() -> Result<(), &'static str> {
        let mut profile = ListeningProfile::default();
        let mut fft = SpectralAnalyzer::new();
        let mut cfg = AppConfig::default();
        cfg.metadata_eq.max_gain_db = 0.75;
        let mut class = ClassificationResult::default();
        assert!(!profile.observe(&mut fft, vec![(48000, [0.0; 2048]); 12]));
        assert!(profile.curve(&mut class, &cfg).is_none());
        let tone = std::array::from_fn(|i| {
            (i as f32 * std::f32::consts::TAU * 80.0 / 48000.0).sin() * 0.2
        });
        assert!(!profile.observe(&mut fft, vec![(48000, tone); 11]));
        assert!(profile.observe(&mut fft, vec![(48000, tone)]));
        let curve = profile
            .curve(&mut class, &cfg)
            .ok_or("missing live curve")?;
        assert!(curve.bands_db[1] < 0.0);
        assert!(curve.bands_db.iter().all(|v| v.abs() <= 0.75));
        assert_eq!(class.origin, ClassificationOrigin::LocalAudioAnalysis);
        let mut fresh = ClassificationResult::default();
        cfg.metadata_eq.max_gain_db = 5.0;
        let wider = profile
            .curve(&mut fresh, &cfg)
            .ok_or("missing wider curve")?;
        assert!(wider.bands_db.iter().any(|g| g.abs() > 2.0));
        assert!(wider.bands_db.iter().all(|g| g.abs() <= 5.0));
        class.origin = ClassificationOrigin::UserTrackOverride;
        assert!(profile.curve(&mut class, &cfg).is_none());
        assert!(!profile.observe(&mut fft, vec![(48000, tone)]));
        Ok(())
    }
}
