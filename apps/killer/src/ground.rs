use glam::{Mat4, Vec2, Vec3};
use killer_assets::pace::{Pace, at_once};
use killer_assets::scene::{DrawKind, MeshDraw, Pass, Scene};
use killer_world::Entity;

pub const WALKABLE_FLOOR_Z: f32 = 0.7;
pub const ENGINE_PLACE_ABOVE: f32 = 20.0;
pub const ENGINE_PLACE_BELOW: f32 = 10.0;
pub const ENGINE_PLACE_STEP: f32 = 30.0;
pub const ENGINE_PLACE_RETRIES: u32 = 30;
pub const MIN_FLOOR_DIST: f32 = 1.9;
pub const MAX_FLOOR_DIST: f32 = 2.4;
pub const FLOOR_HOVER: f32 = (MIN_FLOOR_DIST + MAX_FLOOR_DIST) * 0.5;
const CELL: f32 = 128.0;
const EDGE_TOLERANCE: f32 = -1e-5;
/// Triangles spanning more cells than this stay out of the grid and are tested on every query: the world-sized floor
/// planes of the maps (±327680 x ±262144) stretched it to 21M cells and ~290 MB.
const LARGE_TRIANGLE_CELLS: usize = 256;

/// Applies a session event and tells whether it created the player. A `UserInfo` creates it at login and after a
/// relog, at the height the server gave, that of its feet: the player is raised to its centre like any pawn that
/// appears. A later `UserInfo` leaves the player where it stands.
pub fn apply_raising_new_player(world: &mut killer_world::World, event: &killer_world::session::SessionEvent) -> bool {
    let known = world.me.as_ref().map(|me| me.object_id);
    world.apply(event);
    match world.me.as_mut().filter(|me| known != Some(me.object_id)) {
        Some(me) => {
            me.position.z += me.collision_height;
            true
        }
        None => false,
    }
}

/// Floor of a tile: its statics (BSP, meshes) and its terrain apart, so a re-seam replaces only the terrain.
#[derive(Debug, Default, Clone)]
pub struct GroundGrid {
    statics: FloorCells,
    terrain: FloorCells,
}

/// The terrain floor of a tile built again with its seam, made off the frame by the re-seam job.
#[derive(Debug, Default)]
pub struct TerrainFloor(FloorCells);

impl TerrainFloor {
    pub fn build(draws: &[MeshDraw]) -> Self {
        at_once(async |pace| Self::paced(pace, draws).await)
    }

    pub async fn paced(pace: &Pace, draws: &[MeshDraw]) -> Self {
        let terrain: Vec<&MeshDraw> = draws.iter().filter(|d| d.kind == DrawKind::Terrain && d.pass == Pass::Opaque).collect();
        Self(FloorCells::build(pace, &terrain, facing_up).await)
    }
}

#[derive(Debug, Default, Clone)]
struct FloorCells {
    origin: Vec2,
    columns: usize,
    rows: usize,
    cell_start: Vec<u32>,
    cell_triangles: Vec<u32>,
    large_triangles: Vec<u32>,
    triangles: Vec<[Vec3; 3]>,
}

fn bounds<'a>(points: impl IntoIterator<Item = &'a Vec3>) -> (Vec2, Vec2) {
    points.into_iter().fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(lo, hi), p| (lo.min(p.truncate()), hi.max(p.truncate())))
}

fn cells_spanned(lo: Vec2, hi: Vec2) -> f32 {
    ((hi.x - lo.x) / CELL + 1.0) * ((hi.y - lo.y) / CELL + 1.0)
}

impl GroundGrid {
    pub fn build(scene: &Scene) -> Self {
        at_once(async |pace| Self::paced(pace, scene).await)
    }

    pub async fn paced(pace: &Pace, scene: &Scene) -> Self {
        let solid = |d: &&MeshDraw| !matches!(d.pass, Pass::Translucent | Pass::Projector) && !scene.zone(d.zone).is_sky;
        let (terrain, statics): (Vec<&MeshDraw>, Vec<&MeshDraw>) = scene.draws.iter().filter(solid).partition(|d| d.kind == DrawKind::Terrain);
        // The layer passes of the terrain repeat the triangles of its opaque pass.
        let terrain: Vec<&MeshDraw> = terrain.into_iter().filter(|d| d.pass == Pass::Opaque).collect();
        // Terrain is solid wherever it is drawn: a quad too steep to stand on still keeps the search from passing
        // through it to a floor below (a pawn wedged in a steep crease was put on a cave roof 820 units under it).
        let statics = FloorCells::build(pace, &statics, walkable).await;
        Self { statics, terrain: FloorCells::build(pace, &terrain, facing_up).await }
    }

    /// Swaps in the terrain built again with its seam: the first build has no floor under the seam strip.
    pub fn set_terrain(&mut self, terrain: TerrainFloor) {
        self.terrain = terrain.0;
    }

    pub fn triangle_count(&self) -> usize {
        self.statics.triangles.len() + self.terrain.triangles.len()
    }

    pub fn ground_at(&self, x: f32, y: f32, z_from: f32, z_to: f32) -> Option<f32> {
        let statics = self.statics.ground_at(x, y, z_from, z_to);
        let terrain = self.terrain.ground_at(x, y, z_from, z_to);
        statics.into_iter().chain(terrain).max_by(f32::total_cmp)
    }
}

/// Which triangles of a draw are kept: its corners and the sum of its vertex normals.
type Keep = fn(Vec3, Vec3, Vec3, Vec3) -> bool;

impl FloorCells {
    async fn build(pace: &Pace, draws: &[&MeshDraw], keep: Keep) -> Self {
        let triangles = floor_triangles(pace, draws, keep).await;
        let (all_min, all_max) = bounds(triangles.iter().flatten());
        if triangles.is_empty() || !all_min.is_finite() || !all_max.is_finite() {
            return Self::default();
        }
        let (large, gridded): (Vec<u32>, Vec<u32>) = (0..triangles.len() as u32).partition(|&index| {
            let (lo, hi) = bounds(&triangles[index as usize]);
            cells_spanned(lo, hi) > LARGE_TRIANGLE_CELLS as f32
        });
        let (min, max) = bounds(gridded.iter().flat_map(|&index| &triangles[index as usize]));
        if gridded.is_empty() {
            return Self { large_triangles: large, triangles, ..Self::default() };
        }
        let columns = ((max.x - min.x) / CELL).floor() as usize + 1;
        let rows = ((max.y - min.y) / CELL).floor() as usize + 1;
        let cell_of = |p: Vec2| (((p.x - min.x) / CELL).floor() as usize, ((p.y - min.y) / CELL).floor() as usize);
        let spans: Vec<(u32, usize, usize, usize, usize)> = gridded
            .iter()
            .map(|&index| {
                let (lo, hi) = bounds(&triangles[index as usize]);
                let (c0, r0) = cell_of(lo);
                let (c1, r1) = cell_of(hi);
                (index, c0, r0, c1.min(columns - 1), r1.min(rows - 1))
            })
            .collect();
        pace.rest().await;
        let mut cell_start = vec![0u32; columns * rows + 1];
        for &(_, c0, r0, c1, r1) in &spans {
            for r in r0..=r1 {
                for c in c0..=c1 {
                    cell_start[r * columns + c + 1] += 1;
                }
            }
        }
        for i in 1..cell_start.len() {
            cell_start[i] += cell_start[i - 1];
        }
        let mut fill = cell_start.clone();
        let mut cell_triangles = vec![0u32; cell_start[cell_start.len() - 1] as usize];
        for &(index, c0, r0, c1, r1) in &spans {
            for r in r0..=r1 {
                for c in c0..=c1 {
                    let slot = &mut fill[r * columns + c];
                    cell_triangles[*slot as usize] = index;
                    *slot += 1;
                }
            }
        }
        Self { origin: min, columns, rows, cell_start, cell_triangles, large_triangles: large, triangles }
    }

    fn ground_at(&self, x: f32, y: f32, z_from: f32, z_to: f32) -> Option<f32> {
        if self.triangles.is_empty() || z_to > z_from {
            return None;
        }
        let column = (x - self.origin.x) / CELL;
        let row = (y - self.origin.y) / CELL;
        let inside = column >= 0.0 && row >= 0.0 && column < self.columns as f32 && row < self.rows as f32;
        let cell: &[u32] = if inside {
            let cell = row as usize * self.columns + column as usize;
            &self.cell_triangles[self.cell_start[cell] as usize..self.cell_start[cell + 1] as usize]
        } else {
            &[]
        };
        let point = Vec2::new(x, y);
        let mut best: Option<f32> = None;
        for &index in cell.iter().chain(&self.large_triangles) {
            let Some(z) = height_on(&self.triangles[index as usize], point) else { continue };
            if z >= z_to && z <= z_from && best.is_none_or(|b| z > b) {
                best = Some(z);
            }
        }
        best
    }

}

impl GroundGrid {
    pub fn placement_floor(&self, x: f32, y: f32, feet: f32, collision_height: f32) -> Option<f32> {
        (0..ENGINE_PLACE_RETRIES).find_map(|retry| {
            let widen = ENGINE_PLACE_STEP * retry as f32;
            self.ground_at(x, y, feet + ENGINE_PLACE_ABOVE + widen, feet - ENGINE_PLACE_BELOW - collision_height - widen)
        })
    }

    pub fn place(&self, entity: &mut Entity) -> bool {
        let feet = entity.position.z - entity.collision_height;
        match self.placement_floor(entity.position.x, entity.position.y, feet, entity.collision_height) {
            Some(floor) => {
                entity.position.z = floor + entity.collision_height + FLOOR_HOVER;
                true
            }
            None => false,
        }
    }

    /// Places a pawn that has just appeared. Its position is the one the server gave, at the height of its feet, and
    /// its centre is its collision height above: taken for the centre as it came, the search for its floor began
    /// that much too low, and a tall pawn was put on the floor under its own. Without a floor it stands at the
    /// height the server gave.
    pub fn place_spawned(&self, entity: &mut Entity) -> bool {
        entity.position.z += entity.collision_height;
        self.place(entity)
    }

    /// `placement_floor` for a pawn already in the world: downward only, from its head (the server puts a swimmer on the
    /// bed; a floor above is the deck over the pool). `carried`, how far the server moved it in the plane, keeps the
    /// reported height, so up a ramp the pawn ends under the floor and the search starts that much higher.
    pub fn settling_floor(&self, x: f32, y: f32, feet: f32, collision_height: f32, carried: f32) -> Option<f32> {
        let top = feet + (2.0 * collision_height).max(ENGINE_PLACE_ABOVE) + carried.max(0.0);
        (0..ENGINE_PLACE_RETRIES).find_map(|retry| {
            let widen = ENGINE_PLACE_STEP * retry as f32;
            self.ground_at(x, y, top, feet - ENGINE_PLACE_BELOW - collision_height - widen)
        })
    }

    pub fn settle(&self, entity: &mut Entity, carried: f32) -> bool {
        let feet = entity.position.z - entity.collision_height;
        stand_on(entity, self.settling_floor(entity.position.x, entity.position.y, feet, entity.collision_height, carried))
    }

    pub fn unbury(&self, entity: &mut Entity, carried: f32) -> bool {
        let feet = entity.position.z - entity.collision_height;
        let top = feet + 2.0 * entity.collision_height + carried.max(0.0);
        stand_on(entity, self.ground_at(entity.position.x, entity.position.y, top, feet))
    }
}

fn stand_on(entity: &mut Entity, floor: Option<f32>) -> bool {
    match floor {
        Some(floor) => {
            entity.position.z = floor + entity.collision_height + FLOOR_HOVER;
            true
        }
        None => false,
    }
}

fn draw_floor(draw: &MeshDraw, keep: Keep, out: &mut Vec<[Vec3; 3]>) {
    let triangles = draw.indices.as_chunks::<3>().0;
    let facings: Vec<Vec3> = triangles
        .iter()
        .map(|triangle| triangle.iter().map(|&index| Vec3::from(draw.vertices[index as usize].normal)).sum::<Vec3>())
        .collect();
    let mut positions: Vec<Vec3> = Vec::with_capacity(draw.vertices.len());
    for index in 0..draw.instances.len().max(1) {
        positions.clear();
        match draw.instances.get(index) {
            Some(instance) => {
                let world = Mat4::from_cols_array_2d(&instance.world);
                positions.extend(draw.vertices.iter().map(|vertex| world.transform_point3(Vec3::from(vertex.position))));
            }
            None => positions.extend(draw.vertices.iter().map(|vertex| Vec3::from(vertex.position))),
        }
        for (triangle, &facing) in triangles.iter().zip(&facings) {
            let [a, b, c] = triangle.map(|vertex| positions[vertex as usize]);
            if keep(a, b, c, facing) {
                out.push([a, b, c]);
            }
        }
    }
}

async fn floor_triangles(pace: &Pace, draws: &[&MeshDraw], keep: Keep) -> Vec<[Vec3; 3]> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let workers = std::thread::available_parallelism().map_or(1, usize::from).min(draws.len().max(1));
        if workers > 1 {
            let weights: Vec<usize> = draws.iter().map(|draw| draw.world_index_count()).collect();
            let share = weights.iter().sum::<usize>().div_ceil(workers).max(1);
            let mut chunks: Vec<&[&MeshDraw]> = Vec::new();
            let (mut start, mut load) = (0, 0);
            for (index, weight) in weights.iter().enumerate() {
                load += weight;
                if load >= share {
                    chunks.push(&draws[start..=index]);
                    start = index + 1;
                    load = 0;
                }
            }
            if start < draws.len() {
                chunks.push(&draws[start..]);
            }
            let parts: Vec<Vec<[Vec3; 3]>> = std::thread::scope(|scope| {
                let handles: Vec<_> = chunks
                    .iter()
                    .map(|chunk| {
                        scope.spawn(move || {
                            let mut out = Vec::new();
                            for draw in *chunk {
                                draw_floor(draw, keep, &mut out);
                            }
                            out
                        })
                    })
                    .collect();
                handles.into_iter().map(|handle| handle.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))).collect()
            });
            return parts.concat();
        }
    }
    let mut out = Vec::new();
    for draw in draws {
        draw_floor(draw, keep, &mut out);
        pace.rest().await;
    }
    out
}

/// The upward component of the triangle's unit normal, turned to the side its vertex normals face.
fn rise(a: Vec3, b: Vec3, c: Vec3, facing: Vec3) -> Option<f32> {
    let mut normal = (b - a).cross(c - a);
    let length = normal.length();
    if length <= 0.0 {
        return None;
    }
    if normal.dot(facing) < 0.0 {
        normal = -normal;
    }
    Some(normal.z / length)
}

pub(crate) fn walkable(a: Vec3, b: Vec3, c: Vec3, facing: Vec3) -> bool {
    rise(a, b, c, facing).is_some_and(|rise| rise >= WALKABLE_FLOOR_Z)
}

fn facing_up(a: Vec3, b: Vec3, c: Vec3, facing: Vec3) -> bool {
    rise(a, b, c, facing).is_some_and(|rise| rise > 0.0)
}

fn height_on(tri: &[Vec3; 3], p: Vec2) -> Option<f32> {
    let [a, b, c] = *tri;
    let v0 = (b - a).truncate();
    let v1 = (c - a).truncate();
    let v2 = p - a.truncate();
    let det = v0.x * v1.y - v1.x * v0.y;
    if det.abs() <= f32::EPSILON {
        return None;
    }
    let v = (v2.x * v1.y - v1.x * v2.y) / det;
    let w = (v0.x * v2.y - v2.x * v0.y) / det;
    let u = 1.0 - v - w;
    (u >= EDGE_TOLERANCE && v >= EDGE_TOLERANCE && w >= EDGE_TOLERANCE).then_some(a.z * u + b.z * v + c.z * w)
}

#[cfg(test)]
mod tests {
    use super::*;
    use killer_assets::scene::{DrawKind, MeshDraw, Vertex, ZoneLighting, texture_material};
    use killer_world::world::WHITE_NAME_COLOR;
    use killer_world::{AnimPlayer, EntityKind};

    fn vertex(position: [f32; 3]) -> Vertex {
        Vertex { position, normal: [0.0, 0.0, 1.0], uv: [0.0; 2], mask_uv: [0.0; 2], color: [1.0; 4] }
    }

    fn ceiling(z: f32, half: f32) -> MeshDraw {
        let mut draw = plane(z, half, Pass::Opaque, 0);
        for v in &mut draw.vertices {
            v.normal = [0.0, 0.0, -1.0];
        }
        draw
    }

    fn draw(vertices: Vec<Vertex>, indices: Vec<u32>, pass: Pass, zone: u8) -> MeshDraw {
        MeshDraw { instances: Vec::new(), vertices, indices, material: texture_material(""), mask: None, kind: DrawKind::StaticMesh, sun_affect: true, pass, zone, lightmap: None, modulate_2x: true, sector: None, fade: None, tint: None, actor: None }
    }

    fn plane(z: f32, half: f32, pass: Pass, zone: u8) -> MeshDraw {
        let v = vec![vertex([-half, -half, z]), vertex([half, -half, z]), vertex([half, half, z]), vertex([-half, half, z])];
        draw(v, vec![0, 1, 2, 0, 2, 3], pass, zone)
    }

    fn wall(x: f32) -> MeshDraw {
        let v = vec![vertex([x, -500.0, -500.0]), vertex([x, 500.0, -500.0]), vertex([x, 500.0, 500.0]), vertex([x, -500.0, 500.0])];
        draw(v, vec![0, 1, 2, 0, 2, 3], Pass::Opaque, 0)
    }

    fn scene() -> Scene {
        Scene {
            draws: vec![plane(0.0, 1000.0, Pass::Opaque, 0), plane(100.0, 300.0, Pass::Opaque, 0), plane(150.0, 300.0, Pass::Translucent, 0), plane(200.0, 300.0, Pass::Opaque, 1), wall(50.0), ceiling(60.0, 300.0)],
            zones: vec![ZoneLighting::default(), ZoneLighting { is_sky: true, ..Default::default() }],
            ..Default::default()
        }
    }

    #[test]
    fn instanced_decorations_preserve_ground_cells_and_floor_heights() {
        let mut compact = scene();
        for draw in &mut compact.draws {
            draw.instances = (0..3).map(|i| killer_assets::scene::DecorationInstance {
                world: glam::Mat4::from_scale_rotation_translation(
                    Vec3::new(-1.0, 0.5, 2.0), glam::Quat::from_rotation_z(i as f32 * 0.7),
                    Vec3::new(i as f32 * 1100.0, i as f32 * -700.0, i as f32 * 20.0),
                ).to_cols_array_2d(), mask_uv: [0.0; 2], color: [1.0; 4],
            }).collect();
        }
        let mut expanded = compact.clone();
        for draw in &mut expanded.draws {
            let vertices = draw.world_vertices().collect();
            let indices = draw.world_indices().collect();
            draw.vertices = vertices;
            draw.indices = indices;
            draw.instances.clear();
        }
        let actual = GroundGrid::build(&compact);
        let expected = GroundGrid::build(&expanded);
        assert_eq!(actual.statics.origin, expected.statics.origin);
        assert_eq!((actual.statics.columns, actual.statics.rows), (expected.statics.columns, expected.statics.rows));
        assert_eq!(actual.statics.triangles, expected.statics.triangles);
        assert_eq!(actual.statics.cell_start, expected.statics.cell_start);
        assert_eq!(actual.statics.cell_triangles, expected.statics.cell_triangles);
        assert_eq!(actual.statics.large_triangles, expected.statics.large_triangles);
        assert!(!actual.statics.triangles.is_empty());
    }

    #[test]
    fn a_world_sized_floor_stays_out_of_the_grid_and_is_still_found() {
        let mut world = scene();
        world.draws.push(plane(-500.0, 327_680.0, Pass::Opaque, 0));
        let grid = GroundGrid::build(&world);
        assert_eq!(grid.statics.large_triangles.len(), 4, "the 1000-unit plane and the world plane");
        assert!(grid.statics.columns * grid.statics.rows <= 25, "{} x {}", grid.statics.columns, grid.statics.rows);
        assert_eq!(grid.ground_at(10.0, 10.0, 110.0, -600.0), Some(100.0));
        assert_eq!(grid.ground_at(10.0, 10.0, -100.0, -600.0), Some(-500.0));
        assert_eq!(grid.ground_at(200_000.0, -150_000.0, 0.0, -600.0), Some(-500.0));
        assert_eq!(grid.ground_at(400_000.0, 0.0, 0.0, -600.0), None);
    }

    #[test]
    fn a_reseam_replaces_the_terrain_floor_and_keeps_the_statics() {
        let terrain = |z: f32, shift: f32| {
            let mut draw = plane(z, 100.0, Pass::Opaque, 0);
            draw.kind = DrawKind::Terrain;
            draw.vertices.iter_mut().for_each(|v| v.position[0] += shift);
            draw
        };
        let mut grid = GroundGrid::build(&Scene { draws: vec![plane(0.0, 100.0, Pass::Opaque, 0), terrain(10.0, 0.0)], zones: vec![ZoneLighting::default()], ..Default::default() });
        assert_eq!(grid.ground_at(-50.0, 0.0, 50.0, -50.0), Some(10.0));
        assert_eq!(grid.ground_at(150.0, 0.0, 50.0, -50.0), None);
        grid.set_terrain(TerrainFloor::build(&[terrain(4.0, 100.0)]));
        assert_eq!(grid.ground_at(-50.0, 0.0, 50.0, -50.0), Some(0.0));
        assert_eq!(grid.ground_at(150.0, 0.0, 50.0, -50.0), Some(4.0));
    }

    #[test]
    fn a_steep_terrain_slope_keeps_the_search_from_the_floor_under_it() {
        // A 60-degree terrain slope (rise 0.5) over a cave roof far below, as by the Ant Nest in 19_23.
        let v = vec![vertex([0.0, 0.0, 0.0]), vertex([100.0, 0.0, 0.0]), vertex([100.0, 100.0, 173.2]), vertex([0.0, 100.0, 173.2])];
        let mut slope = draw(v, vec![0, 1, 2, 0, 2, 3], Pass::Opaque, 0);
        slope.kind = DrawKind::Terrain;
        let scene = Scene { draws: vec![slope.clone(), plane(-820.0, 300.0, Pass::Opaque, 0)], zones: vec![ZoneLighting::default()], ..Default::default() };
        let grid = GroundGrid::build(&scene);
        let z = grid.settling_floor(50.0, 50.0, 80.0, 23.0, 0.0).unwrap();
        assert!((z - 86.6).abs() < 0.1, "{z}");
        assert!((grid.placement_floor(50.0, 50.0, 80.0, 23.0).unwrap() - 86.6).abs() < 0.1);
        // The same slope as a static mesh is no floor: a steep mesh may be a bush the pawn stands in.
        let mut mesh = scene.clone();
        mesh.draws[0].kind = DrawKind::StaticMesh;
        assert_eq!(GroundGrid::build(&mesh).settling_floor(50.0, 50.0, 80.0, 23.0, 0.0), Some(-820.0));
        // Under the terrain (a cave) the floor search from the head still finds the cave floor.
        assert_eq!(grid.settling_floor(50.0, 50.0, -800.0, 23.0, 0.0), Some(-820.0));
        let reseamed = {
            let mut grid = GroundGrid::build(&Scene { draws: vec![plane(-820.0, 300.0, Pass::Opaque, 0)], zones: vec![ZoneLighting::default()], ..Default::default() });
            grid.set_terrain(TerrainFloor::build(&[slope]));
            grid
        };
        assert!((reseamed.settling_floor(50.0, 50.0, 80.0, 23.0, 0.0).unwrap() - 86.6).abs() < 0.1);
    }

    #[test]
    fn the_highest_floor_below_the_step_reach_wins() {
        let grid = GroundGrid::build(&scene());
        assert_eq!(grid.triangle_count(), 4);
        assert_eq!(grid.ground_at(10.0, 10.0, 110.0, -50.0), Some(100.0));
        assert_eq!(grid.ground_at(10.0, 10.0, 50.0, -50.0), Some(0.0));
        assert_eq!(grid.ground_at(10.0, 10.0, 110.0, 50.0), Some(100.0));
        assert_eq!(grid.ground_at(10.0, 10.0, 30.0, 20.0), None);
        assert_eq!(grid.ground_at(500.0, 500.0, 300.0, -50.0), Some(0.0));
    }

    #[test]
    fn translucent_sky_wall_and_ceiling_triangles_are_not_floor() {
        let grid = GroundGrid::build(&scene());
        assert_eq!(grid.ground_at(10.0, 10.0, 1000.0, 120.0), None);
        assert_eq!(grid.ground_at(50.0, 0.0, 400.0, 110.0), None);
        assert_eq!(grid.ground_at(10.0, 10.0, 70.0, 50.0), None);
    }

    #[test]
    fn points_outside_the_grid_or_on_a_sloped_floor_are_handled() {
        let grid = GroundGrid::build(&scene());
        assert_eq!(grid.ground_at(5000.0, 0.0, 100.0, -100.0), None);
        assert_eq!(grid.ground_at(-1000.0, -1000.0, 100.0, -100.0), Some(0.0));
        let v = vec![vertex([0.0, 0.0, 0.0]), vertex([100.0, 0.0, 0.0]), vertex([100.0, 100.0, 50.0]), vertex([0.0, 100.0, 50.0])];
        let slope = Scene { draws: vec![draw(v, vec![0, 1, 2, 0, 2, 3], Pass::Opaque, 0)], zones: vec![ZoneLighting::default()], ..Default::default() };
        let grid = GroundGrid::build(&slope);
        let z = grid.ground_at(50.0, 40.0, 100.0, -100.0).unwrap();
        assert!((z - 20.0).abs() < 1e-3, "{z}");
        assert_eq!(GroundGrid::build(&Scene::default()).ground_at(0.0, 0.0, 10.0, -10.0), None);
    }

    fn entity(position: Vec3) -> Entity {
        Entity {
            item_origin: None,
            abnormal_effect: 0,
            cubics: Vec::new(),
            object_id: 1,
            kind: EntityKind::Npc { npc_id: 1, rhand: 0, chest: 0, lhand: 0, attackable: false },
            weapon_augmentation: 0,
            name: String::new(),
            title: String::new(),
            title_color: WHITE_NAME_COLOR,
            pledge_class: 0,
            position,
            heading: 0,
            dest: None,
            swimming: false,
            on_water_floor: false,
            stop_heading: None,
            desired_heading: 0,
            turn_rate: None,
            run_speed: 120,
            walk_speed: 60,
            swim_run_speed: 0,
            swim_walk_speed: 0,
            speed_multiplier: 1.0,
            attack_speed_multiplier: 1.0,
            m_atk_speed: 0,
            skill_aim: [0; 3],
            p_atk_speed: 0,
            speed_bonus: 0.0,
            speed_bonus_left: 0.0,
            blocked: false,
            follow: None,
            running: true,
            sitting: false,
            fake_dead: false,
            dead: false,
            walk_anim_frame_in_move: 12,
            hp: None,
            mp: None,
            cp: None,
            collision_radius: 8.0,
            collision_height: 24.0,
            base_collision: [0.0; 2],
            karma: 0,
            pvp_flag: 0,
            level: 0,
            exp: 0,
            relation: 0, auto_attack: false, surrender_war_id: 0,
            target: None,
            casting: None,
            magic: Default::default(),
            anim: AnimPlayer::default(),
            spawned: 0,
            name_color: WHITE_NAME_COLOR,
            recommendations: 0,
            name_blink: false,
            name_blink_elapsed: 0.0,
            clan_id: 0,
            clan_crest_id: 0,
            ally_id: 0,
            ally_crest_id: 0,
            store_type: 0,
            in_combat: false,
            fishing: 0,
            mount: None,
            vehicle: None,
            chair: None,
            rotation: None,
        }
    }

    #[test]
    fn a_pawn_in_a_pool_without_a_bed_is_not_put_on_the_deck_above_it() {
        let grid = GroundGrid::build(&scene());
        let swimming = Vec3::new(10.0, 10.0, 100.0 - 700.0 + 24.0);
        let mut e = entity(swimming);
        assert!(!grid.settle(&mut e, 0.0));
        assert_eq!(e.position, swimming);
        assert!(grid.place(&mut e));
        assert_eq!(e.position.z, 24.0 + FLOOR_HOVER);
        let mut e = entity(Vec3::new(10.0, 10.0, 100.0 + 24.0 + 150.0));
        assert!(grid.settle(&mut e, 0.0));
        assert_eq!(e.position.z, 124.0 + FLOOR_HOVER);
    }

    #[test]
    fn a_pawn_that_appears_on_a_floor_is_not_put_on_the_floor_under_it() {
        let draws = vec![plane(0.0, 1000.0, Pass::Opaque, 0), plane(-100.0, 1000.0, Pass::Opaque, 0)];
        let grid = GroundGrid::build(&Scene { draws, zones: vec![ZoneLighting::default()], ..Default::default() });
        for height in [24.0, 75.0, 174.0] {
            let mut pawn = entity(Vec3::ZERO);
            pawn.collision_height = height;
            assert!(grid.place_spawned(&mut pawn));
            assert_eq!(pawn.position.z, height + FLOOR_HOVER, "a pawn {height} high");
        }
        // Where there is no floor it stands at the height the server gave.
        let mut pawn = entity(Vec3::new(5000.0, 0.0, 0.0));
        assert!(!grid.place_spawned(&mut pawn));
        assert_eq!(pawn.position.z, pawn.collision_height);
    }

    #[test]
    fn a_pawn_the_server_put_into_the_floor_is_taken_out_of_it() {
        let grid = GroundGrid::build(&scene());
        let on_the_floor = Vec3::new(10.0, 10.0, 100.0);
        let mut walker = entity(on_the_floor);
        assert!(grid.settle(&mut walker, 0.0));
        assert_eq!(walker.position.z, 124.0 + FLOOR_HOVER);
        let mut swimmer = entity(on_the_floor);
        assert!(grid.unbury(&mut swimmer, 0.0));
        assert_eq!(swimmer.position.z, 124.0 + FLOOR_HOVER);
        let afloat = Vec3::new(10.0, 10.0, 100.0 + 24.0 + 150.0);
        let mut swimmer = entity(afloat);
        assert!(!grid.unbury(&mut swimmer, 0.0));
        assert_eq!(swimmer.position, afloat);
    }

    #[test]
    fn a_pawn_the_server_carried_under_a_ramp_is_put_on_it() {
        let grid = GroundGrid::build(&scene());
        let under = Vec3::new(10.0, 10.0, 100.0 - 200.0);
        for swims in [false, true] {
            let mut e = entity(under);
            let lifted = if swims { grid.unbury(&mut e, 300.0) } else { grid.settle(&mut e, 300.0) };
            assert!(lifted, "swims {swims}");
            assert_eq!(e.position.z, 124.0 + FLOOR_HOVER);
            let mut e = entity(under);
            let lifted = if swims { grid.unbury(&mut e, 0.0) } else { grid.settle(&mut e, 0.0) };
            assert!(!lifted, "swims {swims}");
            assert_eq!(e.position, under);
        }
    }

    #[test]
    fn place_keeps_the_collision_center_a_height_and_the_hover_above_the_floor() {
        let grid = GroundGrid::build(&scene());
        let mut e = entity(Vec3::new(10.0, 10.0, 100.0 + 24.0 - 3.0));
        assert!(grid.place(&mut e));
        assert_eq!(e.position, Vec3::new(10.0, 10.0, 124.0 + FLOOR_HOVER));
        let mut e = entity(Vec3::new(10.0, 10.0, 100.0 + 24.0 + ENGINE_PLACE_ABOVE - 1.0));
        assert!(grid.place(&mut e));
        assert_eq!(e.position.z, 124.0 + FLOOR_HOVER);
        assert_eq!(grid.placement_floor(10.0, 10.0, 100.0 + ENGINE_PLACE_ABOVE - 1.0, 24.0), Some(100.0));
        assert_eq!(grid.placement_floor(5000.0, 0.0, 0.0, 24.0), None);
    }

    #[test]
    fn a_placed_pawn_hovers_between_the_engine_floor_distances_and_places_again_in_place() {
        let grid = GroundGrid::build(&scene());
        let mut e = entity(Vec3::new(10.0, 10.0, 130.0));
        assert!(grid.place(&mut e));
        let bottom = e.position.z - e.collision_height;
        assert!(bottom - 100.0 >= MIN_FLOOR_DIST && bottom - 100.0 <= MAX_FLOOR_DIST, "{bottom}");
        assert_eq!(FLOOR_HOVER, 2.15);
        let before = e.position;
        assert!(grid.place(&mut e));
        assert_eq!(e.position, before);
    }

    #[test]
    fn place_lifts_an_entity_buried_below_the_floor_and_widens_the_search_by_30_per_retry() {
        let grid = GroundGrid::build(&scene());
        let mut e = entity(Vec3::new(10.0, 10.0, 100.0 + 24.0 - 40.0));
        assert!(grid.place(&mut e));
        assert_eq!(e.position, Vec3::new(10.0, 10.0, 124.0 + FLOOR_HOVER));
        let mut e = entity(Vec3::new(500.0, 500.0, 24.0 - 40.0));
        assert!(grid.place(&mut e));
        assert_eq!(e.position, Vec3::new(500.0, 500.0, 24.0 + FLOOR_HOVER));
        let mut e = entity(Vec3::new(10.0, 10.0, 24.0 - 40.0));
        assert!(grid.place(&mut e));
        assert_eq!(e.position.z, 24.0 + FLOOR_HOVER);
        let mut e = entity(Vec3::new(10.0, 10.0, 100.0 + 24.0 - 600.0));
        assert!(grid.place(&mut e));
        assert_eq!(e.position.z, 24.0 + FLOOR_HOVER);
        let mut e = entity(Vec3::new(10.0, 10.0, 100.0 + 24.0 + 700.0));
        assert!(grid.place(&mut e));
        assert_eq!(e.position.z, 124.0 + FLOOR_HOVER);
        let widest = ENGINE_PLACE_ABOVE + ENGINE_PLACE_STEP * (ENGINE_PLACE_RETRIES - 1) as f32;
        let mut e = entity(Vec3::new(10.0, 10.0, 24.0 - widest - 1.0));
        assert!(!grid.place(&mut e));
        assert_eq!(e.position.z, 24.0 - widest - 1.0);
        let mut e = entity(Vec3::new(5000.0, 0.0, 0.0));
        assert!(!grid.place(&mut e));
    }
}

#[cfg(test)]
mod giran {
    use super::*;
    use killer_assets::client::Client;
    use std::path::PathBuf;

    #[test]
    #[ignore]
    fn the_giran_player_start_hangs_84_units_above_its_floor() {
        let Some(root) = std::env::var_os("KILLER_CLIENT_DIR").map(PathBuf::from) else { return };
        let mut client = Client::open(&root).unwrap();
        let loaded = client.load_level("22_22").unwrap();
        let scene = killer_assets::scene::build_scene_with(&mut client, &loaded.level, &killer_assets::options::ClientOptions::default(), killer_assets::scene::Neighbours::default());
        let start = loaded.level.actors.iter().find(|a| a.class.eq_ignore_ascii_case("PlayerStart")).unwrap();
        let [x, y, z] = start.placement.location;
        let grid = GroundGrid::build(&scene);
        assert_eq!(grid.ground_at(x, y, z, z - 600.0), Some(-3417.0));
        assert_eq!(grid.ground_at(x, y, z + 400.0, z - 600.0), Some(-3229.0));
        assert_eq!(crate::trace::TraceMesh::from_scene(&scene).nearest_hit(Vec3::new(x, y, z), Vec3::new(x, y, z - 600.0)), Some(84.0));
    }
}
