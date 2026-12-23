//! Small, bounded stereo FIFO between independently clocked WASAPI endpoints.
//! Windows converts nominal format differences. Here we only correct slow drift.
use std::collections::VecDeque;

const TAPS: usize = 16;
const LEFT: usize = TAPS / 2 - 1;
const RIGHT: usize = TAPS / 2;
const PHASES: usize = 512;

pub(super) struct ClockBuffer {
    frames: VecDeque<[f32; 2]>,
    kernels: Vec<[f32; TAPS]>,
    target: usize,
    phase: f64,
    step: f64,
    running: bool,
}

impl ClockBuffer {
    pub fn new(rate: u32, packet_capacity: usize) -> Self {
        let target = rate as usize * 30 / 1000;
        let mut frames = VecDeque::with_capacity(target * 2 + packet_capacity + TAPS);
        frames.resize(LEFT, [0.; 2]);
        // Windowed sinc, normalized for unity DC gain, shared by both channels.
        let kernels = (0..=PHASES)
            .map(|p| {
                let mut kernel: [f32; TAPS] = std::array::from_fn(|i| {
                    let x =
                        (i as f64 - LEFT as f64 - p as f64 / PHASES as f64) * std::f64::consts::PI;
                    let sinc = if x == 0. { 1. } else { x.sin() / x };
                    (sinc * (0.5 + 0.5 * (x / RIGHT as f64).cos())) as f32
                });
                let sum = kernel.iter().sum::<f32>();
                for v in &mut kernel {
                    *v /= sum;
                }
                kernel
            })
            .collect();
        Self {
            frames,
            kernels,
            target,
            phase: 0.,
            step: 1.,
            running: false,
        }
    }

    pub fn room(&self) -> usize {
        self.frames.capacity() - self.frames.len()
    }

    pub fn push(&mut self, stereo: &[f32], padding: usize) {
        let input = stereo.as_chunks::<2>().0;
        debug_assert!(input.len() <= self.room());
        self.frames.extend(input.iter().copied());
        let depth = self.frames.len() - LEFT + padding;
        if !self.running {
            self.running = depth >= self.target;
            return;
        }
        // Low-pass packet jitter (~0.5 s). A full queue speeds up consumption.
        // Count frames already committed to the renderer as part of the queue.
        let error = (depth as f64 - self.target as f64) / self.target as f64;
        let goal = 1.0 + (error * 0.01).clamp(-0.0025, 0.0025);
        let alpha = (input.len() as f64 / self.target as f64 * 0.06).min(1.0);
        self.step += (goal - self.step) * alpha;
    }

    /// Keep the right half of the filter until another packet arrives. On idle,
    /// flush the tail with zero extension, including sounds shorter than prefill.
    pub fn render(&mut self, output: &mut [f32], idle: bool) -> usize {
        if !self.running && !idle {
            return 0;
        }
        let reserve = if idle { LEFT } else { LEFT + RIGHT };
        let mut count = 0;
        for out in output.as_chunks_mut::<2>().0 {
            if self.frames.len() <= reserve {
                break;
            }
            if self.phase == 0.0 {
                *out = self.frames[LEFT];
            } else {
                let kernel = &self.kernels[(self.phase * PHASES as f64).round() as usize];
                let mut pair = [0.; 2];
                for (frame, k) in self.frames.iter().zip(kernel) {
                    pair[0] += frame[0] * k;
                    pair[1] += frame[1] * k;
                }
                *out = pair;
            }
            self.phase += self.step;
            while self.phase >= 1.0 && self.frames.len() > LEFT {
                self.frames.pop_front();
                self.phase -= 1.;
            }
            count += 1;
        }
        if idle && self.frames.len() == LEFT && (count > 0 || self.running) {
            for frame in &mut self.frames {
                *frame = [0.; 2];
            }
            self.running = false;
            self.step = 1.;
            self.phase = 0.;
        }
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn backpressure_and_idle_preserve_a_short_stereo_packet() {
        let mut b = ClockBuffer::new(48000, 4096);
        let input: Vec<_> = (0..256).flat_map(|i| [i as f32, -(i as f32)]).collect();
        b.push(&input, 0);
        let mut out = vec![0.; input.len()];
        assert_eq!(b.render(&mut [], true), 0);
        assert_eq!(b.render(&mut out, false), 0);
        assert_eq!(b.render(&mut out[..100], true), 50);
        assert_eq!(b.render(&mut out[100..], true), 206);
        assert_eq!(input, out);
        assert_eq!(b.render(&mut out, true), 0);
    }

    #[test]
    fn compensates_both_directions_without_underrun_or_growth() {
        for drift in [-1, 1] {
            let mut b = ClockBuffer::new(32000, 320);
            let input = [0.35, -0.35].repeat(320);
            let mut out = [0.; 642];
            let mut padding = 0;
            let mut total = 0;
            let capacity = b.frames.capacity();
            for tick in 0..1800 {
                if tick >= 3 {
                    let consumed = (320 + if tick % 3 == 0 { drift } else { 0 }) as usize;
                    assert!(padding >= consumed, "underrun at {tick}");
                    padding -= consumed;
                }
                b.push(&input, padding);
                let mut room = 1600 - padding;
                while room > 0 {
                    let n = b.render(&mut out[..room.min(321) * 2], false);
                    if n == 0 {
                        break;
                    }
                    assert!(
                        out[..n * 2]
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .all(|s| (s[0] - 0.35).abs() < 0.0001 && s[0] == -s[1])
                    );
                    total += n;
                    room -= n;
                    padding += n;
                }
                assert_eq!(capacity, b.frames.capacity());
            }
            assert!(padding > 700 && padding < 1200);
            assert!((b.step - 1.0) * (drift as f64) < -0.0007);
            assert!(total > 570_000);
        }
    }
}
