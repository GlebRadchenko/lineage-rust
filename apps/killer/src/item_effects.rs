//! The effects of items that have no `skill.usk` record: potions, antidotes, food, music crystals, fireworks.
//! `APawn::SpawnNTransientEffect` (Interlude Engine.dll 0x104efb30) names their classes and places. The shots are in
//! `killer_assets::shots`, the cubics in `pawn_effects`.

use crate::characters::{self, CharacterCache, EffectModifiers, OwnerFollow, WorldSpawn};
use crate::pawn_effects::Show;
use crate::world_sound::wav_seconds;
use glam::Vec3;
use killer_assets::client::{Client, DatTables};
use killer_assets::pawn::LEFT_ARM_BONE;
use killer_world::{Entity, EntityKind, World};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemEffect {
    pub owner: i32,
    pub skill_id: i32,
    pub target: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Effect {
    /// On the middle of the pawn: these classes trail it and have no `TrailerPrePivot` of their own.
    Middle(&'static str),
    /// `TrailerPrePivot.Z` is the origin of the mesh times this.
    Origin(&'static str, f32),
    /// Notes ahead of the pawn for as long as the tune plays.
    Notes,
    BaiumHeal,
    /// On the left arm of the target.
    BlessShield {
        players_only: bool,
    },
    Firework(Show),
    LargeFirework,
}

/// The case of the switch at 0x104efba1, 0x104f0ca0 or 0x104f10d0.
fn effect_of(skill_id: i32) -> Option<Effect> {
    Some(match skill_id {
        2031 | 2136 => Effect::Middle("LineageEffect.e_u001_a"),
        2032 | 2037 | 2038 | 2048 | 2060 | 2063 | 2101 | 2102 => Effect::Middle("LineageEffect.e_u002_a"),
        2011 | 2012 | 2033..=2035 | 2103 => Effect::Middle("LineageEffect.e_u003_a"),
        // The antidotes are the ones without the change of sign (0x104f0c4f): over the head.
        2042..=2045 => Effect::Origin("LineageEffect.e_u032_a", 1.0),
        4143 => Effect::Origin("LineageEffect.m_u006_e", -1.0),
        2122..=2135 => Effect::Origin(crate::level_up::EFFECT_CLASS, -1.0),
        2066..=2073 | 2140..=2149 | 2187 | 2230 | 2272 | 3206 => Effect::Notes,
        4135 => Effect::BaiumHeal,
        4353 => Effect::BlessShield { players_only: false },
        4398 => Effect::BlessShield { players_only: true },
        2023 => Effect::Firework(Show::One),
        2024 | 3156 => Effect::Firework(Show::Two),
        2025 | 3157 | 3266 | 5039 => Effect::LargeFirework,
        _ => return None,
    })
}

pub fn shows(skill_id: i32) -> bool {
    effect_of(skill_id).is_some()
}

const NOTES_CLASS: &str = "LineageEffect.e_u059_a";
/// `RelativeTrailOffset` of the notes (0x104f0b59): in collision radii ahead and in collision heights up.
const NOTES_OFFSET: (f32, f32) = (2.0, 0.5);
/// `AdjustparticleLife` of the first crystals (0x104f0b74), before the length of the tune.
const NOTES_LIFE: f32 = 10.0;
const HEAL_CLASS: &str = "LineageEffect.m_u001_a";
const HEAL_LIGHT_CLASS: &str = "LineageEffect.m_u001_b";
/// The collision radius at which Baium Heal has its own size (0x104f0fe0).
const HEAL_RADIUS: f32 = 9.0;
/// `SetDelayed` of the light (0x104f10bb).
const HEAL_LIGHT_DELAY: f32 = 2.0;
const SHIELD_CLASS: &str = "LineageEffect.m_u044_b";
/// `RelativeRotation` and `RelativeLocation` of the shield (0x104f1676 to 0x104f16dd).
const SHIELD_TURN: [i32; 3] = [0, 0x4000, 0];
const SHIELD_OFFSET: Vec3 = Vec3::new(0.0, -7.0, 0.0);
const LARGE_FIREWORK_CLASS: &str = "LineageEffect.m_u015_b";
const LARGE_FIREWORK_SIZE: f32 = 0.6;
const LARGE_FIREWORK_LIFE: f32 = 8.0;

/// The rotation of these effects stays that of the spawn: no class has `bTrailerSameRotation`.
fn follow(pre_pivot: Vec3, turned: bool) -> OwnerFollow {
    OwnerFollow { pre_pivot: Some(pre_pivot), rotation: Some([0; 3]), radii_ahead: 0.0, turned }
}

/// `sound` gives the bytes of a sound, or `None` while it is on its way; the effect then waits for it.
pub fn sync(
    cache: &mut CharacterCache,
    world: &World,
    client: &mut Client,
    tables: &DatTables,
    mut sound: impl FnMut(&mut Client, &str) -> Option<Option<Arc<[u8]>>>,
) {
    let find = |id: i32| world.me.as_ref().filter(|me| me.object_id == id).or_else(|| world.entities.get(&id));
    for item in cache.take_item_effects() {
        let Some(owner) = find(item.owner) else { continue };
        let Some(effect) = effect_of(item.skill_id) else { continue };
        match effect {
            Effect::Middle(class) => {
                cache.spawn_following_effect(item.owner, class, follow(Vec3::ZERO, false), EffectModifiers::default());
            }
            Effect::Origin(class, sign) => {
                let origin = characters::entity_key(owner).and_then(|key| cache.mesh_origin_z(key)).unwrap_or(0.0);
                cache.spawn_following_effect(
                    item.owner,
                    class,
                    follow(Vec3::Z * origin * sign, false),
                    EffectModifiers::default(),
                );
            }
            Effect::Notes => match tune_seconds(tables, item.skill_id, |name| sound(client, name)) {
                Some(life) => spawn_notes(cache, owner, life),
                None => cache.push_item_effect(item),
            },
            Effect::BaiumHeal => {
                let place = follow(Vec3::Z * -owner.collision_height, false);
                let size = EffectModifiers {
                    size_scale: Some(owner.collision_radius / HEAL_RADIUS),
                    ..EffectModifiers::default()
                };
                cache.spawn_following_effect(item.owner, HEAL_CLASS, place, size.clone());
                let delay = Some((HEAL_LIGHT_DELAY, true, 0));
                cache.spawn_following_effect(item.owner, HEAL_LIGHT_CLASS, place, EffectModifiers { delay, ..size });
            }
            Effect::BlessShield { players_only } => {
                let target = find(item.target)
                    .filter(|target| !players_only || matches!(target.kind, EntityKind::Player { .. }));
                if let Some((target, key)) = target.and_then(|target| Some((target, characters::entity_key(target)?))) {
                    cache.spawn_turned_effect(
                        target.object_id,
                        key,
                        SHIELD_CLASS,
                        LEFT_ARM_BONE,
                        SHIELD_OFFSET,
                        SHIELD_TURN,
                    );
                }
            }
            Effect::Firework(show) => cache.push_firework(item.owner, show),
            Effect::LargeFirework => {
                cache.push_firework(item.owner, Show::Eight);
                // The only one without an owner: it stays where it was lit.
                cache.push_world_spawn(WorldSpawn {
                    class: LARGE_FIREWORK_CLASS.to_owned(),
                    location: owner.position - Vec3::Z * owner.collision_height,
                    rotation: [0; 3],
                    zone: 0,
                    modifiers: EffectModifiers {
                        size_scale: Some(LARGE_FIREWORK_SIZE),
                        life: Some(LARGE_FIREWORK_LIFE),
                        ..EffectModifiers::default()
                    },
                    owner: None,
                    projectile: None,
                    trailer_physics: None,
                    cast: None,
                });
            }
        }
    }
}

fn spawn_notes(cache: &mut CharacterCache, owner: &Entity, life: f32) {
    let offset = Vec3::new(owner.collision_radius * NOTES_OFFSET.0, 0.0, owner.collision_height * NOTES_OFFSET.1);
    cache.spawn_following_effect(
        owner.object_id,
        NOTES_CLASS,
        follow(offset, true),
        EffectModifiers { life: Some(life), ..EffectModifiers::default() },
    );
}

/// `AdjustparticleLife` with the length of every sound the skill plays (0x104efda7): the last one counts. `None` while
/// a sound is on its way.
fn tune_seconds(
    tables: &DatTables,
    skill_id: i32,
    mut sound: impl FnMut(&str) -> Option<Option<Arc<[u8]>>>,
) -> Option<f32> {
    let Some(record) = l2_dat::skillsoundgrp::find(&tables.skillsound, skill_id, 1) else { return Some(NOTES_LIFE) };
    let mut life = NOTES_LIFE;
    for slot in record.slots.iter().filter(|slot| !slot.spell.name.is_empty()) {
        if let Some(seconds) = sound(&slot.spell.name)?.as_deref().and_then(wav_seconds) {
            life = seconds;
        }
    }
    Some(life)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_skill_has_the_effect_of_its_case_in_the_engine() {
        assert_eq!(effect_of(2031), Some(Effect::Middle("LineageEffect.e_u001_a")));
        assert_eq!(effect_of(2037), Some(Effect::Middle("LineageEffect.e_u002_a")));
        assert_eq!(effect_of(2103), Some(Effect::Middle("LineageEffect.e_u003_a")));
        assert_eq!(effect_of(2044), Some(Effect::Origin("LineageEffect.e_u032_a", 1.0)));
        assert_eq!(effect_of(2066), Some(Effect::Notes));
        assert_eq!(effect_of(2272), Some(Effect::Notes));
        assert_eq!(effect_of(3156), Some(Effect::Firework(Show::Two)));
        // The shots and the cubics have code of their own; 4054 is a cubic, 2047 a spiritshot.
        for other in [0, 1177, 2039, 2047, 2150, 2181, 4054, 5115, 20002] {
            assert_eq!(effect_of(other), None, "{other}");
        }
    }

    /// The engine answers with zero for the small fireworks and for the shield of players (0x104efc43).
    #[test]
    fn an_item_effect_leaves_the_pawn_alone_where_the_engine_does() {
        let stops: Vec<_> =
            (0..0x10000).filter(|&id| shows(id) && !killer_world::magic::only_spawns_an_effect(id)).collect();
        assert_eq!(stops, [2023, 2024, 3156, 4398]);
    }

    #[test]
    fn the_notes_play_as_long_as_the_tune() {
        use l2_dat::skillsoundgrp::{EffectSlot, SkillSound, Sound};
        let sound = |name: &str| Sound { name: name.into(), volume: 1.0, radius: 1.0 };
        let slot = |name: &str| EffectSlot { spell: sound(name), shot: sound(""), explosion: sound("") };
        let slots = [slot("a.tune"), slot(""), slot("")];
        let record = SkillSound {
            id: 2066,
            level: 1,
            slots,
            cast: Vec::new(),
            magic: Vec::new(),
            cast_volume: 1.0,
            cast_radius: 1.0,
        };
        let tables = DatTables { skillsound: vec![record], ..DatTables::default() };
        let mut wave =
            b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x10\0\0\0\x10\0\0\0\x01\0\x08\0data\x20\0\0\0".to_vec();
        wave.extend([0; 32]);
        let wave: Arc<[u8]> = wave.into();
        assert_eq!(tune_seconds(&tables, 2066, |_| Some(Some(wave.clone()))), Some(2.0));
        assert_eq!(tune_seconds(&tables, 2066, |_| Some(None)), Some(NOTES_LIFE), "a sound the client does not have");
        assert_eq!(tune_seconds(&tables, 2066, |_| None), None, "the sound is on its way");
        assert_eq!(tune_seconds(&tables, 2140, |_| None), Some(NOTES_LIFE), "no sound at all");
    }

    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn every_item_shows_its_effect_on_a_pawn() {
        use crate::characters::{Frame, LoadedCharacter};
        use crate::loader::{LoadResult, Shared, load_character};
        use killer_assets::scene::{Scene, ZoneLighting};
        use killer_assets::textures::{BankSource, TextureBank};
        use killer_render::{camera::Camera, environment::Environment, headless::Headless};
        let root = std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR");
        let mut client = Client::open(std::path::Path::new(&root)).unwrap();
        let tables = client.tables().unwrap();
        let options = killer_assets::options::ClientOptions::load(&mut client).unwrap();
        let mut shared = Shared::default();
        let mut sounds = crate::world_sound::SoundBank::default();
        let camera = Camera {
            eye: Vec3::new(90.0, -110.0, 50.0),
            target: Vec3::new(0.0, 0.0, 15.0),
            fov_x_deg: 60.0,
            near: 1.0,
            far: 5000.0,
        };
        for (skill_id, rod) in [
            (2037, 0),
            (2136, 0),
            (2103, 0),
            (2042, 0),
            (2066, 0),
            (2140, 0),
            (2181, 6529),
            (4135, 0),
            (4353, 0),
            (2023, 0),
            (2024, 0),
            (2025, 0),
        ] {
            let mut world = characters::demo_world(Vec3::ZERO, 0, 0);
            world.entities.clear();
            let me = world.me.as_mut().unwrap();
            (me.collision_radius, me.collision_height) = (9.0, 23.0);
            if let EntityKind::Player { equipped, .. } = &mut me.kind {
                equipped.fill(0);
                equipped[l2_net::game::packets::EQUIP_RHAND] = rod;
            }
            let key = characters::appearance_key(&me.kind).unwrap();
            let object_id = me.object_id;
            let look = characters::look(key, &tables).unwrap();
            let LoadResult::Character { parts, animation, draw_scale, weapon_type, mut bank, .. } =
                load_character(&mut client, &mut shared, key, &look.appearance, look.draw_scale)
            else {
                panic!("character")
            };
            let mut gpu = Headless::new(512, 512).unwrap();
            gpu.upload(
                &Scene { zones: vec![ZoneLighting::default()], ..Default::default() },
                &mut BankSource { bank: &mut TextureBank::new(), catalog: client.catalog() },
            );
            gpu.renderer_mut().set_particle_delta(Some(0.05));
            let parts = parts
                .into_iter()
                .map(|mesh| {
                    (
                        gpu.renderer_mut()
                            .upload_character(&mesh, &mut BankSource { bank: &mut bank, catalog: client.catalog() }),
                        Arc::new(mesh),
                    )
                })
                .collect();
            let mut cache = CharacterCache::default();
            cache.insert(key, LoadedCharacter::new(parts, animation, draw_scale, weapon_type).unwrap());
            let mut effects = crate::pawn_effects::Effects::default();
            let frame = Frame { display: Default::default(), viewer: camera.eye, dt: 0.05 };
            if tables.skillgrp.get(&(skill_id as u32, 1)).is_some_and(|skill| skill.cast_style == 0) {
                world.me.as_mut().unwrap().anim.push(killer_world::anim::Trigger::MagicSkillUse {
                    skill_id,
                    level: 1,
                    hit_time: 0,
                    target: object_id,
                });
            } else {
                // Baium Heal is a cast in this client; the engine has its case all the same.
                cache.push_item_effect(ItemEffect { owner: object_id, skill_id, target: object_id });
            }
            let mut shown = 0;
            for tick in 0..10 {
                gpu.renderer_mut().set_time(tick as f32 * 0.05);
                let instances = characters::instances(
                    &mut world,
                    &mut cache,
                    &tables,
                    &frame,
                    |_| 0,
                    |_| killer_assets::scene::actor_lighting::Sample { ambient: [200; 3], ..Default::default() },
                    |_, _| true,
                );
                gpu.renderer_mut().set_instances(&instances);
                sync(&mut cache, &world, &mut client, &tables, |client, name| Some(sounds.load(client, name)));
                effects.sync(gpu.renderer_mut(), &mut cache, &mut client, &world, &options);
                effects.firecrackers(gpu.renderer_mut(), &mut cache, &mut client, &mut world, &options, 0.05);
                shown = shown.max(gpu.renderer_mut().effect_count());
                gpu.render(&camera, &Environment::default()).unwrap();
            }
            assert_ne!(shown, 0, "{skill_id}");
        }
    }
}
