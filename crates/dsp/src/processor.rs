use crate::biquad::{BiquadCoeffs, BiquadState};
use crate::curve::{DEFAULT_BAND_Q, gains_at_rate};
use autoeq_core::{EQ_BAND_COUNT, EQ_FREQUENCIES, EqCurve};

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DspMetrics {
    pub input_rms_dbfs: f32,
    pub input_peak_dbfs: f32,
    pub output_rms_dbfs: f32,
    pub output_peak_dbfs: f32,
    pub clipped_samples: usize,
    pub applied_preamp_db: f32,
}

/// Zero-allocation real-time 10-band stereo biquad IIR processor.
pub struct TenBandEqProcessor {
    sample_rate: f32,
    current: FilterBank,
    previous: FilterBank,
    fade_remaining: usize,
    applied_preamp_db: f32,
    clipping_protection: bool,
    bypass: bool,
}

#[derive(Clone, Copy, Default)]
struct FilterBank {
    coeffs: [BiquadCoeffs; EQ_BAND_COUNT],
    left_states: [BiquadState; EQ_BAND_COUNT],
    right_states: [BiquadState; EQ_BAND_COUNT],
    preamp_linear: f32,
}

impl FilterBank {
    fn process(&mut self, left: f32, right: f32) -> (f32, f32) {
        let mut l = left * self.preamp_linear;
        let mut r = right * self.preamp_linear;
        for i in 0..EQ_BAND_COUNT {
            l = self.left_states[i].process_sample(&self.coeffs[i], l);
            r = self.right_states[i].process_sample(&self.coeffs[i], r);
        }
        (l, r)
    }
}

impl TenBandEqProcessor {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate: sample_rate.max(8_000.0),
            current: FilterBank {
                preamp_linear: 1.0,
                ..Default::default()
            },
            previous: FilterBank::default(),
            fade_remaining: 0,
            applied_preamp_db: 0.0,
            clipping_protection: true,
            bypass: false,
        }
    }

    pub fn set_sample_rate(&mut self, sample_rate: f32) {
        self.sample_rate = sample_rate.max(8_000.0);
        self.reset_states();
    }

    pub fn reset_states(&mut self) {
        self.fade_remaining = 0;
        for s in &mut self.current.left_states {
            s.reset();
        }
        for s in &mut self.current.right_states {
            s.reset();
        }
    }

    /// Crossfade complete, stable cascades (including preamp) over 100 ms.
    pub fn transition_curve(&mut self, curve: &EqCurve) {
        let fade = !self.bypass && !curve.bypass;
        self.previous = self.current;
        self.update_curve(curve);
        if fade {
            self.fade_remaining = (self.sample_rate * 0.1) as usize;
        }
    }

    pub fn update_curve(&mut self, curve: &EqCurve) {
        self.fade_remaining = 0;
        self.bypass = curve.bypass;
        self.clipping_protection = curve.clipping_protection;
        let (gains, preamp_db) = gains_at_rate(curve, self.sample_rate);
        self.applied_preamp_db = preamp_db;
        self.current.preamp_linear = 10.0_f32.powf(preamp_db / 20.0);
        for (i, coeff) in self.current.coeffs.iter_mut().enumerate() {
            *coeff = BiquadCoeffs::peaking_eq(
                self.sample_rate,
                EQ_FREQUENCIES[i],
                DEFAULT_BAND_Q,
                gains[i],
            );
        }
    }

    /// Processes stereo interleaved samples in-place without any heap allocation.
    pub fn process_stereo_interleaved(&mut self, samples: &mut [f32]) -> DspMetrics {
        let mut in_sq_sum = 0.0_f64;
        let mut in_peak = 0.0_f32;
        let mut out_sq_sum = 0.0_f64;
        let mut out_peak = 0.0_f32;
        let mut clipped = 0usize;

        for frame in samples.as_chunks_mut::<2>().0 {
            let in_l = frame[0];
            let in_r = frame[1];
            in_sq_sum += (in_l as f64) * (in_l as f64) + (in_r as f64) * (in_r as f64);
            in_peak = in_peak.max(in_l.abs()).max(in_r.abs());

            let (mut out_l, mut out_r) = if self.bypass {
                (in_l, in_r)
            } else {
                let (mut l, mut r) = self.current.process(in_l, in_r);
                if self.fade_remaining > 0 {
                    let (old_l, old_r) = self.previous.process(in_l, in_r);
                    let t = self.fade_remaining as f32 / (self.sample_rate * 0.1);
                    l += (old_l - l) * t;
                    r += (old_r - r) * t;
                    self.fade_remaining -= 1;
                }
                (l, r)
            };

            if self.clipping_protection && !self.bypass {
                if out_l.abs() > 0.999 {
                    out_l = soft_limit(out_l);
                }
                if out_r.abs() > 0.999 {
                    out_r = soft_limit(out_r);
                }
            }

            if out_l.abs() > 1.0 || out_r.abs() > 1.0 {
                clipped += 1;
            }

            out_sq_sum += (out_l as f64) * (out_l as f64) + (out_r as f64) * (out_r as f64);
            out_peak = out_peak.max(out_l.abs()).max(out_r.abs());
            frame[0] = out_l;
            frame[1] = out_r;
        }

        let count = samples.len().max(1) as f64;
        DspMetrics {
            input_rms_dbfs: linear_to_dbfs((in_sq_sum / count).sqrt() as f32),
            input_peak_dbfs: linear_to_dbfs(in_peak),
            output_rms_dbfs: linear_to_dbfs((out_sq_sum / count).sqrt() as f32),
            output_peak_dbfs: linear_to_dbfs(out_peak),
            clipped_samples: clipped,
            applied_preamp_db: self.applied_preamp_db,
        }
    }
}

#[inline]
fn soft_limit(x: f32) -> f32 {
    // Smooth tanh soft-saturation knee starting above 0.98.
    let sign = x.signum();
    let abs = x.abs();
    if abs <= 0.98 {
        x
    } else {
        let excess = abs - 0.98;
        sign * (0.98 + 0.019 * (excess / 0.02).tanh())
    }
}

#[inline]
fn linear_to_dbfs(val: f32) -> f32 {
    20.0 * val.max(1e-7).log10()
}
