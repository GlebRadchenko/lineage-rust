//! The level-up of a character: the server broadcasts `SocialAction` 15 and the engine shows the particle class
//! `LineageEffect.e_u544_levelup_ca` on it (`e_u540_levelup` is a flame, the Zariche one) and plays `SkillSound.levelup`.

use crate::characters::{self, CharacterCache};
use crate::world_sound::{SoundPlan, VOLUME_SCALE};
use killer_assets::client::Client;
use killer_platform::time::Instant;
use killer_world::World;
use std::time::Duration;

pub const EFFECT_CLASS: &str = "LineageEffect.e_u544_levelup_ca";
/// `SocialAction` 17, sent when a character takes up a cursed weapon: the `e_u540` family (Akamanah, Zariche) is its.
pub const CURSED_WEAPON_CLASS: &str = "LineageEffect.e_u540_levelup";
pub const SOUND: &str = "SkillSound.levelup";
const SOUND_VOLUME: f32 = 250.0;
const SOUND_RADIUS: f32 = 40.0;
/// How long the effect stays on the character before it is taken off.
const EFFECT_SECONDS: f32 = 4.0;

#[derive(Default)]
pub struct LevelUpEffects {
    active: Vec<(u64, Instant)>,
    missing: bool,
}

impl LevelUpEffects {
    pub fn clear(&mut self) {
        self.active.clear();
    }

    pub fn sync(&mut self, cache: &mut CharacterCache, world: &mut World, client: &mut Client, now: Instant) {
        self.active.retain(|(handle, since)| {
            let keep = now.saturating_duration_since(*since) < Duration::from_secs_f32(EFFECT_SECONDS);
            if !keep {
                cache.forget_transient(*handle);
            }
            keep
        });
        for (id, action) in world.effects.take_social_effects() {
            let (class, sound) = match action {
                killer_world::world::SOCIAL_CURSED_WEAPON => (CURSED_WEAPON_CLASS, None),
                _ => (EFFECT_CLASS, Some(SOUND)),
            };
            let Some(entity) = world.me.as_ref().filter(|me| me.object_id == id).or_else(|| world.entities.get(&id)) else { continue };
            if let Some(sound) = sound {
                cache.push_sound_plan(SoundPlan { actor: id, name: sound.to_owned(), position: entity.position, volume: SOUND_VOLUME * VOLUME_SCALE, radius: SOUND_RADIUS, skip_if_playing: false });
            }
            if self.missing {
                continue;
            }
            let Some(key) = characters::entity_key(entity) else { continue };
            if cache.get(key).is_none() {
                continue;
            }
            if client.emitter_class(class).is_none() {
                log::warn!("efeito de social action {class}: classe ausente no cliente");
                self.missing = true;
                continue;
            }
            self.active.push((cache.spawn_owner_effect(id, key, class), now));
        }
    }
}
