use glam::Vec3;
use killer_assets::client::Client;
use std::collections::HashMap;
use std::sync::Arc;

pub const PAWN_ACTOR: u64 = 1 << 40;
pub const VOLUME_SCALE: f32 = f32::from_bits(0x3b808081);
pub const DEFAULT_RADIUS: f32 = 80.0;
/// The flags `UALAudioSubsystem::PlaySound` takes for a sound that repeats and for an ambient one.
pub const LOOP_FLAG: u32 = 0x2;
pub const AMBIENT_FLAG: u32 = 0x20;

pub fn pawn_actor(object_id: i32) -> u64 {
    PAWN_ACTOR | u64::from(object_id as u32)
}

pub fn sound_key(name: &str) -> u64 {
    name.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte.to_ascii_lowercase())).wrapping_mul(0x0000_0100_0000_01b3))
}

#[derive(Clone, Copy, Debug)]
pub struct CrtRand(u32);

impl CrtRand {
    pub fn seeded(seed: u32) -> Self {
        Self(seed)
    }

    pub fn fraction(&mut self) -> f32 {
        (f64::from(self.roll()) * f64::from(f32::from_bits(0x3800_0100))) as f32
    }

    pub fn roll(&mut self) -> i32 {
        self.0 = self.0.wrapping_mul(214013).wrapping_add(2531011);
        ((self.0 >> 16) & 0x7fff) as i32
    }
}

pub const FOOTSTEP_SECTION: &str = "L2FootStepSound";
pub const FOOTSTEP_KEYS: [&str; 8] = [
    "DefWalkSound",
    "DefRunSound",
    "GrassWalkSound",
    "GrassRunSound",
    "WaterWalkSound",
    "WaterRunSound",
    "DefActorWalkSound",
    "DefActorRunSound",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SwimSet {
    pub names: [Option<String>; 3],
    pub volume: f32,
    pub radius: f32,
    pub random: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EtcSound {
    pub name: String,
    pub volume: f32,
    pub radius: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SoundConfig {
    pub critical: EtcSound,
    pub soul_shot: EtcSound,
    pub item_volume: f32,
    pub item_radius: f32,
    pub char_volume: f32,
    pub char_radius: f32,
    pub char_random: i32,
    pub footsteps: [[Option<String>; 3]; 8],
    pub surface_swim: SwimSet,
    pub under_water: SwimSet,
}

impl Default for SoundConfig {
    fn default() -> Self {
        let swim = SwimSet { names: Default::default(), volume: 255.0, radius: 50.0, random: 100 };
        Self {
            critical: EtcSound { name: "SkillSound.Critical_Hit.Critical_Hit".into(), volume: 255.0, radius: 50.0 },
            soul_shot: EtcSound { name: "skillsound.soul_shot_shot".into(), volume: 255.0, radius: 50.0 },
            item_volume: 255.0,
            item_radius: 50.0,
            char_volume: 255.0,
            char_radius: 50.0,
            char_random: 100,
            footsteps: Default::default(),
            surface_swim: swim.clone(),
            under_water: swim,
        }
    }
}

impl SoundConfig {
    pub fn read(ini: &killer_ui::ini::IniFile) -> Self {
        let float = |section: &str, key: &str, default: f32| ini.get(section, key).and_then(|value| value.trim().parse::<f32>().ok()).unwrap_or(default);
        let name = |section: &str, key: &str| ini.get(section, key).map(str::trim).filter(|value| !value.is_empty()).map(str::to_owned);
        let defaults = Self::default();
        let swim = |prefix: &str, fallback: &SwimSet| SwimSet {
            names: std::array::from_fn(|index| name("SwimSound", &format!("{prefix}Sound{}", index + 1))),
            volume: float("SwimSound", &format!("{prefix}SoundVol"), fallback.volume),
            radius: float("SwimSound", &format!("{prefix}SoundRadius"), fallback.radius),
            random: float("SwimSound", &format!("{prefix}SoundRandom"), fallback.random as f32) as i32,
        };
        let etc = |key: &str, fallback: &EtcSound| EtcSound {
            name: ini.get("EtcSound", key).map_or_else(|| fallback.name.clone(), |value| value.trim().to_owned()),
            volume: float("EtcSound", &format!("{key}_Vol"), fallback.volume),
            radius: float("EtcSound", &format!("{key}_Radius"), fallback.radius),
        };
        Self {
            critical: etc("CriticalSound", &defaults.critical),
            soul_shot: etc("SoulShotSound", &defaults.soul_shot),
            item_volume: float("ItemSound", "Vol", defaults.item_volume),
            item_radius: float("ItemSound", "Radius", defaults.item_radius),
            char_volume: float("CharSound", "Vol", defaults.char_volume),
            char_radius: float("CharSound", "Radius", defaults.char_radius),
            char_random: ini.get("CharSound", "Random").and_then(|value| value.trim().parse().ok()).unwrap_or(defaults.char_random),
            footsteps: std::array::from_fn(|table| std::array::from_fn(|index| name(FOOTSTEP_SECTION, &format!("{}{}", FOOTSTEP_KEYS[table], index + 1)))),
            surface_swim: swim("WaterSurface", &defaults.surface_swim),
            under_water: swim("UnderWater", &defaults.under_water),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SoundPlan {
    pub actor: i32,
    pub name: String,
    pub position: Vec3,
    pub volume: f32,
    pub radius: f32,
    pub skip_if_playing: bool,
}

impl SoundPlan {
    pub fn with(&self, encoded: Arc<[u8]>) -> WorldSound {
        WorldSound {
            actor: pawn_actor(self.actor),
            key: sound_key(&self.name),
            name: self.name.clone(),
            encoded,
            position: self.position,
            volume: self.volume,
            radius: self.radius,
            pitch: 1.0,
            skip_if_playing: self.skip_if_playing,
            flags: 0,
        }
    }
}

/// `TransientSoundVolume` of `Mover` and `TransientSoundRadius` of `Actor` (Engine.u), with which a script plays a sound.
const MOVER_VOLUME: f32 = 1.0;
const MOVER_RADIUS: f32 = 300.0;

impl From<killer_render::renderer::DoorSound> for SoundPlan {
    fn from(sound: killer_render::renderer::DoorSound) -> Self {
        Self {
            actor: sound.object_id,
            name: sound.name,
            position: sound.position,
            volume: MOVER_VOLUME,
            radius: MOVER_RADIUS,
            skip_if_playing: false,
        }
    }
}

#[derive(Clone)]
pub struct WorldSound {
    pub actor: u64,
    pub key: u64,
    pub name: String,
    pub encoded: Arc<[u8]>,
    pub position: Vec3,
    pub volume: f32,
    pub radius: f32,
    pub pitch: f32,
    pub skip_if_playing: bool,
    pub flags: u32,
}

pub fn pawn_positions(world: &killer_world::World) -> HashMap<u64, Vec3> {
    world.me.iter().chain(world.entities.values()).map(|entity| (pawn_actor(entity.object_id), entity.position)).collect()
}

/// Doors are not entities of the world, so their sounds take the position from the renderer.
pub fn door_positions(renderer: &killer_render::renderer::Renderer) -> impl Iterator<Item = (u64, Vec3)> + '_ {
    renderer.door_positions().map(|(object_id, position)| (pawn_actor(object_id), position))
}

pub const SOUND_BANK_BYTES: usize = 64 * 1024 * 1024;

#[derive(Default)]
pub struct SoundBank {
    loaded: HashMap<String, Option<Arc<[u8]>>>,
    bytes: usize,
}

impl SoundBank {
    fn trim(&mut self) {
        self.loaded.retain(|_, encoded| encoded.as_ref().is_none_or(|encoded| Arc::strong_count(encoded) > 1));
        self.bytes = self.loaded.values().flatten().map(|encoded| encoded.len()).sum();
    }

    pub fn load(&mut self, client: &mut Client, name: &str) -> Option<Arc<[u8]>> {
        if let Some(known) = self.known(name) {
            return known;
        }
        let encoded = client.sound(name).map(|(_, encoded)| Arc::<[u8]>::from(encoded));
        self.insert(name, encoded.clone());
        encoded
    }

    /// `Some(None)` for a sound that is known to be missing.
    pub fn known(&self, name: &str) -> Option<Option<Arc<[u8]>>> {
        self.loaded.get(&name.to_ascii_lowercase()).cloned()
    }

    pub fn insert(&mut self, name: &str, encoded: Option<Arc<[u8]>>) {
        if self.bytes > SOUND_BANK_BYTES {
            self.trim();
        }
        self.bytes += encoded.as_ref().map_or(0, |encoded| encoded.len());
        self.loaded.insert(name.to_ascii_lowercase(), encoded);
    }

    pub fn resolve(&mut self, client: &mut Client, plan: &SoundPlan) -> Option<WorldSound> {
        Some(plan.with(self.load(client, &plan.name)?))
    }
}

/// The length of a RIFF WAVE file: the size of its `data` over the bytes per second of its `fmt `.
pub fn wav_seconds(encoded: &[u8]) -> Option<f32> {
    let word = |bytes: &[u8], at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let mut chunks = encoded.get(12..)?;
    let mut bytes_per_second = 0;
    loop {
        let size = word(chunks, 4)?;
        match chunks.get(..4)? {
            b"fmt " => bytes_per_second = word(chunks, 16)?,
            b"data" => return (size > 0 && bytes_per_second > 0).then(|| size as f32 / bytes_per_second as f32),
            _ => {}
        }
        chunks = chunks.get(8 + (size as usize).next_multiple_of(2)..)?;
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn sound_bank_trim_keeps_the_sounds_still_playing_and_the_missing_marks() {
        let mut bank = SoundBank::default();
        let playing: Arc<[u8]> = Arc::from(vec![1u8; 8]);
        bank.loaded.insert("playing".into(), Some(playing.clone()));
        bank.loaded.insert("idle".into(), Some(Arc::from(vec![2u8; 8])));
        bank.loaded.insert("missing".into(), None);
        bank.bytes = 16;
        bank.trim();
        assert_eq!(bank.bytes, 8);
        assert!(bank.loaded.contains_key("playing") && bank.loaded.contains_key("missing") && !bank.loaded.contains_key("idle"));
    }

    #[test]
    fn the_length_of_a_wav_skips_the_chunks_before_its_data() {
        let chunk = |id: &[u8; 4], data: &[u8]| {
            let mut chunk = id.to_vec();
            chunk.extend_from_slice(&(data.len() as u32).to_le_bytes());
            chunk.extend_from_slice(data);
            chunk.resize(chunk.len().next_multiple_of(2), 0);
            chunk
        };
        let mut format = vec![1, 0, 1, 0];
        format.extend_from_slice(&22050u32.to_le_bytes());
        format.extend_from_slice(&44100u32.to_le_bytes());
        format.extend_from_slice(&[2, 0, 16, 0]);
        let wav = |chunks: &[Vec<u8>]| [b"RIFF\0\0\0\0WAVE".to_vec(), chunks.concat()].concat();
        let data = chunk(b"data", &[0; 22050]);
        assert_eq!(wav_seconds(&wav(&[chunk(b"fmt ", &format), chunk(b"LIST", &[0; 5]), data.clone()])), Some(0.5));
        assert_eq!(wav_seconds(&wav(&[data])), None);
        assert_eq!(wav_seconds(b"OggS"), None);
    }

    #[test]
    fn etc_sound_105edc30_reads_critical_and_soulshot_from_alaudio_with_the_engine_defaults() {
        let ini = killer_ui::ini::parse_ini("[EtcSound]\nCriticalSound=Mine.crit\nCriticalSound_Vol=100.0\n");
        let config = SoundConfig::read(&ini);
        assert_eq!(config.critical, EtcSound { name: "Mine.crit".into(), volume: 100.0, radius: 50.0 });
        assert_eq!(config.soul_shot, SoundConfig::default().soul_shot);
        assert_eq!(SoundConfig::default().soul_shot.name, "skillsound.soul_shot_shot");
    }

    use super::*;

    #[test]
    fn volume_scale_is_the_engine_constant_one_over_255() {
        assert_eq!(VOLUME_SCALE.to_bits(), 0x3b808081);
        assert!((VOLUME_SCALE * 255.0 - 1.0).abs() < 1e-6);
    }

    #[test]
    fn crt_rand_is_the_msvc_linear_congruential_generator() {
        let mut generator = CrtRand::seeded(1);
        assert_eq!([generator.roll(), generator.roll(), generator.roll()], [41, 18467, 6334]);
    }

    #[test]
    fn crt_fraction_is_app_frand_one_over_32767() {
        let mut generator = CrtRand::seeded(1);
        assert_eq!(generator.fraction(), (41.0_f64 * f64::from(f32::from_bits(0x3800_0100))) as f32);
    }

    #[test]
    fn sound_key_ignores_case_and_separates_actors() {
        assert_eq!(sound_key("ChrSound.Breath_1"), sound_key("chrsound.breath_1"));
        assert_ne!(sound_key("a"), sound_key("b"));
        assert_ne!(pawn_actor(5), pawn_actor(6));
        assert!(pawn_actor(5) > u64::from(u32::MAX));
    }
}
