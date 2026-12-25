use super::{ActorState, Renderer, TextureSource};
use killer_assets::scene::MeshDraw;
use killer_assets::scene::actor_view::ViewType;
use ue2_level::Placement;

impl Renderer {
    pub fn add_spawned(&mut self, key: u64, tile: &str, draws: &[MeshDraw], textures: &mut dyn TextureSource) -> bool {
        self.add_spawned_draws(key, tile, draws, textures, false)
    }

    /// Like [`Self::add_spawned`], for an actor that [`Self::move_spawned`] moves. An actor that is there already, as one
    /// that sailed into another tile, does not fade in again.
    pub fn add_moving_spawned(
        &mut self,
        key: u64,
        tile: &str,
        draws: &[MeshDraw],
        textures: &mut dyn TextureSource,
    ) -> bool {
        self.add_spawned_draws(key, tile, draws, textures, true)
    }

    fn add_spawned_draws(
        &mut self,
        key: u64,
        tile: &str,
        draws: &[MeshDraw],
        textures: &mut dyn TextureSource,
        moves: bool,
    ) -> bool {
        let fades_in = !moves || !self.has_spawned(key);
        self.remove_spawned(key);
        let Some(index) = self.tiles.iter().position(|loaded| loaded.name == tile) else { return false };
        self.reserve_materials(draws.iter().map(|draw| draw.material.passes.len() as u32).sum());
        let mut added = false;
        for draw in draws {
            let Some(mut gpu) = self.gpu_draw(draw, textures, index) else { continue };
            gpu.spawned = Some(key);
            if moves {
                gpu.set_moving(None, None, &draw.vertices);
            }
            if let Some(view) = gpu.view
                && let Some(state) = self.tiles[index].views.get_mut(view)
            {
                *state = ActorState::default();
                if fades_in {
                    state.view.set_view_type(ViewType::Spawning);
                }
            }
            self.draws.push(gpu);
            added = true;
        }
        added
    }

    /// Moves an actor of [`Self::add_moving_spawned`] built at `origin`; `false` when it is not there any more.
    pub fn move_spawned(&mut self, key: u64, origin: Placement, pose: Placement) -> bool {
        let mut found = false;
        for draw in self.draws.iter_mut().filter(|draw| draw.spawned == Some(key)) {
            draw.place(&self.queue, origin, pose);
            found = true;
        }
        found
    }

    pub fn has_spawned(&self, key: u64) -> bool {
        self.draws.iter().any(|draw| draw.spawned == Some(key))
    }

    pub fn despawn(&mut self, key: u64) {
        let views: Vec<(usize, usize)> =
            self.draws.iter().filter(|draw| draw.spawned == Some(key)).filter_map(|draw| Some((draw.tile, draw.view?))).collect();
        for (tile, view) in views {
            if let Some(state) = self.tiles.get_mut(tile).and_then(|tile| tile.views.get_mut(view)) {
                state.view.set_view_type(ViewType::Despawning);
            }
        }
    }

    pub fn remove_spawned(&mut self, key: u64) {
        let mut kept = Vec::with_capacity(self.draws.len());
        for draw in self.draws.drain(..) {
            if draw.spawned == Some(key) {
                for pass in draw.material.passes {
                    super::release_slot(&mut self.materials, &mut self.textures, pass.slot);
                }
            } else {
                kept.push(draw);
            }
        }
        self.draws = kept;
        self.draw_runs.clear();
    }
}
