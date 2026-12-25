use crate::characters::{self, AppearanceKey, CharacterCache, TransientSpawn};
use killer_assets::{projectile::Projectile, characters::CharacterMesh, client::Client, options::ClientOptions, pawn::PawnEffect, pawn_script::DeathEffect, scene::emitters::EmitterAsset, textures::{BankSource, TextureBank}};
use killer_render::renderer::{Renderer, EffectId, EffectPlacement};
use killer_render::skinned::{CharacterId, CharacterInstance};
use killer_world::World;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct Effects {
    weapons: HashMap<(i32, usize), (AppearanceKey, u32, EffectId)>,
    /// The NPCs with an effect at their death that were alive in the last frame.
    living: HashSet<i32>,
    active: HashMap<u64, EffectId>,
    spawned: HashMap<u64, TransientSpawn>,
    respawn: Vec<TransientSpawn>,
    loose: Vec<EffectId>,
    cubics: HashMap<(i32, usize), Cubic>,
    cubic_time: f32,
    /// Cast-phase effects standing in the world, with their (caster, skill): removed when the cast ends.
    cast_loose: Vec<(i32, i32, EffectId)>,
    /// The same for those trailing a pawn, by the handle of their transient. `clear` keeps the list: the transients come
    /// back under the same handles and still have to go when the cast ends.
    cast_trailing: Vec<(i32, i32, u64)>,
    camera: Vec<EffectId>,
    viewer: Option<(glam::Vec3, [i32; 3], u8)>,
    pub assets: HashMap<String, Option<EmitterAsset>>,
    trailer: HashMap<String, killer_assets::client::TrailerClass>,
    flying: HashMap<String, bool>,
    flights: Vec<Flight>,
    arrow_meshes: HashMap<i32, Option<ArrowMesh>>,
    arrow_bank: TextureBank,
    arrows: Vec<ArrowFlight>,
    firecrackers: Vec<Firecracker>,
    enter_events: Vec<EffectId>,
    quest_arrow: Option<EffectId>,
    pub bank: TextureBank,
}

pub const BANK_TRIM_BYTES: usize = 128 * 1024 * 1024;

impl Effects {
    pub fn trim_banks(&mut self) -> usize {
        self.bank.trim_over(BANK_TRIM_BYTES) + self.arrow_bank.trim_over(BANK_TRIM_BYTES)
    }
}

const FIRECRACKER_SEED: &str = "LineageEffect.e_u519_fireseed_";
const FIRECRACKER_BOOM: &str = "LineageEffect.e_u519_firecracker_";
const FIRECRACKER_ROCKETS: usize = 8;
const FIRECRACKER_ACCELERATION: f32 = -200.0;
const FIRECRACKER_MAX_RISE: f32 = 4.0;

/// The shows of `UGameEngine::OnFirecracker` (0x104930f0), its second argument 0 to 3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Show {
    /// The one of an event match: 3 to 5 rockets with everything left to chance.
    Random,
    One,
    Two,
    Eight,
}

impl Show {
    /// What the constructor of `FireCrackerAction` (0x1048dcd0) writes over the random rockets: the start in seconds,
    /// the class, the least height and the least speed. Up to 9 comes on top of both.
    fn script(self) -> &'static [(f32, usize, i32, i32)] {
        match self {
            Self::Random => &[],
            Self::One => &[(0.0, 0, 20, 140)],
            Self::Two => &[(0.0, 0, 20, 140), (0.0, 2, 30, 170)],
            Self::Eight => &[
                (1.0, 0, 110, 230),
                (1.5, 2, 130, 170),
                (2.5, 1, 110, 230),
                (3.0, 0, 80, 170),
                (4.0, 3, 110, 170),
                (4.5, 2, 130, 230),
                (5.0, 1, 80, 170),
                (6.0, 3, 110, 170),
            ],
        }
    }
}

struct Rocket {
    start: f32,
    speed: f32,
    ceiling: f32,
    offset: glam::Vec3,
    class: usize,
    rise_from: f32,
    z: f32,
    yaw: i32,
    effect: Option<EffectId>,
    done: bool,
}

struct Firecracker {
    owner: i32,
    origin: Option<glam::Vec3>,
    elapsed: f32,
    count: usize,
    rockets: Vec<Rocket>,
}

impl Firecracker {
    fn new(owner: i32, show: Show, mut rand: impl FnMut() -> i32) -> Self {
        let script = show.script();
        let count = if script.is_empty() { (3 + rand() % 3) as usize } else { script.len() };
        let mut rockets: Vec<_> = (0..FIRECRACKER_ROCKETS)
            .map(|_| {
                let start = (rand() % 5) as f32 * 0.4;
                let speed = (rand() % 50 + 200) as f32;
                let ceiling = (rand() % 15 + 20) as f32 * 4.5;
                let x = ((rand() % 7) * 8 - 24) as f32;
                let y = ((rand() % 7) * 8 - 24) as f32;
                let class = (rand() % 4) as usize;
                Rocket { start, speed, ceiling, offset: glam::Vec3::new(x, y, 0.0), class, rise_from: 0.0, z: 0.0, yaw: 0, effect: None, done: false }
            })
            .collect();
        for (rocket, &(start, class, ceiling, speed)) in rockets.iter_mut().zip(script) {
            (rocket.start, rocket.class) = (start, class);
            rocket.ceiling = (rand() % 10 + ceiling) as f32;
            rocket.speed = (rand() % 10 + speed) as f32;
            if show != Show::Eight {
                rocket.offset = glam::Vec3::ZERO;
            }
        }
        Self { owner, origin: None, elapsed: 0.0, count, rockets }
    }

    fn remove_rockets(&self, renderer: &mut Renderer) {
        for effect in self.rockets.iter().filter_map(|rocket| rocket.effect) {
            renderer.remove_effect(effect);
        }
    }
}

const ARROW_CLASS: &str = "LineageEffect.NArrow";

struct Cubic {
    id: u16,
    effect: EffectId,
}

/// The gap between the pawn and the circle its cubics fly on, in world units.
const CUBIC_ORBIT_GAP: f32 = 12.0;
/// In radians per second.
const CUBIC_ORBIT_SPEED: f32 = 1.15;
/// Above the middle of the pawn, as a part of its collision height.
const CUBIC_HEIGHT: f32 = 0.72;
const CUBIC_BOB_HEIGHT: f32 = 2.5;
/// In radians per second.
const CUBIC_BOB_SPEED: f32 = 2.4;

/// The class of a cubic by the ids of the server (`Cubic.java`: storm, vampiric, life, viper, poltergeist, binding,
/// aqua, spark, attract). `NCubics` has one type for all that cast debuffs, and `s_u013_b` is its class.
fn cubic_class(id: u16) -> Option<&'static str> {
    Some(match id {
        1 => "LineageEffect.s_u013_a",
        2 => "LineageEffect.s_u013_d",
        3 => "LineageEffect.s_u013_c",
        4 => "LineageEffect.s_u013_e",
        5..=8 => "LineageEffect.s_u013_b",
        9 => "LineageEffect.e_u096_cubic",
        _ => return None,
    })
}

/// "Cubic cast effect" in the source of the class.
const CUBIC_CAST_CLASS: &str = "LineageEffect.s_u013_x";

/// The cubic that uses a skill (`stats/cubics` of the server).
pub fn cubic_of_skill(skill_id: i32) -> Option<u16> {
    Some(match skill_id {
        4049 => 1,
        4050 => 2,
        4051 => 3,
        4052 => 4,
        4053..=4055 => 5,
        4164 => 6,
        4165 => 7,
        4166 => 8,
        5115 | 5116 => 9,
        _ => return None,
    })
}

/// The projectile of the storm and of the aqua cubic. The C4 engine gives their skills the explosion of Wind Strike and
/// of Ice Dagger; the skills with these explosions shoot these classes.
fn cubic_shot(skill_id: i32) -> Option<&'static str> {
    match skill_id {
        4049 => Some("LineageEffect.m_u000_c"),
        4165 => Some("LineageEffect.m_u037_d"),
        _ => None,
    }
}

/// The cubics of a pawn share one circle around it, evenly spaced.
fn cubic_location(owner: &killer_world::Entity, slot: usize, time: f32) -> glam::Vec3 {
    let share = std::f32::consts::TAU * slot as f32 / owner.cubics.len() as f32;
    let radius = owner.collision_radius + CUBIC_ORBIT_GAP;
    let (sin, cos) = (time * CUBIC_ORBIT_SPEED + share).sin_cos();
    let height = owner.collision_height * CUBIC_HEIGHT + (time * CUBIC_BOB_SPEED + share).sin() * CUBIC_BOB_HEIGHT;
    owner.position + glam::Vec3::new(cos * radius, sin * radius, height)
}

struct ArrowMesh {
    id: CharacterId,
    mesh: CharacterMesh,
}

fn arrow_instance(
    arrow: &ArrowMesh,
    position: glam::Vec3,
    rotation: [i32; 3],
    scale: f32,
    view: &impl crate::items::Geometry,
) -> CharacterInstance {
    use killer_assets::scene::actor_lighting::{Bounds, Query};
    let world = killer_assets::collision::transform::actor(
        ue2_level::Placement { location: position.to_array(), rotation },
        [scale, 1.0, 1.0],
        [0.0; 3],
    ) * arrow.mesh.local;
    let bounds = Bounds::transformed(arrow.mesh.bounding_box, world);
    let center = world.transform_point3(glam::Vec3::from_slice(&arrow.mesh.bounding_sphere[..3]));
    let radius = arrow.mesh.bounding_sphere[3] * arrow.mesh.scale.abs().max_element();
    let lighting = view.actor_lighting(Query { position, center, radius, bounds });
    CharacterInstance {
        overlay: [0.0; 4],
        actor_id: 0,
        actor_position: position,
        collision_height: 0.0,
        shadow_caster: false,
        light_sphere: [center.x, center.y, center.z, radius],
        mesh: arrow.id,
        world,
        palette: vec![glam::Mat4::IDENTITY; arrow.mesh.bones.len()].into(),
        zone: view.zone_at(position),
        lights: lighting.lights,
        pawn_lights: Vec::new(),
        ambient: lighting.ambient,
        sun_affect: lighting.sun_affect,
    }
}

struct ArrowFlight {
    item: i32,
    projectile: Projectile,
    attacker: i32,
    light: bool,
    victim: i32,
    scale: f32,
    effects: Vec<crate::characters::WorldSpawn>,
    launched: bool,
    hit: killer_world::anim::Hit,
    victim_pawn: bool,
    curvature: i32,
}

pub(crate) const PROJECTILE_BASE: &str = "Engine.NProjectile";
const PROJECTILE_DEFAULT_ACC_SPEED: f32 = 10.0;
/// The drain orbs: spawned on the victim with the caster as owner, so they fly back to the caster.
const MOVER_PROJECTILES: [&str; 3] = ["LineageEffect.m_u003_b", "LineageEffect.s_u019_c", "LineageEffect.s_u020_c"];

struct Flight {
    projectile: Projectile,
    effect: EffectId,
    shot: crate::characters::ProjectileSpawn,
    target: i32,
    explodes: bool,
    zone: u8,
    launched: bool,
    /// The arrow of a bow skill; its class has a mesh and no emitters.
    arrow: Option<i32>,
}

/// The classes with `bRelativeTrail` that `APawn::SkillEffectInit` (0x104f2ed0) puts in front of the caster, and how many
/// of its collision radii away (`RelativeTrailOffset.X`, Engine.dll 0x104f43e3-0x104fa564). The others stand on it.
const RELATIVE_TRAILS: [(&str, f32); 8] = [
    ("LineageEffect.m_u000_b", 1.0),
    ("LineageEffect.m_u024_a", 2.0),
    ("LineageEffect.m_u025_a", 2.0),
    ("LineageEffect.m_u027_a", 2.0),
    ("LineageEffect.m_u028_a", 2.0),
    ("LineageEffect.m_u034_a", 2.0),
    ("LineageEffect.m_u039_b", 1.0),
    ("LineageEffect.m_u800_a", 2.0),
];

/// How `AActor::physTrailer` (0x10638c80) carries an emitter after its owner. A `bRelativeTrail` class takes
/// `RelativeTrailOffset`, turned with the owner, in place of `TrailerPrePivot`. The rotation is that of any trailer.
pub fn owner_follow(class: &str, trailer: killer_assets::client::TrailerClass, pre_pivot: glam::Vec3, rotation: [i32; 3]) -> characters::OwnerFollow {
    let ahead = RELATIVE_TRAILS.iter().find(|(name, _)| trailer.relative_trail && name.eq_ignore_ascii_case(class));
    characters::OwnerFollow {
        pre_pivot: (trailer.pre_pivot && !trailer.relative_trail).then_some(pre_pivot),
        rotation: (!trailer.same_rotation).then_some(rotation),
        radii_ahead: ahead.map_or(0.0, |(_, radii)| *radii),
        turned: false,
    }
}

fn flight_course(class: &str, shot: &crate::characters::ProjectileSpawn) -> (i32, bool) {
    if MOVER_PROJECTILES.iter().any(|mover| mover.eq_ignore_ascii_case(class)) { (shot.caster, false) } else { (shot.target, true) }
}

fn target_point(cache: &CharacterCache, world: &World, object_id: i32) -> Option<glam::Vec3> {
    cache.effect_target(object_id).or_else(|| {
        let entity = world.me.iter().find(|me| me.object_id == object_id).or_else(|| world.entities.get(&object_id))?;
        Some(entity.position + glam::Vec3::Z * (entity.collision_height * 0.5))
    })
}

/// Where a projectile goes: to its target, or to the last place of a target that is gone. `Tick` of `NArrow` leaves
/// `LastTargetLocation` alone without a `TargetActor`.
fn course_point(cache: &CharacterCache, world: &World, target: i32, projectile: &Projectile, launched: bool) -> Option<glam::Vec3> {
    target_point(cache, world, target).or(launched.then_some(projectile.target))
}

impl Effects {
    pub fn arrow_instances(&self, cache: &CharacterCache, view: &impl crate::items::Geometry) -> Vec<CharacterInstance> {
        let nocked = cache.nocked_arrows().iter().map(|arrow| (arrow.model.item, arrow.location, arrow.rotation, arrow.scale));
        let flying = self.arrows.iter().filter(|flight| flight.launched);
        let skills = self.flights.iter().filter(|flight| flight.launched);
        nocked
            .chain(flying.map(|flight| (flight.item, flight.projectile.location, flight.projectile.rotation, flight.scale)))
            .chain(skills.filter_map(|flight| Some((flight.arrow?, flight.projectile.location, flight.projectile.rotation, 1.0))))
            .filter_map(|(item, location, rotation, scale)| {
                let arrow = self.arrow_meshes.get(&item)?.as_ref()?;
                Some(arrow_instance(arrow, location, rotation, scale, view))
            })
            .collect()
    }

    fn load_arrow_mesh(&mut self, renderer: &mut Renderer, client: &mut Client, model: &characters::ArrowModel) {
        if self.arrow_meshes.contains_key(&model.item) {
            return;
        }
        let part = killer_assets::pawn::Part::new(&model.mesh, model.texture.iter().cloned().collect());
        let loaded = killer_assets::characters::load_part(client, &part).map(|mesh| {
            let id = renderer.upload_character(&mesh, &mut BankSource { bank: &mut self.arrow_bank, catalog: client.catalog() });
            ArrowMesh { id, mesh }
        });
        log::info!("arrow item {:#x}: mesh {} texture {:?} loaded={}", model.item, model.mesh, model.texture, loaded.is_some());
        self.arrow_meshes.insert(model.item, loaded);
    }

    fn spawn_arrows(&mut self, renderer: &mut Renderer, cache: &mut CharacterCache, client: &mut Client) {
        for arrow in cache.nocked_arrows() {
            self.load_arrow_mesh(renderer, client, &arrow.model);
        }
        let spawns = cache.take_arrow_spawns();
        if spawns.is_empty() {
            return;
        }
        for spawn in &spawns {
            let Some(model) = &spawn.model else {
                log::warn!("arrow of {}: the item has no model", spawn.attacker);
                continue;
            };
            self.load_arrow_mesh(renderer, client, model);
        }
        let acc_speed = client
            .class_float_defaults(ARROW_CLASS, &["AccSpeed"])
            .ok()
            .and_then(|defaults| defaults.get("AccSpeed").copied())
            .unwrap_or(PROJECTILE_DEFAULT_ACC_SPEED);
        let directional = client
            .class_boolean_defaults(ARROW_CLASS, &["bDirectional"])
            .ok()
            .and_then(|defaults| defaults.get("bDirectional").copied())
            .unwrap_or(false);
        for spawn in spawns {
            let item = spawn.model.as_ref().map(|model| model.item);
            if !item.is_some_and(|item| matches!(self.arrow_meshes.get(&item), Some(Some(_)))) {
                for effect in spawn.effects {
                    cache.push_world_spawn(effect);
                }
                cache.push_arrow_impact(spawn.victim, spawn.hit);
                if spawn.victim_pawn && characters::arrow_damage_act(spawn.hit, true) {
                    cache.attacked(spawn.victim);
                }
                continue;
            }
            self.arrows.push(ArrowFlight {
                item: item.unwrap_or_default(),
                projectile: Projectile::new(spawn.start, [0; 3], acc_speed, directional),
                attacker: spawn.attacker,
                light: spawn.light,
                victim: spawn.victim,
                scale: spawn.scale,
                effects: spawn.effects,
                launched: false,
                hit: spawn.hit,
                victim_pawn: spawn.victim_pawn,
                curvature: spawn.curvature,
            });
        }
    }

    fn fly_arrows(&mut self, cache: &mut CharacterCache, world: &World, dt: f32) {
        let mut arrived = Vec::new();
        let mut lights = Vec::new();
        let mut struck = Vec::new();
        let mut impacts = Vec::new();
        self.arrows.retain_mut(|flight| {
            let Some(point) = course_point(cache, world, flight.victim, &flight.projectile, flight.launched) else { return false };
            if !flight.launched {
                if flight.curvature > 0 {
                    flight.projectile.prepare_interpolation(flight.curvature, point - flight.projectile.location);
                }
                flight.projectile.launch(point);
                flight.launched = true;
            }
            if flight.projectile.tick(dt, point).is_some() {
                impacts.push((flight.attacker, flight.victim, flight.hit));
                arrived.append(&mut flight.effects);
                if flight.victim_pawn {
                    struck.push((flight.attacker, flight.victim, flight.hit));
                }
                if flight.light {
                    lights.push((flight.attacker, flight.victim));
                }
                return false;
            }
            true
        });
        for effect in arrived {
            cache.push_world_spawn(effect);
        }
        let find = |id: i32| world.me.iter().find(|me| me.object_id == id).or_else(|| world.entities.get(&id));
        for (attacker, victim, hit) in impacts {
            if find(attacker).is_some_and(|entity| characters::is_pawn(&entity.kind)) {
                cache.push_arrow_impact(victim, hit);
            }
        }
        for (attacker, victim, hit) in struck {
            let attacker_pawn = find(attacker).is_some_and(|entity| characters::is_pawn(&entity.kind));
            if characters::arrow_damage_act(hit, attacker_pawn) {
                cache.attacked(victim);
            }
        }
        for (attacker, victim) in lights {
            let (Some(attacker), Some(victim)) = (find(attacker), find(victim)) else { continue };
            if characters::is_pawn(&attacker.kind) && characters::is_pawn(&victim.kind) {
                characters::add_hit_light(cache.pawn_lights_mut(victim.object_id), attacker.position, victim.position, victim.collision_radius);
            }
        }
    }

    pub fn fly(&mut self, renderer: &mut Renderer, cache: &mut CharacterCache, world: &World, dt: f32) {
        self.cubic_time += dt;
        self.fly_arrows(cache, world, dt);
        let mut arrivals = Vec::new();
        self.flights.retain_mut(|flight| {
            let Some(point) = course_point(cache, world, flight.target, &flight.projectile, flight.launched) else {
                renderer.remove_effect(flight.effect);
                return false;
            };
            if !flight.launched {
                flight.projectile.launch(point);
                flight.launched = true;
            }
            let hit = flight.projectile.tick(dt, point);
            renderer.place_effect(
                flight.effect,
                EffectPlacement { location: flight.projectile.location, rotation: flight.projectile.rotation, zone: flight.zone, visible: true },
            );
            if let Some(hit) = &hit
                && flight.explodes
            {
                arrivals.push(crate::characters::Arrival { shot: flight.shot.clone(), location: flight.projectile.location, rotation: flight.projectile.rotation, normal: hit.normal });
            }
            if hit.is_some() || renderer.effect_finished(flight.effect) {
                renderer.remove_effect(flight.effect);
                return false;
            }
            true
        });
        for arrival in arrivals {
            cache.push_arrival(arrival);
        }
    }

    fn firecracker_asset(&mut self, client: &mut Client, options: &ClientOptions, class: &str) -> Option<EmitterAsset> {
        self.assets
            .entry(class.to_owned())
            .or_insert_with(|| client.emitter_class(class).map(|emitter| killer_assets::scene::emitters::effect_asset(client, &emitter, options)))
            .clone()
    }

    pub fn firecrackers(&mut self, renderer: &mut Renderer, cache: &mut CharacterCache, client: &mut Client, world: &mut World, options: &ClientOptions, dt: f32) {
        self.start_firecrackers(cache, client, world, options);
        self.launch_firecrackers(renderer, cache, client, world, dt);
    }

    pub fn enter_events(&mut self, renderer: &mut Renderer, client: &mut Client, world: &mut World, options: &ClientOptions) {
        self.enter_events.retain(|id| {
            let finished = renderer.effect_finished(*id);
            if finished {
                renderer.remove_effect(*id);
            }
            !finished
        });
        for spawn in world.effects.take_enter_effects() {
            let Some(mut asset) = self.firecracker_asset(client, options, &spawn.class) else { continue };
            killer_assets::weapon_effects::set_size_scale(&mut asset.definition, spawn.scale);
            let id = renderer.add_effect(&asset, &mut killer_assets::textures::BankSource { bank: &mut self.bank, catalog: client.catalog() });
            renderer.place_effect(id, EffectPlacement { location: glam::Vec3::from(spawn.location), rotation: [0, spawn.yaw, 0], zone: 0, visible: true });
            self.enter_events.push(id);
        }
    }

    fn start_firecrackers(&mut self, cache: &mut CharacterCache, client: &mut Client, world: &mut World, options: &ClientOptions) {
        let matches = world.effects.take_firecrackers().into_iter().map(|owner| (owner, Show::Random));
        for (owner, show) in matches.chain(cache.take_fireworks()) {
            let classes = (0..4).all(|i| {
                self.firecracker_asset(client, options, &format!("{FIRECRACKER_SEED}{i}")).is_some()
                    && self.firecracker_asset(client, options, &format!("{FIRECRACKER_BOOM}{i}")).is_some()
            });
            if classes && world.entity(owner).is_some() {
                self.firecrackers.push(Firecracker::new(owner, show, || cache.crt_rand()));
            }
        }
    }

    fn launch_firecrackers(&mut self, renderer: &mut Renderer, cache: &mut CharacterCache, client: &mut Client, world: &World, dt: f32) {
        let mut firecrackers = std::mem::take(&mut self.firecrackers);
        firecrackers.retain_mut(|show| {
            let Some(owner) = world.me.as_ref().filter(|me| me.object_id == show.owner).or_else(|| world.entity(show.owner)) else {
                show.remove_rockets(renderer);
                return false;
            };
            let origin = *show.origin.get_or_insert(owner.position);
            let height = owner.collision_height;
            show.elapsed += dt;
            for rocket in show.rockets.iter_mut().take(show.count).filter(|rocket| !rocket.done) {
                match rocket.effect {
                    None if show.elapsed >= rocket.start => {
                        let position = origin + rocket.offset;
                        let Some(asset) = self.assets.get(&format!("{FIRECRACKER_SEED}{}", rocket.class)).cloned().flatten() else {
                            rocket.done = true;
                            continue;
                        };
                        let id = renderer.add_effect(&asset, &mut killer_assets::textures::BankSource { bank: &mut self.bank, catalog: client.catalog() });
                        let yaw = cache.crt_rand() & 0xffff;
                        rocket.yaw = yaw;
                        rocket.rise_from = position.z + height;
                        rocket.z = position.z;
                        rocket.ceiling += rocket.rise_from;
                        renderer.place_effect(id, EffectPlacement { location: position, rotation: [0, yaw, 0], zone: 0, visible: true });
                        rocket.effect = Some(id);
                    }
                    Some(id) => {
                        let t = show.elapsed - rocket.start;
                        let position = origin + rocket.offset;
                        if rocket.z < rocket.ceiling && FIRECRACKER_ACCELERATION * t + rocket.speed >= 0.0 && t < FIRECRACKER_MAX_RISE {
                            rocket.z = 0.5 * FIRECRACKER_ACCELERATION * t * t + rocket.speed * t + rocket.rise_from;
                            renderer.place_effect(id, EffectPlacement { location: glam::Vec3::new(position.x, position.y, rocket.z), rotation: [0, rocket.yaw, 0], zone: 0, visible: true });
                        } else {
                            renderer.remove_effect(id);
                            if let Some(asset) = self.assets.get(&format!("{FIRECRACKER_BOOM}{}", rocket.class)).cloned().flatten() {
                                let boom = renderer.add_effect(&asset, &mut killer_assets::textures::BankSource { bank: &mut self.bank, catalog: client.catalog() });
                                renderer.place_effect(boom, EffectPlacement { location: glam::Vec3::new(position.x, position.y, rocket.z), rotation: [0, 0, 0], zone: 0, visible: true });
                                self.loose.push(boom);
                            }
                            rocket.done = true;
                        }
                    }
                    None => {}
                }
            }
            !show.rockets.iter().take(show.count).all(|rocket| rocket.done)
        });
        self.firecrackers = firecrackers;
    }

    pub fn sync(&mut self, renderer: &mut Renderer, cache: &mut CharacterCache, client: &mut Client, world: &World, options: &ClientOptions) {
        self.spawn_arrows(renderer, cache, client);
        sync_weapon_effects(renderer, cache, &mut self.weapons, client, world);
        self.cast_cubics(cache, world);
        sync_transients(renderer, cache, self, client, world, options);
        self.sync_cubics(renderer, cache, client, world, options);
    }

    /// The cast effect at the cubic and, for the two that shoot, the projectile from there.
    fn cast_cubics(&self, cache: &mut CharacterCache, world: &World) {
        for cast in cache.take_cubic_casts() {
            let Some(owner) = world.me.iter().find(|me| me.object_id == cast.owner).or_else(|| world.entities.get(&cast.owner)) else { continue };
            let cubic = cubic_of_skill(cast.skill_id);
            let Some(slot) = owner.cubics.iter().position(|&id| Some(id) == cubic) else { continue };
            let location = cubic_location(owner, slot, self.cubic_time);
            let zone = cache.instance_lighting(owner.object_id).map_or(0, |lighting| lighting.zone);
            let mut spawn = |class: &str, projectile| {
                cache.push_world_spawn(characters::WorldSpawn {
                    class: class.to_owned(),
                    location,
                    rotation: [0; 3],
                    zone,
                    modifiers: characters::EffectModifiers::default(),
                    owner: None,
                    projectile,
                    trailer_physics: None,
                    cast: None,
                });
            };
            spawn(CUBIC_CAST_CLASS, None);
            if let Some(class) = cubic_shot(cast.skill_id) {
                let (target, skill_id, level) = (cast.target, cast.skill_id, cast.level);
                spawn(class, Some(characters::ProjectileSpawn { target, caster: cast.owner, skill_id, level, area: Vec::new(), flying_time: None }));
            }
        }
    }

    fn sync_cubics(&mut self, renderer: &mut Renderer, cache: &CharacterCache, client: &mut Client, world: &World, options: &ClientOptions) {
        let mut present = std::collections::HashSet::new();
        for entity in world.me.iter().chain(world.entities.values()) {
            for (slot, &id) in entity.cubics.iter().enumerate() {
                let key = (entity.object_id, slot);
                if self.cubics.get(&key).is_none_or(|cubic| cubic.id != id) {
                    let Some(class) = cubic_class(id) else { continue };
                    let loaded = self.assets.entry(class.to_owned()).or_insert_with(|| {
                        client.emitter_class(class).map(|emitter| killer_assets::scene::emitters::effect_asset(client, &emitter, options))
                    });
                    let Some(asset) = loaded else { continue };
                    let effect = renderer.add_effect(asset, &mut BankSource { bank: &mut self.bank, catalog: client.catalog() });
                    if let Some(old) = self.cubics.insert(key, Cubic { id, effect }) {
                        renderer.remove_effect(old.effect);
                    }
                }
                present.insert(key);
                let zone = cache.instance_lighting(entity.object_id).map_or(0, |lighting| lighting.zone);
                let location = cubic_location(entity, slot, self.cubic_time);
                renderer.place_effect(self.cubics[&key].effect, EffectPlacement { location, rotation: [0; 3], zone, visible: true });
            }
        }
        self.cubics.retain(|key, cubic| {
            let keep = present.contains(key);
            if !keep {
                renderer.remove_effect(cubic.effect);
            }
            keep
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn quest_arrow(&mut self, renderer: &mut Renderer, cache: &mut CharacterCache, client: &mut Client, world: &mut World, options: &ClientOptions, arrow_option: bool, zone: u8) {
        use crate::quest_arrow::{ARRIVAL_CLASS, ARRIVAL_PHYSICS, ARROW_CLASS, Frame, frame};
        let Some(me) = world.me.as_ref().filter(|_| !world.observer.ctrl_observer) else {
            if let Some(id) = self.quest_arrow.take() {
                renderer.remove_effect(id);
            }
            return;
        };
        let target = world.windows.radar.arrow();
        let active = target.is_some() && arrow_option;
        let target = glam::Vec3::from(target.unwrap_or_default());
        let step = frame(active, self.quest_arrow.is_some(), me.position, me.collision_height, target);
        let owner = me.object_id;
        match step {
            Frame::Idle => {}
            Frame::Spawn { location } => {
                if let Some(asset) = self.firecracker_asset(client, options, ARROW_CLASS) {
                    let id = renderer.add_effect(&asset, &mut BankSource { bank: &mut self.bank, catalog: client.catalog() });
                    renderer.place_effect(id, EffectPlacement { location, rotation: [0; 3], zone, visible: true });
                    self.quest_arrow = Some(id);
                }
            }
            Frame::Place { location, rotation, arrived } => {
                if let Some(id) = self.quest_arrow {
                    renderer.place_effect(id, EffectPlacement { location, rotation, zone, visible: true });
                }
                if arrived {
                    world.windows.radar.arrived();
                }
            }
            Frame::Despawn { burst, pre_pivot } => {
                if let Some(id) = self.quest_arrow.take() {
                    renderer.remove_effect(id);
                }
                let same_rotation = self.trailer.entry(ARRIVAL_CLASS.to_owned()).or_insert_with(|| client.trailer_class(ARRIVAL_CLASS).unwrap_or_default()).same_rotation;
                cache.push_world_spawn(characters::WorldSpawn {
                    class: ARRIVAL_CLASS.to_owned(),
                    location: burst,
                    rotation: [0; 3],
                    zone,
                    modifiers: characters::EffectModifiers::default(),
                    owner: Some(characters::OwnerSpawn { object_id: owner, pre_pivot, turned: false }),
                    projectile: None,
                    trailer_physics: Some((ARRIVAL_PHYSICS, true, same_rotation)),
                    cast: None,
                });
            }
        }
    }

    pub fn set_viewer(&mut self, eye: glam::Vec3, rotation: [i32; 3], zone: u8) {
        self.viewer = Some((eye, rotation, zone));
    }

    /// Everything in the air stays behind when the player goes to another place. Without this it would go on to where its
    /// targets were, and the ones shot at the player would follow to the new place.
    pub fn left_the_place(&mut self, renderer: &mut Renderer, cache: &mut CharacterCache) {
        self.drop_flights(renderer);
        cache.drop_projectiles();
    }

    fn drop_flights(&mut self, renderer: &mut Renderer) {
        for flight in self.flights.drain(..) {
            renderer.remove_effect(flight.effect);
        }
        self.arrows.clear();
    }

    /// The effects that the script of a pawn class spawns when the pawn dies. A pawn that is first seen as a body has died
    /// before and shows none.
    pub fn deaths(&mut self, cache: &mut CharacterCache, world: &World, zone_of: impl Fn(glam::Vec3) -> u8) {
        self.living.retain(|id| world.entities.contains_key(id));
        for entity in world.entities.values().filter(|entity| matches!(entity.kind, killer_world::EntityKind::Npc { .. })) {
            let character = characters::entity_key(entity).and_then(|key| cache.get(key));
            let Some(character) = character.filter(|character| !character.death_effects.is_empty()) else { continue };
            if !entity.dead {
                self.living.insert(entity.object_id);
            } else if self.living.remove(&entity.object_id) {
                let zone = zone_of(entity.position);
                let spawn = |effect| death_spawn(effect, entity, zone);
                let spawns: Vec<_> = character.death_effects.iter().map(spawn).collect();
                for spawn in spawns {
                    cache.push_world_spawn(spawn);
                }
            }
        }
    }

    pub fn clear(&mut self, renderer: &mut Renderer) {
        self.drop_flights(renderer);
        for id in self.camera.drain(..) {renderer.remove_effect(id);}
        for (_, (_, _, id)) in self.weapons.drain() {renderer.remove_effect(id);}
        self.living.clear();
        for (handle, id) in self.active.drain() {
            renderer.remove_effect(id);
            if let Some(spawn) = self.spawned.remove(&handle) {
                self.respawn.push(spawn);
            }
        }
        self.spawned.clear();
        for id in self.loose.drain(..) {renderer.remove_effect(id);}
        for (_, cubic) in self.cubics.drain() {renderer.remove_effect(cubic.effect);}
        for (_, _, id) in self.cast_loose.drain(..) {renderer.remove_effect(id);}
        if let Some(id) = self.quest_arrow.take() {renderer.remove_effect(id);}
        for id in self.enter_events.drain(..) {
            renderer.remove_effect(id);
        }
        for show in self.firecrackers.drain(..) {
            show.remove_rockets(renderer);
        }
        self.assets.clear();
        self.bank=TextureBank::new();
    }

    fn stop_cast(&mut self, renderer: &mut Renderer, cache: &mut CharacterCache, stopped: i32) {
        self.cast_trailing.retain(|&(caster, _, handle)| {
            if caster == stopped {
                cache.forget_transient(handle);
            }
            caster != stopped
        });
        self.cast_loose.retain(|&(caster, _, id)| {
            if caster == stopped {
                renderer.remove_effect(id);
            }
            caster != stopped
        });
    }
}

fn death_spawn(effect: &DeathEffect, entity: &killer_world::Entity, zone: u8) -> characters::WorldSpawn {
    let height = entity.collision_height;
    let delay = (effect.delay > 0.0).then_some((effect.delay, true, 0));
    characters::WorldSpawn {
        class: effect.class.clone(),
        location: entity.position + effect.location.at(height),
        rotation: [0, entity.heading, 0],
        zone,
        modifiers: characters::EffectModifiers { delay, ..Default::default() },
        owner: Some(characters::OwnerSpawn {
            object_id: entity.object_id,
            pre_pivot: effect.relative_trail.unwrap_or(effect.pre_pivot).at(height),
            turned: effect.relative_trail.is_some(),
        }),
        projectile: None,
        trailer_physics: effect.relative_trail.map(|_| (killer_assets::client::PHYS_TRAILER, true, false)),
        cast: None,
    }
}

fn sync_weapon_effects(renderer: &mut Renderer, cache: &mut CharacterCache, active: &mut HashMap<(i32, usize), (AppearanceKey, u32, EffectId)>, client: &mut Client, world: &World) {
    let frames = cache.take_effect_frames();
    let mut seen = std::collections::HashSet::new();
    for frame in frames {
        let slot = (frame.object_id, frame.index);
        seen.insert(slot);
        if let Some((key, start, id)) = active.get(&slot).copied()
            && (key != frame.key || Some(start) != frame.start)
        {
            renderer.remove_effect(id);
            active.remove(&slot);
        }
        let Some(start) = frame.start else { continue };
        if let std::collections::hash_map::Entry::Vacant(vacant) = active.entry(slot) {
            let Some(character) = cache.loaded_mut(frame.key) else { continue };
            let Some(loaded) = character.effect(frame.index) else { continue };
            let mut asset = loaded.asset.clone();
            match &loaded.effect {
                PawnEffect::Weapon(weapon) => killer_assets::weapon_effects::apply_weapon_scale(&mut asset.definition, weapon, frame.weapon_scale),
                PawnEffect::HeroAura => killer_assets::weapon_effects::set_size_scale(&mut asset.definition, frame.collision_radius * killer_assets::weapon_effects::HERO_AURA_SIZE_PER_RADIUS),
                PawnEffect::Script(_) => {},
            }
            let id = renderer.add_effect(&asset, &mut BankSource { bank: &mut character.effect_bank, catalog: client.catalog() });
            vacant.insert((frame.key, start, id));
        }
        if let Some((_, _, id)) = active.get(&slot) {
            renderer.place_effect(*id, EffectPlacement { location: frame.location, rotation: frame.rotation, zone: frame.zone, visible: frame.visible });
        }
    }
    active.retain(|slot, (key, _, id)| {
        if seen.contains(slot) {
            return true;
        }
        let entity = world.me.iter().find(|me| me.object_id == slot.0).or_else(|| world.entities.get(&slot.0));
        if entity.and_then(characters::entity_key) == Some(*key) {
            renderer.set_effect_visible(*id, false);
            true
        } else {
            renderer.remove_effect(*id);
            false
        }
    });
}

/// A skill on its own caster plans a projectile with nowhere to fly; its class never ends by itself.
fn stranded(flying_class: bool, has_flight: bool) -> bool {
    flying_class && !has_flight
}

/// An effect that goes on until something takes it away. The others play once.
fn plays_on(definition: &ue2_level::Emitter) -> bool {
    let resets = definition.auto_reset || definition.sprites.iter().any(|sprite| sprite.auto_reset);
    (resets && !definition.auto_destroy) || definition.sprites.iter().any(|sprite| sprite.respawn_dead_particles)
}

fn sync_transients(renderer: &mut Renderer, cache: &mut CharacterCache, transients: &mut Effects, client: &mut Client, world: &World, options: &ClientOptions) {
    let exists = |object_id: i32| world.me.iter().any(|me| me.object_id == object_id) || world.entities.contains_key(&object_id);
    // before the new ones: the same skill may have been cast again at once
    for stopped in cache.take_stopped_casts() {
        transients.stop_cast(renderer, cache, stopped);
    }
    let respawn: Vec<TransientSpawn> = transients.respawn.drain(..).filter(|spawn| cache.transient_alive(spawn.handle, exists)).collect();
    let respawn = respawn.into_iter().map(|spawn| (spawn, true));
    for (spawn, again) in respawn.chain(cache.take_transient_spawns().into_iter().map(|spawn| (spawn, false))) {
        let loaded = transients.assets.entry(spawn.class.clone()).or_insert_with(|| {
            client.emitter_class(&spawn.class).map(|emitter| killer_assets::scene::emitters::effect_asset(client, &emitter, options))
        });
        let Some(mut asset) = loaded.clone() else {
            cache.forget_transient(spawn.handle);
            continue;
        };
        if again && !plays_on(&asset.definition) {
            cache.forget_transient(spawn.handle);
            continue;
        }
        spawn.modifiers.apply(&mut asset.definition);
        if let Some(velocity) = spawn.stick_velocity {
            for sprite in asset.definition.sprites.iter_mut().take(2) {
                sprite.start_velocity[0] = [velocity, velocity];
            }
        }
        let id = renderer.add_effect(&asset, &mut BankSource { bank: &mut transients.bank, catalog: client.catalog() });
        if let Some(rate) = spawn.modifiers.speed_rate {
            renderer.set_effect_speed_rate(id, rate);
        }
        if let Some((trailer, bone)) = &spawn.trailer {
            renderer.attach_trailer(id, trailer, bone);
        }
        if let Some(rotation) = cache.first_rotation(spawn.handle) {
            // a trailer that comes back after `clear`; hidden until the frame of its owner places it
            renderer.place_effect(id, EffectPlacement { location: glam::Vec3::ZERO, rotation, zone: 0, visible: false });
        }
        transients.active.insert(spawn.handle, id);
        transients.spawned.insert(spawn.handle, spawn);
    }
    for class in cache.take_camera_effects() {
        let loaded = transients.assets.entry(class.clone()).or_insert_with(|| {
            client.emitter_class(&class).map(|emitter| killer_assets::scene::emitters::effect_asset(client, &emitter, options))
        });
        let Some(asset) = loaded.clone() else { continue };
        let id = renderer.add_effect(&asset, &mut BankSource { bank: &mut transients.bank, catalog: client.catalog() });
        transients.camera.push(id);
    }
    if let Some((eye, rotation, zone)) = transients.viewer {
        transients.camera.retain(|id| {
            if renderer.effect_finished(*id) {
                renderer.remove_effect(*id);
                return false;
            }
            renderer.place_effect(*id, EffectPlacement { location: eye, rotation, zone, visible: true });
            true
        });
    }
    for spawn in cache.take_world_spawns() {
        let loaded = transients.assets.entry(spawn.class.clone()).or_insert_with(|| {
            client.emitter_class(&spawn.class).map(|emitter| killer_assets::scene::emitters::effect_asset(client, &emitter, options))
        });
        let Some(mut asset) = loaded.clone() else { continue };
        let flying = *transients.flying.entry(spawn.class.clone()).or_insert_with(|| client.class_is_a(&spawn.class, PROJECTILE_BASE).unwrap_or(false));
        if stranded(flying, spawn.projectile.is_some()) {
            log::debug!("projectile {} has no target to fly to, not spawned", spawn.class);
            continue;
        }
        if let Some(shot) = spawn.projectile
            && (shot.flying_time.is_some() || flying)
        {
            spawn.modifiers.apply(&mut asset.definition);
            let id = renderer.add_effect(&asset, &mut BankSource { bank: &mut transients.bank, catalog: client.catalog() });
            if let Some(rate) = spawn.modifiers.speed_rate {
                renderer.set_effect_speed_rate(id, rate);
            }
            let acc_speed = client
                .class_float_defaults(&spawn.class, &["AccSpeed"])
                .ok()
                .and_then(|defaults| defaults.get("AccSpeed").copied())
                .unwrap_or(PROJECTILE_DEFAULT_ACC_SPEED);
            let directional = client
                .class_boolean_defaults(&spawn.class, &["bDirectional"])
                .ok()
                .and_then(|defaults| defaults.get("bDirectional").copied())
                .unwrap_or(false);
            let (target, explodes) = flight_course(&spawn.class, &shot);
            let mut projectile = Projectile::new(spawn.location, spawn.rotation, acc_speed, directional);
            projectile.flying_time = shot.flying_time;
            let arrow = characters::skill_arrow_model(&spawn.class).map(|model| {
                transients.load_arrow_mesh(renderer, client, &model);
                model.item
            });
            transients.flights.push(Flight {
                projectile,
                effect: id,
                shot,
                target,
                explodes,
                zone: spawn.zone,
                launched: false,
                arrow,
            });
            continue;
        }
        let mut trailer = *transients.trailer.entry(spawn.class.clone()).or_insert_with(|| client.trailer_class(&spawn.class).unwrap_or_default());
        cache.note_trailer_class(&spawn.class, trailer);
        if let Some((physics, pre_pivot, same_rotation)) = spawn.trailer_physics {
            trailer.physics = physics;
            trailer.pre_pivot = pre_pivot;
            trailer.same_rotation = same_rotation;
        }
        let follow = match spawn.owner {
            Some(owner) if trailer.physics == killer_assets::client::PHYS_TRAILER => {
                let follow = owner_follow(&spawn.class, trailer, owner.pre_pivot, spawn.rotation);
                Some((owner, characters::OwnerFollow { turned: owner.turned, ..follow }))
            }
            _ => None,
        };
        spawn.modifiers.apply(&mut asset.definition);
        let id = renderer.add_effect(&asset, &mut BankSource { bank: &mut transients.bank, catalog: client.catalog() });
        if let Some(rate) = spawn.modifiers.speed_rate {
            renderer.set_effect_speed_rate(id, rate);
        }
        if let Some((owner, follow)) = follow {
            // its first rotation; hidden until the frame of its owner places it
            renderer.place_effect(id, EffectPlacement { location: spawn.location, rotation: spawn.rotation, zone: spawn.zone, visible: false });
            let handle = cache.follow_owner(owner.object_id, follow);
            transients.active.insert(handle, id);
            let cast = spawn.cast;
            let spawn = TransientSpawn { handle, class: spawn.class, stick_velocity: None, modifiers: spawn.modifiers, trailer: None };
            transients.spawned.insert(handle, spawn);
            transients.cast_trailing.extend(cast.map(|(caster, skill)| (caster, skill, handle)));
            continue;
        }
        renderer.place_effect(id, EffectPlacement { location: spawn.location, rotation: spawn.rotation, zone: spawn.zone, visible: true });
        match spawn.cast {
            Some((caster, skill)) => transients.cast_loose.push((caster, skill, id)),
            None => transients.loose.push(id),
        }
    }
    let casting = |caster: i32, skill: i32| {
        let entity = world.me.iter().find(|me| me.object_id == caster).or_else(|| world.entities.get(&caster));
        entity.is_some_and(|entity| matches!(&entity.anim.action, killer_world::anim::Action::Magic(magic) if magic.skill_id == skill))
    };
    transients.cast_trailing.retain(|&(caster, skill, handle)| {
        let keep = casting(caster, skill);
        if !keep {
            cache.forget_transient(handle);
        }
        keep && transients.active.contains_key(&handle)
    });
    transients.cast_loose.retain(|&(caster, skill, id)| {
        let keep = casting(caster, skill) && !renderer.effect_finished(id);
        if !keep {
            renderer.remove_effect(id);
        }
        keep
    });
    transients.loose.retain(|id| {
        let finished = renderer.effect_finished(*id);
        if finished {
            renderer.remove_effect(*id);
        }
        !finished
    });
    let mut seen = std::collections::HashSet::new();
    for frame in cache.take_transient_frames() {
        if let Some(id) = transients.active.get(&frame.handle) {
            seen.insert(frame.handle);
            let placement = EffectPlacement { location: frame.location, rotation: frame.rotation, zone: frame.zone, visible: true };
            if frame.keep_rotation {
                renderer.move_effect(*id, placement);
            } else {
                renderer.place_effect(*id, placement);
            }
            if let Some(ribbon) = frame.ribbon {
                renderer.set_effect_ribbon(*id, ribbon);
            }
        }
    }
    transients.active.retain(|handle, id| {
        let alive = cache.transient_alive(*handle, exists);
        if !alive || renderer.effect_finished(*id) {
            renderer.remove_effect(*id);
            cache.forget_transient(*handle);
            transients.spawned.remove(handle);
            return false;
        }
        if !seen.contains(handle) {
            renderer.set_effect_visible(*id, false);
        }
        true
    });
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cubics_of_a_pawn_are_spread_over_one_circle_around_it() {
        let kind = killer_world::EntityKind::Npc { npc_id: 1, rhand: 0, chest: 0, lhand: 0, attackable: false };
        let mut owner = crate::characters::demo_entity(7, kind, glam::Vec3::new(10.0, 20.0, 30.0), 0, 24.0);
        owner.cubics = vec![1, 3];
        for time in [0.0, 2.5] {
            let [first, second] = [0, 1].map(|slot| cubic_location(&owner, slot, time) - owner.position);
            let radius = owner.collision_radius + CUBIC_ORBIT_GAP;
            assert!((first.truncate().length() - radius).abs() < 1e-3);
            assert!((first.truncate() + second.truncate()).length() < 1e-3, "opposite sides: {first} {second}");
        }
    }

    #[test]
    fn a_cubic_casts_from_its_own_place() {
        let mut world = characters::demo_world(glam::Vec3::ZERO, 0, 0);
        let me = world.me.as_mut().unwrap();
        me.cubics = vec![3, 1];
        let owner = me.clone();
        let mut cache = CharacterCache::default();
        let effects = Effects::default();
        let mut cast = |skill_id| {
            cache.push_cubic_cast(characters::CubicCast { owner: owner.object_id, skill_id, level: 1, target: 9 });
            effects.cast_cubics(&mut cache, &world);
            assert!(cache.take_cubic_casts().is_empty());
            cache.take_world_spawns()
        };
        let [heal] = &cast(4051)[..] else { panic!("the life cubic only casts") };
        assert_eq!((heal.class.as_str(), heal.location, &heal.projectile), (CUBIC_CAST_CLASS, cubic_location(&owner, 0, 0.0), &None));
        let [flash, shot] = &cast(4049)[..] else { panic!("the storm cubic casts and shoots") };
        assert_eq!((flash.class.as_str(), flash.location), (CUBIC_CAST_CLASS, cubic_location(&owner, 1, 0.0)));
        assert_eq!((shot.class.as_str(), shot.location), ("LineageEffect.m_u000_c", flash.location));
        assert_eq!(shot.projectile.as_ref().map(|shot| (shot.target, shot.caster, shot.skill_id)), Some((9, owner.object_id, 4049)));
        assert!(cast(4165).is_empty(), "the pawn has no aqua cubic");
    }

    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn the_cast_and_the_shots_of_the_cubics_can_be_shown() {
        let root = std::path::PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        let cast = client.emitter_class(CUBIC_CAST_CLASS).unwrap();
        assert!(!plays_on(&cast), "it ends by itself");
        for skill in [4049, 4165] {
            let class = cubic_shot(skill).unwrap();
            assert!(client.emitter_class(class).is_some(), "{class}");
            assert!(!killer_assets::skill_effects::explosion::steps(0, skill).is_empty(), "{skill}");
        }
    }

    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn every_cubic_has_a_class_with_its_mesh_that_never_ends() {
        let root = std::path::PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        let meshes = ["wind00", "vamp00", "heal00", "vipr00", "supp00", "supp00", "supp00", "supp00", "12Faces"];
        for (id, mesh) in (1..).zip(meshes) {
            let class = cubic_class(id).unwrap();
            let emitter = client.emitter_class(class).expect(class);
            assert!(emitter.sprites.iter().all(|sprite| sprite.respawn_dead_particles), "{class}");
            let named = format!("LineageEffectsStaticmeshes.Cubics.cubic_{mesh}");
            let shapes = emitter.sprites.iter().filter_map(|sprite| sprite.mesh.as_ref()?.mesh.as_deref());
            assert!(shapes.into_iter().any(|shape| shape == named), "{class}");
        }
    }

    #[test]
    fn clearing_the_effects_keeps_the_cast_that_a_trailing_one_belongs_to() {
        let Ok(mut gpu) = killer_render::headless::Headless::new(16, 16) else { return };
        let mut effects = Effects::default();
        effects.cast_trailing.push((7, 1204, 3));
        effects.clear(gpu.renderer_mut());
        assert_eq!(effects.cast_trailing, [(7, 1204, 3)]);
    }

    #[test]
    fn clearing_the_effects_takes_every_one_out_of_the_renderer() {
        struct NoTextures;
        impl killer_render::textures::TextureSource for NoTextures {
            fn texture(&mut self, _: &str) -> std::sync::Arc<killer_assets::textures::TextureData> { unreachable!() }
        }
        let Ok(mut gpu) = killer_render::headless::Headless::new(16, 16) else { return };
        let mut add = || gpu.renderer_mut().add_effect(&EmitterAsset::default(), &mut NoTextures);
        let mut effects = Effects::default();
        effects.weapons.insert((1, 0), (AppearanceKey::Mount { npc_id: 1, ride_type: 1 }, 0, add()));
        effects.active.insert(3, add());
        effects.loose.push(add());
        effects.cast_loose.push((1, 1204, add()));
        effects.camera.push(add());
        effects.flights.push(Flight {
            projectile: Projectile::new(glam::Vec3::ZERO, [0; 3], 3000.0, false),
            effect: add(),
            shot: characters::ProjectileSpawn {
                target: 2,
                caster: 1,
                skill_id: 56,
                level: 1,
                area: Vec::new(),
                flying_time: None,
            },
            target: 2,
            explodes: false,
            zone: 0,
            launched: false,
            arrow: None,
        });
        let mut show = Firecracker::new(1, Show::Random, || 0);
        show.rockets[0].effect = Some(add());
        effects.firecrackers.push(show);
        effects.enter_events.push(add());
        effects.quest_arrow = Some(add());
        effects.cubics.insert((1, 0), Cubic { id: 1, effect: add() });
        assert_eq!(gpu.renderer_mut().effect_count(), 10);
        effects.clear(gpu.renderer_mut());
        assert_eq!(gpu.renderer_mut().effect_count(), 0);
        assert!(effects.firecrackers.is_empty() && effects.enter_events.is_empty());
    }

    fn arrow_at(victim: i32) -> ArrowFlight {
        ArrowFlight {
            item: 17,
            projectile: Projectile::new(glam::Vec3::ZERO, [0; 3], 3000.0, false),
            attacker: 1,
            light: false,
            victim,
            scale: 1.0,
            effects: Vec::new(),
            launched: false,
            hit: killer_world::anim::Hit::default(),
            victim_pawn: true,
            curvature: 0,
        }
    }

    #[test]
    fn nothing_in_the_air_follows_the_player_to_another_place() {
        let Ok(mut gpu) = killer_render::headless::Headless::new(16, 16) else { return };
        let mut cache = CharacterCache::default();
        let mut effects = Effects::default();
        effects.arrows.push(arrow_at(1));
        effects.left_the_place(gpu.renderer_mut(), &mut cache);
        assert!(effects.arrows.is_empty());
    }

    #[test]
    fn an_arrow_goes_on_to_where_its_target_was() {
        let mut world = characters::demo_world(glam::Vec3::new(600.0, 0.0, 0.0), 0, 0);
        let mut cache = CharacterCache::default();
        let mut effects = Effects::default();
        effects.arrows.push(arrow_at(world.me.as_ref().unwrap().object_id));
        effects.fly_arrows(&mut cache, &world, 0.1);
        let last = effects.arrows[0].projectile.target;
        world.me = None;
        effects.fly_arrows(&mut cache, &world, 0.1);
        assert_eq!(effects.arrows[0].projectile.target, last);
        for _ in 0..10 {
            effects.fly_arrows(&mut cache, &world, 0.1);
        }
        assert!(effects.arrows.is_empty());
    }

    #[test]
    fn a_relative_trail_stands_in_front_of_its_owner_without_the_trailer_pre_pivot() {
        let trailer = killer_assets::client::TrailerClass { pre_pivot: true, ..Default::default() };
        let follow = |class, trailer| super::owner_follow(class, trailer, glam::Vec3::Z, [0, 8192, 0]);
        let plain = follow("LineageEffect.m_u024_a", trailer);
        assert_eq!((plain.pre_pivot, plain.rotation, plain.radii_ahead), (Some(glam::Vec3::Z), Some([0, 8192, 0]), 0.0));
        let relative = killer_assets::client::TrailerClass { relative_trail: true, same_rotation: true, ..trailer };
        let ahead = ["lineageeffect.m_u024_a", "LineageEffect.m_u000_b", "LineageEffect.m_u026_b"].map(|class| follow(class, relative));
        assert_eq!(ahead.map(|follow| (follow.pre_pivot, follow.rotation, follow.radii_ahead)), [2.0, 1.0, 0.0].map(|radii| (None, None, radii)));
    }

    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn every_relative_trail_class_trails_and_ends_by_itself() {
        let root = std::path::PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        let others = ["LineageEffect.m_u026_b", "LineageEffect.m_u037_b", "LineageEffect.m_u038_b"];
        for class in RELATIVE_TRAILS.iter().map(|(class, _)| *class).chain(others) {
            let trailer = client.trailer_class(class).unwrap();
            assert!(trailer.relative_trail && trailer.physics == killer_assets::client::PHYS_TRAILER, "{class}: {trailer:?}");
            assert_eq!(client.class_vector_defaults(class, &["RelativeTrailOffset"]).unwrap().get("RelativeTrailOffset"), None, "{class}");
            assert!(!plays_on(&client.emitter_class(class).expect(class)), "{class} would stay on its owner");
        }
    }

    #[test]
    fn a_cast_that_is_broken_off_ends_only_the_effects_of_its_caster() {
        let Ok(mut gpu) = killer_render::headless::Headless::new(16, 16) else { return };
        let mut cache = CharacterCache::default();
        let mut effects = Effects::default();
        let own = cache.spawn_owner_effect(7, "LineageEffect.a");
        let other = cache.spawn_owner_effect(8, "LineageEffect.a");
        effects.cast_trailing.extend([(7, 1204, own), (8, 1204, other)]);
        effects.stop_cast(gpu.renderer_mut(), &mut cache, 7);
        assert_eq!(effects.cast_trailing, [(8, 1204, other)]);
        assert!(!cache.transient_alive(own, |_| true) && cache.transient_alive(other, |_| true));
    }

    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn an_effect_that_plays_once_does_not_start_again_after_the_map_is_loaded_again() {
        let root = std::path::PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        let options = ClientOptions::load(&mut client).unwrap();
        let mut gpu = killer_render::headless::Headless::new(16, 16).unwrap();
        let world = characters::demo_world(glam::Vec3::ZERO, 0, 0);
        let me = world.me.as_ref().unwrap().object_id;
        let mut cache = CharacterCache::default();
        let mut effects = Effects::default();
        let once = ["LineageEffect.e_u004_a", "LineageEffect.el_flame_strike_ta"].map(|class| cache.spawn_owner_effect(me, class));
        let stays = ["LineageEffect.a_u002_a", "LineageEffect.e_u520_identifier_r"].map(|class| cache.spawn_owner_effect(me, class));
        effects.sync(gpu.renderer_mut(), &mut cache, &mut client, &world, &options);
        assert_eq!(effects.active.len(), 4);
        effects.clear(gpu.renderer_mut());
        effects.sync(gpu.renderer_mut(), &mut cache, &mut client, &world, &options);
        assert!(once.iter().all(|handle| !effects.active.contains_key(handle) && !cache.transient_alive(*handle, |_| true)));
        assert!(stays.iter().all(|handle| effects.active.contains_key(handle)));
        assert_eq!(effects.active.len(), 2);
    }

    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn the_quest_arrow_is_away_while_the_player_observes() {
        let root = std::path::PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        let options = ClientOptions::load(&mut client).unwrap();
        let mut gpu = killer_render::headless::Headless::new(16, 16).unwrap();
        let mut world = characters::demo_world(glam::Vec3::ZERO, 0, 0);
        world.windows.radar.enabled = true;
        world.windows.radar.target = Some([5000.0, 0.0, 0.0]);
        let mut cache = CharacterCache::default();
        let mut effects = Effects::default();
        for (observes, arrows) in [(false, 1), (true, 0), (true, 0), (false, 1)] {
            world.observer.ctrl_observer = observes;
            effects.quest_arrow(gpu.renderer_mut(), &mut cache, &mut client, &mut world, &options, true, 0);
            assert_eq!(gpu.renderer_mut().effect_count(), arrows);
        }
        world.me = None;
        effects.quest_arrow(gpu.renderer_mut(), &mut cache, &mut client, &mut world, &options, true, 0);
        assert_eq!(gpu.renderer_mut().effect_count(), 0);
        assert!(cache.take_world_spawns().is_empty(), "the target was not reached");
    }

    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn the_arrow_of_a_quest_ends_at_its_target_and_comes_back_for_the_next_one() {
        let root = std::path::PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        let options = ClientOptions::load(&mut client).unwrap();
        let mut gpu = killer_render::headless::Headless::new(16, 16).unwrap();
        let mut world = characters::demo_world(glam::Vec3::ZERO, 0, 0);
        let near = world.me.as_ref().unwrap().position + glam::Vec3::X * 50.0;
        let mut cache = CharacterCache::default();
        let mut effects = Effects::default();
        for (target, arrows, bursts) in [
            (Some([5000.0, 0.0, 0.0]), [1, 1, 1], 0),
            (Some(near.to_array()), [1, 0, 0], 1),
            (Some([5000.0, 0.0, 0.0]), [1, 1, 1], 0),
            (None, [0, 0, 0], 1),
        ] {
            world.windows.radar.set_quest(target);
            for count in arrows {
                effects.quest_arrow(gpu.renderer_mut(), &mut cache, &mut client, &mut world, &options, true, 0);
                assert_eq!(gpu.renderer_mut().effect_count(), count, "{target:?}");
            }
            assert_eq!(cache.take_world_spawns().len(), bursts, "{target:?}");
            assert_eq!(world.windows.radar.quest(), target);
        }
    }

    #[test]
    fn a_projectile_without_a_flight_is_not_left_in_the_world() {
        assert!(super::stranded(true, false));
        assert!(!super::stranded(true, true));
        assert!(!super::stranded(false, false));
        assert!(!super::stranded(false, true));
    }

    #[test]
    fn a_drain_orb_flies_back_to_the_caster_and_does_not_explode() {
        let shot = crate::characters::ProjectileSpawn { target: 2, caster: 1, skill_id: 1147, level: 1, area: Vec::new(), flying_time: None };
        assert_eq!(super::flight_course("LineageEffect.m_u003_b", &shot), (1, false));
        assert_eq!(super::flight_course("lineageeffect.S_U019_C", &shot), (1, false));
        assert_eq!(super::flight_course("LineageEffect.el_wind_strike_fl", &shot), (2, true));
    }

    #[test]
    fn firecracker_action_10471c60_draws_count_and_eight_rockets_from_rand() {
        let mut values = (0..).map(|i| i * 7 + 3);
        let show = Firecracker::new(1, Show::Random, || values.next().unwrap());
        assert_eq!(show.count, 3);
        let first = &show.rockets[0];
        assert_eq!((first.start, first.speed, first.ceiling), ((10 % 5) as f32 * 0.4, 217.0, (24 % 15 + 20) as f32 * 4.5));
        assert_eq!((first.offset.x, first.offset.y, first.class), (((31 % 7) * 8 - 24) as f32, ((38 % 7) * 8 - 24) as f32, (45 % 4) as usize));
        assert_eq!(show.rockets.len(), FIRECRACKER_ROCKETS);
    }

    #[test]
    fn the_shows_of_the_firework_items_follow_their_script() {
        let show = |show| {
            let Firecracker { count, rockets, .. } = Firecracker::new(1, show, || 13);
            rockets.into_iter().take(count).collect::<Vec<_>>()
        };
        let two = show(Show::Two);
        assert_eq!(two.iter().map(|rocket| (rocket.start, rocket.class, rocket.ceiling, rocket.speed)).collect::<Vec<_>>(), [(0.0, 0, 23.0, 143.0), (0.0, 2, 33.0, 173.0)]);
        assert!(two.iter().all(|rocket| rocket.offset == glam::Vec3::ZERO));
        assert_eq!(show(Show::One).len(), 1);
        let eight = show(Show::Eight);
        assert_eq!(eight.len(), FIRECRACKER_ROCKETS);
        assert!(eight.is_sorted_by(|a, b| a.start < b.start));
        assert_eq!((eight[7].start, eight[7].class, eight[7].ceiling, eight[7].speed), (6.0, 3, 113.0, 173.0));
        assert_ne!(eight[0].offset, glam::Vec3::ZERO);
    }

    #[test]
    #[ignore]
    fn shared_host_renders_enchants_hero_and_soulshots_and_releases_on_character_change() {
        use crate::characters::{Frame, LoadedCharacter};
        use crate::loader::{LoadResult, Shared, load_character};
        use glam::Vec3;
        use killer_assets::scene::{Scene, ZoneLighting};
        use killer_render::{camera::Camera, environment::Environment, headless::Headless};
        use std::sync::Arc;
        let root=std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR");
        let mut client=Client::open(std::path::Path::new(&root)).unwrap();
        let tables=client.tables().unwrap();
        let options=ClientOptions::load(&mut client).unwrap();
        let mut shared=Shared::default();
        let camera=Camera {eye:Vec3::new(90.0,-120.0,65.0),target:Vec3::new(0.0,0.0,15.0),fov_x_deg:60.0,near:1.0,far:1000.0};
        for (weapon,hero) in [(80,false),(150,false),(1,true)] {
            let mut world=characters::demo_world(Vec3::ZERO,0,0);
            world.entities.clear();
            let me=world.me.as_mut().unwrap();
            if let killer_world::EntityKind::Player {equipped,enchant_effect,hero:flag,..}=&mut me.kind {
                equipped.fill(0);
                equipped[l2_net::game::packets::EQUIP_RHAND]=weapon;
                *enchant_effect=16;
                *flag=hero;
            }
            let key=characters::appearance_key(&me.kind).unwrap();
            let object_id=me.object_id;
            let look=characters::look(key,&tables).unwrap();
            let LoadResult::Character {parts,animation,draw_scale,weapon_type,mut bank,effects:loaded,..}=load_character(&mut client,&mut shared,key,&look.appearance,look.draw_scale) else {panic!("character");};
            assert!(!loaded.effects.is_empty());
            let mut gpu=Headless::new(256,256).unwrap();
            gpu.upload(&Scene {zones:vec![ZoneLighting::default()],..Default::default()},&mut BankSource {bank:&mut TextureBank::new(),catalog:client.catalog()});
            gpu.renderer_mut().set_particle_delta(Some(0.05));
            let empty=gpu.render(&camera,&Environment::default()).unwrap();
            let parts=parts.into_iter().map(|mesh|{
                let id=gpu.renderer_mut().upload_character(&mesh,&mut BankSource {bank:&mut bank,catalog:client.catalog()});
                (id,Arc::new(mesh))
            }).collect();
            let character=LoadedCharacter::new(parts,animation,draw_scale,weapon_type).unwrap().with_effects(loaded.effects,loaded.bank);
            let mut cache=CharacterCache::default();
            cache.insert(key,character);
            let mut effects=Effects::default();
            let frame=Frame {display:Default::default(),viewer:camera.eye,dt:0.05};
            let mut capture=Vec::new();
            for tick in 0..12 {
                gpu.renderer_mut().set_time(tick as f32*0.05);
                characters::instances(&mut world,&mut cache,&tables,&frame,|_|0,|_|Default::default(),|_,_|true);
                effects.sync(gpu.renderer_mut(),&mut cache,&mut client,&world,&options);
                assert!(!effects.weapons.is_empty());
                capture=gpu.render(&camera,&Environment::default()).unwrap();
            }
            assert_ne!(capture,empty,"weapon {weapon}, hero {hero}");
            killer_assets::textures::write_png(std::path::Path::new(&format!("/tmp/web-desktop-effects-{weapon}.png")),256,256,&capture).unwrap();
            cache.spawn_shot_effects(object_id,key,2150,&tables.soulshot);
            characters::instances(&mut world,&mut cache,&tables,&frame,|_|0,|_|Default::default(),|_,_|true);
            effects.sync(gpu.renderer_mut(),&mut cache,&mut client,&world,&options);
            assert!(!effects.active.is_empty(),"soulshot {weapon}");
            world.me=None;
            effects.sync(gpu.renderer_mut(),&mut cache,&mut client,&world,&options);
            assert!(effects.weapons.is_empty() && effects.active.is_empty());
            effects.clear(gpu.renderer_mut());
            assert_eq!(gpu.renderer_mut().effect_count(),0);
            assert_eq!(gpu.render(&camera,&Environment::default()).unwrap(),empty);
        }
    }

    #[test]
    fn a_pawn_that_dies_in_sight_shows_its_effects_once_and_a_body_none() {
        let below = killer_assets::pawn_script::Offset { fixed: glam::Vec3::ZERO, per_height: glam::Vec3::NEG_Z };
        let left = DeathEffect {
            class: "LineageEffect.e_u070_a".into(),
            delay: 7.0,
            location: below,
            pre_pivot: Default::default(),
            relative_trail: None,
        };
        let behind = killer_assets::pawn_script::Offset { fixed: glam::Vec3::new(-20.0, 0.0, 0.0), ..below };
        let trailing = DeathEffect { location: Default::default(), relative_trail: Some(behind), ..left.clone() };
        let mut world = World::default();
        let npc = |id, npc_id| {
            let kind = killer_world::EntityKind::Npc { npc_id, rhand: 0, chest: 0, lhand: 0, attackable: true };
            characters::demo_entity(id, kind, glam::Vec3::new(10.0, 20.0, 30.0), 100, 24.0)
        };
        world.entities.extend([(1, npc(1, 5)), (2, npc(2, 5)), (3, npc(3, 6))]);
        world.entities.get_mut(&2).unwrap().dead = true;
        let (mut cache, mut effects) = (CharacterCache::default(), Effects::default());
        for (id, death_effects) in [(1, vec![left, trailing]), (3, Vec::new())] {
            let mut character = characters::LoadedCharacter::new(Vec::new(), None, 1.0, 0).unwrap();
            character.death_effects = death_effects;
            cache.insert(characters::entity_key(&world.entities[&id]).unwrap(), character);
        }
        let mut frame = |world: &World| {
            effects.deaths(&mut cache, world, |_| 4);
            cache.take_world_spawns()
        };
        assert_eq!(frame(&world), [], "a body has died before it was seen");
        for entity in world.entities.values_mut() {
            entity.dead = true;
        }
        let spawns = frame(&world);
        let [left, trailing] = &spawns[..] else { panic!("{spawns:?}") };
        let pawn = &world.entities[&1];
        let feet = pawn.position - glam::Vec3::Z * pawn.collision_height;
        assert_eq!((left.location, left.rotation, left.zone, left.modifiers.delay), (feet, [0, 100, 0], 4, Some((7.0, true, 0))));
        assert_eq!((left.trailer_physics, left.owner.unwrap().turned), (None, false));
        let pre_pivot = glam::Vec3::new(-20.0, 0.0, -pawn.collision_height);
        assert_eq!(trailing.owner, Some(characters::OwnerSpawn { object_id: 1, pre_pivot, turned: true }));
        assert_eq!(trailing.trailer_physics, Some((killer_assets::client::PHYS_TRAILER, true, false)));
        assert_eq!(frame(&world), [], "once");
        world.entities.get_mut(&1).unwrap().dead = false;
        assert_eq!(frame(&world), []);
        world.entities.get_mut(&1).unwrap().dead = true;
        assert_eq!(frame(&world).len(), 2, "it was raised and died again");
    }

    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn every_effect_of_a_death_ends_by_itself_and_has_no_place_of_its_own() {
        let root = std::path::PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        let pawns = ["Monster.mimic_even", "Monster2.tomb_guard_a", "Monster2.anakim", "Monster.baium"];
        let pawns = pawns.map(|pawn| format!("Lineage{pawn}"));
        let shown = pawns.iter().flat_map(|pawn| killer_assets::pawn_script::script_effects(&mut client, pawn, &[]).unwrap().death);
        let mut classes: Vec<_> = shown.map(|effect| effect.class).collect();
        classes.push("LineageEffect.e_u005_d".to_owned());
        for class in classes {
            let emitter = client.emitter_class(&class).expect(&class);
            assert!(!plays_on(&emitter), "{class}");
            let own = client.class_vector_defaults(&class, &["TrailerPrePivot", "RelativeTrailOffset"]).unwrap();
            assert!(own.is_empty(), "{class}: {own:?}");
        }
    }
}
