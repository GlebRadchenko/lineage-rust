use glam::Vec3;
use killer_assets::client::Client;
use killer_assets::collision::model::Model;
use killer_assets::collision::world::{
    DEFAULT_VOLUME_PRIORITY, View, default_physics_props, music_volume_at, physics_volume_at, water_surface,
};
use killer_assets::collision::{resources::Resources, transform};
use std::{path::PathBuf, sync::Arc};

#[test]
#[ignore]
fn physics_volumes_of_the_143_tiles_encompass_their_own_centers() {
    let root = PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
    let mut client = Client::open(&root).unwrap();
    let mut resources = Resources::default();
    let mut by_class: std::collections::BTreeMap<String, [usize; 4]> = Default::default();
    let (mut tiles, mut volumes, mut inside, mut water, mut wrong_priority, mut defaults) = (0, 0, 0, 0, 0, 0);
    for x in 15..=26 {
        for y in 10..=26 {
            let name = format!("{x}_{y}");
            let Ok(loaded) = client.load_level(&name) else { continue };
            tiles += 1;
            let level = Arc::new(loaded.level);
            let views = vec![View { name: name.clone(), level: level.clone(), poses: Default::default() }];
            let tile = resources.tile(&mut client, &name, &level).unwrap();
            defaults += usize::from(tile.default_volume.is_some());
            let in_actors = tile.actors.iter().filter(|shape| level.actors[shape.index].class.ends_with("WaterVolume")).count();
            if in_actors > 0 { eprintln!("WV {name}: {in_actors} WaterVolume among the collision actors"); }
            for volume in &tile.volumes {
                volumes += 1;
                let entry = by_class.entry(level.actors[volume.index].class.clone()).or_default();
                entry[0] += 1; entry[1] += usize::from(volume.props.water); entry[2] += usize::from(volume.props.l2_water); entry[3] += usize::from(volume.props.l2_step);
                let actor = &level.actors[volume.index];
                let data = resources.model(&mut client, &volume.brush).unwrap();
                let [lo, hi] = data.bounding_box;
                let transform = transform::actor(actor.placement, actor.scale, volume.pre_pivot);
                let center = transform.transform_point3(Vec3::from(lo).midpoint(Vec3::from(hi)));
                let found = physics_volume_at(&mut client, &mut resources, &views, center).unwrap();
                if found.priority >= volume.props.priority { inside += 1; } else { wrong_priority += 1; }
                if volume.props.water && found.water { water += 1; }
            }
        }
    }
    eprintln!("CLASSES {by_class:?}");
    eprintln!("VOLUMES {tiles} tiles, {volumes} volumes, {inside} contain their own center (priority >=), {wrong_priority} do not, {water} water volumes found, {defaults} tiles with a DefaultPhysicsVolume");
    assert_eq!(tiles, 143);
}

#[test]
#[ignore]
fn immediately_stop_and_pushable_decorations_over_the_143_tiles() {
    let root = PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
    let mut client = Client::open(&root).unwrap();
    let mut resources = Resources::default();
    let mut by_class: std::collections::BTreeMap<String, [usize; 2]> = Default::default();
    let (mut tiles, mut shapes) = (0, 0);
    for x in 15..=26 {
        for y in 10..=26 {
            let name = format!("{x}_{y}");
            let Ok(loaded) = client.load_level(&name) else { continue };
            tiles += 1;
            let level = Arc::new(loaded.level);
            let tile = resources.tile(&mut client, &name, &level).unwrap();
            shapes += tile.actors.len();
            for shape in tile.actors.iter().filter(|shape| shape.immediately_stop || shape.pushable_mass.is_some()) {
                let entry = by_class.entry(level.actors[shape.index].class.clone()).or_default();
                entry[0] += usize::from(shape.immediately_stop);
                entry[1] += usize::from(shape.pushable_mass.is_some());
            }
        }
    }
    eprintln!("STOP {tiles} tiles, {shapes} collision actors; by class [bImmediatelyStop, Decoration bPushable]: {by_class:?}");
    assert_eq!(tiles, 143);
}

#[test]
#[ignore]
fn deco_layer_instances_feed_the_grass_field() {
    let root = PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
    let mut client = Client::open(&root).unwrap();
    let (mut tiles, mut with_grass) = (0, 0);
    for x in 15..=26 {
        for y in 10..=26 {
            let Ok(loaded) = client.load_level(&format!("{x}_{y}")) else { continue };
            tiles += 1;
            let layers: usize = loaded.level.terrains.iter().map(|terrain| terrain.deco_layers.len()).sum();
            if layers == 0 { continue; }
            let mut field = killer_assets::scene::deco::GrassField::new(&mut client, &loaded.level, true);
            let center = killer_assets::tiles::TileId::parse(&format!("{x}_{y}")).unwrap().center();
            let around = (-8..8).flat_map(|i| (-8..8).map(move |j| [i, j].map(|step| step as f32 * 2048.0)));
            let mut near = |[x, y]: [f32; 2]| field.count_within(&loaded.level, center[0] + x, center[1] + y, 64.0);
            let near: usize = around.map(&mut near).sum();
            if near > 0 { with_grass += 1; }
        }
    }
    eprintln!("GRASS {tiles} tiles, {with_grass} with deco instances");
    assert!(with_grass > 0);
}

#[test]
#[ignore]
fn music_volumes_of_the_143_tiles_resolve_to_their_own_music_at_the_center() {
    let root = PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
    let mut client = Client::open(&root).unwrap();
    let mut resources = Resources::default();
    let (mut tiles, mut volumes, mut found_own, mut forced, mut looped) = (0, 0, 0, 0, 0);
    let mut ids = std::collections::BTreeSet::new();
    for x in 15..=26 {
        for y in 10..=26 {
            let name = format!("{x}_{y}");
            let Ok(loaded) = client.load_level(&name) else { continue };
            tiles += 1;
            let level = Arc::new(loaded.level);
            let views = vec![View { name: name.clone(), level: level.clone(), poses: Default::default() }];
            let tile = resources.tile(&mut client, &name, &level).unwrap();
            for volume in &tile.music_volumes {
                volumes += 1;
                ids.insert(volume.props.music_id);
                forced += usize::from(volume.props.force_play);
                looped += usize::from(volume.props.looped);
                let actor = &level.actors[volume.index];
                let data = resources.model(&mut client, &volume.brush).unwrap();
                let [lo, hi] = data.bounding_box;
                let transform = transform::actor(actor.placement, actor.scale, volume.pre_pivot);
                let center = transform.transform_point3(Vec3::from(lo).midpoint(Vec3::from(hi)));
                let zone = music_volume_at(&mut client, &mut resources, &views, center).unwrap();
                if zone.is_some_and(|zone| zone.tile == name) { found_own += 1; }
            }
        }
    }
    eprintln!("MUSIC {tiles} tiles, {volumes} MusicVolume, {found_own} found at their own center, {forced} with bForcePlayMusic, {looped} with bLoopMusic, ids {ids:?}");
    assert_eq!(tiles, 143);
    assert!(volumes > 0);
    assert!(found_own > 0);
}

#[test]
#[ignore]
fn the_red_pool_carries_a_veil_over_the_camera_in_it_and_other_water_does_not() {
    let root = PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
    let mut client = Client::open(&root).unwrap();
    if client.chronicle() != l2_dat::Chronicle::Interlude {
        eprintln!("not an Interlude client; skipping");
        return;
    }
    let mut resources = Resources::default();
    let veil_at = |client: &mut Client, resources: &mut Resources, tile: &str, point: [f32; 3]| {
        let loaded = client.load_level(tile).unwrap();
        let views = vec![View { name: tile.to_owned(), level: Arc::new(loaded.level), poses: Default::default() }];
        physics_volume_at(client, resources, &views, Vec3::from(point)).unwrap().veil
    };
    let veil = veil_at(&mut client, &mut resources, "24_20", [136900.0, 79450.0, -3990.0]);
    assert_eq!(veil, Some([184, 12, 37, 64]), "{veil:?}");
    let above = veil_at(&mut client, &mut resources, "24_20", [136900.0, 79450.0, -3500.0]);
    assert_eq!(above, None, "above the water there is no veil: {above:?}");
    let plain = veil_at(&mut client, &mut resources, "18_24", [-41534.0, 207334.0, -5400.0]);
    assert_eq!(plain, None, "the water of 18_24 carries no veil: {plain:?}");
}

/// `18_21.WaterVolume6` has `PrePivot` (-16384, 16384, 500); placed without it, it lands a tile away over dry land.
#[test]
#[ignore]
fn interlude_water_volumes_are_placed_around_their_pre_pivot() {
    let root = PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
    let mut client = Client::open(&root).unwrap();
    if client.chronicle() != l2_dat::Chronicle::Interlude {
        eprintln!("not an Interlude client; skipping");
        return;
    }
    let mut resources = Resources::default();
    let loaded = client.load_level("18_21").unwrap();
    let level = Arc::new(loaded.level);
    let tile = resources.tile(&mut client, "18_21", &level).unwrap();
    let volume = tile.volumes.iter().find(|volume| level.actors[volume.index].name == "WaterVolume6").unwrap();
    assert_eq!(volume.pre_pivot, [-16384.0, 16384.0, 500.0]);
    let views = vec![View { name: "18_21".into(), level: level.clone(), poses: Default::default() }];
    let water = |client: &mut Client, resources: &mut Resources, point: Vec3| {
        physics_volume_at(client, resources, &views, point).unwrap().l2_water
    };
    assert!(water(&mut client, &mut resources, Vec3::new(-59000.0, 126700.0, -3679.0)));
    assert!(!water(&mut client, &mut resources, Vec3::new(-75392.0, 143104.0, -2900.0)));
    let (over, under) = (Vec3::new(-59000.0, 126700.0, 2000.0), Vec3::new(-59000.0, 126700.0, -3679.0));
    let surface = water_surface(&mut client, &mut resources, &views, over, under).unwrap().expect("the surface");
    assert_eq!(surface.truncate(), over.truncate());
    assert!(water(&mut client, &mut resources, surface - Vec3::Z));
    assert!(!water(&mut client, &mut resources, surface + Vec3::Z));
    assert_eq!(water_surface(&mut client, &mut resources, &views, surface - Vec3::Z, under), Ok(None));
}

/// Points in and around every volume of three tiles, against the brush of every volume without its bounds.
#[test]
#[ignore]
fn volume_lookups_match_a_scan_of_every_brush() {
    let root = PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
    let mut client = Client::open(&root).unwrap();
    let mut resources = Resources::default();
    let (mut in_physics, mut in_music) = (0, 0);
    for name in ["18_21", "22_22", "24_20"] {
        let level = Arc::new(client.load_level(name).unwrap().level);
        let views = [View { name: name.into(), level: level.clone(), poses: Default::default() }];
        let tile = resources.tile(&mut client, name, &level).unwrap();
        let physics = tile.volumes.iter().map(|volume| (volume.index, &volume.brush, volume.pre_pivot));
        let music = tile.music_volumes.iter().map(|volume| (volume.index, &volume.brush, volume.pre_pivot));
        let brushes: Vec<_> = physics
            .chain(music)
            .map(|(index, brush, pre_pivot)| {
                let actor = &level.actors[index];
                let unscaled = actor.draw_scale == 1.0 && actor.draw_scale_3d == [1.0; 3];
                let model = resources.model(&mut client, brush).unwrap();
                (model, transform::actor(actor.placement, actor.scale, pre_pivot), unscaled)
            })
            .collect();
        let contains = |at: usize, point: Vec3| {
            let (data, transform, unscaled) = &brushes[at];
            Model { tree: &data.tree, data: &data.render, transform: Some(*transform), unscaled: *unscaled }
                .trace_line(point.to_array(), (point + Vec3::Z * 0.01).to_array(), 0)
                .is_some()
        };
        let points: Vec<_> = brushes
            .iter()
            .flat_map(|(data, transform, _)| {
                let [lo, hi] = data.bounding_box.map(Vec3::from);
                (0..343).map(move |i| {
                    let step = Vec3::new((i % 7) as f32, (i / 7 % 7) as f32, (i / 49) as f32);
                    transform.transform_point3(lo + (hi - lo) * (step * 0.2 - 0.1))
                })
            })
            .collect();
        for point in points {
            let mut expected = tile.default_volume.unwrap_or_else(default_physics_props);
            expected.priority = DEFAULT_VOLUME_PRIORITY;
            for (at, volume) in tile.volumes.iter().enumerate() {
                if volume.props.priority > expected.priority && contains(at, point) {
                    expected = volume.props;
                }
            }
            let last = (0..tile.music_volumes.len()).rfind(|at| contains(tile.volumes.len() + at, point));
            let found = physics_volume_at(&mut client, &mut resources, &views, point).unwrap();
            let zone = music_volume_at(&mut client, &mut resources, &views, point).unwrap();
            assert_eq!(found, expected, "{name} {point}");
            assert_eq!(zone.as_ref().map(|zone| zone.index), last.map(|at| tile.music_volumes[at].index), "{name} {point}");
            in_physics += usize::from(expected.priority != DEFAULT_VOLUME_PRIORITY);
            in_music += usize::from(zone.is_some());
        }
    }
    assert!(in_physics > 0 && in_music > 0, "{in_physics} {in_music}");
}
