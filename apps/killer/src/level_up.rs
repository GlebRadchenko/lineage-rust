//! What a `SocialAction` shows on a character that is not an animation: a new level, the hero status, a cursed weapon.
//! `UGameEngine::OnSocialAction` (Interlude Engine.dll 0x10488e40) turns the actions 15, 16 and 17 into the effects 20002,
//! 20004 and 20005 of `APawn::SpawnNTransientEffect` (0x104efb30), which names the classes and their places.

use crate::characters::{self, CharacterCache, EffectModifiers};
use crate::interlude_script::minimap_wnd::{AKAMANAH_ID, ZARICHE_ID};
use crate::world_sound::{SoundPlan, VOLUME_SCALE};
use killer_assets::client::Client;
use killer_assets::pawn::{LEFT_HAND_BONE, RIGHT_HAND_BONE};
use killer_world::world::{SOCIAL_CURSED_WEAPON, SOCIAL_HERO, SOCIAL_HERO_L2J};
use killer_world::{EntityKind, World};

/// A new level (0x104f1a10).
pub const EFFECT_CLASS: &str = "LineageEffect.e_u004_a";
/// The hero status (0x104f192d).
pub const HERO_CLASS: &str = "LineageEffect.e_u091_a";
/// Akamanah in the hand (8689, 0x104f1b3b): one on each hand.
pub const AKAMANAH_CLASS: &str = "LineageEffect.e_u540_levelup";
/// Zariche in the hand (8190, 0x104f1b97): on the right hand.
pub const ZARICHE_CLASS: &str = "LineageEffect.it_zariche_levelup";
/// The sound of the effect 20002 in skillsoundgrp.dat; 20004 and 20005 have none.
pub const SOUND: &str = "SkillSound.levelup";
const SOUND_VOLUME: f32 = 250.0;
const SOUND_RADIUS: f32 = 40.0;

#[derive(Debug, PartialEq)]
enum Place {
    Feet,
    Bones(&'static [&'static str]),
}

/// The effect class of a `SocialAction` and its place. A cursed weapon shows nothing while the hand holds another item.
fn effect_of(action: i32, kind: &EntityKind) -> Option<(&'static str, Place)> {
    match action {
        SOCIAL_CURSED_WEAPON => {
            let held = killer_world::anim::equipped(kind);
            let holds = |id| [held.rhand, held.lrhand].contains(&id);
            if holds(ZARICHE_ID) {
                Some((ZARICHE_CLASS, Place::Bones(&[RIGHT_HAND_BONE])))
            } else {
                holds(AKAMANAH_ID).then_some((AKAMANAH_CLASS, Place::Bones(&[RIGHT_HAND_BONE, LEFT_HAND_BONE])))
            }
        }
        SOCIAL_HERO | SOCIAL_HERO_L2J => Some((HERO_CLASS, Place::Feet)),
        _ => Some((EFFECT_CLASS, Place::Feet)),
    }
}

/// The winner of a monster race (`FNMonsterRaceMgr::PlayFinished`, 0x104bd6a0), over its head.
pub const RACE_CLASS: &str = "LineageEffect.s_u007_b";
pub const RACE_SOUND: &str = "ItemSound2.race_end";
const RACE_SOUND_RADIUS: f32 = 300.0;

fn race_winners(cache: &mut CharacterCache, world: &mut World, client: &mut Client) {
    for id in world.effects.take_race_winners() {
        let Some(entity) = world.entities.get(&id) else { continue };
        cache.push_sound_plan(SoundPlan { actor: id, name: RACE_SOUND.to_owned(), position: entity.position, volume: 1.0, radius: RACE_SOUND_RADIUS, skip_if_playing: false });
        let Some(origin) = characters::entity_key(entity).and_then(|key| cache.mesh_origin_z(key)) else { continue };
        if client.emitter_class(RACE_CLASS).is_none() {
            log::warn!("monster race effect {RACE_CLASS}: class missing in the client");
            continue;
        }
        let handle = cache.spawn_owner_effect(id, RACE_CLASS);
        cache.set_transient_pre_pivot_z(handle, origin);
    }
}

/// The effects end by themselves (`AutoDestroy`), so nothing here takes them off.
pub fn sync(cache: &mut CharacterCache, world: &mut World, client: &mut Client) {
    race_winners(cache, world, client);
    for (id, action) in world.effects.take_social_effects() {
        let Some(entity) = world.me.as_ref().filter(|me| me.object_id == id).or_else(|| world.entities.get(&id)) else { continue };
        let Some((class, place)) = effect_of(action, &entity.kind) else { continue };
        if class == EFFECT_CLASS {
            cache.push_sound_plan(SoundPlan { actor: id, name: SOUND.to_owned(), position: entity.position, volume: SOUND_VOLUME * VOLUME_SCALE, radius: SOUND_RADIUS, skip_if_playing: false });
        }
        let Some(key) = characters::entity_key(entity) else { continue };
        if cache.get(key).is_none() {
            continue;
        }
        if client.emitter_class(class).is_none() {
            log::warn!("social action effect {class}: class missing in the client");
            continue;
        }
        match place {
            Place::Feet => {
                let handle = cache.spawn_owner_effect(id, class);
                // `TrailerPrePivot.Z` is the origin of the mesh without the scale of the pawn (0x104f126a).
                if let Some(origin) = cache.mesh_origin_z(key) {
                    cache.set_transient_pre_pivot_z(handle, -origin);
                }
            }
            Place::Bones(bones) => {
                for bone in bones {
                    cache.spawn_attached_effect(id, key, class, bone, glam::Vec3::ZERO, EffectModifiers::default());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use killer_world::world::{SOCIAL_LEVEL_UP, WorldEvent};

    fn holding(rhand: i32) -> EntityKind {
        EntityKind::Npc { npc_id: 1, rhand, chest: 0, lhand: 0, attackable: false }
    }

    #[test]
    fn each_social_action_has_the_effect_of_the_engine() {
        let hands: &[&str] = &[RIGHT_HAND_BONE, LEFT_HAND_BONE];
        assert_eq!(effect_of(SOCIAL_CURSED_WEAPON, &holding(ZARICHE_ID)), Some((ZARICHE_CLASS, Place::Bones(&hands[..1]))));
        assert_eq!(effect_of(SOCIAL_CURSED_WEAPON, &holding(AKAMANAH_ID)), Some((AKAMANAH_CLASS, Place::Bones(hands))));
        assert_eq!(effect_of(SOCIAL_CURSED_WEAPON, &holding(0)), None);
        assert_eq!(effect_of(SOCIAL_LEVEL_UP, &holding(ZARICHE_ID)), Some((EFFECT_CLASS, Place::Feet)));
        for hero in [SOCIAL_HERO, SOCIAL_HERO_L2J] {
            assert_eq!(effect_of(hero, &holding(0)), Some((HERO_CLASS, Place::Feet)));
        }
    }

    /// A body whose mesh stands 20 units over its feet, with the two bones that hold a weapon.
    fn body() -> characters::LoadedCharacter {
        let bone = |name: &str| ue2_assets::Bone {
            name: name.into(),
            parent: 0,
            rotation: [0.0, 0.0, 0.0, 1.0],
            position: [0.0; 3],
        };
        let mut master = killer_assets::characters::CharacterMesh::empty();
        master.placement = killer_assets::pawn::Placement::Master;
        master.origin = glam::Vec3::new(0.0, 0.0, 20.0);
        master.bones = vec![bone("Bip01"), bone(RIGHT_HAND_BONE), bone(LEFT_HAND_BONE)];
        let parts = vec![(killer_render::skinned::CharacterId(0), std::sync::Arc::new(master))];
        characters::LoadedCharacter::new(parts, None, 1.5, 0).unwrap()
    }

    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn the_winner_of_a_race_has_its_effect_and_its_sound() {
        let root = std::path::PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        assert!(client.sound(RACE_SOUND).is_some());
        // the classes whose `TrailerPrePivot` the engine writes, so a place beside their owner counts
        for class in ["m_u003_c", "m_u037_a", "m_u038_a", "m_u039_a", "s_u007_b"] {
            let trailer = client.trailer_class(&format!("LineageEffect.{class}")).unwrap();
            assert!(trailer.physics == killer_assets::client::PHYS_TRAILER && trailer.pre_pivot, "{class}: {trailer:?}");
        }
        let options = killer_assets::options::ClientOptions::load(&mut client).unwrap();
        let mut gpu = killer_render::headless::Headless::new(16, 16).unwrap();
        let mut effects = crate::pawn_effects::Effects::default();
        let mut world = characters::demo_world(glam::Vec3::ZERO, 0, 0);
        let mut runner = world.me.clone().unwrap();
        (runner.object_id, runner.kind) = (900, holding(0));
        let mut cache = CharacterCache::default();
        cache.insert(characters::entity_key(&runner).unwrap(), body());
        world.entities.insert(900, runner);
        world.effects.race_winners.push_back(900);
        sync(&mut cache, &mut world, &mut client);
        effects.sync(gpu.renderer_mut(), &mut cache, &mut client, &world, &options);
        assert_eq!(gpu.renderer_mut().effect_count(), 1);
        sync(&mut cache, &mut world, &mut client);
        effects.sync(gpu.renderer_mut(), &mut cache, &mut client, &world, &options);
        assert_eq!(gpu.renderer_mut().effect_count(), 1, "only once");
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
        for (action, sword, class, count) in [
            (SOCIAL_LEVEL_UP, 0, EFFECT_CLASS, 1),
            (SOCIAL_CURSED_WEAPON, AKAMANAH_ID, AKAMANAH_CLASS, 2),
            (SOCIAL_CURSED_WEAPON, ZARICHE_ID, ZARICHE_CLASS, 1),
            (SOCIAL_HERO, 0, HERO_CLASS, 1),
        ] {
            let mut gpu = killer_render::headless::Headless::new(16, 16).unwrap();
            let mut effects = crate::pawn_effects::Effects::default();
            let mut world = characters::demo_world(glam::Vec3::ZERO, 0, 0);
            let me = world.me.as_mut().unwrap();
            me.kind = holding(sword);
            let object_id = me.object_id;
            let mut cache = CharacterCache::default();
            cache.insert(characters::entity_key(me).unwrap(), body());
            world.apply_world(&WorldEvent::SocialAction(l2_net::game::SocialAction { object_id, action }));
            let emitter = client.emitter_class(class).unwrap();
            let end = |sprite: &ue2_level::SpriteEmitter| {
                let spawning = sprite.max_particles as f32 / sprite.initial_particles_per_second;
                sprite.initial_delay[1] + spawning + sprite.lifetime[1]
            };
            let length = emitter.sprites.iter().map(end).fold(0.0, f32::max);
            let (mut alive_until, mut most) = (0.0, 0);
            gpu.renderer_mut().set_particle_delta(Some(0.1));
            for tick in 0..((length + 2.0) * 10.0) as usize {
                sync(&mut cache, &mut world, &mut client);
                effects.sync(gpu.renderer_mut(), &mut cache, &mut client, &world, &options);
                most = most.max(gpu.renderer_mut().effect_count());
                if gpu.renderer_mut().effect_count() > 0 {
                    alive_until = tick as f32 * 0.1;
                }
                gpu.render(&camera, &killer_render::environment::Environment::default()).unwrap();
            }
            assert_eq!(most, count, "{class}");
            assert!((alive_until - length).abs() < 0.5, "{class}: {alive_until} s of {length} s");
        }
    }
}
