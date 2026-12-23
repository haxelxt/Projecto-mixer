use autoeq_core::{AdaptiveWindow, EQ_FREQUENCIES};
use rustfft::{Fft, FftPlanner, num_complex::Complex};
use std::sync::Arc;

const SIZE: usize = 8192;

pub struct FeatureAnalyzer {
    fft: Arc<dyn Fft<f32>>,
    bins: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    window: Vec<f32>,
}

#[derive(Clone, Copy, Debug)]
pub struct Features {
    pub rms_dbfs: f32,
    pub crest_db: f32,
    pub centroid_hz: f32,
    /// Relative octave power in dB. A uniform volume change cancels out.
    pub balance: [f32; 10],
}

impl Default for FeatureAnalyzer {
    fn default() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(SIZE);
        Self {
            scratch: vec![Complex::default(); fft.get_inplace_scratch_len()],
            fft,
            bins: vec![Complex::default(); SIZE],
            window: (0..SIZE)
                .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / SIZE as f32).cos())
                .collect(),
        }
    }
}

impl FeatureAnalyzer {
    pub fn analyze(&mut self, frame: &AdaptiveWindow) -> Option<Features> {
        if frame.rate == 0 {
            return None;
        }
        let mut squares = 0.0;
        let mut peak = 0.0_f32;
        for ((bin, &sample), &weight) in self.bins.iter_mut().zip(&frame.samples).zip(&self.window)
        {
            if !sample.is_finite() {
                return None;
            }
            squares += sample * sample;
            peak = peak.max(sample.abs());
            *bin = Complex::new(sample * weight, 0.0);
        }
        let rms = (squares / SIZE as f32).sqrt();
        let rms_dbfs = 20.0 * rms.log10();
        if !rms_dbfs.is_finite() || rms_dbfs <= -55.0 {
            return None;
        }
        self.fft
            .process_with_scratch(&mut self.bins, &mut self.scratch);
        let mut power = [0.0; 10];
        let mut weighted = 0.0;
        let mut total = 0.0;
        let mut band = 0;
        for (i, bin) in self.bins.iter().enumerate().take(SIZE / 2).skip(1) {
            let hz = i as f32 * frame.rate as f32 / SIZE as f32;
            if !(20.0..=20_000.0).contains(&hz) {
                continue;
            }
            while band < 9 && hz > EQ_FREQUENCIES[band] * std::f32::consts::SQRT_2 {
                band += 1;
            }
            let p = bin.norm_sqr();
            power[band] += p;
            total += p;
            weighted += p * hz;
        }
        if total <= 1e-8 || !total.is_finite() {
            return None;
        }
        Some(Features {
            rms_dbfs,
            crest_db: 20.0 * (peak / rms).log10(),
            centroid_hz: weighted / total,
            balance: power.map(|p| 10.0 * (p / total).max(1e-6).log10()),
        })
    }
}
