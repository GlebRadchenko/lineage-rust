use ue2_assets::{Property, find};
use ue2_package::{ObjectRef, Package};

use crate::placement;

const DEFAULT_RANDOM: i32 = 100;
const DEFAULT_RADIUS: f32 = 64.0;
const DEFAULT_VOLUME: u8 = 190;
const DEFAULT_PITCH: u8 = 64;

/// `AmbientSoundType`: when an ambient sound is heard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AmbientSoundKind {
    Always,
    Day,
    Night,
    /// Only by a listener under water, who hears no other kind.
    Water,
}

/// An `AmbientSoundObject`. It is a `LevelObject`, not an actor: it stores no `Level`.
#[derive(Debug, Clone, PartialEq)]
pub struct AmbientSound {
    /// Path of the sound: `Package.Group.Name`.
    pub sound: String,
    pub location: [f32; 3],
    pub kind: AmbientSoundKind,
    /// The chance in percent to play once each time the length of the sound has passed; `None` for a loop.
    pub chance: Option<i32>,
    /// `AmbientSoundStartTime`: a moment, in seconds, from which those lengths are counted.
    pub start_time: f32,
    pub radius: f32,
    /// 255 is the full volume.
    pub volume: u8,
    /// 64 is the pitch of the recording.
    pub pitch: u8,
}

pub(crate) fn read(package: &Package, properties: &[Property<'_>]) -> Option<AmbientSound> {
    let byte = |name: &str, default: u8| find(properties, name).and_then(Property::byte).unwrap_or(default);
    let float = |name: &str, default: f32| find(properties, name).and_then(Property::float).unwrap_or(default);
    let sound = match find(properties, "AmbientSound").and_then(|sound| sound.object(package))? {
        ObjectRef::Null => return None,
        sound => package.object_path(sound),
    };
    let random = find(properties, "AmbientRandom").and_then(Property::int).unwrap_or(DEFAULT_RANDOM);
    Some(AmbientSound {
        sound,
        location: placement(properties).location,
        kind: match byte("AmbientSoundType", 0) {
            1 => AmbientSoundKind::Day,
            2 => AmbientSoundKind::Night,
            3 => AmbientSoundKind::Water,
            _ => AmbientSoundKind::Always,
        },
        chance: (1..100).contains(&random).then_some(random),
        start_time: float("AmbientSoundStartTime", 0.0),
        radius: float("SoundRadius", DEFAULT_RADIUS),
        volume: byte("SoundVolume", DEFAULT_VOLUME),
        pitch: byte("SoundPitch", DEFAULT_PITCH),
    })
}
