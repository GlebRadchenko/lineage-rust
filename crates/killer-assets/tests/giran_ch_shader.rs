use killer_assets::client::Client;
use std::path::PathBuf;

fn test_client() -> Option<Client> {
    let root = std::env::var_os("KILLER_CLIENT_DIR").map(PathBuf::from)?;
    Client::open(&root).ok()
}

#[test]
#[ignore]
fn giran_temple_shaders_resolve_to_textures() {
    let Some(mut client) = test_client() else { return };
    for path in ["interior_A_ch_t.Skins.z_ch16", "interior_A_ch_t.Skins.z_ch10", "interior_A_ch_t.Skins.z_ch13"] {
        let material = client.catalog().material(path).unwrap_or_else(|| panic!("{path}: no material"));
        assert!(!material.texture_paths().is_empty(), "{path}: no textures");
        assert!(material.root_class == "shader", "{path}: {}", material.root_class);
    }
}

#[test]
#[ignore]
fn giran_temple_altar_takes_the_point_lights_its_bake_lacks() {
    let Some(mut client) = test_client() else { return };
    let loaded = client.load_level("22_22").unwrap();
    let scene = killer_assets::scene::build_scene(&mut client, &loaded.level);
    let inside = |draw: &killer_assets::scene::MeshDraw| {
        draw.material
            .texture_paths()
            .iter()
            .any(|path| path.eq_ignore_ascii_case("interior_a_ch_t.Skins.interior_A_ch16"))
    };
    let altar = scene.draws.iter().filter(|draw| inside(draw)).max_by_key(|draw| draw.vertices.len());
    let Some(draw) = altar else { panic!("the altar of the temple of Giran is not in the scene") };
    let brightest = draw.vertices.iter().map(|vertex| vertex.color[0]).fold(0.0_f32, f32::max);
    assert!(brightest > 0.0, "the altar has no light around it: largest vertex color {brightest}");
}
