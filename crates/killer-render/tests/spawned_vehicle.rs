use glam::{Vec3, vec3};
use killer_assets::client::Client;
use killer_assets::options::ClientOptions;
use killer_assets::scene::props::{SpawnedMesh, build_spawned};
use killer_assets::scene::{Neighbours, build_scene_with};
use killer_assets::textures::{BankSource, TextureBank};
use killer_assets::timeenv::TimeEnv;
use killer_render::camera::Camera;
use killer_render::environment::Environment;
use killer_render::headless::Headless;
use std::path::PathBuf;
use ue2_level::Placement;

#[test]
#[ignore]
fn a_moving_spawned_actor_leaves_its_old_place_and_comes_back() {
    let Some(mut client) =
        std::env::var_os("KILLER_CLIENT_DIR").map(PathBuf::from).and_then(|root| Client::open(&root).ok())
    else {
        return;
    };
    let loaded = client.load_level("17_25").unwrap();
    let options = ClientOptions::load(&mut client).unwrap();
    let scene = build_scene_with(&mut client, &loaded.level, &options, Neighbours::default());
    let dock = Placement { location: [-96622.0, 261660.0, -3610.0], rotation: [0, 49152, 0] };
    let meshes = ["L2_ship_L01_S.L2_ship_L01_base", "L2_ship_L01_S.L2_ship_L01_mast"];
    let meshes = meshes.map(|mesh| SpawnedMesh { mesh: mesh.into(), placement: dock, actor_id: 7 });
    let draws: Vec<_> =
        build_spawned(&mut client, &loaded.level, &options.clipping, &meshes).into_iter().flatten().collect();
    let timeenv = TimeEnv::load(&mut client, 0).unwrap();
    let Ok(mut headless) = Headless::new(960, 540) else { return };
    let mut bank = TextureBank::new();
    let mut source = BankSource { bank: &mut bank, catalog: client.catalog() };
    headless.renderer_mut().clear();
    headless.renderer_mut().add_tile("17_25", &scene, &mut source);
    let target = Vec3::from(dock.location) + vec3(0.0, 0.0, 200.0);
    headless.renderer_mut().set_view_target(Some(target));
    let camera =
        Camera { eye: target + vec3(-1500.0, -1300.0, 900.0), target, fov_x_deg: 70.0, near: 10.0, far: 60000.0 };
    let env = Environment::from_time(&timeenv, 12.0);
    let picture = |headless: &mut Headless| headless.render(&camera, &env).unwrap();
    let differing =
        |a: &[u8], b: &[u8]| a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0).filter(|(a, b)| a != b).count();

    let empty = picture(&mut headless);
    assert!(headless.renderer_mut().add_moving_spawned(7, "17_25", &draws, &mut source));
    assert!(
        headless.renderer_mut().add_moving_spawned(7, "17_25", &draws, &mut source),
        "the second time without the fade"
    );
    let docked = picture(&mut headless);
    assert!(differing(&empty, &docked) > 20_000, "{}", differing(&empty, &docked));

    let away = Placement { location: [-116622.0, 261660.0, -3610.0], rotation: [0, 0, 0] };
    assert!(headless.renderer_mut().move_spawned(7, dock, away));
    assert_eq!(differing(&empty, &picture(&mut headless)), 0);
    assert!(headless.renderer_mut().move_spawned(7, dock, dock));
    assert_eq!(differing(&docked, &picture(&mut headless)), 0);

    headless.renderer_mut().remove_spawned(7);
    assert!(!headless.renderer_mut().move_spawned(7, dock, away));
    assert_eq!(differing(&empty, &picture(&mut headless)), 0);
}
