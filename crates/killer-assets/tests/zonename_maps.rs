use killer_assets::client::Client;
use std::path::PathBuf;

#[test]
#[ignore]
fn the_real_zonename_table_carries_the_towns_and_the_six_new_maps() {
    let root = PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
    let mut client = Client::open(&root).unwrap();
    assert_eq!(
        client.chronicle(),
        l2_dat::Chronicle::Interlude,
        "the Interlude client folder must be KILLER_CLIENT_DIR"
    );
    let body = client.read_system_file("zonename-e.dat").unwrap();
    let zones = l2_dat::zonename::read_interlude(&body).unwrap();
    assert_eq!(zones.len(), 362);
    let with_maps: Vec<(u32, &str)> = zones
        .iter()
        .filter(|(_, info)| !info.is_empty())
        .map(|(zone, info)| (zone.id, info.texture.as_str()))
        .collect();
    assert_eq!(
        with_maps,
        vec![
            (20, "map_gludio_castle_town"),
            (21, "map_gludin_village"),
            (32, "dungeon_map_elven_ruin"),
            (35, "map_talkin_island_village"),
            (43, "map_giran_castle_town"),
            (48, "map_dion_castle_town"),
            (58, "map_floran_village"),
            (60, "dungeon_map_dungeon_of_trial"),
            (62, "map_orc_village"),
            (64, "map_dwarven_village"),
            (66, "dungeon_map_abaodoned_mime"),
            (74, "map_hunters_village"),
            (77, "map_town_of_aden"),
            (101, "map_town_of_oren"),
            (107, "map_dark_elven_village"),
            (110, "dungeon_map_black_magic_laboratory"),
            (113, "map_elven_village"),
            (114, "dungeon_map_elven_underground_fortress"),
            (118, "map_heine"),
            (269, "map_godard_castle_town"),
            (291, "map_rune_village"),
            (326, "map_town_of_schuttgart"),
        ]
    );
    let info_of = |zone_id: u32| -> &l2_dat::zonename::ZoneMapInfo {
        &zones.iter().find(|(zone, _)| zone.id == zone_id).unwrap().1
    };
    for (zone_id, origin) in [
        (20, (-19968, 117504)),
        (35, (-90624, 236416)),
        (77, (139264, 16384)),
        (269, (140256, -64320)),
        (326, (77344, -147392)),
    ] {
        assert_eq!((info_of(zone_id).values[2], info_of(zone_id).values[3]), origin, "zone {zone_id}");
    }
    for (_, info) in zones.iter().filter(|(_, info)| !info.is_empty()) {
        assert_eq!(info.scale, 0.05);
        assert_eq!((info.values[4], info.values[5]), (1024, 1024));
    }
    // a grid index is the world coordinate over 32768 rounded down, plus 20 along x and 18 along y
    for zone_id in [32, 60, 66, 110, 114, 326] {
        let (zone, info) = zones.iter().find(|(zone, _)| zone.id == zone_id).unwrap();
        let origin = (info.values[2], info.values[3]);
        let cell_x = ((f64::from(origin.0)) / 32768.0).floor() + 20.0;
        let cell_y = ((f64::from(origin.1)) / 32768.0).floor() + 18.0;
        assert_eq!(cell_x, f64::from(zone.grid_x), "zone {zone_id}");
        assert_eq!(cell_y, f64::from(zone.grid_y), "zone {zone_id}");
    }
    let with_info = l2_dat::zonename::read_with_maps(&body, client.chronicle()).unwrap();
    assert_eq!(with_info.len(), 362);
    assert_eq!(with_info.iter().filter(|(_, info)| !info.is_empty()).count(), 22);
}
