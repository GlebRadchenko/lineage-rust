use crate::ui2d::GameUi;
use crate::ui_option_config::ConfigEdit;
use killer_ui::window::WindowId;

const SAVED_ID_LIMIT: u32 = 0x10000;

pub fn edits(ui: &GameUi) -> Vec<ConfigEdit> {
    let mut edits = Vec::new();
    for window in &ui.desktop.windows {
        let id = window.id.0;
        if id == 0 || id >= SAVED_ID_LIMIT {
            continue;
        }
        let section = id.to_string();
        edits.push(ConfigEdit::new(&section, "posX", window.rect.x.to_string()));
        edits.push(ConfigEdit::new(&section, "posY", window.rect.y.to_string()));
    }
    // The Interlude interface reads its windows' positions by xdat name, so a moved window is also saved under it.
    if let Some(interlude) = &ui.interlude {
        let desktop = crate::ui_interlude::WINDOWS.iter().filter_map(|&(id, name)| Some((name, ui.desktop.window(id)?.rect)));
        for (name, rect) in desktop.chain(interlude.saved_places()) {
            edits.push(ConfigEdit::new(name, "posX", rect.x.to_string()));
            edits.push(ConfigEdit::new(name, "posY", rect.y.to_string()));
            if interlude.enabled && interlude.keeps_width(name) {
                edits.push(ConfigEdit::new(name, "width", rect.w.to_string()));
            }
        }
    }
    for id in [WindowId::TARGET, WindowId::STATUS] {
        if let Some(window) = ui.desktop.window(id) {
            edits.push(ConfigEdit::new(&id.0.to_string(), "width", window.rect.w.to_string()));
        }
    }
    if let Some(window) = ui.desktop.window(WindowId::CHAT) {
        edits.push(ConfigEdit::new(&WindowId::CHAT.0.to_string(), "Height", window.rect.h.to_string()));
    }
    let rotate = if ui.shortcut.vertical { "False" } else { "True" };
    edits.push(ConfigEdit::new(&WindowId::SHORTCUT.0.to_string(), "rotate", rotate));
    let screen = killer_ui::ini::SCREEN_SECTION;
    edits.push(ConfigEdit::new(screen, "width", ui.desktop.size.0.to_string()));
    edits.push(ConfigEdit::new(screen, "height", ui.desktop.size.1.to_string()));
    edits
}

#[cfg(test)]
pub fn save(path: &std::path::Path, ui: &GameUi) -> std::io::Result<()> {
    crate::ui_option_config::save_or_create(path, &edits(ui))
}

#[cfg(test)]
mod tests {
    use super::*;
    use killer_ui::ini::{WindowsInfo, parse_ini};

    #[test]
    fn windows_info_save_10073370_round_trips_through_the_load() {
        let mut ui = crate::ui2d::tests::game_ui((1558, 933));
        {
            let status = ui.desktop.window_mut(WindowId::STATUS).unwrap();
            status.rect.x = 41;
            status.rect.y = 42;
            status.rect.w = 250;
        }
        {
            let target = ui.desktop.window_mut(WindowId::TARGET).unwrap();
            target.rect.w = 374;
            target.rect.x = 600;
        }
        let ini = parse_ini(&crate::ui_option_config::edit_ini("", &edits(&ui)));
        let info = WindowsInfo::from_ini(&ini);
        assert_eq!(info.position(WindowId::STATUS), Some((41, 42)));
        assert_eq!(info.width(WindowId::STATUS), Some(250));
        assert_eq!(info.width(WindowId::TARGET), Some(374));
        assert_eq!(info.position(WindowId::TARGET).map(|p| p.0), Some(600));
        assert_eq!(info.width(WindowId::PARTY_STATUS), None);
        assert_eq!(info.chat_height, Some(187));
        assert_eq!(info.shortcut_rotate, Some(false));
        assert_eq!(info.screen, Some(ui.desktop.size));
        assert!(info.positions.keys().all(|id| *id < SAVED_ID_LIMIT));
    }

    #[test]
    #[ignore = "reads the files of an Interlude client (KILLER_CLIENT_DIR)"]
    fn a_script_window_is_back_where_it_was_left_also_on_a_smaller_screen() {
        let root = std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR");
        let mut client = killer_assets::client::Client::open(std::path::Path::new(&root)).unwrap();
        let mut ui = GameUi::load(&mut client, (1024, 768)).unwrap();
        ui.desktop.size = (1024, 768);
        let mut load = |ui: &mut GameUi, info: &WindowsInfo| {
            let interlude = crate::ui_interlude::InterludeUi::load(&mut client, &mut ui.texture_bank, false, info, &ui.small).unwrap();
            ui.set_interlude(interlude);
        };
        let rect = |ui: &GameUi, name: &str| ui.interlude.as_ref().unwrap().generic.iter().find(|entry| entry.name == name).unwrap().rect;
        ui.options.viewport = Some((1024, 768));
        load(&mut ui, &WindowsInfo::default());
        let interlude = ui.interlude.as_mut().unwrap();
        interlude.place_generic((1024, 768));
        for entry in interlude.generic.iter_mut().filter(|entry| ["HennaListWnd", "SSQMainEventWnd"].contains(&entry.name.as_str())) {
            (entry.rect.x, entry.rect.y) = (1024 - entry.rect.w, 30);
        }
        let left = rect(&ui, "HennaListWnd");
        ui.desktop.window_mut(WindowId::MAIN).unwrap().rect.x = 321;

        let info = WindowsInfo::from_ini(&parse_ini(&crate::ui_option_config::edit_ini("", &edits(&ui))));
        assert_eq!(info.saved("SSQMainEventWnd").position, None, "the file does not ask for its place");
        load(&mut ui, &info);
        assert_eq!(rect(&ui, "HennaListWnd"), left);
        ui.resized((800, 600));
        assert_eq!(rect(&ui, "HennaListWnd").x, 800 - left.w);
        ui.resized((1024, 768));
        assert_eq!(rect(&ui, "HennaListWnd").x, left.x);
        ui.enable_interlude_hud(true);
        assert_eq!(ui.desktop.window(WindowId::MAIN).unwrap().rect.x, 321, "a window of the HUD");

        // the screen is smaller than it was when the place was saved
        ui.desktop.size = (800, 600);
        load(&mut ui, &info);
        assert_eq!(rect(&ui, "HennaListWnd").x, 800 - left.w);
    }

    #[test]
    fn saving_creates_the_file_when_missing_and_keeps_other_sections() {
        let ui = crate::ui2d::tests::game_ui((1558, 933));
        let dir = std::env::temp_dir().join(format!("killer-wininfo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("WindowsInfo.ini");
        save(&path, &ui).unwrap();
        let first = std::fs::read_to_string(&path).unwrap();
        assert_eq!(WindowsInfo::from_ini(&parse_ini(&first)).width(WindowId::STATUS), Some(172));
        std::fs::write(&path, format!("[999]\nposX=1\n{first}")).unwrap();
        save(&path, &ui).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("[999]\nposX=1"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
