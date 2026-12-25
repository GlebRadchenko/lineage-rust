use super::grid::Grid;
use crate::client::Client;
use crate::pace::{Pace,at_once};
use l2_catalog::StaticCollision;
use rustc_hash::{FxHashMap,FxHashSet};
use std::{borrow::Cow, collections::{BTreeSet,HashMap}, sync::{Arc,OnceLock,Weak}};
use ue2_level::{BspModel,Level,Placement};

#[derive(Clone)]
pub struct Bounds {
    pub bounds: [[f32;3];2],
    pub model: Option<String>,
}

pub struct Actor {
    pub index: usize,
    pub trace_flags: u32,
    pub primitive: Primitive,
    pub pre_pivot: [f32;3],
    pub static_mesh_actor: bool,
    pub immediately_stop: bool,
    pub pushable_mass: Option<f32>,
    /// `None` when the brush model is missing.
    pub placed: Option<Placed>,
    /// The mesh of `primitive`, once a sweep has met it.
    pub(super) mesh: OnceLock<Arc<StaticCollision>>,
}

#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub transform: glam::Mat4,
    pub world_to_local: glam::Mat4,
    pub corners: Option<(glam::Vec3,glam::Vec3)>,
}

impl Placed {
    /// `actor` at `placement`, with the bounds of its shape in `bounds`.
    pub(super) fn new(
        actor: &ue2_level::Actor, placement: Placement, pre_pivot: [f32;3], bounds: Option<[[f32;3];2]>,
    ) -> Self {
        let transform = super::transform::actor(placement,actor.scale,pre_pivot);
        let world_to_local = super::transform::world_to_local(placement,actor.draw_scale,actor.draw_scale_3d,pre_pivot);
        Self { transform,world_to_local,corners:bounds.map(|bounds| super::world::world_box(bounds,transform)) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsProps {
    pub gravity: [f32;3],
    pub zone_velocity: [f32;3],
    pub ground_friction: f32,
    pub terminal_velocity: f32,
    pub fluid_friction: f32,
    pub priority: i32,
    pub water: bool,
    pub l2_water: bool,
    pub l2_step: bool,
    pub step_sound_id: i32,
    /// The veil laid over the 3D picture while the eye is inside the volume: its `DistanceFogColor` (RGBA bytes) when
    /// `bUseCellophane` and `bUseDistanceFogColor` are true. The blend `out = scene * (1 - a) + color * a`, `a = A / 255`,
    /// is fitted to a screenshot of the original client (red pool of 24_20, 0.25·(184, 12, 37)), not read from the engine.
    pub veil: Option<[u8;4]>,
}

pub struct VolumeActor<P> {
    pub index: usize,
    pub brush: String,
    pub pre_pivot: [f32;3],
    pub props: P,
    pub placed: std::sync::OnceLock<Placed>,
}

#[derive(Clone, Copy, Debug)]
pub struct MusicProps {
    pub music_id: i32,
    pub force_play: bool,
    pub looped: bool,
}

pub enum Primitive {
    Mesh(String),
    Model(String),
    Cylinder { radius: f32, height: f32 },
}

pub const COLLISION_FIELDS: [&str;9] = ["bCollideActors","bWorldGeometry","bBlockNonZeroExtentTraces","bUseCylinderCollision","bProjTarget","bBlockActors","bBlockPlayers","bImmediatelyStop","bPushable"];

pub fn eligible_trace_flags(mover: bool, flags: &[bool;9]) -> Option<u32> {
    let trace_flags = if mover { 2 } else if flags[1] { 0x80 } else if flags[4] || (flags[5] && flags[6]) { 0x20 } else { 0 };
    (flags[0] && flags[2] && trace_flags != 0).then_some(trace_flags)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClassCollision {
    pub trace_flags: u32,
    pub cylinder: Option<(f32,f32)>,
    pub pre_pivot: [f32;3],
    pub draw_scale: f32,
    pub draw_scale_3d: [f32;3],
    pub static_mesh_actor: bool,
    pub immediately_stop: bool,
    pub pushable_mass: Option<f32>,
}

impl ClassCollision {
    pub fn scale(&self) -> [f32;3] {
        self.draw_scale_3d.map(|axis| axis * self.draw_scale)
    }

    pub fn unscaled(&self) -> bool {
        self.draw_scale == 1.0 && self.draw_scale_3d == [1.0;3]
    }
}

#[derive(Default)]
pub struct Tile {
    pub actors: Vec<Actor>,
    pub grid: Grid,
    /// Index in `actors` by actor name.
    pub names: FxHashMap<String,usize>,
    pub volumes: Vec<VolumeActor<PhysicsProps>>,
    pub default_volume: Option<PhysicsProps>,
    pub music_volumes: Vec<VolumeActor<MusicProps>>,
    pub terrains: Vec<super::terrain::Vertices>,
    /// Each zone with a terrain and its index in `terrains`.
    pub terrain_zones: Vec<(usize,usize)>,
}

impl Tile {
    /// The meshes of the actors, and the models of the actors and volumes.
    fn shapes(&self) -> (BTreeSet<&str>,BTreeSet<&str>) {
        let volumes = self.volumes.iter().map(|volume| volume.brush.as_str());
        let music = self.music_volumes.iter().map(|volume| volume.brush.as_str());
        let mut models: BTreeSet<_> = volumes.chain(music).collect();
        let mut meshes = BTreeSet::new();
        for actor in &self.actors {
            match &actor.primitive {
                Primitive::Mesh(path) => drop(meshes.insert(path.as_str())),
                Primitive::Model(path) => drop(models.insert(path.as_str())),
                Primitive::Cylinder { .. } => {}
            }
        }
        (meshes,models)
    }
}

enum Volume {
    Physics(VolumeActor<PhysicsProps>),
    /// The level's `DefaultPhysicsVolume`, which holds wherever no other volume does.
    Default(PhysicsProps),
    Music(VolumeActor<MusicProps>),
}

fn lowercase(path: &str) -> Cow<'_, str> {
    if path.bytes().any(|byte| byte.is_ascii_uppercase() || !byte.is_ascii()) { Cow::Owned(path.to_lowercase()) } else { Cow::Borrowed(path) }
}

#[derive(Default)]
pub struct Resources {
    bounds: FxHashMap<String,Bounds>,
    meshes: FxHashMap<String,Arc<StaticCollision>>,
    models: FxHashMap<String,Arc<BspModel>>,
    tiles: Vec<(Weak<Level>,Arc<Tile>)>,
    classes: FxHashMap<String,Option<ClassCollision>>,
}

impl Resources {
    pub fn tile(&mut self, client: &mut Client, name: &str, level: &Arc<Level>) -> Result<Arc<Tile>,String> {
        self.tiles.retain(|(level,_)| level.strong_count() > 0);
        if let Some((_,tile)) = self.tiles.iter().find(|(key,_)| key.ptr_eq(&Arc::downgrade(level))) { return Ok(tile.clone()); }
        at_once(async |pace| self.load_tile(pace,client,name,level).await)
    }

    /// Loads a tile with the meshes and models of its actors, so that no sweep has to wait for one of them.
    /// They stay as long as a loaded tile has them. A sweep reads any other shape when it meets it.
    pub async fn load_tile_with_shapes(
        &mut self,
        pace: &Pace,
        client: &mut Client,
        name: &str,
        level: &Arc<Level>,
    ) -> Result<(),String> {
        let tile = self.load_tile(pace,client,name,level).await?;
        let (meshes, models) = tile.shapes();
        let meshes: Vec<_> = meshes.into_iter().collect();
        let simple = pace.read_each(client,&meshes,|client,path| self.mesh(client,path).ok()?.model.clone()).await;
        let mut models: Vec<_> = models.into_iter().map(str::to_owned).chain(simple.into_iter().flatten()).collect();
        models.sort_unstable();
        models.dedup();
        pace.read_each(client,&models,|client,path| drop(self.model(client,path))).await;
        Ok(())
    }

    /// Drops the tiles whose level is gone and the shapes that none of the others has.
    fn drop_unused(&mut self) {
        self.tiles.retain(|(level,_)| level.strong_count() > 0);
        let (mut meshes, mut models) = (FxHashSet::default(), FxHashSet::default());
        for (_,tile) in &self.tiles {
            let own = tile.shapes();
            meshes.extend(own.0.into_iter().map(lowercase));
            models.extend(own.1.into_iter().map(lowercase));
        }
        self.meshes.retain(|path,_| meshes.contains(path.as_str()));
        models.extend(self.meshes.values().filter_map(|mesh| mesh.model.as_deref()).map(lowercase));
        self.models.retain(|path,_| models.contains(path.as_str()));
    }

    pub async fn load_tile(
        &mut self,
        pace: &Pace,
        client: &mut Client,
        name: &str,
        level: &Arc<Level>,
    ) -> Result<Arc<Tile>,String> {
        self.drop_unused();
        let fields = COLLISION_FIELDS;
        let mut classes = HashMap::new();
        let mut sizes = HashMap::new();
        let mut static_mesh_actors = HashMap::new();
        let mut decorations = HashMap::new();
        let mut masses = HashMap::new();
        let level_actors = level.actors.iter().enumerate().collect::<Vec<_>>();
        type Indexed<'a> = (usize,&'a ue2_level::Actor);
        let read_actor = |client: &mut Client,&(index,actor): &Indexed<'_>| -> Result<Option<Actor>,String> {
            let path = format!("{name}.{}",actor.name);
            let (class,flags,pre_pivot,brush,size,mass) = client.catalog().inspect_object(&path,"",|package,file,export| {
                let properties = ue2_assets::object_properties(package,file,export).ok()?;
                let brush = ue2_assets::find(&properties,"Brush").and_then(|p| p.object(package)).and_then(|object| match object {
                    ue2_package::ObjectRef::Null => None,
                    ue2_package::ObjectRef::Export(_) => Some(format!("{name}.{}",package.object_path(object))),
                    _ => Some(package.object_path(object)),
                });
                let size = ["CollisionRadius","CollisionHeight"].map(|name| ue2_assets::find(&properties,name).and_then(ue2_assets::Property::float));
                let mass = ue2_assets::find(&properties,"Mass").and_then(ue2_assets::Property::float);
                Some((package.object_path(export.class),fields.map(|name| ue2_assets::find(&properties,name).and_then(ue2_assets::Property::bool)),
                    ue2_assets::find(&properties,"PrePivot").and_then(ue2_assets::Property::vector).unwrap_or([0.0;3]),brush,size,mass))
            }).ok_or_else(|| format!("collision properties missing: {path}"))?;
            if !classes.contains_key(&class) {
                let defaults = client.class_boolean_defaults(&class,&fields).map_err(|e| format!("defaults {class}: {e}"))?;
                classes.insert(class.clone(),defaults);
            }
            let defaults = &classes[&class];
            let flags: [bool;9] = std::array::from_fn(|i| flags[i].or_else(|| defaults.get(fields[i]).copied()).unwrap_or(false));
            let Some(trace_flags) = eligible_trace_flags(actor.mover.is_some(),&flags) else { return Ok(None); };
            let resolved = actor.static_mesh.as_ref().filter(|mesh| client.catalog().inspect_object(mesh,"StaticMesh",|_,_,_| Some(())).is_some());
            let primitive = if !flags[3] && let Some(mesh) = resolved {
                self.bounds(client,mesh)?;
                Primitive::Mesh(mesh.clone())
            } else if !flags[3] && let Some(brush) = brush {
                Primitive::Model(brush)
            } else {
                if !sizes.contains_key(&class) {
                    sizes.insert(class.clone(),client.class_float_defaults(&class,&["CollisionRadius","CollisionHeight"]).map_err(|e| format!("extents of {class}: {e}"))?);
                }
                let size = ["CollisionRadius","CollisionHeight"].map(|name| sizes[&class].get(name).copied()).into_iter().zip(size)
                    .map(|(default,value)| value.or(default).unwrap_or(0.0)).collect::<Vec<_>>();
                Primitive::Cylinder { radius:size[0],height:size[1] }
            };
            if !static_mesh_actors.contains_key(&class) {
                let is_a = client.class_is_a(&class,"Engine.StaticMeshActor").map_err(|e| format!("inheritance of {class}: {e}"))?;
                static_mesh_actors.insert(class.clone(),is_a);
            }
            if !decorations.contains_key(&class) {
                let is_a = client.class_is_a(&class,"Engine.Decoration").map_err(|e| format!("inheritance of {class}: {e}"))?;
                decorations.insert(class.clone(),is_a);
            }
            let pushable_mass = if decorations[&class] && flags[8] {
                if !masses.contains_key(&class) {
                    let defaults = client.class_float_defaults(&class,&["Mass"]).map_err(|e| format!("massa {class}: {e}"))?;
                    masses.insert(class.clone(),defaults.get("Mass").copied());
                }
                Some(mass.or(masses[&class]).unwrap_or(0.0))
            } else {
                None
            };
            Ok(Some(Actor {
                index,
                trace_flags,
                primitive,
                pre_pivot,
                static_mesh_actor: static_mesh_actors[&class],
                immediately_stop: flags[7],
                pushable_mass,
                placed: Default::default(),
                mesh: Default::default(),
            }))
        };
        let actors = pace.read_each(client,&level_actors,read_actor).await;
        let mut actors = actors.into_iter().filter_map(Result::transpose).collect::<Result<Vec<_>,String>>()?;
        let mut volumes = Vec::new();
        let mut music_volumes = Vec::new();
        let mut default_volume = None;
        let volume_actors = level_actors.iter().copied()
            .filter(|(_,actor)| actor.class.to_ascii_lowercase().ends_with("volume")).collect::<Vec<_>>();
        let read_volume = |client: &mut Client,&(index,actor): &Indexed<'_>| -> Result<Option<Volume>,String> {
            let path = format!("{name}.{}",actor.name);
            let (class,props_brush) = client.catalog().inspect_object(&path,"",|package,file,export| {
                let properties = ue2_assets::object_properties(package,file,export).ok()?;
                let brush = ue2_assets::find(&properties,"Brush").and_then(|p| p.object(package)).and_then(|object| match object {
                    ue2_package::ObjectRef::Null => None,
                    ue2_package::ObjectRef::Export(_) => Some(format!("{name}.{}",package.object_path(object))),
                    _ => Some(package.object_path(object)),
                });
                let read = |field: &str| ue2_assets::find(&properties,field);
                let own = (
                    ["Gravity","ZoneVelocity"].map(|field| read(field).and_then(ue2_assets::Property::vector)),
                    ["GroundFriction","TerminalVelocity","FluidFriction"].map(|field| read(field).and_then(ue2_assets::Property::float)),
                    ["bWaterVolume","bL2WaterVolume","bL2StepVolume","bUseCellophane","bUseDistanceFogColor"]
                        .map(|field| read(field).and_then(ue2_assets::Property::bool)),
                    ["Priority","StepSoundID"].map(|field| read(field).and_then(ue2_assets::Property::int)),
                    (read("nMusicID").and_then(ue2_assets::Property::int),["bForcePlayMusic","bLoopMusic"].map(|field| read(field).and_then(ue2_assets::Property::bool))),
                    read("DistanceFogColor").and_then(ue2_assets::Property::color),
                );
                let pre_pivot = read("PrePivot").and_then(ue2_assets::Property::vector).unwrap_or([0.0;3]);
                Some((package.object_path(export.class),(brush,pre_pivot,own)))
            }).ok_or_else(|| format!("volume properties missing: {path}"))?;
            let (brush,pre_pivot,(vectors,floats,bools,ints,(music_id,music_flags),veil_color)) = props_brush;
            if client.class_is_a(&class,"Engine.MusicVolume").map_err(|e| format!("inheritance of {class}: {e}"))? {
                return if let Some(brush) = brush {
                    let int_defaults = client.class_int_defaults(&class,&["nMusicID"]).map_err(|e| format!("defaults {class}: {e}"))?;
                    let bool_defaults = client.class_boolean_defaults(&class,&["bForcePlayMusic","bLoopMusic"]).map_err(|e| format!("defaults {class}: {e}"))?;
                    let flag = |own: Option<bool>,field: &str| own.or_else(|| bool_defaults.get(field).copied()).unwrap_or(false);
                    let props = MusicProps {
                        music_id: music_id.or_else(|| int_defaults.get("nMusicID").copied()).unwrap_or(0),
                        force_play: flag(music_flags[0],"bForcePlayMusic"),looped: flag(music_flags[1],"bLoopMusic"),
                    };
                    Ok(Some(Volume::Music(VolumeActor { index,brush,pre_pivot,props,placed:Default::default() })))
                } else {
                    Ok(None)
                };
            }
            if !client.class_is_a(&class,"Engine.PhysicsVolume").map_err(|e| format!("inheritance of {class}: {e}"))? {
                return Ok(None);
            }
            let vector_defaults = client.class_vector_defaults(&class,&["Gravity","ZoneVelocity"]).map_err(|e| format!("defaults {class}: {e}"))?;
            let float_defaults = client.class_float_defaults(&class,&["GroundFriction","TerminalVelocity","FluidFriction"]).map_err(|e| format!("defaults {class}: {e}"))?;
            let bool_defaults = client.class_boolean_defaults
                (&class,&["bWaterVolume","bL2WaterVolume","bL2StepVolume","bUseCellophane","bUseDistanceFogColor"])
                .map_err(|e| format!("defaults {class}: {e}"))?;
            let int_defaults = client.class_int_defaults(&class,&["Priority","StepSoundID"]).map_err(|e| format!("defaults {class}: {e}"))?;
            let pick = |own: Option<[f32;3]>,field: &str| own.or_else(|| vector_defaults.get(field).copied()).unwrap_or([0.0;3]);
            let float = |own: Option<f32>,field: &str| own.or_else(|| float_defaults.get(field).copied()).unwrap_or(0.0);
            let flag = |own: Option<bool>,field: &str| own.or_else(|| bool_defaults.get(field).copied()).unwrap_or(false);
            let int = |own: Option<i32>,field: &str| own.or_else(|| int_defaults.get(field).copied()).unwrap_or(0);
            // The colour is the volume's own; a volume lacking either flag must not veil (the water of 18_24).
            let veil = veil_color.filter(|_| flag(bools[3],"bUseCellophane") && flag(bools[4],"bUseDistanceFogColor"));
            let props = PhysicsProps {
                gravity: pick(vectors[0],"Gravity"),zone_velocity: pick(vectors[1],"ZoneVelocity"),
                ground_friction: float(floats[0],"GroundFriction"),terminal_velocity: float(floats[1],"TerminalVelocity"),fluid_friction: float(floats[2],"FluidFriction"),
                water: flag(bools[0],"bWaterVolume"),l2_water: flag(bools[1],"bL2WaterVolume"),l2_step: flag(bools[2],"bL2StepVolume"),
                priority: int(ints[0],"Priority"),step_sound_id: int(ints[1],"StepSoundID"),
                veil,
            };
            Ok(if class.eq_ignore_ascii_case("Engine.DefaultPhysicsVolume") {
                Some(Volume::Default(props))
            } else {
                let volume = |brush| VolumeActor { index,brush,pre_pivot,props,placed:Default::default() };
                brush.map(|brush| Volume::Physics(volume(brush)))
            })
        };
        for volume in pace.read_each(client,&volume_actors,read_volume).await {
            match volume? {
                Some(Volume::Physics(volume)) => volumes.push(volume),
                Some(Volume::Default(props)) => default_volume = Some(props),
                Some(Volume::Music(volume)) => music_volumes.push(volume),
                None => {}
            }
        }
        let terrains = pace.read_each(client,&level.terrains,|client,terrain| {
            let heightmap = client.catalog().heightmap_with_base(&terrain.heightmap,terrain.base_height)
                .ok_or_else(|| format!("collision heightmap missing: {}",terrain.heightmap))?;
            super::terrain::Vertices::new(terrain,[heightmap.width,heightmap.height],&heightmap.samples)
        }).await.into_iter().collect::<Result<_,_>>()?;
        let terrain_zones = super::world::terrain_zones(level,name)?;
        let mut grid = Grid::default();
        let mut names = FxHashMap::default();
        for (at,shape) in actors.iter_mut().enumerate() {
            let actor = &level.actors[shape.index];
            names.insert(actor.name.clone(),at);
            let place = |client: &mut Client| self.place(client,shape,actor,actor.placement,None).ok();
            shape.placed = pace.read(client,place).await;
            let bounds = match shape.primitive {
                Primitive::Cylinder { radius,height } => {
                    let location = glam::Vec3::from(actor.placement.location);
                    // One unit more than the cylinder: its own bounds check rounds in another order.
                    let extent = glam::Vec3::new(radius,radius,height)+1.0;
                    Some((location-extent,location+extent))
                }
                // Without its model, a brush fails every trace of its flags, wherever the trace is.
                Primitive::Mesh(_) | Primitive::Model(_) => shape.placed.and_then(|placed| placed.corners),
            };
            grid.insert(at,bounds);
        }
        let tile = Arc::new(Tile { actors,grid,names,volumes,default_volume,music_volumes,terrains,terrain_zones });
        self.tiles.push((Arc::downgrade(level),tile.clone()));
        Ok(tile)
    }

    pub fn class_collision(&mut self, client: &mut Client, class: &str) -> Result<Option<ClassCollision>,String> {
        if let Some(cached) = self.classes.get(class) { return Ok(*cached); }
        let defaults = client.class_boolean_defaults(class,&COLLISION_FIELDS).map_err(|e| format!("defaults {class}: {e}"))?;
        let flags: [bool;9] = std::array::from_fn(|i| defaults.get(COLLISION_FIELDS[i]).copied().unwrap_or(false));
        let collision = match eligible_trace_flags(false,&flags) {
            None => None,
            Some(trace_flags) => {
                let floats = client.class_float_defaults(class,&["CollisionRadius","CollisionHeight","DrawScale","Mass"]).map_err(|e| format!("extents of {class}: {e}"))?;
                let vectors = client.class_vector_defaults(class,&["PrePivot","DrawScale3D"]).map_err(|e| format!("scale of {class}: {e}"))?;
                let float = |name: &str| floats.get(name).copied();
                let static_mesh_actor = client.class_is_a(class,"Engine.StaticMeshActor").map_err(|e| format!("inheritance of {class}: {e}"))?;
                let decoration = client.class_is_a(class,"Engine.Decoration").map_err(|e| format!("inheritance of {class}: {e}"))?;
                Some(ClassCollision {
                    trace_flags,
                    cylinder: flags[3].then(|| (float("CollisionRadius").unwrap_or(0.0),float("CollisionHeight").unwrap_or(0.0))),
                    pre_pivot: vectors.get("PrePivot").copied().unwrap_or([0.0;3]),
                    draw_scale: float("DrawScale").unwrap_or(1.0),
                    draw_scale_3d: vectors.get("DrawScale3D").copied().unwrap_or([1.0;3]),
                    static_mesh_actor,
                    immediately_stop: flags[7],
                    pushable_mass: (decoration && flags[8]).then(|| float("Mass").unwrap_or(0.0)),
                })
            }
        };
        self.classes.insert(class.to_owned(),collision);
        Ok(collision)
    }

    pub fn absorb(&mut self, other: Resources) {
        self.bounds.extend(other.bounds);
        self.tiles.extend(other.tiles);
        for (key, class) in other.classes {
            self.classes.entry(key).or_insert(class);
        }
        for (key, mesh) in other.meshes {
            self.meshes.entry(key).or_insert(mesh);
        }
        for (key, model) in other.models {
            self.models.entry(key).or_insert(model);
        }
        self.drop_unused();
    }

    pub fn has_tile(&self, level: &Arc<Level>) -> bool {
        self.tiles.iter().any(|(key, _)| key.ptr_eq(&Arc::downgrade(level)))
    }

    pub fn bounds(&mut self, client: &mut Client, path: &str) -> Result<Bounds,String> {
        if let Some(bounds) = self.bounds.get(path) { return Ok(bounds.clone()); }
        let key = lowercase(path);
        if let Some(bounds) = self.bounds.get(key.as_ref()) {
            let bounds = bounds.clone();
            self.bounds.insert(path.to_owned(),bounds.clone());
            return Ok(bounds);
        }
        let (mut bounds,model) = client.catalog().static_mesh_collision_bounds(path).ok_or_else(|| format!("collision bounds missing: {path}"))?;
        if let Some(path) = &model {
            let model = self.model(client,path)?;
            bounds[0] = std::array::from_fn(|axis| bounds[0][axis].min(model.bounding_box[0][axis]));
            bounds[1] = std::array::from_fn(|axis| bounds[1][axis].max(model.bounding_box[1][axis]));
        }
        let bounds = Bounds { bounds,model };
        self.bounds.insert(key.into_owned(),bounds.clone());
        Ok(bounds)
    }

    /// The matrices and the world bounds of an actor at `placement`, with `mesh` in place of its own.
    pub(super) fn place(
        &mut self, client: &mut Client, shape: &Actor, actor: &ue2_level::Actor, placement: Placement, mesh: Option<&str>,
    ) -> Result<Placed,String> {
        let bounds = match &shape.primitive {
            Primitive::Mesh(path) => Some(self.bounds(client,mesh.unwrap_or(path))?.bounds),
            Primitive::Model(path) => Some(self.model(client,path)?.bounding_box),
            Primitive::Cylinder { .. } => None,
        };
        Ok(Placed::new(actor,placement,shape.pre_pivot,bounds))
    }

    /// The mesh of an actor: its own one, or `posed` in place of it.
    pub(super) fn mesh_of(
        &mut self, client: &mut Client, shape: &Actor, path: &str, posed: Option<&str>,
    ) -> Result<Arc<StaticCollision>,String> {
        if let Some(path) = posed { return self.mesh(client,path); }
        if let Some(mesh) = shape.mesh.get() { return Ok(mesh.clone()); }
        let mesh = self.mesh(client,path)?;
        Ok(shape.mesh.get_or_init(|| mesh).clone())
    }

    pub fn mesh(&mut self, client: &mut Client, path: &str) -> Result<Arc<StaticCollision>,String> {
        let key = lowercase(path);
        if let Some(mesh) = self.meshes.get(key.as_ref()) { return Ok(mesh.clone()); }
        let mesh = client.catalog().static_mesh_collision(path).ok_or_else(|| format!("collision missing: {path}"))?;
        let mesh = Arc::new(mesh);
        self.meshes.insert(key.into_owned(),mesh.clone());
        Ok(mesh)
    }

    pub fn model(&mut self, client: &mut Client, path: &str) -> Result<Arc<BspModel>,String> {
        let key = lowercase(path);
        if let Some(model) = self.models.get(key.as_ref()) { return Ok(model.clone()); }
        let mut model = client.catalog().inspect_object(path,"Model",|package,file,export| ue2_level::read_model(package,file,export).ok().flatten())
            .ok_or_else(|| format!("collision model missing: {path}"))?;
        model.polygons = Vec::new();
        model.zones = Vec::new();
        model.render = ue2_level::BspRender {
            collision_bounds: std::mem::take(&mut model.render.collision_bounds),
            leaf_hulls: std::mem::take(&mut model.render.leaf_hulls),
            root_outside: model.render.root_outside,
            linked: model.render.linked,
            ..Default::default()
        };
        let model = Arc::new(model);
        self.models.insert(key.into_owned(),model.clone());
        Ok(model)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eligible_trace_flags_follow_should_trace_and_the_nonzero_extent_rule() {
        let flags = |on: &[usize]| std::array::from_fn::<bool,9,_>(|i| on.contains(&i));
        assert_eq!(eligible_trace_flags(false,&flags(&[0,1,2])),Some(0x80));
        assert_eq!(eligible_trace_flags(true,&flags(&[0,1,2])),Some(2));
        assert_eq!(eligible_trace_flags(false,&flags(&[0,2,4])),Some(0x20));
        assert_eq!(eligible_trace_flags(false,&flags(&[0,2,5,6])),Some(0x20));
        assert_eq!(eligible_trace_flags(false,&flags(&[0,2,5])),None);
        assert_eq!(eligible_trace_flags(false,&flags(&[1,2])),None);
        assert_eq!(eligible_trace_flags(false,&flags(&[0,1])),None);
        let shape = ClassCollision { trace_flags:0x80,cylinder:None,pre_pivot:[0.0;3],draw_scale:2.0,draw_scale_3d:[1.0,0.5,3.0],static_mesh_actor:true,immediately_stop:true,pushable_mass:None };
        assert_eq!(shape.scale(),[2.0,1.0,6.0]);
        assert!(!shape.unscaled());
        assert!(ClassCollision { draw_scale:1.0,draw_scale_3d:[1.0;3],..shape }.unscaled());
    }

    #[test]
    fn a_shape_lives_as_long_as_a_loaded_tile_has_it() {
        let model = |path: &str| {
            let (bounding_box,tree,render) = ([[0.0;3];2],Default::default(),Default::default());
            (path.to_owned(),Arc::new(BspModel { bounding_box,polygons:Vec::new(),tree,zones:Vec::new(),render }))
        };
        let tile = |path: &str| {
            let actor = Actor {
                index: 0,
                trace_flags: 0x80,
                primitive: Primitive::Model(path.into()),
                pre_pivot: [0.0;3],
                static_mesh_actor: false,
                immediately_stop: false,
                pushable_mass: None,
                placed: None,
                mesh: Default::default(),
            };
            let level = Arc::new(Level::default());
            let tile = Tile { actors:vec![actor],..Default::default() };
            let tiles = vec![(Arc::downgrade(&level),Arc::new(tile))];
            let models = FxHashMap::from_iter([model(&path.to_lowercase())]);
            (level,Resources { tiles,models,..Default::default() })
        };
        let (west,loaded) = tile("West.Model1");
        let (east,neighbour) = tile("East.Model2");
        let mut resources = loaded;
        resources.models.extend([model("fence.model3")]);
        resources.absorb(neighbour);
        let paths = |resources: &Resources| resources.models.keys().cloned().collect::<BTreeSet<_>>();
        assert_eq!(paths(&resources),["east.model2","west.model1"].map(String::from).into());
        drop(west);
        resources.absorb(Resources::default());
        assert_eq!(paths(&resources),["east.model2"].map(String::from).into());
        drop(east);
    }
}
