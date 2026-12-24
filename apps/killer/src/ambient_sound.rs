//! The sounds placed in the maps, played as `UALAudioSubsystem::Update` does (alaudio.dll, 0x1000d5ad and 0x1000da8d).
use crate::tiles::NeighbourSet;
use crate::world_sound::{AMBIENT_FLAG, LOOP_FLAG, VOLUME_SCALE, WorldSound, sound_key, wav_seconds};
use glam::Vec3;
use killer_assets::tiles::TileId;
use killer_assets::timeenv::{PHASE_NIGHT, phase};
use std::sync::Arc;
use ue2_level::{AmbientSound, AmbientSoundKind};

const AMBIENT_ACTOR: u64 = 1 << 48;
/// `GAudioMaxRadiusMultiplier` (core.dll, 0x101352ec).
const MAX_RADIUS_MULTIPLIER: f32 = 50.0;
/// The `SoundPitch` that leaves a recording as it is.
const NORMAL_PITCH: f32 = 64.0;

pub struct Listener {
    pub position: Vec3,
    pub under_water: bool,
    pub hour: f32,
}

impl Listener {
    fn hears(&self, sound: &AmbientSound) -> bool {
        let night = matches!(phase(self.hour), 0 | PHASE_NIGHT);
        let kind = match sound.kind {
            AmbientSoundKind::Water => self.under_water,
            _ if self.under_water => false,
            AmbientSoundKind::Always => true,
            AmbientSoundKind::Day => !night,
            AmbientSoundKind::Night => night,
        };
        let range = sound.radius * MAX_RADIUS_MULTIPLIER;
        kind && self.position.distance_squared(Vec3::from(sound.location)) < range * range
    }
}

#[derive(Clone, Copy)]
pub struct Audible<'a> {
    pub actor: u64,
    pub sound: &'a AmbientSound,
}

/// The place of the login map, which is not a tile, in the actor ids.
pub const LOBBY: TileId = TileId { x: 0, y: 0 };

/// The sounds of a tile and of its loaded neighbours.
pub fn of_tiles(set: &NeighbourSet) -> impl Iterator<Item = (TileId, &[AmbientSound])> {
    let neighbours = set.tiles.iter().filter_map(|(name, tile)| Some((TileId::parse(name)?, &*tile.level)));
    std::iter::once((set.window.main, &*set.main_level))
        .chain(neighbours)
        .map(|(tile, level)| (tile, &*level.ambient_sounds))
}

/// What the listener can hear now. A sound that leaves this list stops at once.
pub fn audible<'a>(maps: impl Iterator<Item = (TileId, &'a [AmbientSound])>, listener: &Listener) -> Vec<Audible<'a>> {
    maps
        .flat_map(|(tile, sounds)| {
            let first_actor = AMBIENT_ACTOR | u64::from(tile.x as u8) << 40 | u64::from(tile.y as u8) << 32;
            (first_actor..).zip(sounds)
        })
        .filter(|(_, sound)| listener.hears(sound))
        .map(|(actor, sound)| Audible { actor, sound })
        .collect()
}

pub fn positions(audible: &[Audible<'_>]) -> impl Iterator<Item = (u64, Vec3)> {
    audible.iter().map(|heard| (heard.actor, Vec3::from(heard.sound.location)))
}

pub trait AmbientOut {
    fn is_playing(&self, actor: u64, sound: u64) -> bool;
    fn priority(&self, position: Vec3, radius: f32, volume: f32) -> f32;
    /// `false` when no source is free for it.
    fn play(&mut self, sound: &WorldSound) -> bool;
}

#[derive(Default)]
pub struct AmbientSounds {
    previous_time: Option<f64>,
}

impl AmbientSounds {
    /// Starts the audible sounds that are due, the ones of the highest priority first, until the sources run out.
    pub fn play(
        &mut self,
        audible: Vec<Audible<'_>>,
        time: f64,
        mut load: impl FnMut(&str) -> Option<Arc<[u8]>>,
        roll: impl FnMut() -> i32,
        out: &mut impl AmbientOut,
    ) {
        let silent = audible.into_iter().filter(|heard| !out.is_playing(heard.actor, sound_key(&heard.sound.sound)));
        let mut due = self.due(silent, time, |name| wav_seconds(&load(name)?), roll);
        let priority = |heard: &Audible<'_>| {
            out.priority(Vec3::from(heard.sound.location), heard.sound.radius, f32::from(heard.sound.volume) * VOLUME_SCALE)
        };
        due.sort_by(|a, b| priority(b).total_cmp(&priority(a)));
        for Audible { actor, sound } in due {
            let Some(encoded) = load(&sound.sound) else { continue };
            let sound = WorldSound {
                actor,
                key: sound_key(&sound.sound),
                name: sound.sound.clone(),
                encoded,
                position: Vec3::from(sound.location),
                volume: f32::from(sound.volume) * VOLUME_SCALE,
                radius: sound.radius,
                pitch: f32::from(sound.pitch) / NORMAL_PITCH,
                skip_if_playing: true,
                flags: if sound.chance.is_some() { AMBIENT_FLAG } else { AMBIENT_FLAG | LOOP_FLAG },
            };
            if !out.play(&sound) {
                break;
            }
        }
    }

    /// A loop is always due. Any other sound takes its chance once in each period as long as the sound itself.
    fn due<'a>(
        &mut self,
        silent: impl Iterator<Item = Audible<'a>>,
        time: f64,
        mut seconds: impl FnMut(&str) -> Option<f32>,
        mut roll: impl FnMut() -> i32,
    ) -> Vec<Audible<'a>> {
        let previous = self.previous_time.replace(time).unwrap_or(time);
        silent
            .filter(|heard| {
                let Some(chance) = heard.sound.chance else { return true };
                let Some(seconds) = seconds(&heard.sound.sound) else { return false };
                let period = |time: f64| ((time - f64::from(heard.sound.start_time)) / f64::from(seconds)).floor();
                period(time) > period(previous) && roll() % 100 < chance
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(kind: AmbientSoundKind, x: f32) -> AmbientSound {
        AmbientSound {
            sound: "AmbSound.Wind.wind_04".into(),
            location: [x, 0.0, 0.0],
            kind,
            chance: None,
            start_time: 0.0,
            radius: 64.0,
            volume: 190,
            pitch: 64,
        }
    }

    fn heard(sounds: &[AmbientSound], x: f32, under_water: bool, hour: f32) -> Vec<AmbientSoundKind> {
        let listener = Listener { position: Vec3::new(x, 0.0, 0.0), under_water, hour };
        let tile = TileId { x: 22, y: 21 };
        audible(std::iter::once((tile, sounds)), &listener).iter().map(|heard| heard.sound.kind).collect()
    }

    #[test]
    fn the_kind_of_a_sound_the_hour_and_the_water_decide_what_is_heard() {
        use AmbientSoundKind::{Always, Day, Night, Water};
        let sounds = [Always, Day, Night, Water].map(|kind| sound(kind, 0.0));
        assert_eq!(heard(&sounds, 0.0, false, 12.0), [Always, Day]);
        for hour in [0.0, 5.9, 22.0] {
            assert_eq!(heard(&sounds, 0.0, false, hour), [Always, Night], "{hour}");
        }
        assert_eq!(heard(&sounds, 0.0, false, 6.0), [Always, Day]);
        assert_eq!(heard(&sounds, 0.0, true, 12.0), [Water]);
    }

    #[test]
    fn a_sound_is_heard_up_to_fifty_times_its_radius() {
        let sounds = [sound(AmbientSoundKind::Always, 0.0)];
        assert_eq!(heard(&sounds, 3199.0, false, 12.0).len(), 1);
        assert!(heard(&sounds, 3200.0, false, 12.0).is_empty());
    }

    #[test]
    fn the_sounds_of_two_maps_have_different_actors() {
        let sounds = vec![sound(AmbientSoundKind::Always, 0.0); 2];
        let listener = Listener { position: Vec3::ZERO, under_water: false, hour: 12.0 };
        let maps = [TileId { x: 22, y: 21 }, TileId { x: 21, y: 22 }, LOBBY];
        let heard = audible(maps.iter().map(|tile| (*tile, &*sounds)), &listener);
        let actors: std::collections::HashSet<u64> = heard.iter().map(|heard| heard.actor).collect();
        assert_eq!(actors.len(), 6);
    }

    #[test]
    fn a_sound_with_a_chance_rolls_once_in_each_of_its_lengths_and_a_loop_is_always_due() {
        let bird = AmbientSound { chance: Some(40), start_time: 0.5, ..sound(AmbientSoundKind::Always, 0.0) };
        let wind = sound(AmbientSoundKind::Always, 0.0);
        let mut ambient = AmbientSounds::default();
        let mut due = |time: f64, roll: i32| {
            let silent = [Audible { actor: 1, sound: &bird }, Audible { actor: 2, sound: &wind }];
            let due = ambient.due(silent.into_iter(), time, |_| Some(2.0), || roll);
            due.iter().map(|heard| heard.actor).collect::<Vec<_>>()
        };
        assert_eq!(due(10.0, 0), [2], "the first look has no period behind it");
        assert_eq!(due(10.4, 0), [2]);
        assert_eq!(due(10.6, 39), [1, 2]);
        assert_eq!(due(10.7, 39), [2], "one roll in a period");
        assert_eq!(due(12.6, 40), [2], "the roll failed");
    }

    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn the_sounds_of_a_town_are_found_and_have_a_length() {
        let root = std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR");
        let mut client = killer_assets::client::Client::open(std::path::Path::new(&root)).unwrap();
        let level = client.load_level("22_22").unwrap().level;
        let mut bank = crate::world_sound::SoundBank::default();
        assert!(level.ambient_sounds.len() > 1000, "{}", level.ambient_sounds.len());
        for sound in &level.ambient_sounds {
            let seconds = bank.load(&mut client, &sound.sound).and_then(|encoded| wav_seconds(&encoded));
            assert!(seconds.is_some_and(|seconds| seconds > 0.0), "{}", sound.sound);
        }
        let tile = TileId { x: 22, y: 22 };
        let giran = Vec3::new(83400.0, 148000.0, -3430.0);
        for hour in [12.0, 0.0] {
            let listener = Listener { position: giran, under_water: false, hour };
            let heard = audible(std::iter::once((tile, &*level.ambient_sounds)), &listener);
            let loops = heard.iter().filter(|heard| heard.sound.chance.is_none()).count();
            assert!(!heard.is_empty(), "{hour}");
            eprintln!("hour {hour}: {} sounds in range, {loops} of them loops", heard.len());
        }
    }
}
