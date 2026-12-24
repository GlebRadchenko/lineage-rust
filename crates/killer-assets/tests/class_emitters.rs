use killer_assets::client::Client;
use std::path::PathBuf;

fn test_client() -> Option<Client> {
    let root = std::env::var_os("KILLER_CLIENT_DIR").map(PathBuf::from)?;
    Client::open(&root).ok()
}

/// `LineageNPC.teleport_npc_sm` (npcgrp 31100, the gatekeeper orb) has no mesh and keeps `LineageEffect.teleport_small`.
#[test]
#[ignore]
fn teleport_gatekeeper_31100_carries_lineageeffect_teleport_small() {
    let mut client = test_client().expect("KILLER_CLIENT_DIR is required");
    let tables = client.tables().unwrap();
    let npc = tables.npcgrp.get(31100).unwrap();
    assert!(npc.mesh.is_empty(), "unexpected mesh of 31100: {:?}", npc.mesh);
    assert!(
        npc.textures.iter().all(|texture| texture.is_empty()),
        "unexpected textures of 31100: {:?}",
        npc.textures
    );
    let defaults = client.class_reference_defaults(&npc.class, &["EmitterClass"]).unwrap();
    let class = defaults.get("EmitterClass").map(String::as_str).unwrap_or_default();
    assert!(
        class.eq_ignore_ascii_case("LineageEffect.teleport_small"),
        "class defaults of {:?}: {:?}",
        npc.class,
        defaults
    );
    let emitter = client.emitter_class(class).unwrap();
    assert!(emitter.sprites.len() >= 10, "teleport emitter: {} emitters", emitter.sprites.len());
}
