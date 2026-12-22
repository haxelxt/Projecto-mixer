use autoeq_core::{EqCurve, SpectrumSnapshot};
use rustfft::{Fft, FftPlanner, num_complex::Complex};
use std::f32::consts::PI;
use std::sync::Arc;

const FFT_SIZE: usize = 2048;
const DISPLAY_BANDS: usize = 24;

/// Real-time / offline FFT spectral analyzer built on `rustfft`.
pub struct SpectralAnalyzer {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    buffer: Vec<Complex<f32>>,
    band_edges_hz: Vec<f32>,
}

impl SpectralAnalyzer {
    pub fn new() -> Self {
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let window: Vec<f32> = (0..FFT_SIZE)
            .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_SIZE - 1) as f32).cos()))
            .collect();

        let log_min = 25.0_f32.ln();
        let log_max = 18_000.0_f32.ln();
        let band_edges_hz = (0..=DISPLAY_BANDS)
            .map(|i| (log_min + (i as f32 / DISPLAY_BANDS as f32) * (log_max - log_min)).exp())
            .collect();

        Self {
            fft,
            window,
            buffer: vec![Complex::new(0.0, 0.0); FFT_SIZE],
            band_edges_hz,
        }
    }

    /// Analyzes a mono slice of PCM samples (using up to `FFT_SIZE` samples).
    pub fn analyze_mono(
        &mut self,
        mono_samples: &[f32],
        sample_rate: f32,
        label: &str,
    ) -> SpectrumSnapshot {
        if mono_samples.is_empty() || sample_rate <= 0.0 {
            return SpectrumSnapshot::default();
        }

        let len = mono_samples.len().min(FFT_SIZE);
        let mut sq_sum = 0.0_f64;
        let mut peak = 0.0_f32;

        for i in 0..FFT_SIZE {
            let s = if i < len { mono_samples[i] } else { 0.0 };
            sq_sum += (s as f64) * (s as f64);
            peak = peak.max(s.abs());
            self.buffer[i] = Complex::new(s * self.window[i], 0.0);
        }

        self.fft.process(&mut self.buffer);

        let bin_hz = sample_rate / FFT_SIZE as f32;
        let nyquist_bins = FFT_SIZE / 2;
        let norm_factor = FFT_SIZE as f32 * 0.5;

        let mut bands = vec![0.0_f32; DISPLAY_BANDS];
        let mut centroid_num = 0.0_f64;
        let mut centroid_den = 0.0_f64;

        for (bin, c) in self.buffer.iter().enumerate().take(nyquist_bins).skip(1) {
            let freq = bin as f32 * bin_hz;
            let mag = c.norm() / norm_factor;
            centroid_num += (freq as f64) * (mag as f64);
            centroid_den += mag as f64;
        }

        for (b_idx, band_val) in bands.iter_mut().enumerate() {
            let low = self.band_edges_hz[b_idx];
            let high = self.band_edges_hz[b_idx + 1];
            let mut bin_start = (low / bin_hz).floor() as usize;
            let mut bin_end = (high / bin_hz).ceil() as usize;
            bin_start = bin_start.clamp(1, nyquist_bins - 1);
            bin_end = bin_end.clamp(bin_start + 1, nyquist_bins);

            let mut max_mag = 0.0_f32;
            for c in self.buffer.iter().take(bin_end).skip(bin_start) {
                let mag = c.norm() / norm_factor;
                if mag > max_mag {
                    max_mag = mag;
                }
            }
            let db = 20.0 * max_mag.max(1e-5).log10();
            // Map [-72 dB .. 0 dB] -> [0.0 .. 1.0]
            *band_val = ((db + 72.0) / 72.0).clamp(0.0, 1.0);
        }

        let rms_db = 20.0 * ((sq_sum / len as f64).sqrt() as f32).max(1e-7).log10();
        let peak_db = 20.0 * peak.max(1e-7).log10();
        let centroid = if centroid_den > 1e-9 {
            Some((centroid_num / centroid_den) as f32)
        } else {
            None
        };

        SpectrumSnapshot {
            available: true,
            is_demo_data: false,
            bands_normalized: bands,
            rms_dbfs: Some(rms_db),
            peak_dbfs: Some(peak_db),
            spectral_centroid_hz: centroid,
            source_label: label.to_string(),
        }
    }

    /// Generates explicitly marked demo spectrum data when the user turns on Demo Mode.
    pub fn generate_demo(phase: f32, curve: &EqCurve) -> SpectrumSnapshot {
        let mut bands = Vec::with_capacity(DISPLAY_BANDS);
        let log_min = 25.0_f32.ln();
        let log_max = 18_000.0_f32.ln();
        let freqs: Vec<f32> = (0..DISPLAY_BANDS)
            .map(|i| {
                (log_min + (i as f32 / (DISPLAY_BANDS - 1) as f32) * (log_max - log_min)).exp()
            })
            .collect();
        let response = crate::curve::compute_curve_response(curve, 48_000.0, &freqs, true);

        for (i, &resp_db) in response.iter().enumerate() {
            let slope = 0.65 - (i as f32 / DISPLAY_BANDS as f32) * 0.35;
            let wave = 0.14 * (phase * 2.3 + i as f32 * 0.55).sin()
                + 0.08 * (phase * 4.1 + i as f32 * 1.1).cos();
            let eq_delta = (resp_db / 24.0).clamp(-0.35, 0.35);
            bands.push((slope + wave + eq_delta).clamp(0.05, 0.98));
        }

        SpectrumSnapshot {
            available: true,
            is_demo_data: true,
            bands_normalized: bands,
            rms_dbfs: Some(-14.2 + (phase * 1.7).sin() * 1.5),
            peak_dbfs: Some(-3.1 + (phase * 2.1).cos() * 0.8),
            spectral_centroid_hz: Some(1450.0 + (phase * 0.9).sin() * 220.0),
            source_label: "DEMO MODE (Simulated Signal)".to_string(),
        }
    }
}

impl Default for SpectralAnalyzer {
    fn default() -> Self {
        Self::new()
    }
}
