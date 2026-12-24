use glam::Vec3;
use killer_assets::{client::Client, options::ClientOptions, scene::{Scene, emitters}, textures::{BankSource, TextureBank, write_png}};
use killer_render::{camera::Camera, environment::Environment, headless::Headless, particles::{EmptyWorld, ParticleSystem}};
use std::path::PathBuf;

#[test]
#[ignore]
fn original_vertex_effects_animate_and_reach_gpu() {
    let root = PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
    let mut client = Client::open(&root).unwrap();
    let options = ClientOptions::load(&mut client).unwrap();
    let file = client.read_system_file("LineageEffect.u").unwrap();
    let package = ue2_package::Package::parse(&file).unwrap();
    let mut gpu = Headless::new(512, 512).unwrap();
    let camera = Camera { eye: Vec3::new(220.0, -350.0, 200.0), target: Vec3::new(0.0, 0.0, 25.0), fov_x_deg: 60.0, near: 1.0, far: 10000.0 };
    let environment = Environment::default();
    let output = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/renders/vertex-effects");
    std::fs::create_dir_all(&output).unwrap();
    let mut count = 0;
    for export in package.exports().iter().filter(|e| package.class_name(e) == "Class") {
        let name = package.name(export.name);
        let Some(actor) = client.emitter_class(&format!("LineageEffect.{name}")) else { continue };
        if !actor.sprites.iter().any(|e| e.vertex_mesh.is_some()) { continue; }
        let mut asset = emitters::effect_asset(&mut client, &actor, &options);
        for (definition, part) in actor.sprites.iter().zip(&mut asset.parts) {
            if definition.vertex_mesh.is_none() { part.draws.clear(); }
            else {
                assert!(part.vertex_mesh.is_some(), "{name}");
                assert!(!part.draws.is_empty(), "{name}");
                assert!(part.draws.iter().all(|d| !d.indices.is_empty()), "{name}");
                assert!(part.draws.iter().all(|d| d.material.texture_paths().iter().any(|p| !p.is_empty())), "{name}: the original material was dropped");
            }
        }
        let mut system = ParticleSystem::new(&actor, 1);
        let mut animated = false;
        for _ in 0..20 {
            system.tick(1.0 / 30.0, true, &asset, &mut EmptyWorld);
            for (state, part) in system.states.iter().zip(&asset.parts) {
                if part.vertex_mesh.is_none() { continue; }
                animated |= state.particles[..state.active].iter().any(|p| p.alive() && p.vertex_frame > 0.0);
            }
        }
        assert!(animated, "{name}: the frames do not advance");
        let mut bank = TextureBank::new();
        gpu.upload(&Scene::default(), &mut BankSource { bank: &mut bank, catalog: client.catalog() });
        let empty = gpu.render(&camera, &environment).unwrap();
        gpu.upload(&Scene { emitters: vec![asset], ..Default::default() }, &mut BankSource { bank: &mut bank, catalog: client.catalog() });
        gpu.renderer_mut().set_particle_delta(Some(0.0));
        for _ in 0..12 { gpu.renderer_mut().tick_particles(1.0 / 30.0, camera.eye); }
        let first = gpu.render(&camera, &environment).unwrap();
        for _ in 0..8 { gpu.renderer_mut().tick_particles(1.0 / 30.0, camera.eye); }
        let second = gpu.render(&camera, &environment).unwrap();
        let changed = [&first, &second].into_iter().map(|image| image.as_chunks::<4>().0.iter().zip(empty.as_chunks::<4>().0.iter()).filter(|(a,b)| a != b).count()).max().unwrap();
        assert!(changed > 0, "{name}: no pixel of the VertMesh");
        assert_ne!(first, second, "{name}: the picture does not move");
        write_png(&output.join(format!("{name}-040.png")), 512, 512, &first).unwrap();
        write_png(&output.join(format!("{name}-067.png")), 512, 512, &second).unwrap();
        eprintln!("{name}: {changed} pixels, animation and GPU passed");
        count += 1;
        client.catalog().release_files();
    }
    assert_eq!(count, 7);
}

#[test]
#[ignore]
fn vertex_effects_of_unlit_actors_are_not_darkened() {
    let root = PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
    let mut client = Client::open(&root).unwrap();
    let options = ClientOptions::load(&mut client).unwrap();
    let mut gpu = Headless::new(256, 256).unwrap();
    let camera = Camera {
        eye: Vec3::new(220.0, -350.0, 200.0),
        target: Vec3::new(0.0, 0.0, 25.0),
        fov_x_deg: 60.0,
        near: 1.0,
        far: 10000.0,
    };
    let environment = Environment::default();
    let mut dark = Vec::new();
    for name in ["el_hydro_blast_ca", "el_hydro_blast_ta", "el_ice_dagger_ca", "m_u033_a", "m_u033_b", "m_u037_a"] {
        let actor = client.emitter_class(&format!("LineageEffect.{name}")).unwrap();
        let mut asset = emitters::effect_asset(&mut client, &actor, &options);
        for (definition, part) in actor.sprites.iter().zip(&mut asset.parts) {
            if definition.vertex_mesh.is_none() {
                part.draws.clear();
            }
        }
        let mut bank = TextureBank::new();
        gpu.upload(&Scene::default(), &mut BankSource { bank: &mut bank, catalog: client.catalog() });
        let empty = gpu.render(&camera, &environment).unwrap();
        gpu.upload(
            &Scene { emitters: vec![asset], ..Default::default() },
            &mut BankSource { bank: &mut bank, catalog: client.catalog() },
        );
        gpu.renderer_mut().set_particle_delta(Some(0.0));
        let mut brighter = 0;
        for _ in 0..20 {
            gpu.renderer_mut().tick_particles(1.0 / 30.0, camera.eye);
            let image = gpu.render(&camera, &environment).unwrap();
            brighter = brighter.max(image.iter().zip(&empty).filter(|(with, without)| with > without).count());
        }
        if brighter == 0 {
            dark.push(name);
        }
        client.catalog().release_files();
    }
    assert!(dark.is_empty(), "nothing brighter than the empty scene: {dark:?}");
}
