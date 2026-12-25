//! The level-up of a character: the server broadcasts `SocialAction` 15 and the engine shows the particle class
//! `LineageEffect.e_u544_levelup_ca` on it (`e_u540_levelup` is a flame, the Zariche one) and plays `SkillSound.levelup`.

use crate::characters::{self, CharacterCache};
use crate::world_sound::{SoundPlan, VOLUME_SCALE};
use killer_assets::client::Client;
use killer_world::World;

pub const EFFECT_CLASS: &str = "LineageEffect.e_u544_levelup_ca";
/// `SocialAction` 17, sent when a character takes up a cursed weapon: the `e_u540` family (Akamanah, Zariche) is its.
pub const CURSED_WEAPON_CLASS: &str = "LineageEffect.e_u540_levelup";
pub const SOUND: &str = "SkillSound.levelup";
const SOUND_VOLUME: f32 = 250.0;
const SOUND_RADIUS: f32 = 40.0;

/// The effects end by themselves (`AutoDestroy`), so nothing here takes them off.
pub fn sync(cache: &mut CharacterCache, world: &mut World, client: &mut Client) {
    for (id, action) in world.effects.take_social_effects() {
        let (class, sound) = match action {
            killer_world::world::SOCIAL_CURSED_WEAPON => (CURSED_WEAPON_CLASS, None),
            _ => (EFFECT_CLASS, Some(SOUND)),
        };
        let Some(entity) = world.me.as_ref().filter(|me| me.object_id == id).or_else(|| world.entities.get(&id)) else { continue };
        if let Some(sound) = sound {
            cache.push_sound_plan(SoundPlan { actor: id, name: sound.to_owned(), position: entity.position, volume: SOUND_VOLUME * VOLUME_SCALE, radius: SOUND_RADIUS, skip_if_playing: false });
        }
        let Some(key) = characters::entity_key(entity) else { continue };
        if cache.get(key).is_none() {
            continue;
        }
        if client.emitter_class(class).is_none() {
            log::warn!("social action effect {class}: class missing in the client");
            continue;
        }
        cache.spawn_owner_effect(id, class);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use killer_world::world::{SOCIAL_CURSED_WEAPON, SOCIAL_LEVEL_UP, WorldEvent};

    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn the_effects_play_to_their_end() {
        let root = std::path::PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        let options = killer_assets::options::ClientOptions::load(&mut client).unwrap();
        let camera = killer_render::camera::Camera {
            eye: glam::Vec3::new(200.0, 0.0, 0.0),
            target: glam::Vec3::ZERO,
            fov_x_deg: 60.0,
            near: 1.0,
            far: 1000.0,
        };
        for (action, class) in [(SOCIAL_LEVEL_UP, EFFECT_CLASS), (SOCIAL_CURSED_WEAPON, CURSED_WEAPON_CLASS)] {
            let mut gpu = killer_render::headless::Headless::new(16, 16).unwrap();
            let mut effects = crate::pawn_effects::Effects::default();
            let mut world = characters::demo_world(glam::Vec3::ZERO, 0, 0);
            let me = world.me.as_ref().unwrap();
            let object_id = me.object_id;
            let mut cache = CharacterCache::default();
            cache.insert(characters::entity_key(me).unwrap(), characters::LoadedCharacter::new(Vec::new(), None, 1.0, 0).unwrap());
            world.apply_world(&WorldEvent::SocialAction(l2_net::game::SocialAction { object_id, action }));
            let emitter = client.emitter_class(class).unwrap();
            let end = |sprite: &ue2_level::SpriteEmitter| {
                let spawning = sprite.max_particles as f32 / sprite.initial_particles_per_second;
                sprite.initial_delay[1] + spawning + sprite.lifetime[1]
            };
            let length = emitter.sprites.iter().map(end).fold(0.0, f32::max);
            let mut alive_until = 0.0;
            gpu.renderer_mut().set_particle_delta(Some(0.1));
            for tick in 0..((length + 2.0) * 10.0) as usize {
                sync(&mut cache, &mut world, &mut client);
                effects.sync(gpu.renderer_mut(), &mut cache, &mut client, &world, &options);
                if gpu.renderer_mut().effect_count() > 0 {
                    alive_until = tick as f32 * 0.1;
                }
                gpu.render(&camera, &killer_render::environment::Environment::default()).unwrap();
            }
            assert!((alive_until - length).abs() < 0.5, "{class}: {alive_until} s of {length} s");
        }
    }
}
