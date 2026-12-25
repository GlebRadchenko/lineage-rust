use super::{point_check::PointHit,model::{Hit,Model},resources::{ClassCollision,MusicProps,PhysicsProps,Placed,Primitive,Resources,Tile,VolumeActor},static_mesh::Mesh,terrain::{Quad,QuadTrace,Vertices}};
use crate::{client::Client,tiles::TileId,pickup::{TraceHit,TraceQuery},scene::terrain::{edge_turned,quad_visible}};
use glam::{Mat4,Vec3};
use rustc_hash::FxHashMap;
use std::{cell::OnceCell,sync::Arc};
use ue2_level::{Level,Placement};

/// Collision tiles of the `+X`, `+Y` and diagonal neighbours of `name` among the loaded views.
fn seam_tiles(client: &mut Client, resources: &mut Resources, views: &[View], name: &str) -> Result<[Option<Arc<Tile>>;3],String> {
    let Some(id) = TileId::parse(name) else { return Ok([None,None,None]); };
    let mut out = [None,None,None];
    for (slot,(dx,dy)) in out.iter_mut().zip([(1,0),(0,1),(1,1)]) {
        let wanted = Some(id.offset(dx,dy));
        if let Some(view) = views.iter().find(|view| TileId::parse(&view.name) == wanted) { *slot = Some(resources.tile(client,&view.name,&view.level)?); }
    }
    Ok(out)
}

/// A terrain grid with the seam column and row of the seamless client: the column 0 / row 0 of the neighbour, as the
/// rendered terrain has. Without that neighbour the seam quad stays out: there is nothing to bridge to.
struct SeamedGrid<'a> {
    own: &'a Vertices,
    right: Option<&'a Vertices>,
    top: Option<&'a Vertices>,
    corner: Option<&'a Vertices>,
}

impl<'a> SeamedGrid<'a> {
    fn new(own: &'a Vertices, seam: &'a [Option<Arc<Tile>>;3]) -> Self {
        let first = |tile: &'a Option<Arc<Tile>>| tile.as_deref().and_then(|tile| tile.terrains.first());
        Self { own,right:first(&seam[0]),top:first(&seam[1]),corner:first(&seam[2]) }
    }

    fn size(&self) -> [usize;2] {
        [self.own.size[0]+usize::from(self.right.is_some()),self.own.size[1]+usize::from(self.top.is_some())]
    }

    fn position(&self, x: usize, y: usize) -> Option<[f32;3]> {
        let [w,h] = self.own.size;
        match (x < w,y < h) {
            (true,true) => Some(self.own.position(x,y)),
            (false,true) => self.right.filter(|r| x == w && y < r.size[1]).map(|r| r.position(0,y)),
            (true,false) => self.top.filter(|t| y == h && x < t.size[0]).map(|t| t.position(x,0)),
            (false,false) => self.corner.filter(|_| x == w && y == h).map(|c| c.position(0,0)),
        }
    }

    /// Whether the quad under a point in heightmap units has its four corners; outside the grid there is none to miss.
    fn covers(&self, at: [f32;3]) -> bool {
        let [x,y,_] = at.map(f32::floor);
        if x < 0.0 || y < 0.0 || x >= self.own.size[0] as f32 || y >= self.own.size[1] as f32 { return true; }
        let (x,y) = (x as usize,y as usize);
        [(x+1,y),(x,y+1),(x+1,y+1)].into_iter().all(|(x,y)| self.position(x,y).is_some())
    }

    fn quad(&self, terrain: &ue2_level::Terrain, x: usize, y: usize) -> Option<Quad> {
        let vertices = [self.position(x,y)?,self.position(x+1,y)?,self.position(x+1,y+1)?,self.position(x,y+1)?];
        let w = self.own.size[0];
        // `PostLoad` in seamless mode: the last quad column and row are always visible.
        let seam = x+1 >= w || y+1 >= self.own.size[1];
        Some(Quad { vertices,turned:edge_turned(&terrain.edge_turn,w,x,y),inverted:terrain.inverted,
            visible:seam || quad_visible(&terrain.visible_quads,w,x,y),deleted:false })
    }
}

/// Whether the ground under `point` is loaded: its tile is among the views and, where the point is over the seam
/// column or row of a terrain, so is the neighbour whose heights that seam ends on. Views that are not tiles have no
/// neighbours.
pub fn ground_loaded(client: &mut Client, resources: &mut Resources, views: &[View], point: Vec3) -> Result<bool,String> {
    if views.iter().all(|view| TileId::parse(&view.name).is_none()) { return Ok(true); }
    let id = TileId::of(point.x,point.y);
    let Some(view) = views.iter().find(|view| TileId::parse(&view.name) == Some(id)) else { return Ok(false); };
    let tile = resources.tile(client,&view.name,&view.level)?;
    let seam = seam_tiles(client,resources,views,&view.name)?;
    let covered = |coords,own| SeamedGrid::new(own,&seam).covers(super::terrain::transform_point_by(coords,point.to_array()));
    Ok(view.level.terrains.iter().zip(&tile.terrains).all(|(terrain,own)| terrain.native.to_heightmap.is_none_or(|coords| covered(coords,own))))
}

pub struct Pose {
    pub placement: Placement,
    pub mesh: Option<String>,
    pub disabled: bool,
}

/// The poses of the actors that are not where the level puts them, by actor name.
#[derive(Default)]
pub struct Poses {
    by_name: FxHashMap<String,Pose>,
    moved: OnceCell<Vec<Moved>>,
}

/// A posed actor of the tile and where its pose puts it, `None` when its brush model is missing.
struct Moved {
    at: usize,
    placed: Option<Placed>,
}

impl Poses {
    pub fn insert(&mut self, name: String, pose: Pose) {
        self.by_name.insert(name,pose);
        self.moved.take();
    }

    /// The posed actors in the order of the tile. They are placed once, not once per trace.
    fn moved(&self, client: &mut Client, resources: &mut Resources, tile: &Tile, level: &Level) -> &[Moved] {
        self.moved.get_or_init(|| {
            let place = |(name,pose): (&String,&Pose)| {
                let at = *tile.names.get(name)?;
                let shape = &tile.actors[at];
                let scale = level.actors[shape.index].scale;
                let placed = resources.place(client,shape,pose.placement,scale,pose.mesh.as_deref()).ok();
                Some(Moved { at,placed })
            };
            let mut moved: Vec<_> = self.by_name.iter().filter_map(place).collect();
            moved.sort_unstable_by_key(|moved| moved.at);
            moved
        })
    }
}

fn moved_actor(moved: &[Moved], at: usize) -> Option<&Moved> {
    moved.binary_search_by_key(&at,|moved| moved.at).ok().map(|index| &moved[index])
}

pub struct View {
    pub name: String,
    pub level: Arc<Level>,
    pub poses: Poses,
}

#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub object_id: i32,
    pub spawned: u64,
    pub position: Vec3,
    pub radius: f32,
    pub height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Spawned {
    pub class: String,
    pub mesh: String,
    pub placement: Placement,
    pub object_id: Option<i32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Level,
    Terrain,
    StaticMeshActor,
}

#[derive(Clone, Copy, Debug)]
pub struct Selection {
    pub hit: TraceHit,
    pub target: Option<Target>,
    pub surface: Option<Surface>,
    pub immediately_stop: bool,
    pub pushable_mass: Option<f32>,
    pub server_id: Option<i32>,
    /// `object_id` of the [`Spawned`] actor.
    pub spawned: Option<i32>,
}

pub fn trace(client: &mut Client, resources: &mut Resources, views: &[View], query: TraceQuery) -> Result<Option<TraceHit>,String> {
    if query.flags != 0x86 { return Err(format!("trace with unsupported flags: {:x}",query.flags)); }
    line_check(client,resources,views,query,&[],&[],query.extent).map(|hit| hit.map(|hit| hit.hit))
}

pub fn trace_selection(client: &mut Client, resources: &mut Resources, views: &[View], query: TraceQuery) -> Result<Option<Selection>,String> {
    if query.flags != 0x86 { return Err(format!("trace with unsupported flags: {:x}",query.flags)); }
    line_check(client,resources,views,query,&[],&[],query.extent)
}

pub fn trace_blocking(client: &mut Client, resources: &mut Resources, views: &[View], query: TraceQuery, targets: &[Target]) -> Result<Option<Selection>,String> {
    if query.flags != 0x86 { return Err(format!("trace with unsupported flags: {:x}",query.flags)); }
    line_check(client,resources,views,query,targets,&[],query.extent)
}

pub fn trace_spawned(client: &mut Client, resources: &mut Resources, views: &[View], query: TraceQuery, targets: &[Target], spawned: &[Spawned]) -> Result<Option<Selection>,String> {
    if query.flags != 0x86 { return Err(format!("trace with unsupported flags: {:x}",query.flags)); }
    line_check(client,resources,views,query,targets,spawned,query.extent)
}

pub fn trace_targets(client: &mut Client, resources: &mut Resources, views: &[View], query: TraceQuery, targets: &[Target], spawned: &[Spawned]) -> Result<Option<Selection>,String> {
    if !matches!(query.flags,0x200bf | 0x300bf) { return Err(format!("trace with unsupported flags: {:x}",query.flags)); }
    line_check(client,resources,views,query,targets,spawned,Vec3::ZERO)
}

fn line_check(client: &mut Client, resources: &mut Resources, views: &[View], query: TraceQuery, targets: &[Target], spawned: &[Spawned], level_extent: Vec3) -> Result<Option<Selection>,String> {
    if views.is_empty() { return Ok(None); }
    let mut hits = Vec::new();
    let mut fraction = 1.0;
    let mut end = query.end;
    let flags = query.flags | 0x400;
    for view in views {
        let model = Model { tree:&view.level.bsp_tree,data:&view.level.bsp_render,transform:None,unscaled:true };
        let hit = if level_extent == Vec3::ZERO { model.trace_line(query.start.to_array(),end.to_array(),flags) }
            else { model.trace(query.start.to_array(),end.to_array(),level_extent.to_array(),flags) };
        if let Some(hit) = hit {
            let hit = TraceHit { position:Vec3::from(hit.position),normal:Vec3::from(hit.normal),time:hit.time*fraction,non_level_actor:false };
            fraction = shorten(query.start,hit,5.0);
            end = query.start+(query.end-query.start)*fraction;
            hits.push(Selection { hit,target:None,surface:Some(Surface::Level),immediately_stop:false,pushable_mass:None,server_id:None,spawned:None });
        }
    }
    // Every loaded tile's terrain, not only the pawn's: a sweep across a tile border meets the neighbour's.
    for view in views {
    let level = &view.level;
    let tile = resources.tile(client,&view.name,level)?;
    let seam = seam_tiles(client,resources,views,&view.name)?;
    for &(zone,index) in &tile.terrain_zones {
        let terrain = &level.terrains[index];
        let grid = SeamedGrid::new(&tile.terrains[index],&seam);
        let coords = terrain.native.to_heightmap.ok_or_else(|| format!("collision coordinates missing: {}.{}",view.name,terrain.name))?;
        let mut hit = None;
        QuadTrace { start:query.start.to_array(),end:end.to_array(),extent:query.extent.to_array(),to_heightmap:coords,alternate:None,size:grid.size() }
            .visit(|x,y| grid.quad(terrain,x,y).is_some_and(|quad| quad.trace(query.start.to_array(),end.to_array(),query.extent.to_array(),false,&mut hit)));
        if let Some(hit) = hit {
            let region = zone_name(level,level.bsp_tree.zone_at(hit.position) as usize);
            if region != zone_name(level,zone) && region != level_info(level) { continue; }
            let hit = TraceHit { position:Vec3::from(hit.position),normal:Vec3::from(hit.normal),time:hit.time*fraction,non_level_actor:true };
            fraction = shorten(query.start,hit,20.0);
            end = query.start+(query.end-query.start)*fraction;
            hits.push(Selection { hit,target:None,surface:Some(Surface::Terrain),immediately_stop:false,pushable_mass:None,server_id:None,spawned:None });
        }
    }
    }
    let mut found = Vec::new();
    for view in views {
        let tile = resources.tile(client,&view.name,&view.level)?;
        let mut nearest = None;
        let moved = view.poses.moved(client,resources,&tile,&view.level);
        find_actors(&tile,moved,query.start,end,query.extent,&mut found);
        for &index in &found {
            let shape = &tile.actors[index];
            if shape.trace_flags & query.flags == 0 { continue; }
            let actor = &view.level.actors[shape.index];
            let moved = moved_actor(moved,index);
            let pose = moved.and_then(|_| view.poses.by_name.get(&actor.name));
            if pose.is_some_and(|pose| pose.disabled) { continue; }
            let placement = pose.map_or(actor.placement,|pose| pose.placement);
            let path = match &shape.primitive {
                Primitive::Mesh(path) => Some(pose.and_then(|pose| pose.mesh.as_deref()).unwrap_or(path)),
                _ => None,
            };
            let placed = match moved.map_or(shape.placed,|moved| moved.placed) {
                Some(placed) => placed,
                None => resources.place(client,shape,placement,actor.scale,path)?,
            };
            let transform = placed.transform;
            if let Some((lo,hi)) = placed.corners && !touches(lo,hi,query.start,end,query.extent) { continue; }
            let unscaled = actor.draw_scale == 1.0 && actor.draw_scale_3d == [1.0;3];
            let hit = match &shape.primitive {
                Primitive::Mesh(_) => {
                    let Some(path) = path else { continue };
                    let mesh = resources.mesh(client,path)?;
                    let simple = if query.extent == Vec3::ZERO { mesh.simple_line } else { mesh.simple_box };
                    if simple && flags & 0x100 == 0 && let Some(path) = &mesh.model {
                        let data = resources.model(client,path)?;
                        Model { tree:&data.tree,data:&data.render,transform:Some(transform),unscaled }.trace(query.start.to_array(),end.to_array(),query.extent.to_array(),flags)
                    } else {
                        let world_to_local = super::transform::world_to_local(placement,actor.draw_scale,actor.draw_scale_3d,shape.pre_pivot);
                        Mesh { vertices:&mesh.positions,triangles:&mesh.triangles,nodes:&mesh.nodes,transform,world_to_local }
                            .trace(query.start.to_array(),end.to_array(),query.extent.to_array())
                    }
                }
                Primitive::Model(path) => {
                    let data = resources.model(client,path)?;
                    Model { tree:&data.tree,data:&data.render,transform:Some(transform),unscaled }.trace(query.start.to_array(),end.to_array(),query.extent.to_array(),flags)
                }
                Primitive::Cylinder { radius,height } => super::cylinder::trace(placement.location,*radius,*height,query.start.to_array(),end.to_array(),query.extent.to_array()),
            };
            if let Some(hit) = hit {
                let hit = TraceHit { position:Vec3::from(hit.position),normal:Vec3::from(hit.normal),time:hit.time*fraction,non_level_actor:true };
                if nearest.as_ref().is_none_or(|old: &Selection| hit.time < old.hit.time) { nearest = Some(Selection { hit,target:None,surface:shape.static_mesh_actor.then_some(Surface::StaticMeshActor),immediately_stop:shape.immediately_stop,pushable_mass:shape.pushable_mass,server_id:actor.server_id,spawned:None }); }
            }
        }
        for piece in spawned {
            let [x,y,_] = piece.placement.location;
            if crate::tiles::TileId::of(x,y).name() != view.name { continue; }
            let Some(shape) = resources.class_collision(client,&piece.class)? else { continue; };
            if shape.trace_flags & query.flags == 0 { continue; }
            if let Some(hit) = spawned_hit(client,resources,piece,&shape,query,end,flags)? {
                let hit = TraceHit { position:Vec3::from(hit.position),normal:Vec3::from(hit.normal),time:hit.time*fraction,non_level_actor:true };
                if nearest.as_ref().is_none_or(|old: &Selection| hit.time < old.hit.time) { nearest = Some(Selection { hit,target:None,surface:shape.static_mesh_actor.then_some(Surface::StaticMeshActor),immediately_stop:shape.immediately_stop,pushable_mass:shape.pushable_mass,server_id:None,spawned:piece.object_id }); }
            }
        }
        for target in targets {
            let tile = crate::tiles::TileId::of(target.position.x,target.position.y).name();
            if tile != view.name { continue; }
            if let Some(hit) = super::cylinder::trace(target.position.to_array(),target.radius,target.height,query.start.to_array(),end.to_array(),query.extent.to_array()) {
                let hit = TraceHit { position:Vec3::from(hit.position),normal:Vec3::from(hit.normal),time:hit.time*fraction,non_level_actor:true };
                if nearest.as_ref().is_none_or(|old: &Selection| hit.time < old.hit.time) { nearest = Some(Selection { hit,target:Some(*target),surface:None,immediately_stop:false,pushable_mass:None,server_id:None,spawned:None }); }
            }
        }
        if hits.len() < 64 && let Some(hit) = nearest { hits.push(hit); }
    }
    Ok(hits.into_iter().min_by(|a,b| a.hit.time.total_cmp(&b.hit.time)))
}

pub fn point_check(client: &mut Client, resources: &mut Resources, views: &[View], spawned: &[Spawned], location: Vec3, extent: Vec3) -> Result<bool,String> {
    if views.is_empty() { return Ok(false); }
    let (at,size) = (location.to_array(),extent.to_array());
    let (low,high,flat) = ([at[0],at[1],at[2]-size[2]],[at[0],at[1],at[2]+size[2]],[size[0],size[1],0.0]);
    let mut hit = PointHit { location:[0.0;3],normal:[0.0;3],item:0 };
    for view in views {
        let model = Model { tree:&view.level.bsp_tree,data:&view.level.bsp_render,transform:None,unscaled:true };
        if !model.point_check(at,size,0).0 { return Ok(true); }
    }
    // Every loaded tile's terrain, not only the pawn's: a sweep across a tile border meets the neighbour's.
    for view in views {
    let level = &view.level;
    let tile = resources.tile(client,&view.name,level)?;
    let seam = seam_tiles(client,resources,views,&view.name)?;
    for &(zone,index) in &tile.terrain_zones {
        let terrain = &level.terrains[index];
        let grid = SeamedGrid::new(&tile.terrains[index],&seam);
        let coords = terrain.native.to_heightmap.ok_or_else(|| format!("collision coordinates missing: {}.{}",view.name,terrain.name))?;
        let mut found = None;
        QuadTrace { start:low,end:high,extent:flat,to_heightmap:coords,alternate:None,size:grid.size() }
            .visit(|x,y| grid.quad(terrain,x,y).is_some_and(|quad| quad.trace(low,high,flat,false,&mut found)));
        if let Some(found) = found {
            let lifted = [found.position[0],found.position[1],found.position[2]+size[2]];
            if zone_name(level,level.bsp_tree.zone_at(lifted) as usize) == zone_name(level,zone) { return Ok(true); }
        }
    }
    }
    let mut found = Vec::new();
    for view in views {
        let tile = resources.tile(client,&view.name,&view.level)?;
        let moved = view.poses.moved(client,resources,&tile,&view.level);
        find_actors(&tile,moved,location,location,extent,&mut found);
        for &index in &found {
            let shape = &tile.actors[index];
            if shape.trace_flags & 0x86 == 0 { continue; }
            let actor = &view.level.actors[shape.index];
            let moved = moved_actor(moved,index);
            let pose = moved.and_then(|_| view.poses.by_name.get(&actor.name));
            if pose.is_some_and(|pose| pose.disabled) { continue; }
            let placement = pose.map_or(actor.placement,|pose| pose.placement);
            let path = match &shape.primitive {
                Primitive::Mesh(path) => Some(pose.and_then(|pose| pose.mesh.as_deref()).unwrap_or(path)),
                _ => None,
            };
            let placed = match moved.map_or(shape.placed,|moved| moved.placed) {
                Some(placed) => placed,
                None => resources.place(client,shape,placement,actor.scale,path)?,
            };
            let transform = placed.transform;
            if let Some((lo,hi)) = placed.corners && !touches(lo,hi,location,location,extent) { continue; }
            let unscaled = actor.draw_scale == 1.0 && actor.draw_scale_3d == [1.0;3];
            let blocked = match &shape.primitive {
                Primitive::Mesh(_) => {
                    let Some(path) = path else { continue };
                    let mesh = resources.mesh(client,path)?;
                    if mesh.simple_box && let Some(model) = &mesh.model {
                        let data = resources.model(client,model)?;
                        !Model { tree:&data.tree,data:&data.render,transform:Some(transform),unscaled }.point_check(at,size,0).0
                    } else {
                        let world_to_local = super::transform::world_to_local(placement,actor.draw_scale,actor.draw_scale_3d,shape.pre_pivot);
                        Mesh { vertices:&mesh.positions,triangles:&mesh.triangles,nodes:&mesh.nodes,transform,world_to_local }.point_check(at,size,&mut hit)
                    }
                }
                Primitive::Model(path) => {
                    let data = resources.model(client,path)?;
                    !Model { tree:&data.tree,data:&data.render,transform:Some(transform),unscaled }.point_check(at,size,0).0
                }
                Primitive::Cylinder { radius,height } => super::cylinder::point_check(placement.location,*radius,*height,at,size,&mut hit),
            };
            if blocked { return Ok(true); }
        }
        for piece in spawned {
            let [x,y,_] = piece.placement.location;
            if crate::tiles::TileId::of(x,y).name() != view.name { continue; }
            let Some(shape) = resources.class_collision(client,&piece.class)? else { continue; };
            if shape.trace_flags & 0x86 == 0 { continue; }
            if let Some((radius,height)) = shape.cylinder {
                if super::cylinder::point_check(piece.placement.location,radius,height,at,size,&mut hit) { return Ok(true); }
                continue;
            }
            let transform = super::transform::actor(piece.placement,shape.scale(),shape.pre_pivot);
            let (lo,hi) = world_box(resources.bounds(client,&piece.mesh)?.bounds,transform);
            if !touches(lo,hi,location,location,extent) { continue; }
            let mesh = resources.mesh(client,&piece.mesh)?;
            let blocked = if mesh.simple_box && let Some(model) = &mesh.model {
                let data = resources.model(client,model)?;
                !Model { tree:&data.tree,data:&data.render,transform:Some(transform),unscaled:shape.unscaled() }.point_check(at,size,0).0
            } else {
                let world_to_local = super::transform::world_to_local(piece.placement,shape.draw_scale,shape.draw_scale_3d,shape.pre_pivot);
                Mesh { vertices:&mesh.positions,triangles:&mesh.triangles,nodes:&mesh.nodes,transform,world_to_local }.point_check(at,size,&mut hit)
            };
            if blocked { return Ok(true); }
        }
    }
    Ok(false)
}

fn spawned_hit(client: &mut Client, resources: &mut Resources, piece: &Spawned, shape: &ClassCollision, query: TraceQuery, end: Vec3, flags: u32) -> Result<Option<Hit>,String> {
    if let Some((radius,height)) = shape.cylinder {
        return Ok(super::cylinder::trace(piece.placement.location,radius,height,query.start.to_array(),end.to_array(),query.extent.to_array()));
    }
    let transform = super::transform::actor(piece.placement,shape.scale(),shape.pre_pivot);
    let (lo,hi) = world_box(resources.bounds(client,&piece.mesh)?.bounds,transform);
    if !touches(lo,hi,query.start,end,query.extent) { return Ok(None); }
    let mesh = resources.mesh(client,&piece.mesh)?;
    let simple = if query.extent == Vec3::ZERO { mesh.simple_line } else { mesh.simple_box };
    if simple && flags & 0x100 == 0 && let Some(path) = &mesh.model {
        let data = resources.model(client,path)?;
        return Ok(Model { tree:&data.tree,data:&data.render,transform:Some(transform),unscaled:shape.unscaled() }.trace(query.start.to_array(),end.to_array(),query.extent.to_array(),flags));
    }
    let world_to_local = super::transform::world_to_local(piece.placement,shape.draw_scale,shape.draw_scale_3d,shape.pre_pivot);
    Ok(Mesh { vertices:&mesh.positions,triangles:&mesh.triangles,nodes:&mesh.nodes,transform,world_to_local }
        .trace(query.start.to_array(),end.to_array(),query.extent.to_array()))
}

/// The actors that can touch the sweep, in the order of the tile, on which the choice between equal hits depends.
/// The grid holds them where the level puts them, so the moved ones are looked for where they are now.
fn find_actors(tile: &Tile, moved: &[Moved], start: Vec3, end: Vec3, extent: Vec3, found: &mut Vec<usize>) {
    found.clear();
    tile.grid.query(start.min(end)-extent,start.max(end)+extent,found);
    found.retain(|&at| moved_actor(moved,at).is_none());
    let near = |moved: &&Moved| {
        moved.placed.and_then(|placed| placed.corners).is_none_or(|(lo,hi)| touches(lo,hi,start,end,extent))
    };
    found.extend(moved.iter().filter(near).map(|moved| moved.at));
    found.sort_unstable();
    found.dedup();
}

fn level_info(level: &Level) -> Option<&str> {
    level.actors.iter().find(|actor| actor.class.eq_ignore_ascii_case("LevelInfo")).map(|actor| actor.name.as_str())
}

/// The actor of a zone, `LevelInfo` where the zone has none.
fn zone_name(level: &Level, zone: usize) -> Option<&str> {
    level.zones.get(zone).and_then(|zone| zone.actor.as_deref()).or_else(|| level_info(level))
}

/// Each zone with a terrain and the number of that terrain in the level.
pub(super) fn terrain_zones(level: &Level, tile: &str) -> Result<Vec<(usize,usize)>,String> {
    let mut found = Vec::new();
    for zone in 0..64 {
        let info = zone_name(level,zone).and_then(|name| level.zone_infos.get(name));
        for name in info.filter(|info| info.terrain_zone).iter().flat_map(|info| &info.terrains) {
            let index = level.terrains.iter().position(|terrain| terrain.name.eq_ignore_ascii_case(name))
                .ok_or_else(|| format!("zone terrain missing: {tile}.{name}"))?;
            found.push((zone,index));
        }
    }
    Ok(found)
}

fn shorten(start: Vec3,hit: TraceHit,margin: f64) -> f32 {
    let [x,y,z] = (hit.position-start).to_array().map(f64::from);
    let distance = (x*x+y*y+z*z).sqrt();
    (((distance+margin)*hit.time as f64)/(distance+0.0001_f32 as f64)).min(1.0) as f32
}

pub(super) fn world_box(bounds: [[f32;3];2],transform: Mat4) -> (Vec3,Vec3) {
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for corner in 0..8 {
        let point = transform.transform_point3(Vec3::from(std::array::from_fn::<_,3,_>(|axis| bounds[usize::from(corner & (1<<axis) != 0)][axis])));
        lo = lo.min(point);
        hi = hi.max(point);
    }
    (lo,hi)
}

fn touches(lo: Vec3,hi: Vec3,start: Vec3,end: Vec3,extent: Vec3) -> bool {
    let min = start.min(end)-extent;
    let max = start.max(end)+extent;
    (0..3).all(|axis| min[axis] <= hi[axis] && max[axis] >= lo[axis])
}

pub const DEFAULT_VOLUME_PRIORITY: i32 = -1_000_000;

pub fn default_physics_props() -> PhysicsProps {
    PhysicsProps {
        gravity: [0.0,0.0,-1500.0],zone_velocity: [0.0;3],ground_friction: 8.0,terminal_velocity: 2500.0,fluid_friction: 0.3,
        priority: DEFAULT_VOLUME_PRIORITY,water: false,l2_water: false,l2_step: false,step_sound_id: -1,veil: None,
    }
}

/// Whether the segment meets the brush of a volume.
fn crosses_volume<P>(
    client: &mut Client, resources: &mut Resources, view: &View, volume: &VolumeActor<P>, from: Vec3, to: Vec3,
) -> Result<bool,String> {
    Ok(volume_hit(client,resources,view,volume,from,to)?.is_some())
}

/// Where the segment meets the brush of a volume. The placement of a volume without a pose is kept in `placed`.
fn volume_hit<P>(
    client: &mut Client,
    resources: &mut Resources,
    view: &View,
    volume: &VolumeActor<P>,
    from: Vec3,
    to: Vec3,
) -> Result<Option<Hit>, String> {
    let actor = &view.level.actors[volume.index];
    let pose = view.poses.by_name.get(&actor.name);
    if pose.is_some_and(|pose| pose.disabled) {
        return Ok(None);
    }
    let cached = if pose.is_none() { volume.placed.get().copied() } else { None };
    let placed = match cached {
        Some(placed) => placed,
        None => {
            let placement = pose.map_or(actor.placement,|pose| pose.placement);
            let transform = super::transform::actor(placement,actor.scale,volume.pre_pivot);
            let corners = Some(world_box(resources.model(client,&volume.brush)?.bounding_box,transform));
            let placed = Placed { transform,corners };
            if pose.is_none() { let _ = volume.placed.set(placed); }
            placed
        }
    };
    if let Some((lo,hi)) = placed.corners && !touches(lo,hi,from,to,Vec3::ZERO) { return Ok(None); }
    let data = resources.model(client,&volume.brush)?;
    let unscaled = actor.draw_scale == 1.0 && actor.draw_scale_3d == [1.0;3];
    let model = Model { tree:&data.tree,data:&data.render,transform:Some(placed.transform),unscaled };
    Ok(model.trace_line(from.to_array(),to.to_array(),0))
}

pub fn physics_volume_at(client: &mut Client, resources: &mut Resources, views: &[View], point: Vec3) -> Result<PhysicsProps,String> {
    let mut best = None::<PhysicsProps>;
    for view in views {
        let tile = resources.tile(client,&view.name,&view.level)?;
        if let Some(default) = tile.default_volume && best.is_none() {
            best = Some(PhysicsProps { priority: DEFAULT_VOLUME_PRIORITY,..default });
        }
        for volume in &tile.volumes {
            if best.is_some_and(|best| best.priority >= volume.props.priority) { continue; }
            if crosses_volume(client,resources,view,volume,point,point+Vec3::Z*0.01)? { best = Some(volume.props); }
        }
    }
    Ok(best.unwrap_or_else(default_physics_props))
}

pub fn music_volume_at(client: &mut Client, resources: &mut Resources, views: &[View], point: Vec3) -> Result<Option<MusicZone>,String> {
    let mut found = None;
    for view in views {
        let tile = resources.tile(client,&view.name,&view.level)?;
        for volume in &tile.music_volumes {
            if crosses_volume(client,resources,view,volume,point,point+Vec3::Z*0.01)? {
                let MusicProps { music_id,force_play,looped } = volume.props;
                found = Some(MusicZone { tile: view.name.clone(),index: volume.index,music_id,force_play,looped });
            }
        }
    }
    Ok(found)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicZone {
    pub tile: String,
    pub index: usize,
    pub music_id: i32,
    pub force_play: bool,
    pub looped: bool,
}

pub fn water_surface_crossed(client: &mut Client, resources: &mut Resources, views: &[View], from: Vec3, to: Vec3) -> Result<bool,String> {
    for view in views {
        let tile = resources.tile(client,&view.name,&view.level)?;
        for volume in tile.volumes.iter().filter(|volume| volume.props.l2_water) {
            if crosses_volume(client,resources,view,volume,from,to)? { return Ok(true); }
        }
    }
    Ok(false)
}

/// Where the segment enters the water. `None` when it starts in water or meets none.
pub fn water_surface(
    client: &mut Client,
    resources: &mut Resources,
    views: &[View],
    from: Vec3,
    to: Vec3,
) -> Result<Option<Vec3>, String> {
    let mut first = None::<Hit>;
    for view in views {
        let tile = resources.tile(client, &view.name, &view.level)?;
        for volume in tile.volumes.iter().filter(|volume| volume.props.l2_water) {
            if let Some(hit) = volume_hit(client, resources, view, volume, from, to)?
                && first.is_none_or(|first| hit.time < first.time)
            {
                first = Some(hit);
            }
        }
    }
    Ok(first.filter(|hit| hit.time > 0.0).map(|hit| Vec3::from(hit.position)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seam_quads_of_a_terrain_wait_for_the_neighbour_they_end_on() {
        let terrain = || Vertices { size: [3, 3], points: vec![[0.0; 3]; 9] };
        let neighbour = || {
            let grid = super::super::grid::Grid::default();
            let (actors, names, volumes, music_volumes) = (Vec::new(), Default::default(), Vec::new(), Vec::new());
            let terrains = vec![terrain()];
            let terrain_zones = Vec::new();
            Some(Arc::new(Tile { actors, grid, names, volumes, default_volume: None, music_volumes, terrains, terrain_zones }))
        };
        let own = terrain();
        let covers = |seam: &[Option<Arc<Tile>>; 3], x: f32, y: f32| SeamedGrid::new(&own, seam).covers([x, y, 0.0]);
        let alone = [None, None, None];
        assert!(covers(&alone, 0.5, 1.5), "a quad of the tile itself");
        assert!(!covers(&alone, 2.5, 0.5) && !covers(&alone, 0.5, 2.5) && !covers(&alone, 2.5, 2.5));
        let right = [neighbour(), None, None];
        assert!(covers(&right, 2.5, 0.5) && !covers(&right, 0.5, 2.5) && !covers(&right, 2.5, 2.5));
        let top = [None, neighbour(), None];
        assert!(covers(&top, 0.5, 2.5) && !covers(&top, 2.5, 0.5) && !covers(&top, 2.5, 2.5));
        assert!(covers(&[neighbour(), neighbour(), neighbour()], 2.5, 2.5));
        assert!(covers(&alone, -0.5, 1.0) && covers(&alone, 3.5, 1.0), "outside the terrain");
    }

    #[test]
    fn a_moved_actor_is_found_where_it_is_and_the_order_is_the_one_of_the_tile() {
        let mut grid = super::super::grid::Grid::default();
        let place = |x: f32| (Vec3::splat(x), Vec3::splat(x + 10.0));
        for (index, x) in [9000.0, 100.0, 100.0, 9000.0].into_iter().enumerate() {
            grid.insert(index, Some(place(x)));
        }
        let tile = Tile {
            actors: Vec::new(),
            grid,
            names: Default::default(),
            volumes: Vec::new(),
            default_volume: None,
            music_volumes: Vec::new(),
            terrains: Vec::new(),
            terrain_zones: Vec::new(),
        };
        let moved = |at, x| Moved { at, placed: Some(Placed { transform: Mat4::IDENTITY, corners: Some(place(x)) }) };
        let near = |moved: &[Moved]| {
            let mut found = vec![7];
            find_actors(&tile, moved, Vec3::splat(90.0), Vec3::splat(120.0), Vec3::ONE, &mut found);
            found
        };
        assert_eq!(near(&[]), [1, 2]);
        assert_eq!(near(&[moved(0, 100.0), moved(1, 9000.0)]), [0, 2], "one came, one left");
        assert_eq!(near(&[Moved { at: 3, placed: None }]), [1, 2, 3], "without a place it is always looked at");
    }
}
