//! The rings and splashes that a pawn leaves on the water around it.
//!
//! In the engine `APawn::UpdateWaterHitEffect` and `UpdateWaterHitEffectMovement` spawn them, with the classes that extend
//! `WaterHitEmitter`. `GetSpawnRate` of each class gives its rate from the velocity of the pawn. INFERRED: that the rate
//! counts spawns per second, that of the three pairs of classes the pawns use the one of the fishing float, and that
//! `_w` is for a pawn that waits and `_r` for one that moves (its mesh turns with the pawn, its rate grows with the speed).

use crate::characters::{CharacterCache, EffectModifiers, WorldSpawn};
use crate::walk_world::FootVolume;
use glam::Vec3;
use killer_world::World;
use std::collections::HashMap;

const WAITING_CLASS: &str = killer_assets::fishing_float::RING_CLASS;
const MOVING_CLASS: &str = "LineageEffect.e_u075_r";

/// The class for a pawn at this speed and the `GetSpawnRate` of the class.
fn ring_of(speed: f32) -> (&'static str, f32) {
    if speed > 0.0 { (MOVING_CLASS, (speed / 20.0 + 2.0).clamp(2.0, 12.0)) } else { (WAITING_CLASS, 2.0) }
}

/// The part of the time to its next ring that has passed, for every pawn in water.
#[derive(Default)]
pub struct WaterRings(HashMap<i32, f32>);

impl WaterRings {
    pub fn update(
        &mut self,
        cache: &mut CharacterCache,
        world: &World,
        feet: &HashMap<i32, FootVolume>,
        zone_of: impl Fn(Vec3) -> u8,
        dt: f32,
    ) {
        self.0.retain(|id, _| feet.get(id).is_some_and(|foot| foot.water));
        let seen = world.entities.values().filter(|entity| world.rendered.contains(&entity.object_id));
        for entity in world.me.iter().chain(seen) {
            let Some(surface) = feet.get(&entity.object_id).and_then(|foot| foot.water_surface) else { continue };
            let (class, rate) = ring_of(if entity.dest.is_some() { entity.speed() } else { 0.0 });
            let passed = self.0.entry(entity.object_id).or_default();
            *passed += rate * dt;
            if *passed < 1.0 {
                continue;
            }
            *passed = passed.fract();
            cache.push_world_spawn(WorldSpawn {
                class: class.to_owned(),
                location: surface,
                rotation: [0, entity.heading, 0],
                zone: zone_of(surface),
                modifiers: EffectModifiers::default(),
                owner: None,
                projectile: None,
                trailer_physics: None,
                cast: None,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 64.0;

    fn rings(host: &mut WaterRings, world: &World, feet: &HashMap<i32, FootVolume>, seconds: f32) -> Vec<WorldSpawn> {
        let mut cache = CharacterCache::default();
        for _ in 0..(seconds / DT) as usize {
            host.update(&mut cache, world, feet, |_| 3, DT);
        }
        cache.take_world_spawns()
    }

    fn world() -> World {
        let mut world = World::default();
        for id in [2, 3] {
            let kind = killer_world::EntityKind::Npc { npc_id: 1, rhand: 0, chest: 0, lhand: 0, attackable: true };
            world.entities.insert(id, crate::characters::demo_entity(id, kind, Vec3::ZERO, 16384, 23.0));
        }
        world.rendered.insert(2);
        world
    }

    fn wading(surface: Option<Vec3>) -> HashMap<i32, FootVolume> {
        [2, 3].map(|id| (id, FootVolume { water: true, water_surface: surface, ..Default::default() })).into()
    }

    #[test]
    fn a_waiting_pawn_makes_two_rings_a_second_where_the_water_ends() {
        let surface = Vec3::new(10.0, 20.0, -30.0);
        let spawned = rings(&mut WaterRings::default(), &world(), &wading(Some(surface)), 4.0);
        assert_eq!(spawned.len(), 8, "only the pawn that is drawn");
        for ring in spawned {
            assert_eq!((ring.class.as_str(), ring.location, ring.zone), (WAITING_CLASS, surface, 3));
            assert_eq!(ring.rotation, [0, 16384, 0]);
        }
    }

    #[test]
    fn a_moving_pawn_makes_more_splashes_the_faster_it_is() {
        assert_eq!(ring_of(0.0), (WAITING_CLASS, 2.0));
        assert_eq!(ring_of(80.0), (MOVING_CLASS, 6.0));
        assert_eq!(ring_of(400.0), (MOVING_CLASS, 12.0));
        let mut world = world();
        let pawn = world.entities.get_mut(&2).unwrap();
        (pawn.running, pawn.run_speed, pawn.dest) = (true, 120, Some(Vec3::X));
        assert_eq!(ring_of(world.entities[&2].speed()), (MOVING_CLASS, 8.0));
        let spawned = rings(&mut WaterRings::default(), &world, &wading(Some(Vec3::ZERO)), 1.0);
        assert_eq!(spawned.len(), 8);
        assert!(spawned.iter().all(|ring| ring.class == MOVING_CLASS));
    }

    #[test]
    fn a_pawn_under_water_makes_none_and_one_that_left_the_water_starts_again() {
        let (mut host, world) = (WaterRings::default(), world());
        assert!(rings(&mut host, &world, &wading(None), 2.0).is_empty());
        assert!(rings(&mut host, &world, &wading(Some(Vec3::ZERO)), 0.25).is_empty());
        assert!(rings(&mut host, &world, &wading(None), 2.0).is_empty());
        assert_eq!(rings(&mut host, &world, &wading(Some(Vec3::ZERO)), 0.25).len(), 1, "a dive keeps the time");
        assert!(rings(&mut host, &world, &wading(Some(Vec3::ZERO)), 0.25).is_empty());
        assert!(rings(&mut host, &world, &HashMap::new(), 1.0).is_empty());
        assert!(host.0.is_empty());
    }
}
