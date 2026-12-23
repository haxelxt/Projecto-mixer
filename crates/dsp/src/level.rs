//! Stereo level matching for Adaptive playback. All timing is sample based,
//! independent of WASAPI packet sizes and the rate of curve updates.
use std::f32::consts::TAU;

#[derive(Default)]
struct Meter {
    bass: [f32; 2],
    body: [f32; 2],
    energy: f64,
}

impl Meter {
    // Approximate perceived level: roll off sub-bass, give upper frequencies
    // about 4 dB more weight. Only the meter is filtered, never the audio.
    fn observe(&mut self, frame: [f32; 2], bass_rate: f32, body_rate: f32) {
        for (i, sample) in frame.into_iter().enumerate() {
            self.bass[i] += bass_rate * (sample - self.bass[i]);
            let high_pass = sample - self.bass[i];
            self.body[i] += body_rate * (high_pass - self.body[i]);
            let weighted = high_pass + 0.6 * (high_pass - self.body[i]);
            self.energy += f64::from(weighted).powi(2);
        }
    }
}

pub(super) struct LevelMatch {
    dry: Meter,
    wet: Meter,
    bass_rate: f32,
    body_rate: f32,
    window: usize,
    frames: usize,
    peak: f32,
    dry_mean: f64,
    wet_mean: f64,
    target: f32,
    gain: f32,
    slew: f32,
}

impl LevelMatch {
    pub fn new(rate: f32) -> Self {
        Self {
            dry: Meter::default(),
            wet: Meter::default(),
            bass_rate: 1.0 - (-TAU * 60.0 / rate).exp(),
            body_rate: 1.0 - (-TAU * 1600.0 / rate).exp(),
            window: (rate * 0.01).round() as usize,
            frames: 0,
            peak: 0.0,
            dry_mean: 0.0,
            wet_mean: 0.0,
            target: 1.0,
            gain: 1.0,
            slew: 1.0 - (-1.0 / (0.080 * rate)).exp(),
        }
    }

    pub fn process(&mut self, dry: [f32; 2], wet: [f32; 2]) -> f32 {
        self.dry.observe(dry, self.bass_rate, self.body_rate);
        self.wet.observe(wet, self.bass_rate, self.body_rate);
        self.peak = self.peak.max(wet[0].abs()).max(wet[1].abs());
        self.frames += 1;
        if self.frames == self.window {
            // Compare pre-limiter energies over ~250 ms. Using the limited
            // output here would make the controller fight the limiter.
            let scale = 0.5 / self.window as f64;
            let dry = std::mem::take(&mut self.dry.energy) * scale;
            let wet = std::mem::take(&mut self.wet.energy) * scale;
            self.dry_mean += 0.04 * (dry - self.dry_mean);
            self.wet_mean += 0.04 * (wet - self.wet_mean);
            // Return to unity in quiet passages. Bound makeup to +4 dB.
            let matched = if dry > 1e-6 && self.wet_mean > 1e-10 {
                (self.dry_mean / self.wet_mean).sqrt().clamp(0.25, 1.585) as f32
            } else {
                1.0
            };
            self.target = matched.min(0.99 / self.peak.max(1e-6));
            self.frames = 0;
            self.peak = 0.0;
        }
        self.gain += self.slew * (self.target - self.gain);
        self.gain
    }
}

/// Linked sample-peak limiter. Immediate attack, 20 ms hold to span bass
/// half-cycles and a 100 ms release. No buffering or additional latency.
pub struct StereoLimiter {
    gain: f32,
    hold: usize,
    hold_frames: usize,
    release: f32,
}

impl StereoLimiter {
    pub fn new(rate: f32) -> Self {
        Self {
            gain: 1.0,
            hold: 0,
            hold_frames: (rate * 0.020) as usize,
            release: 1.0 - (-1.0 / (0.100 * rate)).exp(),
        }
    }

    pub fn process(&mut self, left: f32, right: f32) -> f32 {
        if self.hold > 0 {
            self.hold -= 1;
        } else {
            self.gain += self.release * (1.0 - self.gain);
        }
        let peak = left.abs().max(right.abs());
        if peak * self.gain > 0.99 {
            self.gain = 0.99 / peak;
            self.hold = self.hold_frames;
        }
        self.gain
    }
}
