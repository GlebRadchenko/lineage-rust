//! Size of the world picture that keeps a frame short enough, picked from the GPU time of the frames.

/// Frames that one decision about the resolution looks at.
const WINDOW: usize = 20;
/// A frame starts 1 to 4 ms behind DWM and has to end within the 16.7 ms of a 60 Hz screen.
const SLOW_MS: f32 = 12.0;
const FAST_MS: f32 = 9.5;
const STEPS: [f32; 6] = [1.0, 0.9, 0.8, 0.7, 0.6, 0.5];
/// Windows in a row that have to be fast before a larger size is tried, and after that size has failed.
const CALM: u32 = 4;
const CALM_AFTER_FAILURE: u32 = 45;

/// Picks the size of the world from the GPU time of the frames.
#[derive(Default)]
pub struct Resolution {
    step: usize,
    times: Vec<f32>,
    calm: u32,
    failed: Option<usize>,
}

impl Resolution {
    pub fn scale(&self) -> f32 { STEPS[self.step] }

    /// Takes the GPU time of a frame; true when the size has changed.
    pub fn measured(&mut self, ms: f32) -> bool {
        self.times.push(ms);
        if self.times.len() < WINDOW { return false; }
        self.times.sort_by(f32::total_cmp);
        let slowest = self.times[WINDOW * 9 / 10];
        self.times.clear();
        if slowest > SLOW_MS {
            self.calm = 0;
            if self.step + 1 == STEPS.len() { return false; }
            self.failed = Some(self.step);
            self.step += 1;
            return true;
        }
        if slowest > FAST_MS || self.step == 0 {
            self.calm = 0;
            return false;
        }
        self.calm += 1;
        let wait = if self.failed == Some(self.step - 1) { CALM_AFTER_FAILURE } else { CALM };
        if self.calm < wait { return false; }
        self.calm = 0;
        self.step -= 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(resolution: &mut Resolution, ms: f32) -> bool { (0..WINDOW).fold(false, |changed, _| resolution.measured(ms) | changed) }

    #[test]
    fn slow_frames_shrink_the_world_down_to_half() {
        let mut resolution = Resolution::default();
        assert!(window(&mut resolution, 15.0));
        assert_eq!(resolution.scale(), 0.9);
        for _ in 0..10 { window(&mut resolution, 15.0); }
        assert_eq!(resolution.scale(), 0.5);
        assert!(!window(&mut resolution, 15.0));
    }

    #[test]
    fn a_few_slow_frames_change_nothing() {
        let mut resolution = Resolution::default();
        for frame in 0..WINDOW * 5 { assert!(!resolution.measured(if frame % 20 == 0 { 30.0 } else { 8.0 })); }
        assert_eq!(resolution.scale(), 1.0);
    }

    #[test]
    fn a_size_that_was_too_slow_is_tried_again_only_after_a_minute() {
        let mut resolution = Resolution::default();
        window(&mut resolution, 13.0);
        for _ in 1..CALM_AFTER_FAILURE { assert!(!window(&mut resolution, 8.0)); }
        assert!(window(&mut resolution, 8.0));
        assert_eq!(resolution.scale(), 1.0);
    }

    #[test]
    fn a_frame_time_between_the_limits_keeps_the_size() {
        let mut resolution = Resolution::default();
        window(&mut resolution, 13.0);
        for _ in 0..200 { assert!(!window(&mut resolution, 11.0)); }
        assert_eq!(resolution.scale(), 0.9);
    }
}
