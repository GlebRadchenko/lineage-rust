//! The effects that the script of a pawn class spawns when the pawn dies (`NotifyDie`, and `Tick` after it).
//!
//! The script runs once, when the first pawn of the class is loaded, against a host that writes down what it spawns and
//! where it puts it. So the class, the time and the place come from the client that is open, also for classes a server
//! has added.

use crate::client::{AssetError, Client};
use glam::Vec3;
use l2_uscript::vm::{Error, GlobalRef, Host, ObjId, Value, Vm};
use l2_uscript::{ObjectRef, Script};
use std::collections::BTreeSet;

/// A script is followed for this long after the death. The last effect of a retail client starts after 13 seconds.
const SECONDS_AFTER_DEATH: f32 = 20.0;
const TICK: f32 = 0.1;
/// All events of one pawn together may take this many steps of the script machine.
const MAX_STEPS: usize = 1_000_000;
/// No retail script spawns more than nine effects at once.
const EMITTERS: usize = 32;

const EVENTS: [&str; 2] = ["NotifyDie", "Tick"];
const PAWN: &str = "Engine.Pawn";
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

struct Spawned {
    emitter: ObjId,
    class: String,
    location: Vec3,
    time: f32,
}

#[derive(Default)]
struct Recorder {
    /// The actors that `Spawn` hands out.
    emitters: Vec<ObjId>,
    spawned: Vec<Spawned>,
    time: f32,
    steps: usize,
}

impl Host for Recorder {
    fn call_native(&mut self, _: &str, function: &str, _: Option<&Value>, args: &mut [Value]) -> Result<Value, Error> {
        if function != "Spawn" {
            return Ok(Value::None);
        }
        let (Some(class), Some(emitter)) = (args.first(), self.emitters.pop()) else { return Ok(Value::None) };
        let location = args.get(3).map_or(Vec3::ZERO, |location| location.xyz().into());
        self.spawned.push(Spawned { emitter, class: class.as_name(), location, time: self.time });
        Ok(Value::Object(emitter))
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

fn tick(vm: &mut Vm, host: &mut Recorder, pawn: ObjId) -> Result<(), Error> {
    while host.time < SECONDS_AFTER_DEATH && !host.emitters.is_empty() {
        host.time += TICK;
        event(vm, host, pawn, "Tick", vec![Value::Float(TICK)])?;
    }
    Ok(())
}

/// What a dead pawn shows and a living one does not.
fn at_death(vm: &mut Vm, class: &str, height: f32) -> Result<Vec<Placed>, Error> {
    let (pawn, mut alive) = new_pawn(vm, class, height, false)?;
    tick(vm, &mut alive, pawn)?;
    let (pawn, mut host) = new_pawn(vm, class, height, true)?;
    event(vm, &mut host, pawn, "NotifyDie", Vec::new())?;
    tick(vm, &mut host, pawn)?;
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
    let package = &vm.packages[pawn.package].script.package;
    let import = package.imports().iter().enumerate().find(|(_, import)| {
        package.name(import.class_name) == "Class" && package.name(import.name).eq_ignore_ascii_case(name)
    });
    import.map(|(index, _)| package.object_path(ObjectRef::Import(index)))
}

fn run(packages: Vec<(String, Script)>, class: &str) -> Result<Vec<DeathEffect>, Error> {
    let mut vm = Vm::load_classes(packages, &[class, CONTROLLER, EMITTER, PARTICLES]);
    let low = at_death(&mut vm, class, 0.0)?;
    let high = at_death(&mut vm, class, 1.0)?;
    let Some(pawn) = vm.by_path.get(class).copied() else { return Ok(Vec::new()) };
    let effects = low.into_iter().zip(high).filter_map(|(low, high)| {
        Some(DeathEffect {
            class: class_path(&vm, pawn, &low.class)?,
            delay: low.delay,
            location: Offset::between(low.location, high.location),
            pre_pivot: Offset::between(low.pre_pivot, high.pre_pivot),
            relative_trail: low.relative_trail.zip(high.relative_trail).map(|(low, high)| Offset::between(low, high)),
        })
    });
    Ok(effects.collect())
}

/// Most classes have no script of their own for these events; they cost a look at the names in their package.
pub fn death_effects(client: &mut Client, class: &str) -> Result<Vec<DeathEffect>, AssetError> {
    let Some(classes) = client.scripted_classes(class, PAWN, &EVENTS)? else { return Ok(Vec::new()) };
    let own = classes.iter().filter_map(|class| Some(class.split_once('.')?.0.to_ascii_lowercase()));
    let names: BTreeSet<String> = own.chain(["core".to_owned(), "engine".to_owned()]).collect();
    let packages = names.into_iter().map(|name| Ok((name.clone(), client.script(&name)?)));
    let packages = packages.collect::<Result<_, AssetError>>()?;
    run(packages, &class.to_ascii_lowercase()).map_err(|error| AssetError::Package(format!("{class}: {error}")))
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
        let mut shown = |class: &str| death_effects(&mut client, class).unwrap();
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
        npcs.retain(|class, _| death_effects(&mut client, class).is_ok_and(|effects| !effects.is_empty()));
        assert_eq!(npcs.values().sum::<i32>(), 36);
        assert!(death_effects(&mut client, "LineageNone.nobody").is_err(), "a package that is not there");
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
        assert!(tick(&mut vm, &mut host, pawn).is_ok());
        host.steps = MAX_STEPS;
        assert!(event(&mut vm, &mut host, pawn, "NotifyDie", Vec::new()).is_err());
    }
}
