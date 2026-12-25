use glam::Vec3;
use killer_assets::{
    client::Client,
    options::ClientOptions,
    scene::{Neighbours, build_scene_with},
    textures::{BankSource, TextureBank, write_png},
    timeenv::TimeEnv,
};
use killer_render::{camera::Camera, environment::Environment, headless::Headless};
use std::path::PathBuf;

#[test]
#[ignore]
fn original_movers_render_closed_and_open_in_three_tiles() {
    let root = PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("client"));
    let mut client = Client::open(&root).unwrap();
    let options = ClientOptions::load(&mut client).unwrap();
    let time = TimeEnv::load(&mut client, 0).unwrap();
    let output = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/renders");
    for tile in ["22_22", "23_24", "24_18"] {
        let loaded = client.load_level(tile).unwrap();
        let scene = build_scene_with(&mut client, &loaded.level, &options, Neighbours::default());
        let actor = scene
            .moving
            .iter()
            .find(|a| {
                if tile == "23_24" {
                    a.mesh.as_ref().is_some_and(|p| p.ends_with("Innadrile_gondola"))
                } else if tile == "24_18" {
                    a.name == "Mover33"
                } else {
                    a.mover.as_ref().is_some_and(|m| m.server_id.is_some() && m.key_rot[1] != [0; 3])
                }
            })
            .unwrap();
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for vertex in actor.draws.iter().flat_map(|d| &d.vertices) {
            min = min.min(Vec3::from(vertex.position));
            max = max.max(Vec3::from(vertex.position));
        }
        let center = (min + max) * 0.5;
        let span = max - min;
        let distance = span.max_element().max(100.0) * 1.8;
        let direction = if tile == "23_24" {
            Vec3::new(0.15, 0.15, 1.0)
        } else if span.x < span.y {
            Vec3::new(1.0, 0.15, 0.35)
        } else {
            Vec3::new(0.15, 1.0, 0.35)
        };
        let camera =
            Camera { eye: center + direction * distance, target: center, fov_x_deg: 65.0, near: 1.0, far: 60000.0 };
        let mut bank = TextureBank::new();
        let mut source = BankSource { bank: &mut bank, catalog: client.catalog() };
        let mut headless = Headless::new(960, 540).unwrap();
        headless.upload(&scene, &mut source);
        headless.renderer_mut().set_movers_auto_tick(false);
        headless.renderer_mut().set_view_target(Some(center));
        let env = Environment::from_time(&time, 12.0);
        let before = headless.render(&camera, &env).unwrap();
        write_png(&output.join(format!("task10-{tile}-closed.png")), 960, 540, &before).unwrap();
        if let Some(id) = actor.mover.as_ref().and_then(|m| m.server_id) {
            headless.renderer_mut().door_info(100, id);
            headless.renderer_mut().door_status(100, false, 0, false);
        } else {
            headless.renderer_mut().tick_movers(0.0);
        }
        headless.renderer_mut().tick_movers(1.0);
        let after = headless.render(&camera, &env).unwrap();
        assert!(before != after, "{tile}: the movement must show on the GPU");
        write_png(&output.join(format!("task10-{tile}-moving.png")), 960, 540, &after).unwrap();
        assert_eq!(headless.renderer_mut().moving_actors().count(), scene.moving.len());
        client.catalog().release_files();
    }
}

#[test]
#[ignore = "needs KILLER_CLIENT_DIR"]
fn windmills_and_the_lighthouse_turn() {
    let root = PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("client"));
    let mut client = Client::open(&root).unwrap();
    let options = ClientOptions::load(&mut client).unwrap();
    let time = TimeEnv::load(&mut client, 0).unwrap();
    let env = Environment::from_time(&time, 12.0);
    for (tile, name, direction) in [
        ("20_23", "StaticMeshActor575", Vec3::new(1.0, 0.6, 0.3)),
        ("17_22", "StaticMeshActor2248", Vec3::new(1.0, 0.6, 0.3)),
        ("23_24", "StaticMeshActor335", Vec3::new(1.0, 0.2, 0.3)),
    ] {
        let loaded = client.load_level(tile).unwrap();
        let scene = build_scene_with(&mut client, &loaded.level, &options, Neighbours::default());
        let actor = scene.moving.iter().find(|actor| actor.name == name).unwrap();
        let target = Vec3::from(actor.origin.location);
        let reach = actor.draws.iter().flat_map(|draw| &draw.vertices).map(|v| (Vec3::from(v.position) - target).length());
        let distance = reach.fold(100.0, f32::max) * 2.0;
        let camera = Camera { eye: target + direction * distance, target, fov_x_deg: 65.0, near: 1.0, far: 60000.0 };
        let mut bank = TextureBank::new();
        let mut headless = Headless::new(960, 540).unwrap();
        headless.upload(&scene, &mut BankSource { bank: &mut bank, catalog: client.catalog() });
        headless.renderer_mut().set_movers_auto_tick(false);
        let mut frames = Vec::new();
        for step in [0.0, 3.0] {
            headless.renderer_mut().tick_movers(step);
            frames.push(headless.render(&camera, &env).unwrap());
        }
        assert!(frames[0] != frames[1], "{tile}: the turn must show");
        client.catalog().release_files();
    }
}
