use crate::biquad::BiquadCoeffs;
use autoeq_core::{EQ_BAND_COUNT, EQ_FREQUENCIES, EqCurve, MAX_GAIN_DB, MIN_GAIN_DB};

/// Standard Q factor (`sqrt(2)`) for 1-octave spacing across 10 bands.
pub const DEFAULT_BAND_Q: f32 = std::f32::consts::SQRT_2;

/// Generates `count` logarithmically spaced frequencies between `min_hz` and `max_hz`.
pub fn log_spaced_frequencies(min_hz: f32, max_hz: f32, count: usize) -> Vec<f32> {
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![min_hz];
    }
    let log_min = min_hz.ln();
    let log_max = max_hz.ln();
    (0..count)
        .map(|i| {
            let t = i as f32 / (count - 1) as f32;
            (log_min + t * (log_max - log_min)).exp()
        })
        .collect()
}

/// Computes the effective per-band gains and safe preamp in dB.
///
/// When `auto_headroom` or `clipping_protection` is enabled, any positive cascade
/// peak above 0 dB is compensated in the preamp so overall peaks stay <= 0 dBFS.
pub fn effective_gains_and_preamp(curve: &EqCurve) -> ([f32; EQ_BAND_COUNT], f32) {
    gains_at_rate(curve, 48_000.0)
}

pub(crate) fn gains_at_rate(curve: &EqCurve, sample_rate: f32) -> ([f32; EQ_BAND_COUNT], f32) {
    if curve.bypass {
        return ([0.0; EQ_BAND_COUNT], 0.0);
    }

    let intensity = curve.intensity.clamp(0.0, 1.0);
    let mut scaled_gains = [0.0; EQ_BAND_COUNT];
    for (dst, src) in scaled_gains.iter_mut().zip(curve.bands_db.iter()) {
        *dst = (src * intensity).clamp(MIN_GAIN_DB, MAX_GAIN_DB);
    }

    let mut preamp = curve.preamp_db * intensity;
    if curve.auto_headroom || curve.clipping_protection {
        let peak_boost = compute_peak_gain_db(&scaled_gains, sample_rate);
        if peak_boost > 0.0 {
            let required_headroom = -peak_boost;
            preamp = preamp.min(required_headroom);
        }
        if curve.clipping_protection && preamp > 0.0 && peak_boost + preamp > 0.0 {
            preamp = -peak_boost.max(0.0);
        }
    }

    (scaled_gains, preamp.clamp(-24.0, 12.0))
}

/// Computes the maximum positive boost (in dB) of the 10-band cascade between 20 Hz and 20 kHz.
pub fn compute_peak_gain_db(bands_db: &[f32; EQ_BAND_COUNT], sample_rate: f32) -> f32 {
    let coeffs: [BiquadCoeffs; EQ_BAND_COUNT] = std::array::from_fn(|i| {
        BiquadCoeffs::peaking_eq(sample_rate, EQ_FREQUENCIES[i], DEFAULT_BAND_Q, bands_db[i])
    });

    let mut max_db = 0.0_f32;
    let steps = 96;
    let log_min = 20.0_f32.ln();
    let log_max = 20_000.0_f32.ln();
    for s in 0..=steps {
        let t = s as f32 / steps as f32;
        let freq = (log_min + t * (log_max - log_min)).exp();
        let mut mag = 1.0_f32;
        for c in &coeffs {
            mag *= c.magnitude_at(sample_rate, freq);
        }
        let db = 20.0 * mag.max(1e-6).log10();
        if db > max_db {
            max_db = db;
        }
    }
    max_db
}

/// Evaluates the full EQ magnitude response (in dB, including effective preamp if desired)
/// across arbitrary frequencies for accurate UI curve plotting.
pub fn compute_curve_response(
    curve: &EqCurve,
    sample_rate: f32,
    freqs_hz: &[f32],
    include_preamp: bool,
) -> Vec<f32> {
    let (gains, preamp) = gains_at_rate(curve, sample_rate);
    let coeffs: [BiquadCoeffs; EQ_BAND_COUNT] = std::array::from_fn(|i| {
        BiquadCoeffs::peaking_eq(sample_rate, EQ_FREQUENCIES[i], DEFAULT_BAND_Q, gains[i])
    });

    let preamp_offset = if include_preamp { preamp } else { 0.0 };

    freqs_hz
        .iter()
        .map(|&f| {
            let mut mag = 1.0_f32;
            for c in &coeffs {
                mag *= c.magnitude_at(sample_rate, f);
            }
            20.0 * mag.max(1e-6).log10() + preamp_offset
        })
        .collect()
}

/// Smoothly interpolates between two EQ curves (`t` in `0.0..=1.0`).
pub fn interpolate_curves(from: &EqCurve, to: &EqCurve, t: f32) -> EqCurve {
    let alpha = t.clamp(0.0, 1.0);
    let mut bands_db = [0.0; EQ_BAND_COUNT];
    for (i, band) in bands_db.iter_mut().enumerate() {
        *band = from.bands_db[i] + (to.bands_db[i] - from.bands_db[i]) * alpha;
    }
    EqCurve {
        bands_db,
        preamp_db: from.preamp_db + (to.preamp_db - from.preamp_db) * alpha,
        intensity: from.intensity + (to.intensity - from.intensity) * alpha,
        auto_headroom: to.auto_headroom,
        clipping_protection: to.clipping_protection,
        bypass: to.bypass,
    }
}
