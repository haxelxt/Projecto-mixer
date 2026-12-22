use std::f32::consts::PI;

/// Normalized digital biquad filter coefficients (Direct Form I / Transposed II).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BiquadCoeffs {
    pub b0: f32,
    pub b1: f32,
    pub b2: f32,
    pub a1: f32,
    pub a2: f32,
}

impl Default for BiquadCoeffs {
    fn default() -> Self {
        Self::identity()
    }
}

impl BiquadCoeffs {
    pub const fn identity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
        }
    }

    /// Audio EQ Cookbook peaking EQ filter.
    pub fn peaking_eq(sample_rate: f32, freq_hz: f32, q: f32, gain_db: f32) -> Self {
        if gain_db.abs() < 1e-4 || sample_rate <= 0.0 || freq_hz <= 0.0 {
            return Self::identity();
        }
        // Clamp center frequency safely below Nyquist to preserve filter stability.
        let clamped_freq = freq_hz.min(sample_rate * 0.45);
        let a = 10.0_f32.powf(gain_db / 40.0);
        let omega = 2.0 * PI * clamped_freq / sample_rate;
        let sin_w = omega.sin();
        let cos_w = omega.cos();
        let alpha = sin_w / (2.0 * q.max(0.1));

        let b0 = 1.0 + alpha * a;
        let b1 = -2.0 * cos_w;
        let b2 = 1.0 - alpha * a;
        let a0 = 1.0 + alpha / a;
        let a1 = -2.0 * cos_w;
        let a2 = 1.0 - alpha / a;

        let inv_a0 = 1.0 / a0;
        Self {
            b0: b0 * inv_a0,
            b1: b1 * inv_a0,
            b2: b2 * inv_a0,
            a1: a1 * inv_a0,
            a2: a2 * inv_a0,
        }
    }

    /// Evaluates the linear magnitude `|H(e^{j*w})|` at `freq_hz`.
    pub fn magnitude_at(&self, sample_rate: f32, freq_hz: f32) -> f32 {
        let omega = (2.0 * PI * freq_hz / sample_rate) as f64;
        let cos_1 = omega.cos();
        let cos_2 = (2.0 * omega).cos();
        let sin_1 = omega.sin();
        let sin_2 = (2.0 * omega).sin();

        let num_re = self.b0 as f64 + self.b1 as f64 * cos_1 + self.b2 as f64 * cos_2;
        let num_im = -(self.b1 as f64 * sin_1 + self.b2 as f64 * sin_2);
        let den_re = 1.0 + self.a1 as f64 * cos_1 + self.a2 as f64 * cos_2;
        let den_im = -(self.a1 as f64 * sin_1 + self.a2 as f64 * sin_2);

        let num_mag_sq = num_re * num_re + num_im * num_im;
        let den_mag_sq = (den_re * den_re + den_im * den_im).max(1e-18);
        (num_mag_sq / den_mag_sq).sqrt() as f32
    }
}

/// Transposed Direct Form II state for low-noise 32-bit float audio processing.
#[derive(Debug, Clone, Copy, Default)]
pub struct BiquadState {
    z1: f32,
    z2: f32,
}

impl BiquadState {
    pub const fn new() -> Self {
        Self { z1: 0.0, z2: 0.0 }
    }

    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }

    #[inline]
    pub fn process_sample(&mut self, coeffs: &BiquadCoeffs, x: f32) -> f32 {
        let y = coeffs.b0 * x + self.z1;
        self.z1 = coeffs.b1 * x - coeffs.a1 * y + self.z2;
        self.z2 = coeffs.b2 * x - coeffs.a2 * y;
        y
    }
}
