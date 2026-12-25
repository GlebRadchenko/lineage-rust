use crate::characters::{AnimationSet, AppearanceKey};
use killer_assets::characters::{Appearance, CharacterMesh, Part, load_part};
use killer_assets::client::{ClassRenderDefaults, Client};
use killer_assets::options::ClientOptions;
use killer_assets::pawn::{HERO_AURA_CLASS, PawnEffect};
use killer_assets::pawn_script::{self, ScriptEffects, StandingEffect};
use killer_assets::scene::draw_pass;
use killer_assets::scene::emitters::{EmitterAsset, effect_asset};
use killer_assets::textures::TextureBank;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError};
use std::thread;

pub struct PickRequest {
    pub views: Vec<killer_assets::collision::world::View>,
    pub query: killer_assets::pickup::TraceQuery,
    pub targets: Vec<killer_assets::collision::world::Target>,
    pub spawned: Vec<killer_assets::collision::world::Spawned>,
}

pub enum LoadRequest {
    Pick { ticket: u64, request: PickRequest },
    Hover { ticket: u64, request: PickRequest },
    Item { item_id: u32, data: l2_dat::armorgrp::ItemDrop, sound: String },
    PlaceItem { ticket: u64, request: killer_assets::pickup::placement::Request },
    Fence { request: crate::server_objects::Request },
    Vehicle { request: crate::vehicles::Request },
    Character { key: AppearanceKey, appearance: Appearance, draw_scale: f32 },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PawnLoad {
    pub defaults: killer_assets::damage_act::PawnDefaults,
    pub damage_effect: Option<String>,
    pub script_effects: ScriptEffects,
}

pub fn pawn_load(client: &mut Client, appearance: &Appearance, script_effects: ScriptEffects) -> PawnLoad {
    let defaults = appearance.class_name.as_deref().map_or_else(Default::default, |name| match client.pawn_class_defaults(name) {
        Ok(defaults) => defaults,
        Err(error) => {
            log::warn!("pawn defaults {name}: {error}");
            Default::default()
        }
    });
    let damage_effect = appearance.damage_effect.clone().filter(|name| client.class_is_a(name, "Engine.Emitter").unwrap_or(false));
    PawnLoad { defaults, damage_effect, script_effects }
}

/// Run once for all pawns of a class with the same animations.
fn script_of(
    client: &mut Client,
    scripts: &mut HashMap<(String, Option<String>), ScriptEffects>,
    class: &str,
    path: Option<String>,
    animation: Option<&AnimationSet>,
) -> ScriptEffects {
    let key = (class.to_ascii_lowercase(), path);
    if let Some(known) = scripts.get(&key) {
        return known.clone();
    }
    let sequences = animation.iter().flat_map(|animation| &animation.sequences);
    let sequences: Vec<_> = sequences.map(|sequence| sequence.name.to_ascii_lowercase()).collect();
    let ran = pawn_script::script_effects(client, class, &sequences);
    // while files are on their way another attempt follows
    let unfinished = ran.is_err() || key.1.is_some() && animation.is_none();
    let effects = ran.unwrap_or_else(|error| {
        if !killer_platform::deferred_io::blocked() {
            log::warn!("script of {class}: {error}");
        }
        // a gate without a body names its effect in the defaults of the class too
        let standing = class_emitter(client, class).map(|class| StandingEffect { class, ..Default::default() });
        ScriptEffects { standing: standing.into_iter().collect(), ..Default::default() }
    });
    if !(unfinished && killer_platform::deferred_io::blocked()) {
        scripts.insert(key, effects.clone());
    }
    effects
}

pub struct EffectLoad {
    pub effects: Vec<(PawnEffect, EmitterAsset)>,
    pub bank: TextureBank,
}

pub enum LoadResult {
    Pick { ticket: u64, selection: Result<Option<killer_assets::collision::world::Selection>,String> },
    Hover { ticket: u64, selection: Result<Option<killer_assets::collision::world::Selection>,String> },
    Item { item_id: u32, asset: Result<Box<killer_assets::pickup::assets::Asset>,String> },
    PlaceItem { ticket: u64, pieces: Result<Vec<(usize,killer_assets::pickup::drop::Plan)>,String> },
    Fence { batch: crate::server_objects::Batch },
    Vehicle { built: crate::vehicles::Built },
    Character {
        key: AppearanceKey,
        render_defaults: Option<ClassRenderDefaults>,
        pawn: Box<PawnLoad>,
        parts: Vec<CharacterMesh>,
        animation: Option<Arc<AnimationSet>>,
        draw_scale: f32,
        weapon_type: usize,
        bank: Box<TextureBank>,
        effects: Box<EffectLoad>,
    },
    Failed {
        key: AppearanceKey,
        reason: String,
    },
}

pub struct Loader {
    pub requests: Sender<LoadRequest>,
    pub results: Receiver<LoadResult>,
}

impl Loader {
    pub fn spawn(root: PathBuf) -> Self {
        let (requests, inbox) = mpsc::channel::<LoadRequest>();
        let (outbox, results) = mpsc::sync_channel(0);
        thread::spawn(move || serve(&root, &inbox, &outbox));
        Self { requests, results }
    }
}

type Animations = HashMap<String, Weak<AnimationSet>>;

#[derive(Default)]
pub struct Shared {
    pub sounds: HashMap<String,Weak<killer_assets::pickup::assets::Sound>>,
    pub pickup_effects: Option<Arc<[Option<EmitterAsset>;2]>>,
    pub collision: killer_assets::collision::resources::Resources,
    pub animations: Animations,
    pub missing: HashSet<String>,
    /// What the script of a pawn class spawns, by the class and the animations of its mesh.
    scripts: HashMap<(String, Option<String>), ScriptEffects>,
    pub options: Option<ClientOptions>,
}

fn serve(root: &Path, inbox: &Receiver<LoadRequest>, outbox: &SyncSender<LoadResult>) {
    let mut client = None;
    let mut shared = Shared::default();
    let mut next = inbox.recv();
    while let Ok(request) = next {
        let result = match &mut client {
            Some(client) => handle(client, &mut shared, request),
            None => match Client::open(root) {
                Ok(opened) => handle(client.insert(opened), &mut shared, request),
                Err(e) => match request {
                    LoadRequest::Pick { ticket, .. } => LoadResult::Pick { ticket,selection:Err(format!("client: {e}")) },
                    LoadRequest::Hover { ticket, .. } => LoadResult::Hover { ticket,selection:Err(format!("client: {e}")) },
                    LoadRequest::Item { item_id, .. } => LoadResult::Item { item_id, asset:Err(format!("client: {e}")) },
                    LoadRequest::PlaceItem { ticket, .. } => LoadResult::PlaceItem { ticket, pieces:Err(format!("client: {e}")) },
                    LoadRequest::Fence { request } => LoadResult::Fence { batch: crate::server_objects::Batch {
                        pieces: request.pieces.iter().map(|piece| (piece.key, Err(format!("client: {e}")))).collect(), bank: TextureBank::new() } },
                    LoadRequest::Vehicle { request } => LoadResult::Vehicle { built: request.failed() },
                    LoadRequest::Character { key, .. } => LoadResult::Failed { key, reason: format!("client: {e}") },
                },
            },
        };
        if outbox.send(result).is_err() {
            return;
        }
        next = match inbox.try_recv() {
            Ok(request) => Ok(request),
            Err(TryRecvError::Empty) => {
                if let Some(client) = &mut client {
                    client.catalog().release_files();
                    client.release_scripts();
                }
                inbox.recv()
            }
            Err(TryRecvError::Disconnected) => return,
        };
    }
}

pub(crate) fn handle(client: &mut Client, shared: &mut Shared, request: LoadRequest) -> LoadResult {
    match request {
        LoadRequest::Pick { ticket,request } => LoadResult::Pick { ticket,selection:killer_assets::collision::world::trace_targets(client,&mut shared.collision,&request.views,request.query,&request.targets,&request.spawned) },
        LoadRequest::Hover { ticket,request } => LoadResult::Hover { ticket,selection:killer_assets::collision::world::trace_targets(client,&mut shared.collision,&request.views,request.query,&request.targets,&request.spawned) },
        LoadRequest::Item { item_id,data,sound } => {
            let effects = shared.pickup_effects.get_or_insert_with(|| Arc::new(killer_assets::pickup::assets::load_effects(client))).clone();
            let mut asset = killer_assets::pickup::assets::load(client,&data);
            shared.sounds.retain(|_,sound| sound.strong_count() > 0);
            asset.sounds = [sound.as_str(),killer_assets::pickup::drop::THROW_SOUND].map(|name| {
                if name.is_empty() || name.eq_ignore_ascii_case("None") { return None; }
                if let Some(sound) = shared.sounds.get(name).and_then(Weak::upgrade) { return Some(sound); }
                let (_,encoded) = client.sound(name)?;
                let sound = Arc::new(killer_assets::pickup::assets::Sound { name:name.into(),encoded:encoded.into() });
                shared.sounds.insert(name.into(),Arc::downgrade(&sound));
                Some(sound)
            });
            LoadResult::Item { item_id,asset:Ok(Box::new(killer_assets::pickup::assets::with_effects(asset,client,effects))) }
        },
        LoadRequest::Fence { request } => LoadResult::Fence { batch: crate::server_objects::build(client,&mut shared.collision,&request) },
        LoadRequest::Vehicle { request } => LoadResult::Vehicle { built: crate::vehicles::build(client,request) },
        LoadRequest::PlaceItem { ticket,request } => LoadResult::PlaceItem { ticket,pieces:killer_assets::pickup::placement::place(client,&mut shared.collision,&request) },
        LoadRequest::Character { key, appearance, draw_scale } => {
            load_character(client, shared, key, &appearance, draw_scale)
        }
    }
}

fn animation(client: &mut Client, animations: &mut Animations, path: &str) -> Option<Arc<AnimationSet>> {
    let name = path.to_lowercase();
    if let Some(shared) = animations.get(&name).and_then(Weak::upgrade) {
        return Some(shared);
    }
    let loaded = Arc::new(AnimationSet::new(client.catalog().mesh_animation(path)?));
    if !killer_assets::animation::keys_in_order(&loaded) {
        log::warn!("animation {path}: the times of its keys are not in order, its poses can be wrong");
    }
    animations.retain(|_, animation| animation.strong_count() > 0);
    animations.insert(name, Arc::downgrade(&loaded));
    Some(loaded)
}

#[cfg(target_arch = "wasm32")]
pub fn try_load_character(client: &mut Client, shared: &mut Shared, key: AppearanceKey, appearance: &Appearance, draw_scale: f32) -> Result<LoadResult, killer_platform::deferred_io::Ticket> {
    let animations: HashSet<String> = shared.animations.keys().cloned().collect();
    let missing = shared.missing.clone();
    let had_options = shared.options.is_some();
    client.begin_attempt();
    let result = killer_platform::deferred_io::attempt(|| load_character(client, shared, key, appearance, draw_scale));
    client.finish_attempt(result.is_ok());
    if result.is_err() {
        shared.animations.retain(|name, _| animations.contains(name));
        shared.missing = missing;
        if !had_options {
            shared.options = None;
        }
    }
    result
}

#[cfg(target_arch = "wasm32")]
pub fn try_load_item(client: &mut Client, shared: &mut Shared, request: LoadRequest) -> Result<LoadResult, killer_platform::deferred_io::Ticket> {
    let had_effects = shared.pickup_effects.is_some();
    client.begin_attempt();
    let result = killer_platform::deferred_io::attempt(|| handle(client, shared, request));
    client.finish_attempt(result.is_ok());
    if result.is_err() && !had_effects {
        shared.pickup_effects = None;
    }
    result
}

pub fn load_character(
    client: &mut Client,
    shared: &mut Shared,
    key: AppearanceKey,
    appearance: &Appearance,
    draw_scale: f32,
) -> LoadResult {
    let render_defaults = appearance.class_name.as_deref().and_then(|name| {
        match client.class_render_defaults(name) {
            Ok(defaults) => Some(defaults),
            Err(error) => {
                log::warn!("render defaults {name}: {error}; automatic LOD unavailable for this class");
                None
            }
        }
    });
    let draw_scale = draw_scale * render_defaults.and_then(|defaults| defaults.draw_scale).unwrap_or(1.0);
    let options = shared.options.get_or_insert_with(|| {
        ClientOptions::parse("", "", &client.read_system_text("env.int").unwrap_or_default())
    });
    let mut appearance = appearance.clone();
    appearance.parts.retain(|part| match part.placement {
        killer_assets::pawn::Placement::Enchanted { hero, .. } => enchant_enabled(options.enchant_mesh_show, appearance.enchant_effect, hero),
        _ => true,
    });
    for part in &mut appearance.parts {
        if let killer_assets::pawn::Placement::Enchanted { hero, .. } = part.placement {
            let texture = if hero { &options.hero_weapon_texture } else { &options.enchant_mesh_texture };
            part.textures = killer_assets::pawn::Part::new(part.mesh.clone(), vec![texture.clone()]).textures;
        }
    }
    let mut effects: Vec<(PawnEffect, EmitterAsset)> = Vec::new();
    if appearance.hero_aura && let Some(emitter) = client.emitter_class(HERO_AURA_CLASS) {
        effects.push((PawnEffect::HeroAura, effect_asset(client, &emitter, options)));
    }
    effects.extend(
        appearance
            .weapon_effects
            .iter()
            .filter(|effect| {
                effect.variation
                    || killer_assets::weapon_effects::enabled(
                        options.enchant_effect_show,
                        appearance.enchant_effect,
                        effect.hero,
                    )
            })
            .filter_map(|effect| {
                let mut emitter = client.emitter_class(&effect.class)?;
                let particles = if effect.variation {
                    &options.variation_effect_particles
                } else {
                    &options.enchant_effect_particles
                };
                let particles = particles.get(&appearance.enchant_effect).copied()?;
                killer_assets::weapon_effects::apply_enchant(&mut emitter, effect, particles);
                Some((PawnEffect::Weapon(effect.clone()), effect_asset(client, &emitter, options)))
            }),
    );
    let augmented = appearance.weapon_effects.iter().any(|effect| effect.variation);
    let colors = if augmented { &options.variation_mesh_colors } else { &options.enchant_mesh_colors };
    let colors = colors.get(&appearance.enchant_effect).copied();
    let mut enchant_materials = HashMap::new();
    for part in &appearance.parts {
        if let killer_assets::pawn::Placement::Enchanted { hero, .. } = part.placement {
            enchant_materials.entry(hero).or_insert_with(|| {
                let path = if hero { &options.hero_weapon_texture } else { &options.enchant_mesh_texture };
                client.catalog().enchanted_material(path, if hero { None } else { colors }).map(|mut material| {
                    for pass in &mut material.passes {
                        pass.lit = false;
                    }
                    material
                })
            });
        }
    }
    let (mut parts, bodyless) = match loaded_parts(&appearance, &mut shared.missing, |part| {
        if let killer_assets::pawn::Placement::Enchanted { hero, .. } = part.placement {
            let material = enchant_materials.get(&hero)?.as_ref()?;
            let mut mesh = load_part(client, part)?;
            for section in &mut mesh.sections {
                section.material = material.clone();
                section.pass = draw_pass(material);
            }
            Some(mesh)
        } else {
            load_part(client, part)
        }
    }) {
        Ok(parts) => (parts, None),
        // whether it has an effect to stand for a body is known below
        Err(reason) if appearance.parts.is_empty() => (Vec::new(), Some(reason)),
        Err(reason) => return LoadResult::Failed { key, reason },
    };
    if let Some(name) = appearance.class_name.as_deref()
        && let Some(master) = parts.iter_mut().find(|part| part.is_master())
    {
        match client.held_bones(name) {
            Ok(bones) => master.held_bones = bones,
            Err(error) => log::warn!("bones of {name}: {error}"),
        }
    }
    let path = animation_path(&parts);
    let animation = path.as_ref().and_then(|path| animation(client, &mut shared.animations, path));
    let class = appearance.class_name.as_deref();
    let script = class.map(|class| script_of(client, &mut shared.scripts, class, path, animation.as_deref()));
    let pawn = Box::new(pawn_load(client, &appearance, script.unwrap_or_default()));
    for effect in &pawn.script_effects.standing {
        let Some(mut emitter) = client.emitter_class(&effect.class) else { continue };
        if let Some(scale) = effect.size_scale {
            killer_assets::weapon_effects::set_size_scale(&mut emitter, scale);
        }
        if let Some(during) = &effect.during {
            killer_assets::weapon_effects::set_delayed(&mut emitter, during.delay, true, 0);
        }
        effects.push((PawnEffect::Script(effect.clone()), effect_asset(client, &emitter, options)));
    }
    if let Some(reason) = bodyless.filter(|_| !bodyless_ok(&appearance, &effects)) {
        return LoadResult::Failed { key, reason };
    }
    let mut bank = TextureBank::new();
    for path in parts.iter().flat_map(|p| &p.sections).flat_map(|section| section.material.texture_paths()) {
        bank.texture(client.catalog(), path);
    }
    let mut effect_bank = TextureBank::new();
    for path in effects.iter().flat_map(|(_, asset)| &asset.parts).flat_map(|part| &part.draws).flat_map(|draw| draw.material.texture_paths()) {
        effect_bank.texture(client.catalog(), path);
    }
    let weapon_type = appearance.weapon_type as usize;
    LoadResult::Character { key, render_defaults, pawn, parts, animation, draw_scale, weapon_type, bank: Box::new(bank), effects: Box::new(EffectLoad { effects, bank: effect_bank }) }
}

/// The set of the body that the others follow. A worn mesh can name another one (`elf.melf_m003_l` names
/// `Dwarf.MDwarf_anim`), so the master comes first.
fn animation_path(parts: &[CharacterMesh]) -> Option<String> {
    let master = parts.iter().filter(|part| part.is_master());
    master.chain(parts).find_map(|part| part.animation.clone())
}

fn enchant_enabled(threshold: Option<i32>, level: u8, hero_weapon: bool) -> bool {
    threshold.is_some_and(|threshold| threshold >= 0 && (hero_weapon || i32::from(level) >= threshold))
}

fn class_emitter(client: &mut Client, class: &str) -> Option<String> {
    let name = client.class_reference_defaults(class, &["EmitterClass"]).ok()?.remove("EmitterClass")?;
    (!name.is_empty() && !name.eq_ignore_ascii_case("None")).then_some(name)
}

fn bodyless_ok(appearance: &Appearance, effects: &[(PawnEffect, EmitterAsset)]) -> bool {
    appearance.parts.is_empty() && !effects.is_empty()
}

fn loaded_parts(
    appearance: &Appearance,
    missing: &mut HashSet<String>,
    mut load: impl FnMut(&Part) -> Option<CharacterMesh>,
) -> Result<Vec<CharacterMesh>, String> {
    let mut parts = Vec::with_capacity(appearance.parts.len());
    let mut skipped = Vec::new();
    for part in &appearance.parts {
        match load(part) {
            Some(mesh) => parts.push(mesh),
            None => {
                if !killer_platform::deferred_io::blocked() && missing.insert(part.mesh.to_lowercase()) {
                    log::warn!("mesh {} not found; skipping part", part.mesh);
                }
                skipped.push(part.mesh.as_str());
            }
        }
    }
    if !parts.iter().any(|p| p.is_master()) {
        return Err(format!("master mesh (slot 7) did not load: {}", skipped.join(", ")));
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLASSIC_ROW_IDENTITY: [(i32, i32, i32); 14] = [
        (0, 0, 0),
        (0, 0, 1),
        (2, 31, 0),
        (2, 31, 1),
        (4, 53, 0),
        (4, 53, 1),
        (1, 18, 0),
        (1, 18, 1),
        (0, 10, 0),
        (0, 10, 1),
        (3, 44, 0),
        (3, 44, 1),
        (3, 49, 0),
        (3, 49, 1),
    ];

    #[test]
    fn the_animation_set_is_the_one_of_the_master_mesh() {
        let part = |placement, animation: Option<&str>| CharacterMesh {
            placement,
            animation: animation.map(str::to_owned),
            ..CharacterMesh::empty()
        };
        let worn = part(killer_assets::pawn::Placement::Skinned, Some("Dwarf.MDwarf_anim"));
        let face = part(killer_assets::pawn::Placement::Master, Some("elf.MElf_anim"));
        assert_eq!(animation_path(&[worn.clone(), face]).as_deref(), Some("elf.MElf_anim"));
        let bare = part(killer_assets::pawn::Placement::Master, None);
        assert_eq!(animation_path(&[worn, bare]).as_deref(), Some("Dwarf.MDwarf_anim"));
    }

    #[test]
    #[ignore]
    fn distinct_real_characters_share_live_animations_and_release_them_after_removal() {
        let root = PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").unwrap());
        let mut client = Client::open(&root).unwrap();
        let tables = client.tables().unwrap();
        let mut weapons: Vec<_> = tables.weapongrp.iter().filter(|(_, weapon)| !weapon.meshes.is_empty()).map(|(&id, _)| id).collect();
        weapons.sort_unstable();
        assert!(weapons.len() >= tables.chargrp.len());
        let mut shared = Shared::default();
        let mut live = Vec::new();
        let mut meshes = HashSet::new();
        for (row, &weapon) in weapons.iter().enumerate().take(tables.chargrp.len()) {
            let (race, class_id, sex) = CLASSIC_ROW_IDENTITY[row];
            let key = AppearanceKey::Player { race, class_id, sex, face: 0, hair_style: 0, hair_color: 0, equipped: Equipped { rhand: weapon as i32, ..Equipped::default() }, enchant_effect: 0, augmentation: 0, hero: false, mounted: 0 };
            let look = crate::characters::look(key, &tables).unwrap();
            meshes.extend(look.appearance.parts.iter().map(|part| part.mesh.clone()));
            let result = load_character(&mut client, &mut shared, key, &look.appearance, look.draw_scale);
            client.catalog().release_files();
            if !look.appearance.parts.iter().any(|part| part.placement == killer_assets::pawn::Placement::Master) {
                assert!(matches!(result, LoadResult::Failed { .. }));
                continue;
            }
            match &result {
                LoadResult::Character { parts, animation, .. } => {
                    assert!(!parts.is_empty());
                    let current = animation.as_ref().unwrap();
                    assert!(shared.animations.values().filter_map(Weak::upgrade).any(|cached| Arc::ptr_eq(&cached, current)));
                }
                LoadResult::Failed { reason, .. } => panic!("row {row}: {reason}"),
                _ => panic!("the result is not of a character"),
            }
            live.push(result);
        }
        eprintln!(
            "{} characters, {} distinct meshes, {} shared animations",
            live.len(),
            meshes.len(),
            shared.animations.len()
        );
        assert!(meshes.len() > tables.chargrp.len());
        drop(live);
        assert!(shared.animations.values().all(|animation| animation.upgrade().is_none()));
        assert_eq!(client.catalog().cached_bytes(), 0);
    }

    #[test]
    fn get_enchanted_weapon_mesh_105f30d0_requires_enabled_config() {
        for hero in [false, true] {
            assert!(!enchant_enabled(None, 255, hero));
            assert!(!enchant_enabled(Some(-1), 255, hero));
        }
        assert!(!enchant_enabled(Some(4), 3, false));
        assert!(enchant_enabled(Some(4), 4, false));
        assert!(enchant_enabled(Some(4), 0, true));
        assert!(enchant_enabled(Some(0), 0, false));
    }

    #[test]
    fn a_meshless_class_stands_only_when_its_class_emitter_loaded() {
        let appearance = Appearance { class_name: Some("LineageNPC.teleport_npc_sm".into()), ..Default::default() };
        let emitter = || (PawnEffect::Script(Default::default()), EmitterAsset::default());
        assert!(bodyless_ok(&appearance, &[emitter()]));
        assert!(!bodyless_ok(&appearance, &[]), "without an emitter there is no body");
        let mut broken = appearance.clone();
        broken.parts.push(Part::new("Fighter.MFighter_m001", Vec::new()));
        assert!(!bodyless_ok(&broken, &[emitter()]), "lost parts still fail");
    }

    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn the_script_of_a_class_runs_once_for_the_same_animations() {
        let root = PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let (mut client, mut scripts) = (Client::open(&root).unwrap(), HashMap::new());
        let mut run = |class, path: &str| {
            let effects = script_of(&mut client, &mut scripts, class, Some(path.to_owned()), None);
            (effects, scripts.len())
        };
        let (first, one) = run("LineageMonster3.golem_guardian", "one");
        assert_eq!(run("lineagemonster3.Golem_Guardian", "one"), (first, one));
        let other_mesh = run("LineageMonster3.golem_guardian", "two").1;
        let other_class = run("LineageMonster3.chaos_golem", "two").1;
        assert_eq!([one, other_mesh, other_class], [1, 2, 3]);
    }

    #[test]
    #[ignore = "needs KILLER_CLIENT_DIR"]
    fn a_gate_without_a_body_loads_with_the_effect_of_its_class() {
        let root = std::path::PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        let mut load = |class: &str| {
            let appearance = Appearance { class_name: Some(class.into()), ..Default::default() };
            let key = AppearanceKey::Npc { npc_id: 1, equipped: Default::default() };
            match load_character(&mut client, &mut Shared::default(), key, &appearance, 1.0) {
                LoadResult::Character { parts, effects, .. } => Some((parts.len(), effects.effects.len())),
                _ => None,
            }
        };
        assert_eq!(load("LineageNPC.teleport_npc_sm"), Some((0, 1)));
        assert_eq!(load("LineageMonster.gremlin"), None, "no body and no effect");
    }
    use killer_assets::characters::Placement;
    use l2_dat::Equipped;
    use killer_platform::time::Duration;

    fn mesh(part: &Part) -> CharacterMesh {
        let mut mesh = CharacterMesh::empty();
        mesh.slot = part.slot;
        mesh.placement = part.placement;
        mesh
    }

    #[test]
    fn a_missing_part_is_skipped_and_warned_once() {
        let parts = vec![Part::new("Fighter.Face", Vec::new()), Part::new("Nope.Hat", Vec::new())];
        let appearance = Appearance { parts, ..Appearance::default() };
        let mut missing = HashSet::new();
        let load = |part: &Part| (part.mesh == "Fighter.Face").then(|| mesh(part));
        assert_eq!(loaded_parts(&appearance, &mut missing, load).unwrap().len(), 1);
        assert_eq!(loaded_parts(&appearance, &mut missing, load).unwrap().len(), 1);
        assert_eq!(missing.into_iter().collect::<Vec<_>>(), ["nope.hat"]);

        let none = Appearance { parts: vec![Part::new("Nope.Hat", Vec::new())], ..Appearance::default() };
        let reason = loaded_parts(&none, &mut HashSet::new(), |_| None).unwrap_err();
        assert!(reason.contains("Nope.Hat"), "{reason}");
        let mut hat = Part::new("Nope.Hat", Vec::new());
        hat.slot = 6;
        hat.placement = Placement::Skinned;
        let no_master = Appearance { parts: vec![hat], ..Appearance::default() };
        let load = |part: &Part| (part.mesh == "Nope.Hat").then(|| mesh(part));
        let reason = loaded_parts(&no_master, &mut HashSet::new(), load).unwrap_err();
        assert!(reason.contains("slot 7"), "{reason}");
    }

    #[test]
    #[ignore]
    fn a_character_is_loaded_at_the_size_of_its_class() {
        let Some(root) = client_dir() else { return };
        let mut client = Client::open(&root).unwrap();
        let tables = client.tables().unwrap();
        let mut shared = Shared::default();
        // The scale, and the collision height that the server gives: the feet of the mesh are about that far below its
        // origin.
        for (npc_id, scale, height) in [(20786, 2.0, 50.0), (20001, 1.0, 15.0)] {
            let key = AppearanceKey::Npc { npc_id, equipped: Equipped::default() };
            let look = crate::characters::look(key, &tables).unwrap();
            let LoadResult::Character { parts, draw_scale, .. } =
                load_character(&mut client, &mut shared, key, &look.appearance, look.draw_scale)
            else {
                panic!("{npc_id} did not load")
            };
            let master = parts.iter().find(|part| part.is_master()).unwrap();
            assert_eq!(draw_scale, scale, "{npc_id}");
            let feet = master.origin.z * draw_scale;
            assert!((feet / height - 1.0).abs() < 0.25, "{npc_id}: {feet}");
        }
    }

    fn request(id: i32) -> LoadRequest {
        let part = Part::new(format!("Nope.Mesh{id}"), Vec::new());
        let key = AppearanceKey::Npc { npc_id: id, equipped: Equipped::default() };
        let appearance = Appearance { parts: vec![part], ..Appearance::default() };
        LoadRequest::Character { key, appearance, draw_scale: 1.0 }
    }

    fn client_dir() -> Option<PathBuf> {
        let root = std::env::var_os("KILLER_CLIENT_DIR").map(PathBuf::from);
        if root.is_none() {
            eprintln!("KILLER_CLIENT_DIR not set; skipping");
        }
        root
    }

    #[test]
    #[ignore]
    fn a_monster_is_loaded_with_the_hands_of_its_class() {
        let Some(root) = client_dir() else { return };
        let mut client = Client::open(&root).unwrap();
        let tables = client.tables().unwrap();
        // A minotaur with the weapon that the server gives it.
        let key = AppearanceKey::Npc { npc_id: 20159, equipped: Equipped { rhand: 300, ..Equipped::default() } };
        let look = crate::characters::look(key, &tables).unwrap();
        let LoadResult::Character { parts, .. } =
            load_character(&mut client, &mut Shared::default(), key, &look.appearance, look.draw_scale)
        else {
            panic!("the monster did not load")
        };
        let master = parts.iter().find(|part| part.is_master()).unwrap();
        let weapon = parts.iter().find(|part| part.slot == killer_assets::pawn::SLOT_RIGHT_HAND).unwrap();
        let Placement::Attached { bone } = weapon.placement else { panic!("{:?}", weapon.placement) };
        let bone = master.match_held_bone(bone).unwrap();
        assert!(master.bones[bone].name.eq_ignore_ascii_case("Sword Bone"), "{}", master.bones[bone].name);
    }

    #[test]
    #[ignore]
    fn a_missing_part_is_skipped_and_the_rest_of_the_character_loads() {
        let Some(root) = client_dir() else { return };
        let mut client = Client::open(&root).unwrap();
        let mut shared = Shared::default();
        let key = AppearanceKey::Npc { npc_id: 0, equipped: Equipped::default() };
        let parts = vec![
            Part::new("Fighter.MFighter_m000_f", vec!["MFighter.MFighter_m000_t00_f".to_string()]),
            Part::new("Nope.Mesh", Vec::new()),
            Part::new("Magic.MMagic_m005_m00_bh", Vec::new()),
        ];
        let appearance = Appearance { class_name: Some("LineageMonster.gremlin".into()), parts, ..Appearance::default() };
        match load_character(&mut client, &mut shared, key, &appearance, 1.0) {
            LoadResult::Character { parts, render_defaults, .. } => {
                assert_eq!(parts.len(), 1);
                assert_eq!(render_defaults, Some(client.class_render_defaults("LineageMonster.gremlin").unwrap()));
            }
            LoadResult::Failed { reason, .. } => panic!("{reason}"),
            _ => panic!("the result is not of a character"),
        }
        assert_eq!(shared.missing.len(), 2);
        let none = Appearance { parts: vec![Part::new("Nope.Mesh", Vec::new())], ..Appearance::default() };
        match load_character(&mut client, &mut shared, key, &none, 1.0) {
            LoadResult::Failed { reason, .. } => assert!(reason.contains("Nope.Mesh"), "{reason}"),
            _ => panic!("a character without a mesh loaded"),
        }
        assert_eq!(shared.missing.len(), 2);
    }

    #[test]
    fn loader_keeps_serving_after_going_idle() {
        let root = std::env::temp_dir().join(format!("killer-loader-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let loader = Loader::spawn(root);
        for id in [1, 2] {
            loader.requests.send(request(id)).unwrap();
            match loader.results.recv_timeout(Duration::from_secs(10)).unwrap() {
                LoadResult::Failed { key, reason } => {
                    assert_eq!(key, AppearanceKey::Npc { npc_id: id, equipped: Equipped::default() });
                    assert!(reason.contains("Mesh"), "{reason}");
                }
                _ => panic!("a mesh that does not exist loaded"),
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}
