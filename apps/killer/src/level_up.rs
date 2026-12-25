//! The level-up of a character: the server broadcasts `SocialAction` 15 and the engine shows a particle class on it
//! (`e_u540_levelup` is a flame, the one of a cursed weapon) and plays `SkillSound.levelup`.

use crate::characters::{self, CharacterCache};
use crate::interlude_script::minimap_wnd::ZARICHE_ID;
use crate::world_sound::{SoundPlan, VOLUME_SCALE};
use killer_assets::client::Client;
use killer_world::world::{SOCIAL_CURSED_WEAPON, SOCIAL_HERO};
use killer_world::{EntityKind, World};

/// NOT PROVEN for the level-up of a character. The source of this class has the comment "level up";
/// `e_u544_levelup_ca` has none, and skill.usk uses it for a class transfer (`skill.deco.5103`).
pub const EFFECT_CLASS: &str = "LineageEffect.e_u004_a";
/// `SocialAction` 17, sent when a character takes up a cursed weapon. The `e_u540` family is the one of Akamanah:
/// `e_u540_aka_*` and `e_u540_manaf_*`, like the meshes `aka_m00_wp` and `manaf_m00_wp` of the sword in weapongrp.dat.
pub const AKAMANAH_CLASS: &str = "LineageEffect.e_u540_levelup";
/// The family of Zariche is `it_zariche_*` (INFERRED from the names).
pub const ZARICHE_CLASS: &str = "LineageEffect.it_zariche_levelup";
/// `SocialAction` 20016, sent when a character takes the hero status. The source of the class calls it "becoming a hero".
pub const HERO_CLASS: &str = "LineageEffect.e_u091_a";
pub const SOUND: &str = "SkillSound.levelup";
const SOUND_VOLUME: f32 = 250.0;
const SOUND_RADIUS: f32 = 40.0;

/// The effect class and the sound of a `SocialAction`.
fn effect_of(action: i32, kind: &EntityKind) -> (&'static str, Option<&'static str>) {
    match action {
        SOCIAL_CURSED_WEAPON => {
            let held = killer_world::anim::equipped(kind);
            let zariche = [held.rhand, held.lrhand].contains(&ZARICHE_ID);
            (if zariche { ZARICHE_CLASS } else { AKAMANAH_CLASS }, None)
        }
        SOCIAL_HERO => (HERO_CLASS, None),
        _ => (EFFECT_CLASS, Some(SOUND)),
    }
}

/// The height of the effect over the middle of the pawn, measured as in `skill_visual::place`: the offset (0, 0, -1) with
/// which `skill.item.2291` trails `e_u004_a`. INFERRED for the other classes.
fn feet(scaled_mesh_origin_z: Option<f32>, collision_height: f32) -> f32 {
    -scaled_mesh_origin_z.unwrap_or(collision_height)
}

/// The effects end by themselves (`AutoDestroy`), so nothing here takes them off.
pub fn sync(cache: &mut CharacterCache, world: &mut World, client: &mut Client) {
    for (id, action) in world.effects.take_social_effects() {
        let Some(entity) = world.me.as_ref().filter(|me| me.object_id == id).or_else(|| world.entities.get(&id)) else { continue };
        let (class, sound) = effect_of(action, &entity.kind);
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
        let origin = cache.mesh_origin_z(key).map(|z| z * cache.draw_scale_of(key).unwrap_or(1.0));
        let handle = cache.spawn_owner_effect(id, class);
        cache.set_transient_pre_pivot_z(handle, feet(origin, entity.collision_height));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interlude_script::minimap_wnd::AKAMANAH_ID;
    use killer_world::world::{SOCIAL_LEVEL_UP, WorldEvent};

    fn holding(rhand: i32) -> EntityKind {
        EntityKind::Npc { npc_id: 1, rhand, chest: 0, lhand: 0, attackable: false }
    }

    #[test]
    fn each_social_action_has_the_effect_of_its_own() {
        assert_eq!(effect_of(SOCIAL_CURSED_WEAPON, &holding(ZARICHE_ID)), (ZARICHE_CLASS, None));
        assert_eq!(effect_of(SOCIAL_CURSED_WEAPON, &holding(AKAMANAH_ID)), (AKAMANAH_CLASS, None));
        assert_eq!(effect_of(SOCIAL_LEVEL_UP, &holding(ZARICHE_ID)), (EFFECT_CLASS, Some(SOUND)));
        assert_eq!(effect_of(SOCIAL_HERO, &holding(0)), (HERO_CLASS, None));
    }

    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn the_level_up_stands_where_the_client_puts_it() {
        use killer_assets::skill_effects::Actor;
        use killer_assets::skill_visual::{Cast, place};
        let root = std::path::PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        let tables = client.tables().unwrap();
        let visual = tables.skill_visual.get("skill.item.2291").unwrap();
        let [action] = &visual.casting[..] else { panic!("one action") };
        assert_eq!(action.locate_effect.effect_class, EFFECT_CLASS);

        for mesh_origin_z in [None, Some(20.0)] {
            let host = Actor { height: 23.0, draw_scale: 1.5, mesh_origin_z, ..Actor::default() };
            let cast = Cast { ctx: host, aim: Some(host), self_aim: true, projectile: false };
            let placed = place(&action.locate_effect, &cast).unwrap();
            assert_eq!(feet(mesh_origin_z.map(|z| z * host.draw_scale), host.height), placed.location.z);
        }
    }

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
        for (action, sword, class) in [
            (SOCIAL_LEVEL_UP, 0, EFFECT_CLASS),
            (SOCIAL_CURSED_WEAPON, AKAMANAH_ID, AKAMANAH_CLASS),
            (SOCIAL_CURSED_WEAPON, ZARICHE_ID, ZARICHE_CLASS),
            (SOCIAL_HERO, 0, HERO_CLASS),
        ] {
            let mut gpu = killer_render::headless::Headless::new(16, 16).unwrap();
            let mut effects = crate::pawn_effects::Effects::default();
            let mut world = characters::demo_world(glam::Vec3::ZERO, 0, 0);
            let me = world.me.as_mut().unwrap();
            me.kind = holding(sword);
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
