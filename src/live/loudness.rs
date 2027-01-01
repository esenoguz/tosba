//! Per-microphone animation metadata. Never modifies the encoder input.
const SOFT: u8 = 1;
const NORMAL: u8 = 2;
const LOUD: u8 = 3;
const WARMUP: u8 = 75;
const SUSTAIN: u8 = 8;

#[derive(Default)]
pub(super) struct Loudness {
    history: [f32; 2],
    count: u8,
    baseline: f32,
    learned: u8,
    level: u8,
    candidate: u8,
    streak: u8,
    gap: u8,
}

impl Loudness {
    // Keep the learned reference across pauses, but never combine evidence
    // on opposite sides of a pause to trigger a change.
    pub(super) fn pause(&mut self) {
        self.streak = 0;
        self.count = 0;
        self.level = NORMAL;
        self.gap = 0;
    }

    pub(super) fn observe(&mut self, rms: f32, voiced: bool) -> u8 {
        if !voiced || !rms.is_finite() || rms <= 0.0 {
            self.streak = 0;
            self.count = 0;
            self.gap = self.gap.saturating_add(1);
            if self.gap >= 5 {
                self.level = NORMAL;
            }
            return 0;
        }
        self.gap = 0;
        let db = 20.0 * rms.log10();
        let [a, b] = self.history;
        self.history = [b, db];
        if self.count < 2 {
            self.count += 1;
            return if self.level == 0 { NORMAL } else { self.level };
        }
        // Median of three 20 ms packets rejects isolated peaks and dips
        // before either the baseline or the animation can react.
        let median = db.clamp(a.min(b), a.max(b));
        if self.learned < WARMUP {
            self.learned += 1;
            self.baseline += (median - self.baseline) / f32::from(self.learned);
            self.level = NORMAL;
            return NORMAL;
        }
        let delta = median - self.baseline;
        // 600 voiced packets = roughly 12 seconds. Limit the influence of
        // unusually loud/quiet passages to 0.01 dB per voiced packet.
        self.baseline += delta.clamp(-6.0, 6.0) / 600.0;
        let target = if delta >= 6.0 || (self.level == LOUD && delta > 3.0) {
            LOUD
        } else if delta <= -6.0 || (self.level == SOFT && delta < -3.0) {
            SOFT
        } else {
            NORMAL
        };
        if target == self.level {
            self.streak = 0;
        } else {
            if self.candidate != target {
                self.candidate = target;
                self.streak = 0;
            }
            self.streak += 1;
            if self.streak == SUSTAIN {
                self.level = target;
                self.streak = 0;
            }
        }
        self.level
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trained(normal: f32) -> Loudness {
        let mut detector = Loudness::default();
        for _ in 0..(WARMUP + 2) {
            assert_eq!(detector.observe(normal, true), NORMAL);
        }
        detector
    }

    #[test]
    fn learns_the_individual_level_and_rejects_spikes() {
        for normal in [0.02, 0.12] {
            let mut d = trained(normal);
            let baseline = d.baseline;
            for rms in [1.0, normal, normal, 0.002, normal, normal] {
                assert_eq!(d.observe(rms, true), NORMAL);
            }
            assert_eq!(d.baseline, baseline);
            for _ in 0..SUSTAIN {
                assert_eq!(d.observe(normal * 3.0, true), NORMAL);
            }
            assert_eq!(d.observe(normal * 3.0, true), LOUD);
            for _ in 0..15 {
                assert_eq!(d.observe(normal * 1.7, true), LOUD);
            }
            for _ in 0..12 {
                d.observe(normal, true);
            }
            assert_eq!(d.level, NORMAL);
            for _ in 0..12 {
                d.observe(normal / 3.0, true);
            }
            assert_eq!(d.level, SOFT);
            for _ in 0..15 {
                assert_eq!(d.observe(normal / 1.7, true), SOFT);
            }
        }
    }

    #[test]
    fn silence_and_gate_release_do_not_train_or_extend_a_streak() {
        let mut d = trained(0.05);
        for _ in 0..7 {
            d.observe(0.4, true);
        }
        let baseline = d.baseline;
        for _ in 0..300 {
            assert_eq!(d.observe(0.01, false), 0);
            assert_eq!(d.observe(0.0, true), 0);
        }
        assert_eq!(d.baseline, baseline);
        for _ in 0..7 {
            assert_eq!(d.observe(0.4, true), NORMAL);
        }
        d.pause();
        for _ in 0..7 {
            assert_eq!(d.observe(0.4, true), NORMAL);
        }
        assert!(d.baseline > baseline && d.baseline - baseline < 0.11);
    }
}
