use glam::Vec3;
use rustc_hash::FxHashMap;

/// Seconds a shaded pawn, and a sunlit one that stands still, keep their answer.
const KEEP: f32 = 0.35;

#[derive(Default)]
pub struct SunVisibility {
    entries: FxHashMap<i32, Entry>,
}

struct Entry {
    time: f32,
    position: Vec3,
    on: bool,
    previous: bool,
    seen: f32,
}

impl SunVisibility {
    pub fn update(&mut self, now: f32, viewer: Vec3, direction: Vec3, positions: impl IntoIterator<Item = (i32, Vec3)>, mut clear: impl FnMut(Vec3, Vec3) -> bool) {
        for (key, position) in positions {
            let unseen = Entry { time: -KEEP, position, on: false, previous: false, seen: now };
            let entry = self.entries.entry(key).or_insert(unseen);
            entry.seen = now;
            if now - entry.time >= KEEP || (entry.on && position != entry.position) {
                let far = position.truncate().distance(viewer.truncate()) > 512.0;
                entry.previous = entry.on;
                entry.on = far || clear(position, position - direction * 65536.0);
                entry.position = position;
                // A far pawn was not traced: it is as soon as the viewer comes near.
                entry.time = now - if far { KEEP } else { 0.0 };
            }
        }
        self.entries.retain(|_, entry| now - entry.seen <= KEEP);
    }

    pub fn visible(&self, actor_id: i32) -> bool {
        self.entries.get(&actor_id).is_none_or(|entry| entry.on || entry.previous)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fun_10648fe0_retains_previous_sun_for_035_seconds() {
        let mut state = SunVisibility::default();
        state.update(1.0, Vec3::ZERO, -Vec3::Z, [(1, Vec3::ZERO)], |a, b| { assert_eq!(b - a, Vec3::Z * 65536.0); true });
        assert!(state.visible(1));
        state.update(1.1, Vec3::ZERO, -Vec3::Z, [(1, Vec3::X)], |_, _| false);
        assert!(state.visible(1));
        state.update(1.46, Vec3::ZERO, -Vec3::Z, [(1, Vec3::X)], |_, _| false);
        assert!(!state.visible(1));
    }

    #[test]
    fn a_walking_pawn_is_traced_every_frame_until_it_is_in_the_shade() {
        for rate in [30.0, 60.0, 144.0] {
            let mut state = SunVisibility::default();
            let (mut entered, mut dark) = (None, None);
            for frame in 0..(2.0 * rate) as u32 {
                let now = 1.0 + frame as f32 / rate;
                let at = Vec3::X * (now - 1.0) * 120.0;
                if at.x >= 100.0 { entered.get_or_insert(now); }
                state.update(now, Vec3::ZERO, -Vec3::Z, [(1, at)], |from, _| from.x < 100.0);
                if !state.visible(1) { dark.get_or_insert(now); }
            }
            let kept = dark.unwrap() - entered.unwrap();
            assert!((KEEP - 1e-4..KEEP + 1.5 / rate).contains(&kept), "{rate}: {kept}");
        }
    }

    #[test]
    fn a_pawn_that_stands_in_the_sun_is_traced_every_035_seconds() {
        let mut state = SunVisibility::default();
        let mut traces = 0;
        for frame in 0..144 {
            let now = 1.0 + frame as f32 / 144.0;
            state.update(now, Vec3::ZERO, -Vec3::Z, [(1, Vec3::ZERO)], |_, _| { traces += 1; true });
            assert!(state.visible(1));
        }
        assert_eq!(traces, 3);
    }

    #[test]
    fn a_standing_pawn_is_traced_in_the_first_frame_near_the_viewer() {
        let mut state = SunVisibility::default();
        let mut traces = 0;
        for (frame, viewer) in [600.0, 520.0, 500.0].into_iter().enumerate() {
            let now = 1.0 + frame as f32 / 60.0;
            state.update(now, Vec3::X * viewer, -Vec3::Z, [(1, Vec3::ZERO)], |_, _| { traces += 1; false });
            assert_eq!(traces, usize::from(viewer < 512.0));
        }
    }
}
