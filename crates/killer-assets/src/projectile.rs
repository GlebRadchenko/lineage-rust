use crate::scene::transform::vector_rotation;
use glam::Vec3;

pub const PHYS_NONE: u8 = 0;
pub const PHYS_PROJECTILE: u8 = 17;
pub const HERMITE_MIN_DISTANCE: f32 = 550.0;
pub const HERMITE_DURATION: f32 = 0.4;
pub const QUARTER_PI: f32 = std::f32::consts::FRAC_PI_4;
const SAFE_NORMAL_LIMIT: f32 = 1e-8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hermite {
    pub initial_velocity: Vec3,
    pub final_velocity: Vec3,
    pub initial_location: Vec3,
    pub duration: f32,
    pub elapsed: f32,
    /// Distance to the target at the launch, which the two velocities belong to.
    pub displacement: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub normal: Vec3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Projectile {
    pub location: Vec3,
    pub rotation: [i32; 3],
    pub velocity: Vec3,
    pub acceleration: Vec3,
    pub speed: f32,
    pub acc_speed: f32,
    pub target: Vec3,
    pub last_target_rotation: [i32; 3],
    pub directional: bool,
    pub hermite: Option<Hermite>,
    pub physics: u8,
    /// `FlyingTime` of the `skill.usk` effect: straight to the target, lasting exactly that long.
    pub flying_time: Option<f32>,
}

pub fn safe_normal(v: Vec3) -> Vec3 {
    if v.length_squared() <= SAFE_NORMAL_LIMIT { Vec3::ZERO } else { v / v.length() }
}

pub fn hermite(p0: Vec3, p1: Vec3, v0: Vec3, v1: Vec3, t: f64) -> Vec3 {
    let (t2, t3) = (t * t, t * t * t);
    let weight = |a: f64, b: f64, c: f64, d: f64| (a * t3 + b * t2 + c * t + d) as f32;
    p0 * weight(2.0, -3.0, 0.0, 1.0) + v0 * weight(1.0, -2.0, 1.0, 0.0) + p1 * weight(-2.0, 3.0, 0.0, 0.0) + v1 * weight(1.0, -1.0, 0.0, 0.0)
}

impl Projectile {
    pub fn new(location: Vec3, rotation: [i32; 3], acc_speed: f32, directional: bool) -> Self {
        Self {
            location,
            rotation,
            velocity: Vec3::ZERO,
            acceleration: Vec3::ZERO,
            speed: 0.0,
            acc_speed,
            target: location,
            last_target_rotation: [0; 3],
            directional,
            hermite: None,
            physics: PHYS_NONE,
            flying_time: None,
        }
    }

    pub fn launch(&mut self, target: Vec3) {
        self.physics = PHYS_PROJECTILE;
        self.target = target;
        if self.directional && self.hermite.is_none() {
            let aim = vector_rotation(target - self.location);
            self.last_target_rotation = aim;
            self.rotation = aim;
        }
    }

    pub fn prepare_interpolation(&mut self, curvature: i32, delta: Vec3) -> f32 {
        let distance = delta.length();
        if distance <= HERMITE_MIN_DISTANCE {
            return 0.0;
        }
        let quarter = f64::from(QUARTER_PI);
        let count = f64::from(curvature);
        let x = (count * quarter) / ((f64::from(distance) - f64::from(HERMITE_MIN_DISTANCE)) * quarter + count);
        let theta = quarter - x;
        let magnitude = (f64::from(distance) * theta.tan()) as f32;
        self.hermite = Some(Hermite {
            initial_velocity: Vec3::new(delta.x, delta.y, delta.z + magnitude),
            final_velocity: Vec3::new(delta.x, delta.y, delta.z - magnitude),
            initial_location: self.location,
            duration: HERMITE_DURATION,
            elapsed: 0.0,
            displacement: distance,
        });
        theta as f32
    }

    pub fn tick(&mut self, dt: f32, target: Vec3) -> Option<Hit> {
        if self.physics != PHYS_PROJECTILE {
            return None;
        }
        self.target = target;
        if self.flying_time.is_some() && self.hermite.is_none() {
            return self.tick_timed(dt, target);
        }
        let direction = safe_normal(target - self.location);
        if self.hermite.is_none() {
            self.face(target);
        }
        self.speed = self.velocity.length();
        self.velocity = direction * self.speed;
        self.acceleration = direction * self.acc_speed;
        let old = self.location;
        self.velocity += self.acceleration * dt;
        if self.acceleration != Vec3::ZERO && self.velocity.length_squared() > self.acceleration.length_squared() {
            self.velocity = safe_normal(self.velocity) * self.acceleration.length();
        }
        let mut delta = self.velocity * dt;
        if let Some(curve) = self.hermite.as_mut().filter(|curve| curve.duration > 0.0) {
            curve.elapsed += dt;
            let length = (target - curve.initial_location).length();
            let scale = length / curve.displacement;
            let point = hermite(
                curve.initial_location,
                target,
                curve.initial_velocity * scale,
                curve.final_velocity * scale,
                f64::from(curve.elapsed / curve.duration),
            );
            delta = point - self.location;
            self.rotation = vector_rotation(delta);
        }
        self.location += delta;
        let travelled = (self.location - old).length();
        let remaining = (old - target).length();
        let mut hit = None;
        if remaining <= travelled {
            let normal = safe_normal(target - old);
            self.location = target;
            self.physics = PHYS_NONE;
            hit = Some(Hit { normal });
        }
        if dt > 0.0 {
            self.velocity = (self.location - old) / dt;
        }
        hit
    }

    fn face(&mut self, target: Vec3) {
        if self.directional {
            let aim = vector_rotation(safe_normal(target - self.location));
            for ((current, new), last) in self.rotation.iter_mut().zip(aim).zip(self.last_target_rotation) {
                *current = current.wrapping_add(new.wrapping_sub(last));
            }
            self.last_target_rotation = aim;
        } else {
            self.rotation = vector_rotation(target - self.location);
        }
    }

    fn tick_timed(&mut self, dt: f32, target: Vec3) -> Option<Hit> {
        let remaining = self.flying_time.unwrap_or(0.0);
        let last = self.location;
        if remaining <= 0.0 || dt >= remaining {
            let normal = -safe_normal(target - last);
            self.face(target);
            self.location = target;
            if dt > 0.0 {
                self.velocity = (target - last) / dt;
                self.speed = self.velocity.length();
            }
            self.physics = PHYS_NONE;
            self.flying_time = None;
            return Some(Hit { normal });
        }
        self.location += (target - self.location) * (dt / remaining);
        self.flying_time = Some(remaining - dt);
        self.face(target);
        if dt > 0.0 {
            self.velocity = (self.location - last) / dt;
            self.speed = self.velocity.length();
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;

    fn fly(projectile: &mut Projectile, target: Vec3, limit: usize) -> Option<(usize, Hit)> {
        (1..=limit).find_map(|frame| projectile.tick(FRAME, target).map(|hit| (frame, hit)))
    }

    #[test]
    fn a_projectile_does_nothing_until_it_is_launched() {
        let mut projectile = Projectile::new(Vec3::ZERO, [0; 3], 3000.0, false);
        assert_eq!(projectile.tick(FRAME, Vec3::new(100.0, 0.0, 0.0)), None);
        assert_eq!(projectile.location, Vec3::ZERO);
    }

    #[test]
    fn the_first_frame_starts_from_rest_and_only_the_acceleration_moves_it() {
        let mut projectile = Projectile::new(Vec3::ZERO, [0; 3], 3000.0, false);
        let target = Vec3::new(1000.0, 0.0, 0.0);
        projectile.launch(target);
        assert_eq!(projectile.tick(FRAME, target), None);
        assert_eq!(projectile.speed, 0.0);
        assert!((projectile.location.x - 3000.0 * FRAME * FRAME).abs() < 1e-3, "{}", projectile.location.x);
    }

    #[test]
    fn it_reaches_the_target_when_the_step_covers_the_remaining_distance() {
        let mut projectile = Projectile::new(Vec3::ZERO, [0; 3], 3000.0, false);
        let target = Vec3::new(1000.0, 0.0, 0.0);
        projectile.launch(target);
        let (frame, hit) = fly(&mut projectile, target, 600).expect("arrived");
        assert!((49..=52).contains(&frame), "{frame}");
        assert_eq!(projectile.location, target);
        assert_eq!(projectile.physics, PHYS_NONE);
        assert!((hit.normal - Vec3::new(1.0, 0.0, 0.0)).length() < 1e-4, "{:?}", hit.normal);
    }

    #[test]
    fn the_velocity_is_capped_at_the_acceleration_magnitude() {
        let mut projectile = Projectile::new(Vec3::ZERO, [0; 3], 10.0, false);
        let target = Vec3::new(1.0e6, 0.0, 0.0);
        projectile.launch(target);
        for _ in 0..50 {
            projectile.tick(1.0, target);
        }
        assert!(projectile.velocity.length() <= 10.0 + 1e-3, "{}", projectile.velocity.length());
    }

    #[test]
    fn the_flight_homes_on_a_target_that_moves() {
        let mut projectile = Projectile::new(Vec3::ZERO, [0; 3], 3000.0, false);
        let mut target = Vec3::new(1000.0, 0.0, 0.0);
        projectile.launch(target);
        for _ in 0..20 {
            projectile.tick(FRAME, target);
        }
        target = Vec3::new(500.0, 800.0, 0.0);
        projectile.tick(FRAME, target);
        let toward = safe_normal(target - projectile.location);
        assert!(projectile.velocity.normalize().dot(toward) > 0.999);
    }

    #[test]
    fn a_non_directional_projectile_always_faces_the_target() {
        let mut projectile = Projectile::new(Vec3::ZERO, [0; 3], 3000.0, false);
        let target = Vec3::new(0.0, 500.0, 0.0);
        projectile.launch(target);
        projectile.tick(FRAME, target);
        assert_eq!(projectile.rotation, vector_rotation(target - projectile.location));
    }

    #[test]
    fn a_directional_projectile_is_pre_aimed_and_adds_the_change_of_direction() {
        let mut projectile = Projectile::new(Vec3::ZERO, [7, 11, 13], 3000.0, true);
        let target = Vec3::new(0.0, 500.0, 0.0);
        projectile.launch(target);
        assert_eq!(projectile.rotation, vector_rotation(target));
        assert_eq!(projectile.last_target_rotation, vector_rotation(target));
        let before = projectile.rotation;
        let turned = Vec3::new(500.0, 0.0, 0.0);
        projectile.tick(FRAME, turned);
        let aim = vector_rotation(turned - Vec3::ZERO);
        assert_eq!(projectile.last_target_rotation, aim);
        for axis in 0..3 {
            assert_eq!(projectile.rotation[axis], before[axis] + aim[axis] - vector_rotation(target)[axis]);
        }
    }

    #[test]
    fn short_shots_are_not_interpolated_and_long_ones_follow_the_engine_formula() {
        let mut projectile = Projectile::new(Vec3::ZERO, [0; 3], 3000.0, false);
        assert_eq!(projectile.prepare_interpolation(1000, Vec3::new(550.0, 0.0, 0.0)), 0.0);
        assert!(projectile.hermite.is_none());
        let theta = projectile.prepare_interpolation(1000, Vec3::new(1000.0, 0.0, 0.0));
        let quarter = f64::from(QUARTER_PI);
        let x = (1000.0 * quarter) / (450.0 * quarter + 1000.0);
        assert!((f64::from(theta) - (quarter - x)).abs() < 1e-6);
        let curve = projectile.hermite.unwrap();
        let magnitude = (1000.0 * (quarter - x).tan()) as f32;
        assert_eq!(curve.initial_velocity, Vec3::new(1000.0, 0.0, magnitude));
        assert_eq!(curve.final_velocity, Vec3::new(1000.0, 0.0, -magnitude));
        assert_eq!((curve.duration, curve.displacement), (0.4, 1000.0));
    }

    #[test]
    fn the_hermite_curve_starts_and_ends_on_its_points() {
        let (p0, p1) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(40.0, -5.0, 9.0));
        let (v0, v1) = (Vec3::new(10.0, 0.0, 20.0), Vec3::new(10.0, 0.0, -20.0));
        assert!((hermite(p0, p1, v0, v1, 0.0) - p0).length() < 1e-5);
        assert!((hermite(p0, p1, v0, v1, 1.0) - p1).length() < 1e-5);
    }

    #[test]
    fn an_interpolated_arrow_arcs_above_the_straight_line_and_still_arrives() {
        let mut projectile = Projectile::new(Vec3::ZERO, [0; 3], 3000.0, true);
        let target = Vec3::new(1200.0, 0.0, 0.0);
        projectile.prepare_interpolation(1000, target);
        projectile.launch(target);
        let mut peak = 0.0f32;
        let mut arrived = false;
        for _ in 0..240 {
            let hit = projectile.tick(FRAME, target);
            peak = peak.max(projectile.location.z);
            if hit.is_some() {
                arrived = true;
                break;
            }
        }
        assert!(arrived);
        assert!(peak > 10.0, "{peak}");
        assert_eq!(projectile.location, target);
    }

    #[test]
    fn a_flight_with_a_flying_time_arrives_exactly_when_the_time_runs_out() {
        let mut projectile = Projectile::new(Vec3::ZERO, [0; 3], 3000.0, false);
        projectile.flying_time = Some(0.4);
        let target = Vec3::new(1000.0, 2000.0, 0.0);
        projectile.launch(target);
        for _ in 0..10 {
            assert_eq!(projectile.tick(FRAME, target), None);
        }
        assert!((projectile.location - target * (10.0 / 60.0 / 0.4)).length() < 1.0, "{}", projectile.location);
        let mut hit = None;
        for _ in 0..40 {
            if let Some(arrived) = projectile.tick(FRAME, target) {
                hit = Some(arrived);
                break;
            }
        }
        let hit = hit.expect("arrived");
        assert_eq!(projectile.location, target);
        assert_eq!(projectile.physics, PHYS_NONE);
        assert!(projectile.flying_time.is_none());
        assert!((hit.normal + safe_normal(target)).length() < 0.02, "{:?}", hit.normal);
        assert_eq!(projectile.tick(FRAME, target), None);
    }

    #[test]
    fn the_flying_time_flight_homes_on_a_moved_target_and_lands_at_the_end() {
        let mut projectile = Projectile::new(Vec3::ZERO, [0; 3], 3000.0, false);
        projectile.flying_time = Some(0.4);
        let mut target = Vec3::new(1000.0, 0.0, 0.0);
        projectile.launch(target);
        for _ in 0..10 {
            projectile.tick(FRAME, target);
        }
        target = Vec3::new(500.0, 800.0, 0.0);
        assert_eq!(projectile.tick(FRAME, target), None);
        let (before, hit) = {
            let mut hit = None;
            let mut before = Vec3::ZERO;
            for _ in 0..30 {
                before = projectile.location;
                if let Some(arrived) = projectile.tick(FRAME, target) {
                    hit = Some(arrived);
                    break;
                }
            }
            (before, hit.expect("arrived"))
        };
        assert_eq!(projectile.location, target);
        assert!(projectile.flying_time.is_none());
        assert_eq!(hit.normal, -safe_normal(target - before));
    }

    #[test]
    fn a_directional_flying_time_flight_adds_the_change_of_direction_on_each_step() {
        let mut projectile = Projectile::new(Vec3::ZERO, [7, 11, 13], 3000.0, true);
        projectile.flying_time = Some(0.4);
        let target = Vec3::new(0.0, 500.0, 0.0);
        projectile.launch(target);
        projectile.rotation = [7, 11, 13];
        let before = projectile.rotation;
        let turned = Vec3::new(500.0, 0.0, 0.0);
        assert_eq!(projectile.tick(FRAME, turned), None);
        let aim = vector_rotation(safe_normal(turned - projectile.location));
        assert_eq!(projectile.last_target_rotation, aim);
        for axis in 0..3 {
            assert_eq!(projectile.rotation[axis], before[axis] + aim[axis] - vector_rotation(target)[axis]);
        }
    }

    #[test]
    fn a_directional_flying_time_flight_turns_on_its_last_step_too() {
        let mut projectile = Projectile::new(Vec3::ZERO, [7, 11, 13], 3000.0, true);
        projectile.flying_time = Some(0.01);
        let target = Vec3::new(0.0, 500.0, 0.0);
        projectile.launch(target);
        projectile.rotation = [7, 11, 13];
        let before = projectile.rotation;
        let turned = Vec3::new(500.0, 0.0, 0.0);
        assert!(projectile.tick(FRAME, turned).is_some());
        let aim = vector_rotation(safe_normal(turned));
        for axis in 0..3 {
            assert_eq!(projectile.rotation[axis], before[axis] + aim[axis] - vector_rotation(target)[axis]);
        }
    }

    #[test]
    fn a_flight_that_ends_exactly_on_the_target_keeps_its_direction() {
        // The step of one second covers the distance exactly and leaves nothing between the projectile and the target.
        let target = Vec3::new(1000.0, 0.0, 0.0);
        let homing = Projectile::new(Vec3::ZERO, [0; 3], 1000.0, false);
        let mut interpolated = homing.clone();
        interpolated.prepare_interpolation(100, target);
        interpolated.hermite.as_mut().unwrap().duration = 1.0;
        for (kind, mut projectile) in [("homing", homing), ("interpolated", interpolated)] {
            projectile.launch(target);
            assert_eq!(projectile.tick(1.0, target), Some(Hit { normal: Vec3::X }), "{kind}");
        }
    }

    #[test]
    fn an_interpolated_flight_survives_a_target_on_its_launch_point() {
        let mut projectile = Projectile::new(Vec3::ZERO, [0; 3], 3000.0, true);
        let target = Vec3::new(1000.0, 0.0, 0.0);
        projectile.prepare_interpolation(100, target);
        projectile.launch(target);
        assert_eq!(projectile.tick(FRAME, target), None);
        let undisturbed = { let mut other = projectile.clone(); other.tick(2.0 * FRAME, target); other.location };
        projectile.tick(FRAME, Vec3::ZERO);
        projectile.physics = PHYS_PROJECTILE;
        projectile.tick(FRAME, target);
        assert!(projectile.location.abs_diff_eq(undisturbed, 0.01), "{} instead of {undisturbed}", projectile.location);
    }
}
