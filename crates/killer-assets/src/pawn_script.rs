//! The effects that the script of a pawn class spawns: with the pawn (`PostBeginPlay`, `PostSetPawnResource`), with its
//! animations (`AnimBegin`, and `Tick` after it) and when it dies (`NotifyDie`, and `Tick` after it).
//!
//! The script runs once, when the first pawn of the class is loaded, against a host that writes down what it spawns and
//! where it puts it. So the class, the time and the place come from the client that is open, also for classes a server
//! has added.

use crate::client::{AssetError, Client};
use crate::scene::transform::vector_rotation;
use glam::Vec3;
use l2_uscript::vm::{Error, GlobalRef, Host, ObjId, Value, Vm};
use l2_uscript::{ObjectRef, Script};
use std::collections::BTreeSet;
use std::sync::Arc;

/// A script is followed for this long after the death. The last effect of a retail client starts after 13 seconds.
const SECONDS_AFTER_DEATH: f32 = 20.0;
const TICK: f32 = 0.1;
/// All events of one pawn together may take this many steps of the script machine.
const MAX_STEPS: usize = 1_000_000;
/// No retail script spawns more than nine effects at once.
const EMITTERS: usize = 32;

/// The events of a new pawn: it exists, it has its mesh.
const SPAWN_EVENTS: [&str; 2] = ["PostBeginPlay", "PostSetPawnResource"];
const DEATH_EVENTS: [&str; 2] = ["NotifyDie", "Tick"];
/// What the scripts compare the argument of `AnimBegin` with.
const DEATH_SEQUENCES: [&str; 2] = ["death", "deathwait"];
/// Seconds that an animation is followed. The latest effect of one comes 3.7 seconds after its start.
const SECONDS_OF_A_SEQUENCE: f32 = 4.0;
/// An animation that no script knows.
const OTHER_SEQUENCE: &str = "";
/// What all pawns are derived from.
const BASES: [&str; 2] = ["LineagePawn", "Pawn"];
const CONTROLLER: &str = "engine.controller";
const EMITTER: &str = "engine.emitter";
const PARTICLES: &str = "engine.particleemitter";

/// `fixed + CollisionHeight * per_height`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Offset {
    pub fixed: Vec3,
    pub per_height: Vec3,
}

impl Offset {
    pub fn at(self, collision_height: f32) -> Vec3 {
        self.fixed + self.per_height * collision_height
    }

    /// The offset that is `low` for a height of 0 and `high` for a height of 1.
    fn between(low: Vec3, high: Vec3) -> Self {
        Self { fixed: low, per_height: high - low }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeathEffect {
    pub class: String,
    /// Seconds from the death to its first particle.
    pub delay: f32,
    /// The `Location` given to `Spawn`, from the place of the pawn.
    pub location: Offset,
    /// `TrailerPrePivot`, for a class that trails its pawn.
    pub pre_pivot: Offset,
    /// `RelativeTrailOffset`, when the script lets the effect trail its pawn and turn with it.
    pub relative_trail: Option<Offset>,
}

/// An effect that comes with the pawn and stays with it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StandingEffect {
    pub class: String,
    /// Without it the effect stands at the place of the pawn.
    pub attached: Option<Attached>,
    /// `SetSizeScale`.
    pub size_scale: Option<f32>,
    /// The script takes it away at the death. The others go with the body.
    pub ends_at_death: bool,
    /// Without it the effect is there all the time.
    pub during: Option<During>,
}

/// The animations that an effect is there with.
#[derive(Clone, Debug, PartialEq)]
pub struct During {
    /// In lower case.
    pub sequences: Vec<String>,
    /// Seconds from the start of the animation.
    pub delay: f32,
    /// The same animation played again brings it again. Else it goes on.
    pub again: bool,
}

/// `AttachToBone` with `SetRelativeLocation` and `SetRelativeRotation`.
#[derive(Clone, Debug, PartialEq)]
pub struct Attached {
    pub bone: Bone,
    pub location: Vec3,
    pub rotation: [i32; 3],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Bone {
    Name(String),
    Index(usize),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScriptEffects {
    pub standing: Vec<StandingEffect>,
    pub death: Vec<DeathEffect>,
}

impl StandingEffect {
    /// The animations of this effect, when `other` is the same one in an animation that is not among them.
    fn also_during(&mut self, other: &Self) -> Option<&mut During> {
        let (during, more) = (self.during.as_mut()?, other.during.as_ref()?);
        let same = self.class == other.class
            && self.attached == other.attached
            && self.size_scale == other.size_scale
            && during.delay == more.delay
            && during.again == more.again
            && !more.sequences.iter().any(|sequence| during.sequences.contains(sequence));
        same.then_some(during)
    }
}

struct Spawned {
    emitter: ObjId,
    class: String,
    location: Vec3,
    time: f32,
    attached: Option<Attached>,
    size_scale: Option<f32>,
    destroyed: bool,
}

#[derive(Default)]
struct Recorder {
    /// The actors that `Spawn` hands out.
    emitters: Vec<ObjId>,
    spawned: Vec<Spawned>,
    time: f32,
    steps: usize,
}

impl Recorder {
    fn spawn(&mut self, args: &[Value]) -> Value {
        let (Some(class), Some(emitter)) = (args.first(), self.emitters.pop()) else { return Value::None };
        self.spawned.push(Spawned {
            emitter,
            class: class.as_name(),
            location: args.get(3).map_or(Vec3::ZERO, |location| location.xyz().into()),
            time: self.time,
            attached: None,
            size_scale: None,
            destroyed: false,
        });
        Value::Object(emitter)
    }

    fn effect(&mut self, actor: Option<&Value>) -> Option<&mut Spawned> {
        let Some(Value::Object(id)) = actor else { return None };
        self.spawned.iter_mut().find(|effect| effect.emitter == *id)
    }

    fn attach(&mut self, actor: &Value, bone: Bone) {
        if let Some(effect) = self.effect(Some(actor)) {
            effect.attached = Some(Attached { bone, location: Vec3::ZERO, rotation: [0; 3] });
        }
    }
}

impl Host for Recorder {
    fn call_native(
        &mut self,
        _: &str,
        function: &str,
        this: Option<&Value>,
        args: &mut [Value],
    ) -> Result<Value, Error> {
        match (function, &*args) {
            ("Spawn", args) => return Ok(self.spawn(args)),
            // a class of a package that is not loaded is its name
            ("DynamicLoadObject", [path, ..]) => return Ok(Value::Name(path.as_str())),
            ("Vector2Rotator", [vector, ..]) => {
                let [pitch, yaw, roll] = vector_rotation(vector.xyz().into());
                return Ok(Value::rotator(pitch, yaw, roll));
            }
            ("AttachToBone", [actor, bone, ..]) => self.attach(actor, Bone::Name(bone.as_name())),
            ("AttachToBoneWithIndex", [actor, index, ..]) => {
                if let Ok(index) = usize::try_from(index.as_int()) {
                    self.attach(actor, Bone::Index(index));
                }
            }
            ("SetRelativeLocation", [location, ..]) => {
                if let Some(attached) = self.effect(this).and_then(|effect| effect.attached.as_mut()) {
                    attached.location = location.xyz().into();
                }
            }
            ("SetRelativeRotation", [turn, ..]) => {
                if let Some(attached) = self.effect(this).and_then(|effect| effect.attached.as_mut()) {
                    attached.rotation = ["Pitch", "Yaw", "Roll"].map(|axis| turn.field(axis).as_int());
                }
            }
            ("SetSizeScale", [scale, ..]) => {
                if let Some(effect) = self.effect(this) {
                    effect.size_scale = Some(scale.as_float());
                }
            }
            // `Kill` lets the last particles run out
            ("NDestroy" | "Kill", _) => {
                if let Some(effect) = self.effect(this) {
                    effect.destroyed = true;
                }
            }
            _ => {}
        }
        Ok(Value::None)
    }
}

/// An effect as the script left it, for a pawn of one collision height.
struct Placed {
    class: String,
    delay: f32,
    location: Vec3,
    pre_pivot: Vec3,
    relative_trail: Option<Vec3>,
}

fn new_pawn(vm: &mut Vm, class: &str, height: f32, dead: bool) -> Result<(ObjId, Recorder), Error> {
    let class_ref = |vm: &Vm, path: &str| {
        vm.by_path.get(path).copied().ok_or_else(|| Error::new(format!("class {path} not found")))
    };
    let [pawn, controller, emitter, particles] =
        [class_ref(vm, class)?, class_ref(vm, CONTROLLER)?, class_ref(vm, EMITTER)?, class_ref(vm, PARTICLES)?];
    vm.objects.clear();
    let controller = vm.instantiate_ref(controller, "")?;
    vm.set_prop(controller, "bDead", Value::Bool(dead));
    let mut emitters = Vec::with_capacity(EMITTERS);
    for _ in 0..EMITTERS {
        let part = vm.instantiate_ref(particles, "")?;
        let emitter = vm.instantiate_ref(emitter, "")?;
        vm.set_prop(emitter, "Emitters", Value::Array(vec![Value::Object(part)]));
        emitters.push(emitter);
    }
    let pawn = vm.instantiate_ref(pawn, "")?;
    vm.set_prop(pawn, "Controller", Value::Object(controller));
    vm.set_prop(pawn, "CollisionHeight", Value::Float(height));
    // else `LineagePawn` spawns the projector of the shadow
    vm.set_prop(pawn, "bActorShadows", Value::Bool(false));
    Ok((pawn, Recorder { emitters, ..Recorder::default() }))
}

fn event(vm: &mut Vm, host: &mut Recorder, pawn: ObjId, name: &str, args: Vec<Value>) -> Result<(), Error> {
    vm.steps = 0;
    vm.event(host, pawn, name, args)?;
    host.steps += vm.steps;
    if host.steps > MAX_STEPS {
        return Err(Error::new(format!("{name}: more than {MAX_STEPS} steps")));
    }
    Ok(())
}

fn tick(vm: &mut Vm, host: &mut Recorder, pawn: ObjId, until: f32) -> Result<(), Error> {
    while host.time < until && !host.emitters.is_empty() {
        host.time += TICK;
        event(vm, host, pawn, "Tick", vec![Value::Float(TICK)])?;
    }
    Ok(())
}

fn play(vm: &mut Vm, host: &mut Recorder, pawn: ObjId, sequence: &str, seconds: f32) -> Result<(), Error> {
    event(vm, host, pawn, "AnimBegin", vec![Value::Name(sequence.to_owned())])?;
    let until = host.time + seconds;
    tick(vm, host, pawn, until)
}

/// What a dead pawn shows and a living one does not.
fn at_death(vm: &mut Vm, class: &str, height: f32) -> Result<Vec<Placed>, Error> {
    let (pawn, mut alive) = new_pawn(vm, class, height, false)?;
    tick(vm, &mut alive, pawn, SECONDS_AFTER_DEATH)?;
    let (pawn, mut host) = new_pawn(vm, class, height, true)?;
    event(vm, &mut host, pawn, "NotifyDie", Vec::new())?;
    tick(vm, &mut host, pawn, SECONDS_AFTER_DEATH)?;
    let of_the_living: BTreeSet<&str> = alive.spawned.iter().map(|effect| effect.class.as_str()).collect();
    let at_death = host.spawned.iter().filter(|effect| !of_the_living.contains(effect.class.as_str()));
    let vector = |vm: &Vm, object, name| vm.get_prop(object, name).map_or(Vec3::ZERO, |value| value.xyz().into());
    Ok(at_death
        .map(|effect| {
            let part = vm.get_prop(effect.emitter, "Emitters");
            let part = part.and_then(|parts| if let Value::Array(parts) = parts { parts.first() } else { None });
            let wait = match part {
                Some(Value::Object(part)) => {
                    vm.get_prop(*part, "InitialDelayRange").map(|range| range.field("Min").as_float())
                }
                _ => None,
            };
            let turned = vm.get_prop(effect.emitter, "bRelativeTrail").is_some_and(Value::as_bool);
            Placed {
                class: effect.class.clone(),
                delay: effect.time + wait.unwrap_or(0.0),
                location: effect.location,
                pre_pivot: vector(vm, effect.emitter, "TrailerPrePivot"),
                relative_trail: turned.then(|| vector(vm, effect.emitter, "RelativeTrailOffset")),
            }
        })
        .collect())
}

/// `class'Package.Name'` reaches the host as `Name`: the path is that of the import in the package of the pawn.
fn class_path(vm: &Vm, pawn: GlobalRef, name: &str) -> Option<String> {
    if name.contains('.') {
        return Some(name.to_owned());
    }
    let package = &vm.packages[pawn.package].script.package;
    let import = package.imports().iter().enumerate().find(|(_, import)| {
        package.name(import.class_name) == "Class" && package.name(import.name).eq_ignore_ascii_case(name)
    });
    import.map(|(index, _)| package.object_path(ObjectRef::Import(index)))
}

fn standing(vm: &mut Vm, class: &str, pawn_ref: GlobalRef) -> Result<Vec<StandingEffect>, Error> {
    let (pawn, mut host) = new_pawn(vm, class, 0.0, false)?;
    for name in SPAWN_EVENTS {
        event(vm, &mut host, pawn, name, Vec::new())?;
    }
    let mut effects: Vec<_> = host
        .spawned
        .iter()
        .map(|effect| StandingEffect {
            class: class_path(vm, pawn_ref, &effect.class).unwrap_or_default(),
            attached: effect.attached.clone(),
            size_scale: effect.size_scale,
            ends_at_death: false,
            during: None,
        })
        .collect();
    event(vm, &mut host, pawn, "NotifyDie", Vec::new())?;
    for sequence in DEATH_SEQUENCES {
        play(vm, &mut host, pawn, sequence, 0.0)?;
    }
    for (effect, spawned) in effects.iter_mut().zip(&host.spawned) {
        effect.ends_at_death = spawned.destroyed;
    }
    Ok(effects)
}

/// The effects that are there in `sequence`. An effect that the script leaves in place whatever comes next does not
/// belong to an animation, and one that is not on a bone or at the pawn cannot follow it.
fn during(vm: &mut Vm, class: &str, sequence: &str) -> Result<Vec<(Spawned, During)>, Error> {
    let (pawn, mut host) = new_pawn(vm, class, 0.0, false)?;
    for name in SPAWN_EVENTS {
        event(vm, &mut host, pawn, name, Vec::new())?;
    }
    let of_the_pawn = host.spawned.len();
    // some scripts act when the animation is of another kind than the one before
    play(vm, &mut host, pawn, OTHER_SEQUENCE, TICK)?;
    let begin = host.time;
    play(vm, &mut host, pawn, sequence, SECONDS_OF_A_SEQUENCE)?;
    let there: Vec<_> = host.spawned.iter().map(|effect| !effect.destroyed).collect();
    event(vm, &mut host, pawn, "AnimEnd", vec![Value::Int(0)])?;
    play(vm, &mut host, pawn, sequence, TICK)?;
    let again: Vec<_> = host.spawned[there.len()..].iter().map(|effect| effect.class.clone()).collect();
    for next in [OTHER_SEQUENCE].iter().chain(&DEATH_SEQUENCES) {
        play(vm, &mut host, pawn, next, TICK)?;
    }
    let effects = host.spawned.into_iter().zip(there).skip(of_the_pawn);
    let effects = effects.filter(|(effect, there)| *there && effect.destroyed && effect.location == Vec3::ZERO);
    Ok(effects
        .map(|(effect, _)| {
            // the first tick comes a moment after the start
            let delay = Some(effect.time - begin).filter(|&delay| delay > 1.5 * TICK).unwrap_or(0.0);
            let again = again.contains(&effect.class);
            (effect, During { sequences: vec![sequence.to_owned()], delay, again })
        })
        .collect())
}

fn by_animation(
    vm: &mut Vm,
    class: &str,
    pawn_ref: GlobalRef,
    sequences: &[String],
) -> Result<Vec<StandingEffect>, Error> {
    let mut effects: Vec<StandingEffect> = Vec::new();
    for sequence in sequences {
        for (spawned, during) in during(vm, class, sequence)? {
            let effect = StandingEffect {
                class: class_path(vm, pawn_ref, &spawned.class).unwrap_or_default(),
                attached: spawned.attached,
                size_scale: spawned.size_scale,
                ends_at_death: false,
                during: Some(during),
            };
            match effects.iter_mut().find_map(|known| known.also_during(&effect)) {
                Some(during) => during.sequences.push(sequence.clone()),
                None => effects.push(effect),
            }
        }
    }
    Ok(effects)
}

fn run(packages: Vec<(String, Arc<Script>)>, class: &str, sequences: &[String]) -> Result<ScriptEffects, Error> {
    let mut vm = Vm::load_classes(packages, &[class, CONTROLLER, EMITTER, PARTICLES]);
    let Some(pawn) = vm.by_path.get(class).copied() else { return Ok(ScriptEffects::default()) };
    let mut standing = standing(&mut vm, class, pawn)?;
    standing.extend(by_animation(&mut vm, class, pawn, sequences)?);
    let low = at_death(&mut vm, class, 0.0)?;
    let high = at_death(&mut vm, class, 1.0)?;
    let death = low.into_iter().zip(high).filter_map(|(low, high)| {
        Some(DeathEffect {
            class: class_path(&vm, pawn, &low.class)?,
            delay: low.delay,
            location: Offset::between(low.location, high.location),
            pre_pivot: Offset::between(low.pre_pivot, high.pre_pivot),
            relative_trail: low.relative_trail.zip(high.relative_trail).map(|(low, high)| Offset::between(low, high)),
        })
    });
    Ok(ScriptEffects { standing, death: death.collect() })
}

/// Most classes have no script of their own for these events; they cost a look at the names in their package.
/// `sequences` are the animations of the mesh, in lower case.
pub fn script_effects(client: &mut Client, class: &str, sequences: &[String]) -> Result<ScriptEffects, AssetError> {
    let animated = client.scripted_classes(class, &BASES, &["AnimBegin"])?.is_some();
    let events = [&SPAWN_EVENTS[..], &DEATH_EVENTS, &["AnimBegin"]].concat();
    let Some(classes) = client.scripted_classes(class, &BASES, &events)? else { return Ok(ScriptEffects::default()) };
    let names = classes.iter().filter_map(|class| Some(class.split_once('.')?.0.to_ascii_lowercase()));
    let packages = names.collect::<BTreeSet<_>>().into_iter().map(|name| Ok((name.clone(), client.script(&name)?)));
    let packages = packages.collect::<Result<_, AssetError>>()?;
    let sequences = if animated { sequences } else { &[] };
    let effects = run(packages, &class.to_ascii_lowercase(), sequences)
        .map_err(|error| AssetError::Package(format!("{class}: {error}")))?;
    let mut standing = Vec::with_capacity(effects.standing.len());
    for effect in effects.standing {
        match client.class_is_a(&effect.class, "Engine.Emitter") {
            Ok(true) => standing.push(effect),
            Err(error) if killer_platform::deferred_io::blocked() => return Err(error),
            _ => {}
        }
    }
    Ok(ScriptEffects { standing, ..effects })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Written against the script text of the Interlude client.
    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn the_scripts_say_what_a_death_shows_and_when_and_where() {
        let root = std::path::PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        let mut shown = |class: &str| script_effects(&mut client, class, &[]).unwrap().death;
        let below = Offset { fixed: Vec3::ZERO, per_height: Vec3::NEG_Z };
        let simple = |class: &str| DeathEffect {
            class: format!("LineageEffect.{class}"),
            delay: 0.0,
            location: Offset::default(),
            pre_pivot: below,
            relative_trail: None,
        };
        assert_eq!(shown("LineageMonster.mimic_even"), [simple("e_u303_mimic_5even")]);
        assert_eq!(shown("LineageMonster2.tomb_guard_a"), [simple("e_u511_a")]);
        assert_eq!(shown("LineageMonster.antaras"), []);
        assert_eq!(shown("LineageWarrior.MFighter"), []);
        let falls = shown("LineageMonster2.anakim");
        let [fall] = &falls[..] else { panic!("{falls:?}") };
        assert_eq!(fall.class, "LineageEffect.e_u084_a");
        assert!((fall.delay - 1.5).abs() <= TICK, "{}", fall.delay);
        assert_eq!(fall.relative_trail.map(|trail| trail.at(50.0)), Some(Vec3::new(-20.0, 0.0, -50.0)));
        // the sparks of its body come in life too
        let falls = shown("LineageMonster.baium");
        let [fall, wait] = &falls[..] else { panic!("{falls:?}") };
        assert_eq!([&fall.class, &wait.class], ["LineageEffect.e_u070_a", "LineageEffect.e_u070_b"]);
        assert!((fall.delay - 7.0).abs() <= 2.0 * TICK && (wait.delay - fall.delay - 6.0).abs() < 1e-3);
        assert_eq!([fall.location, wait.location], [below; 2]);

        let mut npcs = BTreeMap::new();
        for npc in client.tables().unwrap().npcgrp.iter() {
            *npcs.entry(npc.class.clone()).or_insert(0) += 1;
        }
        npcs.retain(|class, _| script_effects(&mut client, class, &[]).is_ok_and(|effects| !effects.death.is_empty()));
        assert_eq!(npcs.values().sum::<i32>(), 36);
        assert!(script_effects(&mut client, "LineageNone.nobody", &[]).is_err(), "a package that is not there");
    }

    /// Written against the script text of the Interlude client.
    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn the_scripts_say_what_stands_on_a_pawn_and_where() {
        let root = std::path::PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        let mut standing = |class: &str| script_effects(&mut client, class, &[]).unwrap().standing;
        let on = |class: &str, bone: &str, location, rotation| StandingEffect {
            class: format!("LineageEffect.{class}"),
            attached: Some(Attached { bone: Bone::Name(bone.into()), location, rotation }),
            ..Default::default()
        };
        let eye = |class, z| on(class, "Bone02", Vec3::new(65.0, 20.0, z), [0; 3]);
        assert_eq!(standing("LineageMonster.antaras"), [eye("e_u045_l", 44.0), eye("e_u045_r", -44.0)]);
        let halo = on("e_u062_aura", "Bip01 Neck", Vec3::new(0.0, 10.0, 0.0), [0, -11000, 16384]);
        assert_eq!(standing("LineageMonster.baium"), [halo]);
        let bones = standing("LineageMonster2.anakim").into_iter().filter_map(|effect| match effect.attached?.bone {
            Bone::Index(index) => Some(index),
            Bone::Name(_) => None,
        });
        assert_eq!(bones.collect::<Vec<_>>(), (56..64).collect::<Vec<_>>());
        let altar = standing("LineageNPCEV.trioll_altar");
        let [altar] = &altar[..] else { panic!("{altar:?}") };
        assert_eq!((altar.class.as_str(), altar.size_scale, altar.ends_at_death), ("Lineageeffect.trioll_altar", Some(0.15), true));
        assert_eq!(standing("LineageWarrior.MFighter"), []);
        assert_eq!(standing("LineageMonster.gremlin"), []);
    }

    /// Written against the script text of the Interlude client.
    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn the_scripts_say_with_which_animations_an_effect_is_there() {
        let root = std::path::PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        let sequences = ["wait", "atkwait", "run", "atk01", "spatk03", "death", "deathwait"].map(String::from);
        let mut shown = |class: &str| {
            let standing = script_effects(&mut client, class, &sequences).unwrap().standing;
            let shown = standing.into_iter().filter_map(|effect| {
                let During { sequences, delay, again } = effect.during?;
                assert_eq!(again, effect.class.ends_with("clamp_ca"), "{}", effect.class);
                let class = effect.class.split_once('.')?.1.to_owned();
                Some((class, effect.attached.map(|attached| attached.bone), sequences.join(" "), delay))
            });
            shown.collect::<Vec<_>>()
        };
        let on = |class: &str, bone: &str, sequences: &str| {
            (class.to_owned(), Some(Bone::Name(bone.into())), sequences.to_owned(), 0.0)
        };
        let scout = shown("LineageMonster3.golem_microscout");
        for bone in ["Dummy14", "Dummy15"] {
            assert!(scout.contains(&on("bo_golem_smoke_f", bone, "wait")), "{scout:?}");
            let others = "atkwait run atk01 spatk03 death deathwait";
            assert!(scout.contains(&on("bo_golem_smoke_e", bone, others)), "{scout:?}");
        }
        assert_eq!(scout.len(), 4);
        let blaster = shown("LineageMonster3.self_blaster");
        assert_eq!(blaster[0], on("rm_self_blaster_body_a", "Bone54", "wait atkwait run atk01 spatk03"));
        assert_eq!(blaster.len(), 3);
        // the sparks come at random and no animation ends them
        let baium: BTreeSet<_> = shown("LineageMonster.baium").into_iter().map(|effect| (effect.0, effect.2)).collect();
        let fighting = |class: &str| (class.to_owned(), "atkwait atk01 spatk03 death".to_owned());
        assert_eq!(baium, ["e_u062_lhand", "e_u062_onaura", "e_u062_rhand"].map(fighting).into());
        let spirit = shown("LineageMonster3.portrait_spirit");
        assert_eq!(spirit, [("mb_frintessa_ghost_clamp_ca".to_owned(), None, "spatk03".to_owned(), 0.0)]);
        let golem = shown("LineageMonster3.chaos_golem");
        assert_eq!(golem.len(), 5, "{golem:?}");
        assert!(golem.iter().any(|effect| effect.2 == "deathwait" && (effect.3 - 2.0).abs() < 0.11), "{golem:?}");
    }

    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn a_script_that_does_not_end_is_given_up() {
        let root = std::path::PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        let names = ["core", "engine", "lineagewarrior", "lineagemonster"];
        let packages = names.map(|name| (name.to_owned(), client.script(name).unwrap())).into();
        let class = "lineagemonster.baium";
        let mut vm = Vm::load_classes(packages, &[class, CONTROLLER, EMITTER, PARTICLES]);
        let (pawn, mut host) = new_pawn(&mut vm, class, 0.0, true).unwrap();
        assert!(tick(&mut vm, &mut host, pawn, 1.0).is_ok());
        host.steps = MAX_STEPS;
        assert!(event(&mut vm, &mut host, pawn, "NotifyDie", Vec::new()).is_err());
    }
}
