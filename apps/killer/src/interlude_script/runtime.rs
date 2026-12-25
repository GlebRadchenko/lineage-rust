use std::path::Path;

use killer_assets::client::find_file_by_name;
use l2_uscript::vm::{ObjId, Value, Vm};

use super::host_impl::{HostEvent, ScriptHost};
use super::{UiApi, WindowScript};

/// A script call that takes the main thread longer than this is reported in the log.
const SLOW_SCRIPT_CALL: std::time::Duration = std::time::Duration::from_millis(50);

pub const SCRIPT_PACKAGES: [&str; 4] = ["Core", "Engine", "NWindow", "interface"];

enum Backend {
    Hand(Option<Box<dyn WindowScript + Send>>),
    Vm(ObjId),
}

pub const WINDOW_SCRIPTS: [&str; 13] = [
    "ChatWnd",
    "SystemMsgWnd",
    "StatusWnd",
    "TargetStatusWnd",
    "PartyWnd",
    "AbnormalStatusWnd",
    "DetailStatusWnd",
    "InventoryWnd",
    "MenuWnd",
    "ShortcutWnd",
    "RadarWnd",
    "RadarContainerWnd",
    "MinimapWnd",
];

pub struct Runtime {
    pub host: ScriptHost,
    scripts: Vec<(String, Backend)>,
    vm: Option<Vm>,
    pub loaded: bool,
    pub errors: Vec<String>,
}

fn script_for(name: &str) -> Option<Box<dyn WindowScript + Send>> {
    Some(match name {
        "ChatWnd" => Box::new(super::chat_wnd::Script::default()),
        "SystemMsgWnd" => Box::new(super::system_msg_wnd::Script),
        "StatusWnd" => Box::new(super::status_wnd::Script::default()),
        "TargetStatusWnd" => Box::new(super::target_status_wnd::Script::default()),
        "PartyWnd" => Box::new(super::party_wnd::Script::default()),
        "AbnormalStatusWnd" => Box::new(super::abnormal_status_wnd::Script::default()),
        "DetailStatusWnd" => Box::new(super::detail_status_wnd::Script::default()),
        "InventoryWnd" => Box::new(super::inventory_wnd::Script::default()),
        "MenuWnd" => Box::new(super::menu_wnd::Script::default()),
        "ShortcutWnd" => Box::new(super::shortcut_wnd::Script::default()),
        "RadarWnd" => Box::new(super::radar_wnd::Script::default()),
        "RadarContainerWnd" => Box::new(super::radar_container_wnd::Script),
        "MinimapWnd" => Box::new(super::minimap_wnd::Script::default()),
        _ => return None,
    })
}

impl Default for Runtime {
    fn default() -> Self {
        Self::standard()
    }
}

impl Runtime {
    pub fn standard() -> Runtime {
        let scripts = WINDOW_SCRIPTS.iter().filter_map(|name| script_for(name).map(|script| (name.to_string(), Backend::Hand(Some(script))))).collect();
        Runtime { host: ScriptHost::default(), scripts, vm: None, loaded: false, errors: Vec::new() }
    }

    pub fn load_packages(system: &Path) -> Result<Vm, String> {
        let mut packages = Vec::new();
        for name in SCRIPT_PACKAGES {
            let file = format!("{name}.u");
            let path = find_file_by_name(system, &file).unwrap_or_else(|| system.join(file));
            let raw = killer_platform::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
            let plain = l2_crypto::decrypt(&raw, &path).map_err(|error| format!("{}: {error}", path.display()))?;
            let script = l2_uscript::Script::parse(&plain).map_err(|error| format!("{}: {error}", path.display()))?;
            packages.push((name.to_string(), script));
        }
        Ok(Vm::load(packages))
    }

    pub fn from_vm(mut vm: Vm, windows: &[(String, String)]) -> Runtime {
        let mut scripts = Vec::new();
        let mut errors = Vec::new();
        for (window, class) in windows {
            match vm.instantiate(class) {
                Ok(object) => scripts.push((window.clone(), Backend::Vm(object))),
                Err(error) => errors.push(format!("{window}: {class}: {}", error.message)),
            }
        }
        let mut host = ScriptHost::default();
        for (window, backend) in &scripts {
            if let Backend::Vm(object) = backend {
                host.script_objects.insert(window.clone(), object.0);
            }
        }
        for (window, class) in windows {
            if let Some(object) = host.script_objects.get(window).copied() {
                host.script_objects.entry(class.clone()).or_insert(object);
            }
        }
        Runtime { host, scripts, vm: Some(vm), loaded: false, errors }
    }

    pub fn is_vm(&self) -> bool {
        self.vm.is_some()
    }

    pub fn windows(&self) -> impl Iterator<Item = &str> {
        self.scripts.iter().map(|(name, _)| name.as_str())
    }

    fn with(&mut self, window: &str, call: impl FnOnce(&mut Box<dyn WindowScript + Send>, &mut dyn UiApi)) -> bool {
        let Some(index) = self.scripts.iter().position(|(name, _)| name == window) else { return false };
        let Backend::Hand(slot) = &mut self.scripts[index].1 else { return false };
        let Some(mut script) = slot.take() else { return false };
        let previous = std::mem::replace(&mut self.host.current, window.to_string());
        call(&mut script, &mut self.host);
        self.host.current = previous;
        if let Backend::Hand(slot) = &mut self.scripts[index].1 {
            *slot = Some(script);
        }
        true
    }

    fn run(&mut self, window: &str, function: &str, args: Vec<Value>) -> bool {
        let Some(index) = self.scripts.iter().position(|(name, _)| name == window) else { return false };
        let object = match self.scripts[index].1 {
            Backend::Vm(object) => object,
            Backend::Hand(_) => return false,
        };
        let Some(vm) = self.vm.as_mut() else { return false };
        let previous = std::mem::replace(&mut self.host.current, window.to_string());
        if let Err(error) = vm.event(&mut self.host, object, function, args) {
            self.errors
                .push(format!("{window}.{function}: {} at {:?} +{:#x}", error.message, error.function, error.offset));
        }
        self.host.current = previous;
        true
    }

    fn call_script(&mut self, window: &str, function: &str, args: Vec<Value>, hand: impl FnOnce(&mut Box<dyn WindowScript + Send>, &mut dyn UiApi)) -> bool {
        let started = killer_platform::time::Instant::now();
        let ran = if self.vm.is_some() { self.run(window, function, args) } else { self.with(window, hand) };
        self.tell_edit_changes();
        let took = started.elapsed();
        if took > SLOW_SCRIPT_CALL {
            log::warn!("interface.u: {window}.{function} took {took:.0?}");
        }
        ran
    }

    /// `UIScript::OnChangeEditBox(strID)`: the client calls it for what the player types and for what a script writes.
    pub fn tell_edit_changes(&mut self) {
        while !self.host.edit_changes.is_empty() {
            for name in std::mem::take(&mut self.host.edit_changes) {
                if let Some((window, _)) = name.split_once('.') {
                    self.run(window, "OnChangeEditBox", vec![Value::Str(super::host::leaf(&name).to_string())]);
                }
            }
        }
    }

    pub fn load(&mut self) {
        if self.loaded {
            return;
        }
        let names: Vec<String> = self.scripts.iter().map(|(name, _)| name.clone()).collect();
        for name in names {
            self.call_script(&name, "OnLoad", Vec::new(), |script, api| script.on_load(api));
        }
        self.loaded = true;
    }

    pub fn show(&mut self, window: &str) -> bool {
        self.call_script(window, "OnShow", Vec::new(), |script, api| script.on_show(api))
    }

    pub fn hide(&mut self, window: &str) -> bool {
        self.call_script(window, "OnHide", Vec::new(), |script, api| script.on_hide(api))
    }

    pub fn minimize(&mut self, window: &str) -> bool {
        self.call_script(window, "OnMinimize", Vec::new(), |script, api| script.on_minimize(api))
    }

    pub fn default_position(&mut self, window: &str) -> bool {
        self.call_script(window, "OnDefaultPosition", Vec::new(), |script, api| script.on_default_position(api))
    }

    /// The value of a text variable of the script of a window.
    pub fn script_text(&self, window: &str, variable: &str) -> Option<String> {
        let (_, backend) = self.scripts.iter().find(|(name, _)| name == window)?;
        let Backend::Vm(object) = backend else { return None };
        self.vm.as_ref()?.get_prop(*object, variable).map(Value::as_str)
    }

    pub fn expand_frame(&mut self, window: &str, expand: bool) -> bool {
        self.call_script(window, "OnFrameExpandClick", vec![Value::Bool(expand)], |script, api| script.on_frame_expand_click(api, expand))
    }

    pub fn click(&mut self, window: &str, button: &str) -> bool {
        self.call_script(window, "OnClickButton", vec![Value::Str(button.to_string())], |script, api| script.on_click_button(api, button))
    }

    pub fn click_check_box(&mut self, window: &str, control: &str) -> bool {
        self.call_script(window, "OnClickCheckBox", vec![Value::Str(control.to_string())], |_, _| {})
    }

    pub fn select_combo_line(&mut self, window: &str, control: &str, line: usize) -> bool {
        let args = vec![Value::Str(control.to_string()), Value::Int(line as i32)];
        self.call_script(window, "OnComboBoxItemSelected", args, |_, _| {})
    }

    /// `UIScript::OnClickListCtrlRecord(strID)`: a row of a list control was pressed.
    pub fn click_list(&mut self, window: &str, control: &str) -> bool {
        self.call_script(window, "OnClickListCtrlRecord", vec![Value::Str(control.to_string())], |_, _| {})
    }

    /// `UIScript::OnDBClickListCtrlRecord(strID)`: a row of a list control was double clicked.
    pub fn double_click_list(&mut self, window: &str, control: &str) -> bool {
        self.call_script(window, "OnDBClickListCtrlRecord", vec![Value::Str(control.to_string())], |_, _| {})
    }

    /// `UIScript::OnLButtonDown(a_WindowHandle, X, Y)`: a press at (`x`, `y`) of the screen that no control took.
    pub fn press(&mut self, window: &str, x: i32, y: i32) -> bool {
        self.call_script(window, "OnLButtonDown", vec![Value::Handle(window.to_string()), Value::Int(x), Value::Int(y)], |_, _| {})
    }

    /// `UIScript::OnDropItem(a_WindowID, a_ItemInfo, X, Y)`: an item was let go over an item window.
    pub fn drop_item(&mut self, window: &str, control: &str, item: &super::ItemInfo, x: i32, y: i32) -> bool {
        let args = vec![Value::Str(control.to_string()), super::vm_host_controls::item_info_value(item), Value::Int(x), Value::Int(y)];
        self.call_script(window, "OnDropItem", args, |_, _| {})
    }

    pub fn progress_time_up(&mut self, window: &str, control: &str) -> bool {
        self.call_script(window, "OnProgressTimeUp", vec![Value::Str(control.to_string())], |_, _| {})
    }

    pub fn texture_anim_end(&mut self, window: &str, handle: &str) -> bool {
        self.call_script(window, "OnTextureAnimEnd", vec![Value::Handle(handle.to_string())], |_, _| {})
    }

    pub fn timer(&mut self, window: &str, timer_id: i32) -> bool {
        self.call_script(window, "OnTimer", vec![Value::Int(timer_id)], |script, api| script.on_timer(api, timer_id))
    }

    /// `EndShow` of the script stops its timers and its voice and gives the interface back.
    pub fn end_slide_show(&mut self) {
        self.run(super::slide_show::WINDOW, "EndShow", Vec::new());
    }

    pub fn tick(&mut self) {
        let names: Vec<String> = self.scripts.iter().map(|(name, _)| name.clone()).collect();
        for name in names {
            self.tick_window(&name);
        }
    }

    pub fn tick_window(&mut self, window: &str) -> bool {
        self.call_script(window, "OnTick", Vec::new(), |script, api| script.on_tick(api))
    }

    pub fn enter_state(&mut self, window: &str, previous: &str) -> bool {
        self.call_script(window, "OnEnterState", vec![Value::Name(previous.to_string())], |script, api| script.on_enter_state(api, previous))
    }

    pub fn event(&mut self, event_id: i32, param: &str) -> usize {
        let listeners: Vec<String> = self.host.events.listeners(event_id).to_vec();
        let mut delivered = 0;
        for window in listeners {
            let args = vec![Value::Int(event_id), Value::Str(param.to_string())];
            if self.call_script(&window, "OnEvent", args, |script, api| script.on_event(api, event_id, param)) {
                delivered += 1;
            }
        }
        delivered
    }

    pub fn drain(&mut self) -> Vec<HostEvent> {
        let mut external = Vec::new();
        let mut guard = 0;
        while !self.host.queue.is_empty() && guard < 64 {
            guard += 1;
            let pending = std::mem::take(&mut self.host.queue);
            for item in pending {
                match item {
                    HostEvent::ShowWindow(ref window) => {
                        self.show(window);
                        external.push(item);
                    }
                    HostEvent::HideWindow(ref window) => {
                        self.hide(window);
                        external.push(item);
                    }
                    HostEvent::ExecuteEvent(id, ref param) => {
                        self.event(id, param);
                        // the chat line and the board are the host's too (the classic HUD has no ChatWnd script)
                        if matches!(id, super::vm_host_script::EVENT_SET_CHAT_STRING | super::events::EVENT_SHOW_BOARD) {
                            external.push(item);
                        }
                    }
                    HostEvent::TabTop(..) => external.push(item),
                    other => external.push(other),
                }
            }
        }
        external
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interlude_script::UserInfo;

    fn packages_dir() -> Option<std::path::PathBuf> {
        std::env::var_os("KILLER_USCRIPT_DIR")
            .map(std::path::PathBuf::from)
            .filter(|dir| dir.join("interface.u").is_file())
    }

    #[test]
    #[ignore = "reads the client's scripts (KILLER_USCRIPT_DIR)"]
    fn the_waiting_list_script_disables_both_page_buttons_when_there_is_one_page() {
        let Some(dir) = packages_dir() else { return };
        let Ok(vm) = Runtime::load_packages(&dir) else { return };
        let name = "PartyMatchOutWaitListWnd".to_string();
        let mut runtime = Runtime::from_vm(vm, &[(name.clone(), name.clone())]);
        runtime.load();
        runtime.show(&name);
        let mut param = String::new();
        crate::interlude_script::events::param_add_int(&mut param, "AllCount", "3");
        crate::interlude_script::events::param_add_int(&mut param, "Count", "3");
        assert_eq!(runtime.event(crate::interlude_script::events::EVENT_PARTY_WAIT_LIST_START, &param), 1);
        runtime.drain();
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
        let disabled = |button: &str| runtime.host.overlay.disabled.get(&format!("{name}.{button}")).copied();
        assert_eq!((disabled("prev_btn"), disabled("next_btn")), (Some(true), Some(true)));
        assert_eq!(runtime.host.overlay.texts.get(&format!("{name}.MemberCount")).map(String::as_str), Some("1/1"));
    }

    #[test]
    #[ignore = "reads the client's scripts (KILLER_USCRIPT_DIR)"]
    fn the_character_and_the_target_window_show_the_rank_and_the_crests_of_the_clan_and_its_alliance() {
        let dir = packages_dir().expect("KILLER_USCRIPT_DIR");
        let windows = ["DetailStatusWnd", "TargetStatusWnd"].map(|name| (name.to_string(), name.to_string()));
        let mut runtime = Runtime::from_vm(Runtime::load_packages(&dir).unwrap(), &windows);
        runtime.load();
        assert!(runtime.run("TargetStatusWnd", "OnFrameExpandClick", vec![Value::Bool(true)]), "only the expanded window shows the clan");
        let member = |id, name: &str| Some(UserInfo { id, name: name.into(), clan_id: 7, user_rank: 3, ..Default::default() });
        runtime.host.sysstrings.insert(1389, "Knight".into());
        runtime.host.player = member(10, "Bob");
        runtime.host.target = member(20, "Alice");
        let clan = |crest: Option<&str>, alliance: Option<&str>| crate::interlude_script::vm_host_data::ClanData {
            name: "Vanguard".into(),
            alliance_name: "Alliance".into(),
            crest_texture: crest.map(Into::into),
            alliance_crest_texture: alliance.map(Into::into),
            ..Default::default()
        };
        let seen = |runtime: &Runtime, control: &str| {
            (runtime.host.overlay.shown.get(control).copied(), runtime.host.overlay.textures.get(control).cloned())
        };
        runtime.host.clans.insert(7, clan(Some("crest.crest_5"), Some("crest.ally_6")));
        runtime.event(crate::interlude_script::events::EVENT_TARGET_SELECTED, "");
        runtime.event(crate::interlude_script::events::EVENT_USER_INFO, "");
        assert_eq!(runtime.host.overlay.texts.get("DetailStatusWnd.txtRank").map(String::as_str), Some("Knight"));
        assert_eq!(runtime.host.overlay.names.get("TargetStatusWnd.RankName").map(|name| name.0.as_str()), Some("Knight"));
        assert_eq!(seen(&runtime, "DetailStatusWnd.texPledgeCrest").1, Some("crest.crest_5".into()));
        assert_eq!(seen(&runtime, "TargetStatusWnd.texPledgeCrest"), (Some(true), Some("crest.crest_5".into())));
        assert_eq!(seen(&runtime, "TargetStatusWnd.texPledgeAllianceCrest"), (Some(true), Some("crest.ally_6".into())));
        runtime.host.clans.insert(7, clan(None, None));
        runtime.event(crate::interlude_script::events::EVENT_TARGET_SELECTED, "");
        assert_eq!(seen(&runtime, "TargetStatusWnd.texPledgeCrest").0, Some(false));
        assert_eq!(seen(&runtime, "TargetStatusWnd.texPledgeAllianceCrest").0, Some(false));
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    }

    #[test]
    #[ignore = "reads the client's scripts (KILLER_USCRIPT_DIR)"]
    fn the_clan_windows_take_the_packets_and_send_the_rights_of_a_rank_back() {
        use crate::interlude_script::{events::bridge, host_impl::ScriptRequest};
        use killer_world::{World, WorldEvent};
        use l2_net::game::interlude::{PledgeEvent, PledgeSkill, PledgeWar, powers_of_privileges};
        use l2_net::game::{ManagePledgePower, PledgeMember, PledgeShowMemberListAll};
        let dir = packages_dir().expect("KILLER_USCRIPT_DIR");
        let windows = ["ClanWnd", "ClanDrawerWnd"].map(|name| (name.to_string(), name.to_string()));
        let mut runtime = Runtime::from_vm(Runtime::load_packages(&dir).unwrap(), &windows);
        runtime.load();
        runtime.host.player = Some(UserInfo { id: 5, name: "Alice".into(), clan_id: 7, ..Default::default() });
        let mut world = World::default();
        world.social.pledge_powers[0] = 1;
        world.pledge_window.asked_rank = 9;
        let member = |name: &str, pledge_type| PledgeMember { name: name.into(), pledge_type, ..Default::default() };
        let war = |clan: &str| PledgeWar { clan: clan.into(), kind: 0, period: 0 };
        let wars = PledgeEvent::Wars { side: 0, page: 0, clans: vec![war("Owls"), war("Hawks")] };
        let rights = 1 << 1 | 1 << 5 | 1 << 20;
        let events = [
            WorldEvent::PledgeShowMemberListAll(PledgeShowMemberListAll {
                pledge_id: 7,
                name: "Falcons".into(),
                leader_name: "Bob".into(),
                level: 6,
                members: vec![member("Alice", 0), member("Bob", 0)],
                ..Default::default()
            }),
            WorldEvent::PledgeShowMemberListAdd(member("Carol", 100)),
            WorldEvent::Pledge(PledgeEvent::Unit {
                pledge_id: 1,
                pledge_type: 100,
                name: "Guard".into(),
                leader: "Bob".into(),
            }),
            WorldEvent::Pledge(PledgeEvent::Skills(vec![PledgeSkill { id: 370, level: 1 }])),
            WorldEvent::Pledge(PledgeEvent::Ranks((1..=9).map(|rank| [rank, 0]).collect())),
            WorldEvent::Pledge(wars.clone()),
            WorldEvent::Pledge(wars),
            WorldEvent::Pledge(PledgeEvent::Member {
                pledge_type: 0,
                name: "Alice".into(),
                title: "Title".into(),
                rank: 5,
                unit: "Falcons".into(),
                partner: String::new(),
            }),
            WorldEvent::ManagePledgePower(ManagePledgePower {
                first: 0,
                second: 0,
                powers: powers_of_privileges(rights),
            }),
        ];
        for (id, param) in events.iter().flat_map(|event| bridge(event, &world, None)) {
            assert!(runtime.event(id, &param) > 0, "nobody hears {id}");
        }
        let texts = &runtime.host.overlay.texts;
        for (control, text) in [
            ("ClanWnd.ClanNameText", "Falcons"),
            ("ClanWnd.ClanMasterNameText", "Bob"),
            ("ClanWnd.ClanLevelText", "6"),
            ("ClanDrawerWnd.Clan1_CurrentSelectedMemberSName", "Title"),
        ] {
            assert_eq!(texts.get(control).map(String::as_str), Some(text), "{control}");
        }
        assert_eq!(runtime.script_text("ClanWnd", "m_bJoin").as_deref(), Some("1"));
        let rows = |control: &str| runtime.host.controls.list_ctrl(control).map(|list| list.records.len());
        assert_eq!(rows("ClanDrawerWnd.Clan8_DeclaredListCtrl"), Some(2), "the second list replaces the first");
        assert_eq!(rows("ClanDrawerWnd.Clan5_AuthListCtrl"), Some(5));
        assert_eq!(rows("ClanDrawerWnd.Clan5_AuthListCtrl2"), Some(4));
        let closed = runtime.host.overlay.disabled.get("ClanDrawerWnd.Clan6_Check101");
        assert_eq!(closed, Some(&true), "an academy member cannot have this right");
        runtime.drain();
        runtime.host.controls.list_ctrls.get_mut("ClanDrawerWnd.Clan5_AuthListCtrl2").unwrap().selected = Some(3);
        assert!(runtime.click("ClanDrawerWnd", "Clan5_ManageBtn2"));
        let asked = runtime.drain();
        assert!(asked.contains(&HostEvent::Request(ScriptRequest::ClanAuth { grade: 9 })), "{asked:?}");
        assert!(runtime.run("ClanDrawerWnd", "ApplyEditGrade", Vec::new()));
        let asked = runtime.drain();
        let request = HostEvent::Request(ScriptRequest::ClanEditAuth { grade: 9, rights });
        assert!(asked.contains(&request), "{asked:?}");
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    }

    #[test]
    fn the_bytecode_backend_runs_the_real_status_and_chat_scripts_through_the_same_host() {
        let Some(dir) = packages_dir() else { return };
        let vm = Runtime::load_packages(&dir).unwrap();
        let windows = vec![("StatusWnd".to_string(), "StatusWnd".to_string()), ("ChatWnd".to_string(), "ChatWnd".to_string())];
        let mut runtime = Runtime::from_vm(vm, &windows);
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
        runtime.load();
        assert_eq!(runtime.host.events.listeners(70), ["StatusWnd"]);
        assert!(runtime.host.events.listeners(540).contains(&"ChatWnd".to_string()));
        assert_eq!(runtime.host.chat_scroll_bars.get("ChatWnd.NormalChat"), Some(&(5, 10, -25)));
        runtime.host.player = Some(UserInfo { id: 7, cur_hp: 400, max_hp: 900, ..Default::default() });
        runtime.event(200, "ServerID=7 MaxHP=900 ");
        assert_eq!(runtime.host.overlay.point("StatusWnd.HPBar"), Some((400, 900)));
        runtime.event(540, "Type=0 Msg=\u{7f}Killer: hi\u{7f} ColorR=255 ColorG=255 ColorB=255 ");
        assert!(
            runtime.host.chat_lines.values().any(|lines| lines.iter().any(|(_, text)| text == "Killer: hi")),
            "{:?} {:?} {:?}",
            runtime.host.chat_lines,
            runtime.errors,
            runtime.host.unhandled_natives
        );
        assert!(runtime.errors.is_empty(), "{:?}", runtime.errors);
    }

    #[test]
    fn loading_registers_every_window_in_script_order_and_events_reach_them_in_that_order() {
        let mut runtime = Runtime::standard();
        runtime.load();
        assert_eq!(runtime.host.events.listeners(70), ["StatusWnd"]);
        let listeners_180 = runtime.host.events.listeners(180).to_vec();
        assert_eq!(listeners_180.first().map(String::as_str), Some("StatusWnd"));
        assert!(listeners_180.contains(&"DetailStatusWnd".to_string()));
        assert!(runtime.host.events.listeners(540).contains(&"ChatWnd".to_string()));
        runtime.host.player = Some(UserInfo { id: 7, cur_hp: 400, max_hp: 900, cur_mp: 200, max_mp: 300, cur_cp: 100, max_cp: 100, ..Default::default() });
        let delivered = runtime.event(200, "ServerID=7 MaxHP=900 ");
        assert!(delivered >= 1);
        assert_eq!(runtime.host.overlay.point("StatusWnd.HPBar"), Some((400, 900)));
        runtime.host.queue.push(HostEvent::ExecuteEvent(200, "ServerID=7 MaxHP=950 ".into()));
        let external = runtime.drain();
        assert!(!external.iter().any(|item| matches!(item, HostEvent::ExecuteEvent(..))));
        assert!(runtime.host.queue.is_empty());
        assert_eq!(runtime.host.overlay.point("StatusWnd.HPBar"), Some((400, 900)));
    }
}
