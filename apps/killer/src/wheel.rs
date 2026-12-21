use std::time::{Duration, Instant};

/// A pause longer than this starts a new gesture, so a leftover fraction does not add a notch to the next one.
const GESTURE_GAP: Duration = Duration::from_millis(250);

/// Turns a touchpad's stream of fractional scrolls into the whole notches a mouse wheel sends.
/// The UI scrolls one row per notch and the C4 lobby only reads the sign, so a fraction either did nothing
/// or counted as a full notch on every one of the dozens of events a swipe sends.
#[derive(Default)]
pub struct WheelNotches {
    pending: f32,
    last: Option<Instant>,
}

impl WheelNotches {
    pub fn notches(&mut self, delta: f32, now: Instant) -> f32 {
        let stale = self.last.is_none_or(|last| now.duration_since(last) > GESTURE_GAP);
        self.last = Some(now);
        if stale || delta * self.pending < 0.0 {
            self.pending = 0.0;
        }
        self.pending += delta;
        let whole = self.pending.trunc();
        self.pending -= whole;
        whole
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whole_notches_pass_through() {
        let mut wheel = WheelNotches::default();
        let now = Instant::now();
        assert_eq!(wheel.notches(1.0, now), 1.0);
        assert_eq!(wheel.notches(-2.0, now), -2.0);
    }

    #[test]
    fn fractions_add_up_to_one_notch() {
        let mut wheel = WheelNotches::default();
        let now = Instant::now();
        let sent: Vec<f32> = (0..10).map(|_| wheel.notches(0.25, now)).collect();
        assert_eq!(sent.iter().sum::<f32>(), 2.0);
        assert_eq!(sent.iter().filter(|notch| **notch != 0.0).count(), 2);
    }

    #[test]
    fn reversing_or_pausing_drops_the_leftover() {
        let mut wheel = WheelNotches::default();
        let now = Instant::now();
        assert_eq!(wheel.notches(0.75, now), 0.0);
        assert_eq!(wheel.notches(-0.5, now), 0.0);
        assert_eq!(wheel.notches(-0.5, now), -1.0);
        assert_eq!(wheel.notches(0.75, now), 0.0);
        assert_eq!(wheel.notches(0.5, now + GESTURE_GAP * 2), 0.0);
    }
}
