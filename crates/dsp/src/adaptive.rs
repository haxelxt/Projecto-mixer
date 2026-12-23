use crate::features::Features;
use autoeq_core::{AdaptiveConfig, EqCurve, ResponseSpeed};

const WARMUP: usize = 12;
const SHORT: usize = 8;
const LONG: usize = 80;
pub const REGIONS: [usize; 10] = [0, 0, 0, 1, 1, 2, 2, 2, 3, 3];

/// All histories contain measurements of the unfiltered source, never output gains.
/// At four observations per second these means cover two and twenty seconds.
pub struct AdaptiveEngine {
    history: [[f32; 10]; LONG],
    count: usize,
    previous: [f32; 10],
    persistence: [i8; 10],
    target: [f32; 10],
    delta: [f32; 10],
    pub flux: f32,
}

impl Default for AdaptiveEngine {
    fn default() -> Self {
        Self {
            history: [[0.0; 10]; LONG],
            count: 0,
            previous: [0.0; 10],
            persistence: [0; 10],
            target: [0.0; 10],
            delta: [0.0; 10],
            flux: 0.0,
        }
    }
}

impl AdaptiveEngine {
    pub fn ready(&self) -> bool {
        self.count >= WARMUP
    }

    pub fn observe(&mut self, frame: Option<Features>, cfg: &AdaptiveConfig) {
        let Some(features) = frame else {
            // Keep the tonal reference during quiet passages and release the correction.
            self.persistence.fill(0);
            self.target.fill(0.0);
            self.smooth(cfg);
            return;
        };
        let levels = features.balance;
        self.flux = if self.count == 0 {
            0.0
        } else {
            levels
                .iter()
                .zip(self.previous)
                .map(|(&now, old)| {
                    (10.0_f32.powf(now / 20.0) - 10.0_f32.powf(old / 20.0))
                        .max(0.0)
                        .powi(2)
                })
                .sum::<f32>()
                .sqrt()
        };
        self.previous = levels;
        self.history[self.count % LONG] = levels;
        self.count += 1;
        if !self.ready() {
            return;
        }
        let length = self.count.min(LONG);
        for (i, &now) in levels.iter().enumerate() {
            let mean = |n: usize| {
                (1..=n)
                    .map(|j| self.history[(self.count - j) % LONG][i])
                    .sum::<f32>()
                    / n as f32
            };
            let reference = mean(length);
            let change = reference - mean(SHORT);
            // Do not chase isolated hits or amplify an absent instrument/noise floor.
            let reliable = now > -48.0
                && reference > -48.0
                && features.rms_dbfs + now > -85.0
                && features.crest_db < 24.0
                && self.flux < 0.85;
            let desired = if reliable { change * 0.65 } else { 0.0 };
            let sign = desired.signum() as i8;
            let sustained = &mut self.persistence[i];
            if desired.abs() < 0.15 || !reliable {
                *sustained = 0;
                self.target[i] = 0.0;
            } else if desired.abs() >= 0.25 && (reference - now) * desired > 0.0 {
                if sustained.signum() != sign {
                    *sustained = 0;
                }
                *sustained = (*sustained + sign).clamp(-3, 3);
                if sustained.abs() == 3 && self.count.is_multiple_of(2) {
                    self.target[i] = desired;
                }
            } else if (reference - now) * desired <= 0.0 {
                *sustained = 0;
                self.target[i] = 0.0;
            }
        }
        self.smooth(cfg);
    }

    fn smooth(&mut self, cfg: &AdaptiveConfig) {
        let (attack, release) = match cfg.speed {
            ResponseSpeed::Fast => (0.5, 1.5),
            ResponseSpeed::Balanced => (1.0, 3.0),
            ResponseSpeed::Slow => (2.0, 5.0),
        };
        for (i, delta) in self.delta.iter_mut().enumerate() {
            let cap = cfg.gain_limit_db();
            let target = (self.target[i] * weight(cfg, i)).clamp(-cap, cap);
            let increasing = target.abs() > delta.abs() && target * *delta >= 0.0;
            let seconds = if increasing { attack } else { release };
            // Reach 95% of a step in the selected time.
            *delta += (target - *delta) * (1.0 - (-0.75_f32 / seconds).exp());
            *delta = delta.clamp(-cap, cap);
            if (*delta - target).abs() < 0.01 {
                *delta = target;
            }
        }
    }

    pub fn compose(&self, base: &EqCurve, cfg: &AdaptiveConfig) -> EqCurve {
        let mut result = base.clone();
        if !base.bypass {
            let cap = cfg.gain_limit_db();
            for (i, gain) in result.bands_db.iter_mut().enumerate() {
                if weight(cfg, i) > 0.0 {
                    *gain += self.delta[i].clamp(-cap, cap);
                }
            }
        }
        result.clamped()
    }
}

fn weight(cfg: &AdaptiveConfig, i: usize) -> f32 {
    let v = cfg.strength.clamp(0.0, 1.0) * cfg.regions[REGIONS[i]].clamp(0.0, 1.0);
    if v.is_finite() { v } else { 0.0 }
}
