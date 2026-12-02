//! The abnormal visual effect `STEALTH` (0x00100000, set by the server on a GM that went invisible): the engine draws
//! such a character translucent.

use killer_world::World;

pub const STEALTH_MASK: i32 = 0x0010_0000;
/// The share of a stealthed character's pixels that are drawn.
pub const STEALTH_VISIBILITY: f32 = 0.5;

/// The share of its pixels a character with this abnormal effect mask draws.
pub fn visibility(abnormal_effect: i32) -> f32 {
    if abnormal_effect & STEALTH_MASK != 0 { STEALTH_VISIBILITY } else { 1.0 }
}

pub fn visibilities(world: &World) -> impl Iterator<Item = (i32, f32)> + '_ {
    world.entities.values().chain(world.me.iter()).map(|entity| (entity.object_id, visibility(entity.abnormal_effect))).filter(|(_, visibility)| *visibility < 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_character_with_the_stealth_bit_is_translucent() {
        assert_eq!(visibility(0), 1.0);
        assert_eq!(visibility(0x100), 1.0);
        assert_eq!(visibility(STEALTH_MASK | 0x100), STEALTH_VISIBILITY);
        assert_eq!(visibilities(&World::default()).count(), 0);
    }
}
