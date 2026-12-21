use killer_platform::time::{Duration, Instant};

/// A pause longer than this ends a gesture: a leftover fraction does not add a notch to the next one,
/// and a touchpad swipe stops being one.
const GESTURE_GAP: Duration = Duration::from_millis(250);

/// Pixels of right-button drag that one wheel line of a touchpad swipe stands for.
pub const SWIPE_PIXELS_PER_LINE: f32 = 80.0;

/// A pinch moves the wheel slowly, so its lines count double toward a zoom notch.
const PINCH_GAIN: f32 = 2.0;

/// Wheel input in lines: `x` > 0 moves the content right and `y` > 0 moves it down, as winit reports them.
/// A mouse wheel sends whole vertical notches. A touchpad sends fractions and sideways moves, so a two-finger
/// swipe turns the camera like a right-button drag, while a pinch (Ctrl+wheel) and the mouse wheel zoom.
#[derive(Default)]
pub struct Wheel {
    pending: f32,
    last: Option<Instant>,
    swipe_last: Option<Instant>,
}

#[derive(Debug, PartialEq)]
pub enum WheelInput {
    /// Whole mouse-wheel notches, for zoom or for scrolling the window under the cursor.
    Notches(f32),
    /// A two-finger swipe, in pixels of right-button drag.
    Swipe(f32, f32),
    None,
}

impl Wheel {
    pub fn input(&mut self, x: f32, y: f32, pinch: bool, now: Instant) -> WheelInput {
        if !pinch && self.swiping(x, y, now) {
            return WheelInput::Swipe(x * SWIPE_PIXELS_PER_LINE, y * SWIPE_PIXELS_PER_LINE);
        }
        match self.notches(if pinch { y * PINCH_GAIN } else { y }, now) {
            0.0 => WheelInput::None,
            notches => WheelInput::Notches(notches),
        }
    }

    /// A swipe over a window scrolls it, as the wheel would.
    pub fn scroll(&mut self, y: f32, now: Instant) -> f32 {
        self.notches(y, now)
    }

    /// Once a gesture looks like a touchpad it stays one until it pauses, because a touchpad can also send a whole line.
    fn swiping(&mut self, x: f32, y: f32, now: Instant) -> bool {
        let ongoing = self.swipe_last.is_some_and(|last| now.duration_since(last) <= GESTURE_GAP);
        let swiping = ongoing || x != 0.0 || y.fract() != 0.0;
        if swiping {
            self.swipe_last = Some(now);
        }
        swiping
    }

    /// Fractions add up until they make a whole notch: the UI scrolls one row per notch and the C4 lobby reads
    /// only the sign, so a fraction either did nothing or counted as a full notch.
    fn notches(&mut self, delta: f32, now: Instant) -> f32 {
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
    fn a_mouse_wheel_sends_whole_notches() {
        let mut wheel = Wheel::default();
        let now = Instant::now();
        assert_eq!(wheel.input(0.0, 1.0, false, now), WheelInput::Notches(1.0));
        assert_eq!(wheel.input(0.0, -2.0, false, now), WheelInput::Notches(-2.0));
    }

    #[test]
    fn a_touchpad_swipe_turns_the_camera_until_it_pauses() {
        let mut wheel = Wheel::default();
        let now = Instant::now();
        assert_eq!(wheel.input(0.0, 0.25, false, now), WheelInput::Swipe(0.0, 0.25 * SWIPE_PIXELS_PER_LINE));
        assert_eq!(wheel.input(0.5, 0.0, false, now), WheelInput::Swipe(0.5 * SWIPE_PIXELS_PER_LINE, 0.0));
        assert_eq!(wheel.input(0.0, 1.0, false, now), WheelInput::Swipe(0.0, SWIPE_PIXELS_PER_LINE));
        assert_eq!(wheel.input(0.0, 1.0, false, now + GESTURE_GAP * 2), WheelInput::Notches(1.0));
    }

    #[test]
    fn a_pinch_adds_up_to_zoom_notches() {
        let mut wheel = Wheel::default();
        let now = Instant::now();
        let sent: Vec<WheelInput> = (0..8).map(|_| wheel.input(0.0, 0.25 / PINCH_GAIN, true, now)).collect();
        assert_eq!(sent.iter().filter(|input| **input == WheelInput::Notches(1.0)).count(), 2);
        assert_eq!(sent.iter().filter(|input| **input == WheelInput::None).count(), 6);
    }

    #[test]
    fn reversing_or_pausing_drops_the_leftover() {
        let mut wheel = Wheel::default();
        let now = Instant::now();
        assert_eq!(wheel.scroll(0.75, now), 0.0);
        assert_eq!(wheel.scroll(-0.5, now), 0.0);
        assert_eq!(wheel.scroll(-0.5, now), -1.0);
        assert_eq!(wheel.scroll(0.75, now), 0.0);
        assert_eq!(wheel.scroll(0.5, now + GESTURE_GAP * 2), 0.0);
    }
}
