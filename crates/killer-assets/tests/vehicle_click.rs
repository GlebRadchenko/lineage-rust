use glam::Vec3;
use killer_assets::client::Client;
use killer_assets::collision::resources::Resources;
use killer_assets::collision::world::{Spawned, View, trace, trace_targets};
use killer_assets::pickup::TraceQuery;
use std::path::PathBuf;
use ue2_level::Placement;

#[test]
#[ignore]
fn the_mouse_meets_the_deck_of_a_ship_and_the_camera_does_not() {
    let Some(root) = std::env::var_os("KILLER_CLIENT_DIR").map(PathBuf::from) else { return };
    let mut client = Client::open(&root).unwrap();
    let level = std::sync::Arc::new(client.load_level("17_25").unwrap().level);
    let views = [View { name: "17_25".into(), level, poses: Default::default() }];
    let location = Vec3::new(-96622.0, 261660.0, -3610.0);
    let ship = Spawned {
        class: "LineageVehicle.PassengerShip".into(),
        mesh: "L2_ship_L01_S.L2_ship_L01_base".into(),
        placement: Placement { location: location.to_array(), rotation: [0, 49152, 0] },
        object_id: Some(7),
    };
    let above = |flags| TraceQuery {
        start: location + Vec3::Z * 900.0,
        end: location - Vec3::Z * 900.0,
        extent: Vec3::ZERO,
        flags,
    };
    let mut resources = Resources::default();
    let hit = trace_targets(&mut client, &mut resources, &views, above(0x200bf), &[], &[ship]).unwrap().unwrap();
    assert_eq!(hit.spawned, Some(7));
    let walk = trace(&mut client, &mut resources, &views, above(0x86)).unwrap();
    assert!(walk.is_none_or(|walk| walk.position.z < hit.hit.position.z));
}
