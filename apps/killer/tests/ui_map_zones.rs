use glam::vec3;
use killer_assets::client::Client;
use killer_assets::textures::{BankSource, TextureBank, write_png};
use killer_render::camera::Camera;
use killer_render::environment::Environment;
use killer_render::headless::Headless;
use killer_ui::draw::DrawList;
use killer_ui::font::{BitmapFont, Glyphs};
use killer_ui::minimap::{MinimapView, TableMap};
use l2_dat::zonename;
use std::path::{Path, PathBuf};

const SMALL_FONT: &str = "L2Font-e.SmallFont-e";
const MARGIN: i32 = 30;

fn capture(client: &mut Client, view: &MinimapView, font: &BitmapFont, name: &str, size: Option<(i32, i32)>) {
    let (width, height) = size.unwrap_or((view.size().0 + 2 * MARGIN, view.size().1 + 2 * MARGIN));
    let mut headless = Headless::new(width as u32, height as u32).unwrap();
    let mut list = DrawList::default();
    view.paint(&mut list, MARGIN, MARGIN, font, 1.0);
    let mut bank = TextureBank::new();
    {
        let mut source = BankSource { bank: &mut bank, catalog: client.catalog() };
        headless.renderer_mut().set_ui(&list, &mut source);
    }
    let missing: Vec<&str> = bank.missing().collect();
    assert!(missing.is_empty(), "{name}: {missing:?}");
    let camera =
        Camera { eye: vec3(0.0, -300.0, 0.0), target: vec3(0.0, 0.0, 0.0), fov_x_deg: 60.0, near: 1.0, far: 5000.0 };
    let rgba = headless.render(&camera, &Environment::default()).unwrap();
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/renders").join(name);
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    write_png(&out, width as u32, height as u32, &rgba).unwrap();
}

#[test]
#[ignore]
fn the_map_window_shows_the_new_zone_maps_from_the_real_table() {
    let Some(root) = std::env::var_os("KILLER_CLIENT_DIR").map(PathBuf::from) else { return };
    let mut client = Client::open(&root).unwrap();
    assert_eq!(client.chronicle(), l2_dat::Chronicle::Interlude);
    // The table built the way `ui_keys::sync_minimap` builds it from `DatTables`.
    let zones =
        zonename::read_with_maps(&client.read_system_file("zonename-e.dat").unwrap(), client.chronicle()).unwrap();
    let table: Vec<TableMap> = zones
        .iter()
        .filter(|(_, info)| !info.is_empty())
        .map(|(zone, info)| TableMap {
            zone: zone.id as i32,
            texture: info.texture.clone(),
            origin: (info.values[2], info.values[3]),
            size: (info.values[4], info.values[5]),
            scale: info.scale,
            world_spot: (info.values[0], info.values[1]),
        })
        .collect();
    assert_eq!(table.len(), 22);
    let font = BitmapFont::new(
        SMALL_FONT.into(),
        Glyphs::parse(&client.read_system_file("SmallFont-e.gly").unwrap()).unwrap(),
    );
    let mut view = MinimapView::with_sysstrings(|_| Some("zone".into()));
    view.interlude = true;
    view.set_table(table);

    view.show(326, (80_000, -140_000, -3_000));
    assert_eq!(view.map, 38, "Schuttgart gets a map of its own");
    assert_eq!(view.town_texture().unwrap().0, "L2Font-e.TownMap.map_town_of_schuttgart");
    capture(&mut client, &view, &font, "map_schuttgart.png", None);

    view.set_expanded(Some((
        1024 + 2 * killer_ui::minimap::EXPAND_SIDE,
        1024 + killer_ui::minimap::EXPAND_TOP + killer_ui::minimap::EXPAND_BOTTOM,
    )));
    view.scroll = (0, 0);
    let (full_w, full_h) = view.size();
    capture(&mut client, &view, &font, "map_schuttgart_full.png", Some((full_w + 2 * MARGIN, full_h + 2 * MARGIN)));
    view.set_expanded(None);

    view.show(32, (45_000, 246_000, -5_000));
    assert_eq!(view.map, 19);
    assert_eq!(view.town_texture().unwrap().0, "L2Font-e.TownMap.dungeon_map_elven_ruin");
    capture(&mut client, &view, &font, "map_elven_ruins.png", None);

    view.zoom_out((45_000, 246_000, -5_000));
    assert_eq!(view.map, 0);
    assert_eq!(view.zoom_spots().len(), 22);
    view.show(0x2b, (83_400, 148_000, -3_400));
    assert_eq!(view.map, 9);
    assert_eq!(view.town_texture().unwrap().0, "L2Font-e.TownMap.map_giran_castle_town");
    capture(&mut client, &view, &font, "map_giran.png", None);
}
