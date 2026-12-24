use crate::items::Geometry;
use crate::loader::LoadRequest;
use killer_assets::client::Client;
use killer_assets::collision::world::Spawned;
use killer_assets::options::ClippingRange;
use killer_assets::scene::MeshDraw;
use killer_assets::scene::props::{SpawnedMesh, build_spawned};
use killer_assets::textures::{BankSource, TextureBank};
use killer_assets::tiles::TileId;
use killer_render::renderer::Renderer;
use killer_world::{Vehicle, World};
use std::collections::HashMap;
use std::sync::Arc;
use ue2_level::{Level, Placement};

/// `StaticMesh` and `StaticVehicleMast` of `LineageVehicle.PassengerShip`, the only vehicle of the client.
const HULL_MESH: &str = "L2_ship_L01_S.L2_ship_L01_base";
const MAST_MESH: &str = "L2_ship_L01_S.L2_ship_L01_mast";
/// Keeps the keys apart from those of the fence pieces.
const KEY_BASE: u64 = 1 << 32;

pub struct Request {
    pub object_id: i32,
    pub tile: TileId,
    pub level: Arc<Level>,
    pub origin: Placement,
    pub clipping: ClippingRange,
}

impl Request {
    pub fn failed(&self) -> Built {
        Built {
            object_id: self.object_id,
            tile: self.tile,
            origin: self.origin,
            draws: Vec::new(),
            bank: TextureBank::new(),
        }
    }
}

/// A vehicle as it stands at `origin`, with the light of that place. Without draws the meshes did not load.
pub struct Built {
    pub object_id: i32,
    pub tile: TileId,
    pub origin: Placement,
    pub draws: Vec<MeshDraw>,
    pub bank: TextureBank,
}

pub fn build(client: &mut Client, request: Request) -> Built {
    let Request { object_id, tile, level, origin, clipping } = request;
    let actor_id = crate::server_objects::actor_id(key(object_id));
    let meshes = [HULL_MESH, MAST_MESH].map(|mesh| SpawnedMesh { mesh: mesh.into(), placement: origin, actor_id });
    let draws: Vec<_> = build_spawned(client, &level, &clipping, &meshes)
        .into_iter()
        .flatten()
        .filter(|draw| !draw.indices.is_empty())
        .collect();
    let mut bank = TextureBank::new();
    for path in draws.iter().flat_map(|draw| draw.material.texture_paths()) {
        bank.texture(client.catalog(), path);
    }
    Built { object_id, tile, origin, draws, bank }
}

fn key(object_id: i32) -> u64 {
    KEY_BASE | u64::from(object_id as u32)
}

fn pose(vehicle: &Vehicle) -> Placement {
    Placement { location: vehicle.position.to_array(), rotation: [0, vehicle.rotation().round() as i32, 0] }
}

/// The hulls, for the mouse. The class lets pawns and the camera through, and the mast has no collision.
pub fn colliders(world: &World) -> impl Iterator<Item = Spawned> + '_ {
    world.vehicles.iter().map(|(&object_id, vehicle)| Spawned {
        class: "LineageVehicle.PassengerShip".into(),
        mesh: HULL_MESH.into(),
        placement: pose(vehicle),
        object_id: Some(object_id),
    })
}

#[derive(Default)]
struct Ship {
    built: Option<(TileId, Placement)>,
    pending: bool,
    failed: bool,
}

#[derive(Default)]
pub struct Vehicles {
    ships: HashMap<i32, Ship>,
}

impl Vehicles {
    pub fn clear(&mut self) {
        self.ships.clear();
    }

    pub fn retry_pending(&mut self) {
        for ship in self.ships.values_mut() {
            ship.pending = false;
        }
    }

    pub fn sync(&mut self, world: &World, renderer: &mut Renderer) {
        self.ships.retain(|object_id, _| {
            let known = world.vehicles.contains_key(object_id);
            if !known {
                renderer.remove_spawned(key(*object_id));
            }
            known
        });
        for (&object_id, vehicle) in &world.vehicles {
            let ship = self.ships.entry(object_id).or_default();
            // The draws belong to a tile and go with it.
            ship.built = ship.built.filter(|(_, origin)| renderer.move_spawned(key(object_id), *origin, pose(vehicle)));
        }
    }

    /// Asks for the vehicles that are not built, or are built in the light and the fog of a tile they have left.
    pub fn request_with(
        &mut self,
        world: &World,
        view: &impl Geometry,
        renderer: &Renderer,
        clipping: ClippingRange,
        mut send: impl FnMut(LoadRequest) -> bool,
    ) {
        let neighbours = view.neighbours();
        for (&object_id, vehicle) in &world.vehicles {
            let Some(ship) = self.ships.get_mut(&object_id).filter(|ship| !ship.pending && !ship.failed) else {
                continue;
            };
            let below = TileId::of(vehicle.position.x, vehicle.position.y);
            let drawn = |tile: &TileId| renderer.has_tile(&tile_key(*tile, neighbours.window.main));
            let Some(tile) = [below, neighbours.window.main].into_iter().find(drawn) else { continue };
            if ship.built.is_some_and(|(built, _)| built == tile) {
                continue;
            }
            let Some(level) = neighbours.level_of(tile) else { continue };
            ship.pending = send(LoadRequest::Vehicle {
                request: Request { object_id, tile, level, origin: pose(vehicle), clipping },
            });
        }
    }

    pub fn install(&mut self, mut built: Built, main: TileId, renderer: &mut Renderer, client: &mut Client) {
        let Some(ship) = self.ships.get_mut(&built.object_id).filter(|ship| ship.pending) else { return };
        ship.pending = false;
        ship.failed = built.draws.is_empty();
        if ship.failed {
            log::warn!("vehicle {}: its meshes did not load", built.object_id);
            return;
        }
        let mut textures = BankSource { bank: &mut built.bank, catalog: client.catalog() };
        if renderer.add_moving_spawned(key(built.object_id), &tile_key(built.tile, main), &built.draws, &mut textures) {
            ship.built = Some((built.tile, built.origin));
        }
        client.catalog().release_files();
    }
}

/// The name of a tile in the renderer: the main one has none.
fn tile_key(tile: TileId, main: TileId) -> String {
    if tile == main { String::new() } else { tile.name() }
}
