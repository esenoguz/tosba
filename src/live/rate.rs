//! Streaming mono sample-rate conversion. No allocations or trigonometry in callbacks.
use std::time::Duration;
const TAPS: usize = 64;
const PHASES: usize = 128;

pub(super) struct Rate {
    input: u32,
    output: u32,
    phase: u32,
    cursor: usize,
    history: [f32; TAPS * 2],
    filters: Vec<[f32; TAPS]>,
}
impl Rate {
    pub fn new(input: u32, output: u32) -> Self {
        let mut filters = Vec::new();
        if input != output {
            let cutoff = 0.91 * (output as f64 / input as f64).min(1.);
            for p in 0..PHASES {
                let mut row = std::array::from_fn(|k| {
                    let x = k as f64 - 31. - p as f64 / PHASES as f64;
                    let a = std::f64::consts::PI * x;
                    let window = 0.42 + 0.5 * (a / 32.).cos() + 0.08 * (a / 16.).cos();
                    (window
                        * if x == 0. {
                            cutoff
                        } else {
                            (a * cutoff).sin() / a
                        }) as f32
                });
                let sum = row.iter().sum::<f32>();
                for k in &mut row {
                    *k /= sum;
                }
                filters.push(row);
            }
        }
        Self {
            input,
            output,
            phase: output,
            cursor: 0,
            history: [0.; TAPS * 2],
            filters,
        }
    }
    pub fn delay(&self) -> Duration {
        if self.filters.is_empty() {
            Duration::ZERO
        } else {
            Duration::from_secs_f64(32. / self.input as f64)
        }
    }
    pub fn push(&mut self, x: f32) {
        self.history[self.cursor] = x;
        self.history[self.cursor + TAPS] = x;
        self.cursor = (self.cursor + 1) % TAPS;
        self.phase -= self.output;
    }
    pub fn pop(&mut self) -> Option<f32> {
        if self.phase >= self.output {
            return None;
        }
        let p = self.phase as usize * PHASES / self.output as usize;
        self.phase += self.input;
        if self.filters.is_empty() {
            return Some(self.history[self.cursor + TAPS - 1]);
        }
        let samples = &self.history[self.cursor..self.cursor + TAPS];
        Some(
            samples
                .iter()
                .zip(&self.filters[p])
                .map(|(a, b)| a * b)
                .sum::<f32>()
                .clamp(-1., 1.),
        )
    }
}

#[test]
fn steady_timing_and_gain() {
    for hz in [
        8000, 16000, 22050, 32000, 44100, 48000, 88200, 96000, 192000,
    ] {
        for (a, b) in [(hz, 48000), (48000, hz)] {
            let mut r = Rate::new(a, b);
            let mut count = 0;
            for i in 0..a {
                r.push(0.25);
                while let Some(y) = r.pop() {
                    if i > 64 || a == b {
                        assert!((y - 0.25).abs() < 0.0001)
                    }
                    count += 1;
                }
            }
            assert_eq!(count, b);
        }
    }
}
