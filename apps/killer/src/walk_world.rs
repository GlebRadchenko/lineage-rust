use glam::Vec3;
use std::sync::Arc;
use killer_assets::client::Client;
use killer_assets::collision::resources::Resources;
use killer_assets::collision::world::{
    Spawned, Target, View, ground_loaded, physics_volume_at, trace_spawned, water_surface,
};
use killer_assets::pickup::TraceQuery;
use killer_world::walk::{ControllerCall, HitActor, Sweep, SweepHit, WORLD_FLAGS};

pub struct WorldSweep<'a> {
    pub client: &'a mut Client,
    pub resources: &'a mut Resources,
    pub views: &'a [View],
    pub targets: Vec<Target>,
    pub spawned: Vec<Spawned>,
    pub error: Option<String>,
    pub current: i32,
    pub calls: Vec<(i32, ControllerCall)>,
}

impl<'a> WorldSweep<'a> {
    pub fn new(client: &'a mut Client, resources: &'a mut Resources, views: &'a [View]) -> Self {
        Self { client, resources, views, targets: Vec::new(), spawned: Vec::new(), error: None, current: 0, calls: Vec::new() }
    }
}

fn hit_actor(selection: &killer_assets::collision::world::Selection) -> HitActor {
    if selection.target.is_some() {
        HitActor::Pawn
    } else {
        HitActor::Other { immediately_stop: selection.immediately_stop, pushable_mass: selection.pushable_mass }
    }
}

impl Sweep for WorldSweep<'_> {
    fn water_surface_crossed(&mut self, from: Vec3, to: Vec3) -> bool {
        match killer_assets::collision::world::water_surface_crossed(self.client, self.resources, self.views, from, to) {
            Ok(crossed) => crossed,
            Err(error) => {
                self.error.get_or_insert(error);
                false
            }
        }
    }

    fn sweep(&mut self, start: Vec3, end: Vec3, extent: Vec3, flags: u32) -> Option<SweepHit> {
        self.line_check(start, end, extent, flags).map(|(hit, _)| hit)
    }

    fn line_check(&mut self, start: Vec3, end: Vec3, extent: Vec3, _flags: u32) -> Option<(SweepHit, Vec3)> {
        let query = TraceQuery { start, end, extent, flags: WORLD_FLAGS };
        match trace_spawned(self.client, self.resources, self.views, query, &self.targets, &self.spawned) {
            Ok(selection) => selection.map(|selection| (SweepHit { time: selection.hit.time, normal: selection.hit.normal, actor: hit_actor(&selection) }, selection.hit.position)),
            Err(error) => {
                self.error.get_or_insert(error);
                None
            }
        }
    }

    fn encroaching(&mut self, location: Vec3, extent: Vec3) -> Option<bool> {
        match killer_assets::collision::world::point_check(self.client, self.resources, self.views, &self.spawned, location, extent) {
            Ok(blocked) => Some(blocked),
            Err(error) => {
                self.error.get_or_insert(error);
                None
            }
        }
    }

    fn controller_call(&mut self, call: ControllerCall) {
        self.calls.push((self.current, call));
    }
}

pub fn camera_hit(client: &mut Client, resources: &mut Resources, views: &[View], spawned: &[Spawned], from: Vec3, to: Vec3, extent: f32) -> Result<Option<crate::trace::Hit>, String> {
    let query = TraceQuery { start: from, end: to, extent: Vec3::splat(extent), flags: WORLD_FLAGS };
    let hit = trace_spawned(client, resources, views, query, &[], spawned)?;
    Ok(hit.map(|selection| crate::trace::Hit {
        distance: selection.hit.time * (to - from).length(),
        terrain: selection.surface == Some(killer_assets::collision::world::Surface::Terrain),
    }))
}

pub fn packet_coords(v: Vec3) -> [i32; 3] {
    [v.x.round() as i32, v.y.round() as i32, v.z.round() as i32]
}

/// Where `me` is, for the server: aboard a vehicle that is its place on the deck.
pub fn validate(world: &killer_world::World, me: &killer_world::Entity, location: Vec3) -> Option<killer_world::NetCommand> {
    use killer_world::NetCommand;
    let heading = me.heading;
    let Some(passenger) = me.vehicle else {
        return Some(NetCommand::Validate { position: packet_coords(location), heading });
    };
    let vehicle = world.vehicles.get(&passenger.vehicle_id)?;
    let position = packet_coords(killer_world::world::vehicle_local(vehicle, location));
    Some(NetCommand::ValidateInVehicle { vehicle_id: passenger.vehicle_id, position, heading })
}

pub fn controller_commands(world: &mut killer_world::World, calls: &[(i32, ControllerCall)]) -> (Vec<killer_world::NetCommand>, bool) {
    use killer_world::NetCommand;
    let mut commands = Vec::new();
    let mut stopped = false;
    for &(object_id, call) in calls {
        let Some(me) = world.me.as_mut().filter(|me| me.object_id == object_id) else { continue };
        let heading = me.heading;
        let base = me.vehicle.and_then(|aboard| world.vehicles.get(&aboard.vehicle_id).map(|vehicle| (aboard.vehicle_id, *vehicle)));
        match call {
            ControllerCall::CannotMoveAnymore { location, from_hit_wall } => match base {
                Some((vehicle_id, vehicle)) => commands.push(NetCommand::CannotMoveAnymoreInVehicle {
                    vehicle_id,
                    position: packet_coords(killer_world::world::vehicle_local(&vehicle, location)),
                    heading,
                }),
                None if !from_hit_wall => commands.push(NetCommand::CannotMoveAnymore { position: packet_coords(location), heading }),
                None => {}
            },
            ControllerCall::NotifyJumpApex => {}
            ControllerCall::Stop { location } => {
                killer_world::movement::stop(me);
                stopped = true;
                commands.extend(world.me.as_ref().and_then(|me| validate(world, me, location)));
            }
        }
    }
    (commands, stopped)
}

pub const MAX_PLANAR_SPEED: f32 = 2000.0;

pub struct WalkPhysics {
    root: std::path::PathBuf,
    client: Option<Client>,
    resources: Resources,
    state: WalkState,
    disabled: bool,
    warned: std::collections::HashSet<String>,
}

impl WalkPhysics {
    pub fn new(root: std::path::PathBuf) -> Self {
        Self { root, client: None, resources: Resources::default(), state: WalkState::default(), disabled: false, warned: Default::default() }
    }

    pub fn absorb(&mut self, resources: Resources) {
        self.resources.absorb(resources);
    }

    pub fn camera_hit(&mut self, views: &[View], spawned: &[Spawned], from: Vec3, to: Vec3, extent: f32) -> Option<Option<crate::trace::Hit>> {
        if self.disabled {
            return None;
        }
        let client = self.client.as_mut()?;
        match camera_hit(client, &mut self.resources, views, spawned, from, to, extent) {
            Ok(hit) => Some(hit),
            Err(error) => {
                if self.warned.insert(error.clone()) {
                    log::warn!("camera collision: {error}");
                }
                None
            }
        }
    }

    pub fn music_zone(&mut self, views: &[View], point: Vec3) -> Option<killer_assets::collision::world::MusicZone> {
        if self.disabled {
            return None;
        }
        let client = self.client.as_mut()?;
        match killer_assets::collision::world::music_volume_at(client, &mut self.resources, views, point) {
            Ok(zone) => zone,
            Err(error) => {
                if self.warned.insert(error.clone()) {
                    log::warn!("music zone: {error}");
                }
                None
            }
        }
    }

    pub fn veil_at(&mut self, views: &[View], point: Vec3) -> Option<[u8; 4]> {
        if self.disabled {
            return None;
        }
        let client = self.client.as_mut()?;
        match killer_assets::collision::world::physics_volume_at(client, &mut self.resources, views, point) {
            Ok(props) => props.veil,
            Err(error) => {
                if self.warned.insert(error.clone()) {
                    log::warn!("volume veil: {error}");
                }
                None
            }
        }
    }

    pub fn forget(&mut self, object_id: i32) {
        self.state.forget(object_id);
    }

    pub fn foot_volumes(&self) -> &std::collections::HashMap<i32, FootVolume> {
        &self.state.foot
    }

    pub fn swim_ticks(&self) -> &std::collections::HashMap<i32, f32> {
        &self.state.swim
    }

    pub fn is_swimming(&self, object_id: i32) -> bool {
        self.state.is_swimming(object_id)
    }

    #[cfg(test)]
    pub fn mark_swimming(&mut self, object_id: i32) {
        self.state.mark_swimming(object_id);
    }

    pub fn snapshot(&self, world: &killer_world::World) -> Vec<(i32, Vec3)> {
        self.state.snapshot(world)
    }

    pub fn take_calls(&mut self) -> Vec<(i32, ControllerCall)> {
        std::mem::take(&mut self.state.calls)
    }

    pub fn apply(&mut self, world: &mut killer_world::World, before: &[(i32, Vec3)], views: &[View], spawned: &[Spawned], dt: f32, options: &killer_assets::options::ClientOptions) -> Vec<i32> {
        let handled = Vec::new();
        self.state.retain_present(world);
        if self.disabled || before.is_empty() || views.is_empty() || dt <= 0.0 {
            return handled;
        }
        if self.client.is_none() {
            match Client::open(&self.root) {
                Ok(client) => self.client = Some(client),
                Err(error) => {
                    log::warn!("walk physics is off: {error}");
                    self.disabled = true;
                    return handled;
                }
            }
        }
        let Some(client) = self.client.as_mut() else { return handled };
        let started = killer_platform::time::Instant::now();
        let (handled, error) = walk_entities(client, &mut self.resources, &mut self.state, world, Frame { before, views, spawned, dt, options });
        if started.elapsed().as_millis() > 100 {
            log::warn!(
                "walk physics took {:?} with {} tile(s): {}",
                started.elapsed(),
                views.len(),
                views.iter().map(|view| view.name.as_str()).collect::<Vec<_>>().join(",")
            );
        }
        if let Some(error) = error
            && self.warned.insert(error.clone())
        {
            log::warn!("walk physics: {error}");
        }
        handled
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FootVolume {
    pub grass: bool,
    pub water: bool,
    /// Where the surface of the water crosses the body.
    pub water_surface: Option<Vec3>,
    pub step: bool,
    pub step_sound_id: i32,
}

#[derive(Default)]
pub struct WalkState {
    falling: std::collections::HashMap<i32, Vec3>,
    /// The height at which the pawns in the air left the ground.
    fell_from: std::collections::HashMap<i32, f32>,
    pub foot: std::collections::HashMap<i32, FootVolume>,
    pub swim: std::collections::HashMap<i32, f32>,
    grounded: std::collections::HashSet<i32>,
    /// The pawns whose ground is not loaded: the physics leaves them where the world puts them.
    waiting: std::collections::HashSet<i32>,
    /// Where the physics left each pawn: one that is somewhere else has been put there by the world.
    left: std::collections::HashMap<i32, Vec3>,
    swimming: std::collections::HashSet<i32>,
    surfaced: std::collections::HashSet<i32>,
    pub calls: Vec<(i32, ControllerCall)>,
    rand: Option<crate::world_sound::CrtRand>,
    grass: Option<(std::sync::Weak<ue2_level::Level>, bool, killer_assets::scene::deco::GrassField)>,
}

impl WalkState {
    pub fn forget(&mut self, object_id: i32) {
        self.falling.remove(&object_id);
        self.fell_from.remove(&object_id);
        self.grounded.remove(&object_id);
        self.waiting.remove(&object_id);
        self.left.remove(&object_id);
        self.swimming.remove(&object_id);
        self.surfaced.remove(&object_id);
    }

    pub fn retain_present(&mut self, world: &killer_world::World) {
        let present = |id: &i32| world.entities.contains_key(id) || world.me.as_ref().is_some_and(|me| me.object_id == *id);
        self.falling.retain(|id, _| present(id));
        self.fell_from.retain(|id, _| present(id));
        self.foot.retain(|id, _| present(id));
        self.swim.retain(|id, _| present(id));
        self.grounded.retain(|id| present(id));
        self.waiting.retain(|id| present(id));
        self.left.retain(|id, _| present(id));
        self.swimming.retain(|id| present(id));
        self.surfaced.retain(|id| present(id));
    }

    #[cfg(test)]
    pub fn is_grounded(&self, object_id: i32) -> bool {
        self.grounded.contains(&object_id)
    }

    #[cfg(test)]
    pub fn is_falling(&self, object_id: i32) -> bool {
        self.falling.contains_key(&object_id)
    }

    pub fn is_swimming(&self, object_id: i32) -> bool {
        self.swimming.contains(&object_id)
    }

    #[cfg(test)]
    pub fn mark_swimming(&mut self, object_id: i32) {
        self.swimming.insert(object_id);
    }

    /// The pawns that walk on the level. The deck of a vehicle is not part of it and carries its passengers itself, and
    /// a pawn that rises out of the ground or comes down to it at its enter event is moved by that until it stands.
    pub fn snapshot(&self, world: &killer_world::World) -> Vec<(i32, Vec3)> {
        let moves = |entity: &&killer_world::Entity| {
            entity.dest.is_some() || !self.grounded.contains(&entity.object_id) || self.swimming.contains(&entity.object_id)
        };
        let pawns = world.me.iter().chain(world.entities.values().filter(moves));
        let rises = |entity: &killer_world::Entity| world.rising.contains_key(&entity.object_id);
        let walks = |entity: &&killer_world::Entity| entity.vehicle.is_none() && !rises(entity);
        pawns.filter(walks).map(|entity| (entity.object_id, entity.position)).collect()
    }
}

/// Down a slope the simulation leaves the ground for a frame at a time, so a pawn shows a fall when it is lower than a
/// step.
fn note_fall(state: &mut WalkState, entity: &mut killer_world::Entity, height: f32) {
    state.fell_from.insert(entity.object_id, height);
    entity.anim.falling = height - entity.position.z > killer_world::walk::MAX_STEP_HEIGHT;
}

/// Share of a frame's step below which a swimmer is stalled; a fixed length could exceed the whole step.
pub const SWIM_STALLED: f32 = 0.25;

fn swim_move_over(entity: &killer_world::Entity, walker: &killer_world::walk::Walker, from: Vec3, dt: f32) -> bool {
    let Some(dest) = entity.dest else { return false };
    if (dest - walker.location).length() <= entity.collision_radius.min(killer_world::movement::REACHED_RADIUS_CAP) {
        return true;
    }
    if !walker.head_in_water {
        return false;
    }
    (walker.location - from).length() < SWIM_STALLED * walker.move_speed * dt
}

pub const HEAD_OFFSET: f32 = 13.0;
pub const STEP_SOUND_ID_MAX: i32 = 1000;
pub const LANDING_RAND_SEED: u32 = 0x2545_f491;

pub fn step_sound_entry(musicinfo: &std::collections::HashMap<u32, Vec<String>>, step_sound_id: i32) -> Option<&[String]> {
    if !(1..=STEP_SOUND_ID_MAX).contains(&step_sound_id) {
        return None;
    }
    musicinfo.get(&step_sound_id.unsigned_abs()).map(Vec::as_slice).filter(|names| !names.is_empty())
}

pub fn step_sound_name(names: Option<&[String]>, mut rand: impl FnMut() -> i32) -> Option<&String> {
    let names = names?;
    let count = i32::try_from(names.len()).ok()?;
    names.get(usize::try_from(rand().rem_euclid(count)).ok()?)
}

/// Stands a pawn on the floor that the collision has under it, searched as `GroundGrid::placement_floor` searches
/// the drawn one. A swimmer stays where it floats.
fn stand_on_collision(sweep: &mut WorldSweep<'_>, entity: &mut killer_world::Entity) {
    use crate::ground::{ENGINE_PLACE_ABOVE, ENGINE_PLACE_BELOW, ENGINE_PLACE_RETRIES, ENGINE_PLACE_STEP};
    let at = entity.position;
    if physics_volume_at(sweep.client, sweep.resources, sweep.views, at).is_ok_and(|volume| volume.l2_water) {
        return;
    }
    let extent = Vec3::new(entity.collision_radius, entity.collision_radius, entity.collision_height);
    let rest = (0..ENGINE_PLACE_RETRIES).find_map(|retry| {
        let widen = ENGINE_PLACE_STEP * retry as f32;
        let top = at.with_z(at.z + ENGINE_PLACE_ABOVE + widen);
        let bottom = at.with_z(at.z - ENGINE_PLACE_BELOW - entity.collision_height - widen);
        sweep.line_check(top, bottom, extent, WORLD_FLAGS).filter(|(hit, _)| hit.time > 0.0).map(|(_, rest)| rest.z)
    });
    if let Some(rest) = rest {
        entity.position.z = rest;
    }
}

/// Where the physics takes a pawn from. One that the world has put where it is (a spawn, a teleport, a position from
/// the server) may stand in a slope or in a wall, and a sweep does not see what it starts in: it gets a free spot
/// first, as the engine gives one to an actor it places.
fn start_spot<S: Sweep>(sweep: &mut S, placed: bool, from: Vec3, extent: Vec3) -> Vec3 {
    let mut spot = from;
    if placed && killer_world::walk::find_spot(sweep, extent, &mut spot) == Some(true) { spot } else { from }
}

fn volume_of(props: &killer_assets::collision::resources::PhysicsProps) -> killer_world::walk::Volume {
    killer_world::walk::Volume {
        gravity: Vec3::from(props.gravity),
        zone_velocity: Vec3::from(props.zone_velocity),
        terminal_velocity: props.terminal_velocity,
        ground_friction: props.ground_friction,
        fluid_friction: props.fluid_friction,
        water: props.l2_water,
    }
}

pub struct Frame<'a> {
    pub before: &'a [(i32, Vec3)],
    pub views: &'a [View],
    pub spawned: &'a [Spawned],
    pub dt: f32,
    pub options: &'a killer_assets::options::ClientOptions,
}

pub fn walk_entities(client: &mut Client, resources: &mut Resources, state: &mut WalkState, world: &mut killer_world::World, frame: Frame<'_>) -> (Vec<i32>, Option<String>) {
    let Frame { before, views, spawned, dt, options } = frame;
    use killer_world::walk::{AI_CONTROLLER_MIN_HIT_WALL, CONTROLLER_MIN_HIT_WALL, Controller, Landing, Outcome, Walker, enter_swimming, floor_probe, phys_falling, phys_swimming, phys_walking, process_landed, safe_normal};
    let mut handled = Vec::new();
    state.swim.clear();
    state.calls.clear();
    let world_me = world.me.as_ref().map(|me| me.object_id);
    let safe_direction = safe_normal;
    let mut sweep = WorldSweep::new(client, resources, views);
    sweep.spawned.extend_from_slice(spawned);
    let started: std::collections::HashMap<i32, Vec3> = before.iter().copied().collect();
    let mut bodies: std::collections::HashMap<i32, Target> = world
        .me
        .iter()
        .chain(world.entities.values())
        .filter(|entity| !entity.dead && entity.collision_radius > 0.0 && entity.collision_height > 0.0)
        .map(|entity| {
            let position = started.get(&entity.object_id).copied().unwrap_or(entity.position);
            (entity.object_id, Target { object_id: entity.object_id, spawned: entity.spawned, position, radius: entity.collision_radius, height: entity.collision_height })
        })
        .collect();
    let mut previous: Option<i32> = None;
    for &(object_id, from) in before {
        if let Some(done) = previous.replace(object_id) {
            let moved = if world_me == Some(done) { world.me.as_ref() } else { world.entities.get(&done) };
            if let (Some(entity), Some(body)) = (moved, bodies.get_mut(&done)) {
                body.position = entity.position;
            }
        }
        let found = if world_me == Some(object_id) { world.me.as_mut() } else { world.entities.get_mut(&object_id) };
        let Some(entity) = found else { continue };
        if entity.collision_radius <= 0.0 || entity.collision_height <= 0.0 {
            continue;
        }
        entity.anim.falling = false;
        // Where its ground is not loaded a pawn has nothing to walk on or to fall to: it keeps the place the world
        // gives it. When the ground comes it is stood on it like a spawned pawn, and then the physics has it.
        let mut loaded = ground_loaded(sweep.client, sweep.resources, views, entity.position);
        if loaded == Ok(true) && from.truncate() != entity.position.truncate() {
            loaded = ground_loaded(sweep.client, sweep.resources, views, from);
        }
        if loaded != Ok(true) {
            sweep.error = sweep.error.take().or(loaded.err());
            state.forget(object_id);
            state.waiting.insert(object_id);
            continue;
        }
        if state.waiting.remove(&object_id) {
            stand_on_collision(&mut sweep, entity);
            continue;
        }
        let fell_from = state.fell_from.remove(&object_id).unwrap_or(from.z);
        let velocity = (entity.position - from).with_z(0.0) / dt;
        if velocity.length() > MAX_PLANAR_SPEED {
            state.grounded.remove(&object_id);
            state.falling.remove(&object_id);
            continue;
        }
        sweep.current = object_id;
        sweep.targets.clear();
        if killer_world::walk::pawn_blocks_mover(killer_world::walk::LINEAGE_PAWN_CAN_IGNORE_COLLISION, killer_world::walk::LINEAGE_PAWN_CAN_BE_IGNORED_COLLISION) {
            sweep.targets.extend(bodies.iter().filter(|(id, _)| **id != object_id).map(|(_, target)| *target));
        }
        let extent = Vec3::new(entity.collision_radius, entity.collision_radius, entity.collision_height);
        let from = start_spot(&mut sweep, state.left.get(&object_id) != Some(&from), from, extent);
        let mut walker = Walker::new(from, entity.collision_radius, entity.collision_height);
        walker.on_world = state.grounded.contains(&object_id);
        walker.velocity = velocity;
        walker.acceleration = velocity;
        let around = match (
            physics_volume_at(sweep.client, sweep.resources, views, from),
            physics_volume_at(sweep.client, sweep.resources, views, from + Vec3::Z * HEAD_OFFSET),
            physics_volume_at(sweep.client, sweep.resources, views, from - Vec3::Z * entity.collision_height),
        ) {
            (Ok(body), Ok(head), Ok(foot)) => Some((body, head, foot)),
            (Err(error), ..) | (_, Err(error), _) | (.., Err(error)) => {
                sweep.error.get_or_insert(error);
                None
            }
        };
        let Some((body, head, foot)) = around else { continue };
        walker.volume = volume_of(&body);
        walker.head_in_water = head.l2_water;
        let mut grass = false;
        if world_me == Some(object_id) && let Some(view) = views.first() {
            let fresh = state.grass.as_ref().is_some_and(|(level, deco, _)| *deco == options.render_deco && level.upgrade().is_some_and(|level| Arc::ptr_eq(&level, &view.level)));
            if !fresh {
                let field = killer_assets::scene::decoration_points(sweep.client, &view.level, options);
                state.grass = Some((Arc::downgrade(&view.level), options.render_deco, field));
            }
            grass = state.grass.as_ref().is_some_and(|(_, _, field)| field.count_within(from.x, from.y, killer_assets::scene::deco::GrassField::RADIUS) > 1);
        }
        let mut surface = None;
        if foot.l2_water {
            let half = Vec3::Z * entity.collision_height;
            let (top, bottom) = (from + half, from - half);
            surface = water_surface(sweep.client, sweep.resources, views, top, bottom).unwrap_or_else(|error| {
                sweep.error.get_or_insert(error);
                None
            });
        }
        state.foot.insert(
            object_id,
            FootVolume {
                grass,
                water: foot.l2_water,
                water_surface: surface,
                step: foot.l2_step,
                step_sound_id: foot.step_sound_id,
            },
        );
        let mut remaining = dt;
        walker.human = world_me == Some(object_id);
        walker.controller = if walker.human { Controller::Player } else { Controller::Ai };
        walker.my_controller = walker.human;
        walker.moving = entity.dest.is_some();
        walker.min_hit_wall = if walker.human { CONTROLLER_MIN_HIT_WALL } else { AI_CONTROLLER_MIN_HIT_WALL };
        walker.move_speed = entity.speed();
        walker.destination = entity.dest;
        walker.acceleration = entity.dest.map_or(Vec3::ZERO, |dest| safe_direction(dest - from));
        let mut swimming = state.swimming.contains(&object_id);
        // As in the engine, a swimmer with its head out of the water alternates swim and fall steps, staying a swimmer.
        let surfaced = swimming && state.surfaced.remove(&object_id);
        if surfaced {
            swimming = false;
            state.swim.insert(object_id, dt);
        }
        if swimming {
            walker.velocity = state.falling.get(&object_id).copied().unwrap_or(Vec3::ZERO);
            entity.swimming = true;
            state.swim.insert(object_id, dt);
            match phys_swimming(&mut sweep, &mut walker, dt) {
                Outcome::Surfaced { .. } => {
                    entity.on_water_floor = walker.on_water_floor;
                    state.surfaced.insert(object_id);
                    state.falling.insert(object_id, walker.velocity);
                    entity.position = walker.location;
                    handled.push(object_id);
                    continue;
                }
                _ => {
                    entity.on_water_floor = walker.on_water_floor;
                    state.falling.insert(object_id, walker.velocity);
                    if swim_move_over(entity, &walker, from, dt) {
                        entity.dest = None;
                        if let Some(heading) = entity.stop_heading.take() {
                            entity.set_heading(heading);
                        }
                    }
                    entity.position = walker.location;
                    handled.push(object_id);
                    continue;
                }
            }
        }
        if !swimming && (surfaced || !state.grounded.contains(&object_id)) {
            let fall_velocity = state.falling.get(&object_id).copied().unwrap_or(Vec3::ZERO);
            walker.velocity = fall_velocity;
            let old_velocity = walker.velocity;
            match phys_falling(&mut sweep, &mut walker, dt, 0) {
                Outcome::Landed { remaining: left, .. } => {
                    state.swimming.remove(&object_id);
                    entity.swimming = false;
                    entity.on_water_floor = false;
                    let landing = {
                        let generator = state.rand.get_or_insert(crate::world_sound::CrtRand::seeded(LANDING_RAND_SEED));
                        let mut frand = || generator.fraction();
                        process_landed(&mut sweep, &mut walker, !entity.dead, &mut frand)
                    };
                    match landing {
                        Landing::Respotted => {
                            state.falling.insert(object_id, walker.velocity);
                            entity.position = walker.location;
                            note_fall(state, entity, fell_from);
                            handled.push(object_id);
                            continue;
                        }
                        Landing::Stopped => {
                            state.falling.remove(&object_id);
                            state.grounded.insert(object_id);
                            entity.position = walker.location;
                            handled.push(object_id);
                            continue;
                        }
                        Landing::Landed => {}
                    }
                    state.falling.remove(&object_id);
                    state.grounded.insert(object_id);
                    walker.on_world = true;
                    remaining = left;
                    walker.velocity = velocity;
                }
                Outcome::Swimming { remaining: left } => {
                    enter_swimming(&mut sweep, &mut walker, from, old_velocity, dt, left, 0);
                    state.swimming.insert(object_id);
                    entity.swimming = true;
                    entity.on_water_floor = false;
                    state.falling.insert(object_id, walker.velocity);
                    entity.position = walker.location;
                    handled.push(object_id);
                    continue;
                }
                _ => {
                    state.swimming.remove(&object_id);
                    entity.swimming = false;
                    entity.on_water_floor = false;
                    state.falling.insert(object_id, walker.velocity);
                    entity.position = walker.location;
                    note_fall(state, entity, fell_from);
                    handled.push(object_id);
                    continue;
                }
            }
        }
        match phys_walking(&mut sweep, &mut walker, remaining) {
            Outcome::Walking | Outcome::Halted => {
                entity.position = walker.location;
                entity.blocked = walker.location.truncate() == from.truncate();
                handled.push(object_id);
            }
            Outcome::Swimming { remaining: left } => {
                let old_velocity = velocity;
                if matches!(enter_swimming(&mut sweep, &mut walker, from, old_velocity, dt, left, 0), Outcome::Swimming { .. }) {
                    state.swimming.insert(object_id);
                    entity.swimming = true;
                    entity.on_water_floor = false;
                    state.grounded.remove(&object_id);
                    state.falling.insert(object_id, walker.velocity);
                }
                entity.position = walker.location;
                handled.push(object_id);
            }
            Outcome::Blocked => {
                entity.blocked = walker.location.truncate() == from.truncate();
                let mut start = Walker::new(from, entity.collision_radius, entity.collision_height);
                start.on_world = true;
                if floor_probe(&mut sweep, &start).time >= 1.0 {
                    state.grounded.remove(&object_id);
                }
                entity.position = walker.location;
                handled.push(object_id);
            }
            Outcome::Falling { .. } => {
                state.grounded.remove(&object_id);
                state.falling.insert(object_id, walker.velocity);
                entity.position = walker.location;
                note_fall(state, entity, fell_from);
                handled.push(object_id);
            }
            Outcome::Landed { .. } | Outcome::Surfaced { .. } => {}
        }
    }
    for &object_id in &handled {
        let pawn = if world_me == Some(object_id) { world.me.as_ref() } else { world.entities.get(&object_id) };
        if let Some(pawn) = pawn {
            state.left.insert(object_id, pawn.position);
        }
    }
    state.calls.append(&mut sweep.calls);
    (handled, sweep.error.take())
}

#[cfg(test)]
mod tests {
    #[test]
    fn walk_state_forgets_the_actors_that_left_the_world() {
        let mut state = WalkState::default();
        let mut world = killer_world::World::default();
        world.entities.insert(7, crate::characters::demo_entity(7, killer_world::EntityKind::Npc { npc_id: 1, rhand: 0, chest: 0, lhand: 0, attackable: true }, Vec3::ZERO, 0, 20.0));
        for id in [7, 8] {
            state.falling.insert(id, Vec3::ZERO);
            state.fell_from.insert(id, 0.0);
            state.foot.insert(id, FootVolume::default());
            state.swim.insert(id, 0.0);
            state.grounded.insert(id);
            state.swimming.insert(id);
        }
        state.retain_present(&world);
        assert_eq!(state.falling.keys().copied().collect::<Vec<_>>(), [7]);
        assert_eq!(state.fell_from.keys().copied().collect::<Vec<_>>(), [7]);
        assert_eq!(state.foot.keys().copied().collect::<Vec<_>>(), [7]);
        assert_eq!(state.swim.keys().copied().collect::<Vec<_>>(), [7]);
        assert_eq!(state.grounded.iter().copied().collect::<Vec<_>>(), [7]);
        assert_eq!(state.swimming.iter().copied().collect::<Vec<_>>(), [7]);
    }

    use super::*;

    /// A level floor at height zero, solid under it.
    struct Floor(u32);

    impl Sweep for Floor {
        fn water_surface_crossed(&mut self, _from: Vec3, _to: Vec3) -> bool {
            false
        }

        fn sweep(&mut self, start: Vec3, end: Vec3, extent: Vec3, flags: u32) -> Option<SweepHit> {
            self.line_check(start, end, extent, flags).map(|(hit, _)| hit)
        }

        fn line_check(&mut self, start: Vec3, end: Vec3, extent: Vec3, _flags: u32) -> Option<(SweepHit, Vec3)> {
            self.0 += 1;
            let time = (start.z - extent.z) / (start.z - end.z);
            (0.0..1.0).contains(&time).then(|| (SweepHit::world(time, Vec3::Z), start + (end - start) * time))
        }

        fn encroaching(&mut self, location: Vec3, extent: Vec3) -> Option<bool> {
            self.0 += 1;
            Some(location.z - extent.z < 0.0)
        }

        fn controller_call(&mut self, _call: ControllerCall) {}
    }

    #[test]
    fn a_pawn_put_into_the_floor_by_the_world_starts_from_a_free_spot() {
        let extent = Vec3::new(9.0, 9.0, 23.0);
        let sunk = Vec3::new(0.0, 0.0, 18.0);
        let mut floor = Floor(0);
        // Where the physics itself left the pawn nothing is asked.
        assert_eq!(start_spot(&mut floor, false, sunk, extent), sunk);
        assert_eq!(floor.0, 0);
        let spot = start_spot(&mut floor, true, sunk, extent);
        assert!(spot.z >= extent.z && spot.z < extent.z + 3.0 && spot.truncate() == sunk.truncate(), "{spot}");
        // A pawn that stands free stays where it was put.
        let free = Vec3::new(0.0, 0.0, 25.0);
        assert_eq!(start_spot(&mut floor, true, free, extent), free);
    }

    #[test]
    fn a_pawn_keeps_its_place_until_the_ground_under_it_is_loaded() {
        let root = std::env::temp_dir().join(format!("killer-unloaded-ground-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut client = Client::open(&root).unwrap();
        let mut resources = Resources::default();
        let options = killer_assets::options::ClientOptions::default();
        let view = |name: &str| View { name: name.into(), level: Default::default(), poses: Default::default() };
        // The middle of 22_22 and of its neighbour 23_22; neither level has a floor.
        let here = Vec3::new(81920.0, 147456.0, 0.0);
        let there = here + Vec3::X * 32768.0;
        let mut world = crate::characters::demo_world(here, 0, 0);
        let me = world.me.as_mut().unwrap();
        (me.position, me.collision_radius, me.collision_height) = (here, 9.0, 23.0);
        let kind = killer_world::EntityKind::Npc { npc_id: 1, rhand: 0, chest: 0, lhand: 0, attackable: true };
        let mut npc = crate::characters::demo_entity(7, kind, there, 0, 23.0);
        npc.collision_radius = 9.0;
        world.entities.insert(7, npc);
        let mut state = WalkState::default();
        let mut step = |world: &mut killer_world::World, state: &mut WalkState, views: &[View]| {
            for _ in 0..10 {
                let before = state.snapshot(world);
                world.tick(1.0 / 60.0);
                let frame = Frame { before: &before, views, spawned: &[], dt: 1.0 / 60.0, options: &options };
                assert_eq!(walk_entities(&mut client, &mut resources, state, world, frame).1, None);
            }
        };
        step(&mut world, &mut state, &[view("22_22")]);
        assert!(world.me.as_ref().unwrap().position.z < here.z, "over a loaded tile with no floor a pawn falls");
        assert_eq!(world.entities[&7].position, there, "over a tile that is not loaded there is nothing to fall to");
        step(&mut world, &mut state, &[view("22_22"), view("23_22")]);
        assert!(world.entities[&7].position.z < there.z, "the tile is loaded and the physics has the pawn");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_pawn_shows_a_fall_only_when_it_is_lower_than_a_step() {
        let kind = killer_world::EntityKind::Npc { npc_id: 1, rhand: 0, chest: 0, lhand: 0, attackable: true };
        let mut state = WalkState::default();
        let falling = [100.0, 91.0, 89.0].map(|z| {
            let mut pawn = crate::characters::demo_entity(7, kind.clone(), Vec3::Z * z, 0, 20.0);
            note_fall(&mut state, &mut pawn, 100.0);
            pawn.anim.falling
        });
        assert_eq!(falling, [false, false, true]);
        state.forget(7);
        assert!(state.fell_from.is_empty());
    }

    #[test]
    fn step_sound_name_reads_music_info_ids_one_to_a_thousand_and_rolls_rand_modulo_the_count() {
        let mut musicinfo = std::collections::HashMap::new();
        musicinfo.insert(0, vec!["INTRO".to_owned()]);
        musicinfo.insert(7, vec!["S.a".to_owned(), "S.b".to_owned(), "S.c".to_owned()]);
        musicinfo.insert(1000, vec!["S.last".to_owned()]);
        musicinfo.insert(1001, vec!["S.out".to_owned()]);
        musicinfo.insert(9, Vec::new());
        assert_eq!(step_sound_entry(&musicinfo, 0), None);
        assert_eq!(step_sound_entry(&musicinfo, -7), None);
        assert_eq!(step_sound_entry(&musicinfo, 1001), None);
        assert_eq!(step_sound_entry(&musicinfo, 9), None);
        assert_eq!(step_sound_entry(&musicinfo, 8), None);
        assert_eq!(step_sound_entry(&musicinfo, 1000).map(<[String]>::len), Some(1));
        let names = step_sound_entry(&musicinfo, 7);
        assert_eq!(step_sound_name(names, || 32767).map(String::as_str), Some("S.b"));
        assert_eq!(step_sound_name(names, || 5).map(String::as_str), Some("S.c"));
        let mut rolled = false;
        assert_eq!(step_sound_name(None, || { rolled = true; 0 }), None);
        assert!(!rolled);
    }
}
