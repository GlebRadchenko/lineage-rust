use crate::interlude_script::vm_host_controls::ComboState;
use killer_ui::text_input::TextField;
use killer_assets::client::Client;
use killer_assets::textures::TextureBank;
use killer_ui::abnormal::{AbnormalHit, AbnormalView, BuffIcon};
use killer_ui::chat::ChatEntry;
use killer_ui::color::Argb;
use killer_ui::draw::{ButtonRegion, DrawList};
use killer_ui::font::BitmapFont;
use killer_ui::interface_sound;
use killer_ui::inventory::{InventoryView, body_part_to_slot, thousands};
use killer_ui::keys::MainTab;
use killer_ui::list_scroll::TailScroll;
use killer_ui::mainwnd::{MAIN_SIZE, MainWndView};
use killer_ui::minimized::IconView;
use killer_ui::party::PartyView;
use killer_ui::script_tooltip::{self, ScriptTooltip};
use killer_ui::shortcut::{SLOTS, ShortcutView};
use killer_ui::status::StatusView;
use killer_ui::target::TargetView;
use killer_ui::window::{Desktop, Rect, WindowId};
use killer_ui::xdat_paint_html::{
    self, FrameLayout, NPC_FRAME_HEIGHT, NPC_TITLE_SYSSTRING, NPC_VIEWER_SIZE, NPC_WND_BACK, align_width,
    content_height, from_document, layout_frame, npc_content_rect, npc_viewer_position,
};
use killer_ui::xdat_paint_tabs::{SCROLL_DOWN_BTN, SCROLL_THUMB_BOTTOM, SCROLL_THUMB_CENTER, SCROLL_THUMB_TOP, SCROLL_UP_BTN};
use killer_ui::xdat_view::{
    self, BarPoint, BuffCell, Cell, Data, FRAME_BACK_LEFT, FRAME_BACK_MID, FRAME_BACK_RIGHT, FRAME_CLOSE_BTN, FRAME_EXPAND_BTN,
    FRAME_EXPAND_ON_BTN, Layout,
    MinimapState, State, TOWN_MAP_GROUP, TownMap,
};
use killer_world::World;
use crate::interlude_script::{CustomTooltip, DrawItemType};
use crate::interlude_script::slide_show;
use crate::interlude_script::tree_view::{self, TreePress, TreeThumb};
use crate::interlude_script::vm_host_controls::{ControlState, TreeState};
use l2_xdat::{Alignment, Anchor, Kind, TextAlign, TextureLayer, Window, Xdat};
use std::collections::HashMap;

pub const XDAT_FILE: &str = "interface.xdat";
pub const SCRIPT_FILE: &str = "interface.u";
pub const OPTION_FILE: &str = "Option.ini";
pub const BUFF_BACK: &str = "L2UI.EtcWndBack.AbnormalBack";
pub const DEBUFF_BACK: &str = "L2UI_CH3.Debuff";
pub const BUFFS_PER_ROW: usize = 12;
pub const BUFF_ICONS: &str = "StatusIcon";
pub const SILENT_SONG_DANCE: [i32; 30] = [
    276, 273, 365, 275, 274, 271, 272, 310, 264, 265, 266, 267, 268, 269, 349, 270, 304, 305, 306, 308, 363, 364, 529, 277,
    307, 309, 311, 366, 530, 915,
];
pub const SILENT_DEBUFFS: [i32; 57] = [
    28, 92, 101, 102, 105, 115, 129, 1069, 1083, 1160, 1164, 1167, 1168, 1184, 1201, 1206, 1222, 1223, 1224, 100, 95, 96, 120,
    223, 1092, 1095, 1096, 1097, 1099, 1100, 1101, 1102, 1107, 1208, 1209, 18, 48, 65, 84, 97, 98, 103, 106, 107, 116, 122, 127,
    260, 279, 281, 1042, 1049, 1064, 1071, 1072, 1074, 1104,
];

pub const SYSSTRING_FILE: &str = "sysstring-e.dat";
pub const NATIVE_HTML: [WindowId; 2] = [WindowId::NPC_HTML, WindowId::ITEM_HTML];
const NATIVE_TEXTURES: [&str; 12] = [
    NPC_WND_BACK,
    FRAME_BACK_LEFT,
    FRAME_BACK_MID,
    FRAME_BACK_RIGHT,
    FRAME_CLOSE_BTN,
    FRAME_EXPAND_BTN,
    FRAME_EXPAND_ON_BTN,
    SCROLL_UP_BTN,
    SCROLL_DOWN_BTN,
    SCROLL_THUMB_TOP,
    SCROLL_THUMB_CENTER,
    SCROLL_THUMB_BOTTOM,
];

fn own_sysstrings(client: &Client) -> HashMap<u32, String> {
    let path = killer_assets::client::client_file(client.root(), "system", SYSSTRING_FILE);
    let Ok(raw) = killer_platform::fs::read(&path) else { return HashMap::new() };
    let Ok(body) = l2_crypto::decrypt(&raw, &path) else { return HashMap::new() };
    l2_dat::sysstring::read(&body).map(|rows| rows.into_iter().map(|row| (row.id, row.text)).collect()).unwrap_or_default()
}

pub const ZONE_FILE: &str = "zonename-e.dat";

pub const FONT_PACKAGE: &str = "L2Font";
pub const FONT_PACKAGE_LOCALIZED: &str = "L2Font-e";

fn font_package(client: &mut Client, bank: &mut TextureBank, probe: &str) -> &'static str {
    if client.catalog().package_status(FONT_PACKAGE_LOCALIZED) == l2_catalog::PackageStatus::Missing {
        return FONT_PACKAGE;
    }
    let name = format!("{FONT_PACKAGE_LOCALIZED}.{probe}");
    bank.texture(client.catalog(), &name);
    if bank.texture_available(&name) == Some(true) { FONT_PACKAGE_LOCALIZED } else { FONT_PACKAGE }
}

fn own_town_maps(client: &Client, font_package: &str) -> HashMap<u32, TownMap> {
    let path = killer_assets::client::client_file(client.root(), "system", ZONE_FILE);
    let Ok(raw) = killer_platform::fs::read(&path) else { return HashMap::new() };
    let Ok(body) = l2_crypto::decrypt(&raw, &path) else { return HashMap::new() };
    l2_dat::zonename::read_interlude(&body)
        .map(|zones| {
            zones
                .into_iter()
                .filter(|(_, info)| !info.texture.is_empty())
                .map(|(zone, info)| {
                    (
                        zone.id,
                        TownMap {
                            texture: format!("{font_package}.{TOWN_MAP_GROUP}.{}", info.texture),
                            origin: (info.values[2], info.values[3]),
                            size: (info.values[4], info.values[5]),
                            scale: info.scale,
                        },
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn buff_size(script: Script, option: i32) -> i32 {
    match (script, option) {
        (Script::Stock, 0) => 24,
        (Script::Stock, 1) => 20,
        (Script::Stock, 2) => 16,
        (Script::Stock, _) => 0,
        (Script::Silent, 0) => 28,
        (Script::Silent, 1) => 26,
        (Script::Silent, 2) => 24,
        (Script::Silent, 3) => 22,
        (Script::Silent, 4) => 20,
        (Script::Silent, 5) => 18,
        (Script::Silent, 6) => 16,
        (Script::Silent, _) => 0,
    }
}
pub const NAME_DEFAULT_COLOR: Argb = Argb(0xFFDCDCDC);
pub const CLOSE_BUTTON: &str = "BtnClose";
pub const TITLE: &str = "Title";
pub const ITEM_COUNT: &str = "ItemCount";
pub const ADENA_TEXT: &str = "AdenaText";
pub const QUEST_ITEMS: &str = "QuestItem";
pub const ITEM_GRIDS: [&str; 5] = ["InventoryItem", "EquipmentItem", "SuppliesItem", "CraftingItem", QUEST_ITEMS];
pub const PAPERDOLL: [(&str, i32); 14] = [
    ("EquipItem_Underwear", 0),
    ("EquipItem_Head", 1),
    ("EquipItem_Hair", 3),
    ("EquipItem_Neck", 4),
    ("EquipItem_RHand", 5),
    ("EquipItem_Chest", 6),
    ("EquipItem_LHand", 7),
    ("EquipItem_REar", 8),
    ("EquipItem_LEar", 9),
    ("EquipItem_Gloves", 10),
    ("EquipItem_Legs", 11),
    ("EquipItem_Feet", 12),
    ("EquipItem_RFinger", 13),
    ("EquipItem_LFinger", 14),
];

pub const WINDOWS: [(WindowId, &str); 11] = [
    (WindowId::ABNORMAL_STATUS, "AbnormalStatusWnd"),
    (WindowId::RADAR, "NPHRN_MiniMapWnd_NEW"),
    (WindowId::RADAR, "RadarContainerWnd"),
    (WindowId::INVENTORY, "InventoryWnd"),
    (WindowId::STATUS, "StatusWnd"),
    (WindowId::TARGET, "TargetStatusWnd"),
    (WindowId::PARTY_STATUS, "PartyWnd"),
    (WindowId::MENU, "MenuWnd"),
    (WindowId::MAIN, "MainWnd"),
    (WindowId::CHAT, "ChatWnd"),
    (WindowId::SYSTEM_MSG, "SystemMsgWnd"),
];

pub const NESTED: [(WindowId, &str, &str, &str); 1] =
    [(WindowId::SHORTCUT, "ShortcutWnd", "ShortcutWndHorizontal", "ShortcutWndVertical")];
pub const SHORTCUT_SLOT: &str = "Shortcut";
pub const PAGE_TEXT: &str = "PageNumTextBox";
pub const CHAT_INPUT: &str = "ChatEditBox";
pub const PARTY_MATCH_BUTTON: &str = "PartyMatchingBtn";
pub const SYSTEM_MENU_BUTTON: &str = "BtnSystemMenu";
pub const CHAT_TABS: &str = "ChatTabCtrl";
pub const CHAT_WINDOWS: [&str; 5] = ["NormalChat", "TradeChat", "PartyChat", "ClanChat", "AllyChat"];
pub const SYSTEM_MSG_LIST: &str = "SystemMsgList";
pub const CHAT_SCROLL_BAR_STOCK: (i32, i32, i32) = (5, 10, -25);
pub const CHAT_SCROLL_BAR_SILENT: (i32, i32, i32) = (5, 10, -30);
pub const CHAT_TRANSPARENT_ALPHA: [i32; 5] = [255, 200, 150, 80, 0];
pub const CHAT_TRANSPARENT_CTRLS: [&str; 7] = [
    "ChatWnd.ChatWndHeadTex",
    "ChatWnd.ChatWndBodyTex",
    "ChatWnd.ChatWndBottomTex",
    "ChatWnd.ChatWndBottomTex1",
    "SystemMsgWnd.BackTexture",
    "SystemMsgWnd.ChatWndHeadTex",
    "SystemMsgWnd.ChatWndBottomTex2",
];
/// Above the ids of the windows of the desktop.
const SCRIPT_WINDOW_IDS: u32 = 0x1_0000;
/// The pages of the character window. The status page is painted here, the others by the native window, which has the same
/// frame, tabs and place for a page and takes the presses.
pub const MAIN_TARGETS: [&str; 5] = ["DetailStatusWnd", "MagicSkillWnd", "ActionWnd", "ClanWnd", "QuestTreeWnd"];
const STATUS_PAGE: &str = MAIN_TARGETS[0];
/// Script windows that stay shut, because a native window answers the same packet or key and does more: it paints the items in its
/// cells, follows links, and sends what a press on a flashing button asks for.
const NATIVE_WINDOWS: [&str; 25] = [
    "RecipeBookWnd",
    "RecipeManufactureWnd",
    "RecipeTreeWnd",
    "RecipeShopWnd",
    "RecipeBuyListWnd",
    "RecipeBuyManufactureWnd",
    "TradeWnd",
    "TutorialViewerWnd",
    "TutorialBtnWnd",
    "QuestBtnWnd",
    "MailBtnWnd",
    "TownMapWnd",
    "PartyMatchWnd",
    "PartyMatchMakeRoomWnd",
    "PartyMatchRoomWnd",
    "UnionWnd",
    "UnionDetailWnd",
    // the menu that the key opens too, and what its buttons open
    "SystemMenuWnd",
    "BoardWnd",
    "HelpHtmlWnd",
    "MacroListWnd",
    "MacroEditWnd",
    "MacroInfoWnd",
    "OptionWnd",
    "UserPetitionWnd",
];
/// The list of dyes or drawn symbols and the card of one: with the Interlude HUD the script windows stand in for the native ones.
pub const HENNA_WINDOWS: [&str; 2] = ["HennaListWnd", "HennaInfoWnd"];
/// `EMoveType` and `EEnvType` of the scripts.
const MOVE_SLOW: i32 = 1;
const MOVE_FAST: i32 = 2;
const ENVIRONMENT_GROUND: i32 = 1;
const ENVIRONMENT_WATER: i32 = 2;
pub const PARTY_MEMBER: &str = "PartyStatusWnd";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Close,
    Minimize,
    Expand,
    Tab(String, usize),
    Cell(String, usize),
    Button(String),
    /// A press on the bar of a list.
    Scroll,
    /// A press in the input line of the chat, with the left of its text in the window.
    ChatInput(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    Stock,
    Silent,
}

impl Script {
    pub fn detect(client: &Client) -> Script {
        let path = killer_assets::client::client_file(client.root(), "system", SCRIPT_FILE);
        match killer_platform::fs::read(&path).ok().and_then(|raw| l2_crypto::detect(&raw).ok()) {
            Some(l2_crypto::Scheme::FfEdFaCe) => Script::Silent,
            _ => Script::Stock,
        }
    }
}

pub struct GenericWindow {
    pub name: String,
    pub layout: Layout,
    pub rect: Rect,
    pub grip: Rect,
    pub placed: bool,
    /// `killer_ui::window::Window::rearrange_scale`.
    rearrange_scale: (u32, u32),
    /// Where on the screen its script put it.
    anchor: Option<Anchor>,
}

pub const EVENT_RAID_RECORD: i32 = 120;

/// The parameters of [`EVENT_RAID_RECORD`]. The guide window lists every raid boss when it comes, also without points.
pub fn raid_record_param(record: &l2_net::game::interlude::RaidRecord) -> String {
    let mut param = format!("RaidRank={} SeasonPoint={} Count={}", record.rank, record.season_points, record.bosses.len());
    for (i, boss) in record.bosses.iter().enumerate() {
        param += &format!(" MonsterID{i}={} CurrentPoint{i}={} TotalPoint{i}={}", boss.npc_id, boss.season, boss.total);
    }
    param
}

/// The clan page of the main window, and the window that slides out beside it.
pub const CLAN_WINDOW: &str = "ClanWnd";
pub const CLAN_DRAWER: &str = "ClanDrawerWnd";
/// Script windows without a native one: in every HUD their script shows, fills and hides them.
pub const SCRIPT_ONLY_WINDOWS: [&str; 19] = [
    CLAN_WINDOW,
    CLAN_DRAWER,
    "InviteClanPopWnd",
    "DuelManager",
    REFINERY_WINDOW,
    UNREFINERY_WINDOW,
    DIALOG_WINDOW,
    PC_CAFE_WINDOW,
    COUPON_WINDOW,
    ZONE_SCRIPT,
    ZONE_TEXT_WINDOW,
    SCREEN_MESSAGE_SCRIPT,
    "OnScreenMessageWnd2",
    "OnScreenMessageWnd3",
    "OnScreenMessageWnd4",
    "OnScreenMessageWnd5",
    "OnScreenMessageWnd6",
    "OnScreenMessageWnd7",
    "OnScreenMessageWnd8",
];
/// The first of the eight places of a screen message; its script writes in all of them.
pub const SCREEN_MESSAGE_SCRIPT: &str = "OnScreenMessageWnd1";
/// The scripts whose timers run.
const TIMED_SCRIPTS: [&str; 2] = [SCREEN_MESSAGE_SCRIPT, slide_show::WINDOW];
/// The points of the PC cafe event, below the radar while the event lasts.
pub const PC_CAFE_WINDOW: &str = "PCCafeEventWnd";
/// Takes the number of a PC cafe coupon, in five parts.
pub const COUPON_WINDOW: &str = "CouponEventWnd";
/// Writes the kind of the zone below the radar when it changes.
pub const ZONE_SCRIPT: &str = "RadarWnd";
const ZONE_TEXT_WINDOW: &str = "movingtext";
/// Augments a weapon.
pub const REFINERY_WINDOW: &str = "RefineryWnd";
/// Takes the augmentation away.
pub const UNREFINERY_WINDOW: &str = "UnrefineryWnd";
/// The one window in which all scripts ask something.
pub const DIALOG_WINDOW: &str = "DialogBox";
/// The scripts fade a text by a step at each frame of the client; here a frame has a fixed length.
const SCRIPT_FRAME: f32 = 1.0 / 60.0;
const LONGEST_SCRIPT_PAUSE: f32 = 0.25;

fn is_screen_message(window: &str) -> bool {
    window.starts_with("OnScreenMessageWnd")
}

/// Windows that only tell something: no mouse takes hold of them.
fn is_notice(window: &str) -> bool {
    is_screen_message(window) || matches!(window, ZONE_SCRIPT | ZONE_TEXT_WINDOW)
}

/// The pictures of an `AnimTexture`, one after the other.
struct Animation {
    frames: Vec<String>,
    seconds: f32,
}

impl Animation {
    fn load(client: &mut Client, file: &str) -> Self {
        let material = client.catalog().material(file);
        let texture = material.as_ref().and_then(|material| material.first_texture()).filter(|texture| texture.animated());
        let mut frames = vec![file.to_string()];
        frames.extend(texture.iter().flat_map(|texture| texture.frames.iter().cloned()));
        let seconds = texture.map_or(0.0, |texture| frames.len() as f32 / texture.rate);
        Self { frames, seconds }
    }

    fn frame(&self, passed: f32) -> &str {
        let index = if self.seconds > 0.0 { (passed / self.seconds * self.frames.len() as f32) as usize } else { 0 };
        &self.frames[index % self.frames.len()]
    }
}

fn alignment(name: &str) -> Alignment {
    match name {
        "TopCenter" => Alignment::TopCenter,
        "TopRight" => Alignment::TopRight,
        "CenterLeft" => Alignment::CenterLeft,
        "CenterCenter" => Alignment::Center,
        "CenterRight" => Alignment::CenterRight,
        "BottomLeft" => Alignment::BottomLeft,
        "BottomCenter" => Alignment::BottomCenter,
        "BottomRight" => Alignment::BottomRight,
        _ => Alignment::TopLeft,
    }
}

pub const DRAWER_SLIDE_SECONDS: f32 = 0.2;
pub const DRAWER_CLOSE_BUTTON: &str = "CloseButton";

pub struct Drawer {
    pub name: String,
    pub opened: killer_platform::time::Instant,
    pub closing: Option<killer_platform::time::Instant>,
    pub edge: i32,
}

pub struct InterludeUi {
    pub drawers: Vec<Drawer>,
    /// Script windows that a native window opens beside itself in the classic HUD (the party matching waiting list).
    pub extra_visible: Vec<String>,
    /// The window whose icon is under the held mouse button.
    icon_held: Option<String>,
    /// The candidate the Rm. Invite button of the waiting list asked to invite: name and level (the native popup that
    /// makes the room takes it from here).
    pub invite_request: Option<(String, i32)>,
    /// The edit box of a script window that has the keyboard: its whole name (`Window.Control`).
    pub edit_focus: Option<String>,
    /// The focused edit box has all its text selected (a click selects it; the next key replaces it).
    pub edit_input: killer_ui::chat::TextInput,
    /// The pointer is dragging a selection inside the focused edit box.
    pub edit_drag: bool,
    /// The places of the chat list and of the list of system messages.
    chat_scroll: TailScroll,
    system_scroll: TailScroll,
    /// Screen x where the text of the focused edit box starts.
    pub edit_text_x: i32,
    script: Script,
    pub generic: Vec<GenericWindow>,
    pub generic_drag: Option<(usize, i32, i32)>,
    /// A list control's scroll thumb being dragged.
    pub list_drag: Option<ListDrag>,
    pub tree_drag: Option<TreeDrag>,
    /// The combo box that shows its lines.
    pub combo: Option<OpenCombo>,
    buff_size: i32,
    sysstrings: HashMap<u32, String>,
    town_maps: HashMap<u32, TownMap>,
    pub town_zoom: bool,
    song_dance_row: bool,
    system_msg_shown: bool,
    chat_alpha: Option<i32>,
    font_package: &'static str,
    positions: Vec<(WindowId, (i32, i32))>,
    xdat: Xdat,
    nested: Vec<(WindowId, Window)>,
    layouts: Vec<(WindowId, Layout)>,
    status_page: Option<Layout>,
    /// What the status page on the screen shows.
    status_page_of: Option<StatusPageOf>,
    /// The clan and the alliance of the player for which the script of the chat set its tabs.
    chat_tabs_of: Option<(i32, i32)>,
    missing: Vec<String>,
    pub saved: Vec<(WindowId, Rect, Rect, bool)>,
    pub state: State,
    pub enabled: bool,
    /// Seconds since the last frame of the screen message script.
    script_frame: f32,
    script_clock: Option<killer_platform::time::Instant>,
    /// The timers of [`TIMED_SCRIPTS`]: window, id, period and the time of the next call.
    script_timers: Vec<(String, i32, i32, killer_platform::time::Instant)>,
    /// By the name of the control in the overlay.
    animations: HashMap<String, Animation>,
    pub runtime: crate::interlude_script::runtime::Runtime,
}

pub fn textures_of(window: &Window) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |name: &str| {
        if !name.is_empty() && !name.eq_ignore_ascii_case("undefined") && !out.iter().any(|known| known == name) {
            out.push(name.to_string());
        }
    };
    for node in window.nodes() {
        match &node.kind {
            Kind::Texture(texture) => push(&texture.file),
            Kind::Button(button) => {
                push(&button.normal_tex);
                push(&button.pushed_tex);
                push(&button.highlight_tex);
            }
            Kind::EffectButton(button) => {
                push(&button.normal_tex);
                push(&button.pushed_tex);
                push(&button.highlight_tex);
            }
            Kind::Tab(tab) => {
                for element in &tab.tabs {
                    push(&element.normal_tex);
                    push(&element.pushed_tex);
                }
            }
            Kind::StatusBar(bar) => {
                push(&bar.fore_texture);
                push(&bar.back_texture);
            }
            Kind::BarCtrl(bar) => {
                push(&bar.fore_texture);
                push(&bar.back_texture);
            }
            Kind::Progress(progress) => {
                push(&progress.back_texture);
                push(&progress.bar_texture);
            }
            Kind::CheckBox(check) => {
                push(&check.check_texture);
                push(&check.uncheck_texture);
            }
            _ => {}
        }
    }
    out
}

pub fn register_system_packages(client: &mut Client, textures: &[String]) {
    let mut packages: Vec<&str> = textures.iter().filter_map(|name| name.split('.').next()).collect();
    packages.sort_unstable();
    packages.dedup();
    for package in packages {
        if client.catalog().package_status(package) != l2_catalog::PackageStatus::Missing {
            continue;
        }
        let path = killer_assets::client::client_file(client.root(), "system", &format!("{package}.u"));
        if path.is_file() {
            log::info!("interface.xdat: package {package} registered from system/{package}.u");
            client.catalog().register_package(package, &path);
        }
    }
}

fn grip_of(window: &Window, layout: &Layout) -> Rect {
    if let Some(frame) = xdat_view::frame_grip(window, layout.size) {
        return frame;
    }
    let body = layout.placed.iter().find(|placed| {
        placed.rect.x == 0
            && placed.rect.y > 0
            && matches!(xdat_view::node_at(window, &placed.path).map(|node| &node.kind), Some(Kind::Texture(texture)) if texture.layer == TextureLayer::Background)
    });
    Rect::new(0, 0, layout.size.0, body.map_or(killer_ui::frame::TITLE_HEIGHT, |placed| placed.rect.y))
}

fn entry<'a>(
    xdat: &'a Xdat,
    nested: &'a [(WindowId, Window)],
    layouts: &'a [(WindowId, Layout)],
    id: WindowId,
) -> Option<(&'a Window, &'a Layout)> {
    let (_, layout) = layouts.iter().find(|(known, _)| *known == id)?;
    let window = nested
        .iter()
        .find(|(known, _)| *known == id)
        .map(|(_, window)| window)
        .or_else(|| xdat.window(&layout.window))?;
    Some((window, layout))
}

impl InterludeUi {
    pub fn load(
        client: &mut Client,
        bank: &mut TextureBank,
        vertical_shortcut: bool,
        info: &killer_ui::ini::WindowsInfo,
        font: &BitmapFont,
    ) -> Result<InterludeUi, String> {
        let body = client.read_system_file(XDAT_FILE).map_err(|error| error.to_string())?;
        let mut xdat = l2_xdat::read(&body).map_err(|error| error.to_string())?;
        for window in &mut xdat.windows {
            xdat_view::resolve_extends(window);
        }
        let script = Script::detect(client);
        log::info!("interface.u: script {script:?}");
        let option = client.read_system_text(OPTION_FILE).map(|text| killer_ui::ini::parse_ini(&text)).ok();
        let buff_size = buff_size(script, option.as_ref().and_then(|ini| ini.int("Custom", "AbnormalSize")).unwrap_or(0));
        let song_dance_row = option.as_ref().and_then(|ini| ini.bool("Custom", "checkAbSongDance")).unwrap_or(false);
        let system_msg_shown = option.as_ref().and_then(|ini| ini.bool("Game", "SystemMsgWnd")).unwrap_or(false);
        let chat_alpha = match script {
            Script::Silent => option
                .as_ref()
                .and_then(|ini| ini.int("Custom", "ChatTransparent"))
                .and_then(|level| usize::try_from(level).ok())
                .and_then(|level| CHAT_TRANSPARENT_ALPHA.get(level).copied()),
            Script::Stock => None,
        };
        let sysstrings = own_sysstrings(client);
        let language = client.client_language().code;
        let mut runtime = match crate::interlude_script::runtime::Runtime::load_packages(&killer_assets::client::client_folder(client.root(), "system")) {
            Ok(vm) => {
                let scripted: Vec<(String, String)> = xdat
                    .windows
                    .iter()
                    .filter(|window| !window.script.is_empty() && !window.script.eq_ignore_ascii_case("undefined"))
                    .map(|window| {
                        // the client prefers the class of its language: the slides with an English text and voice
                        let localized = format!("{}_{language}", window.script);
                        let known = vm.class_by_name(&localized).is_some();
                        (window.base.name.clone(), if known { localized } else { window.script.clone() })
                    })
                    .collect();
                let runtime = crate::interlude_script::runtime::Runtime::from_vm(vm, &scripted);
                log::info!("interface.u: {} scripts instantiated by the interpreter ({} errors)", scripted.len() - runtime.errors.len(), runtime.errors.len());
                for error in &runtime.errors {
                    log::warn!("interface.u: {error}");
                }
                runtime
            }
            Err(error) => {
                log::warn!("interface.u: the interpreter is not available ({error}); using the scripts ported by hand");
                crate::interlude_script::runtime::Runtime::standard()
            }
        };
        runtime.host.sysstrings = sysstrings.clone();
        runtime.host.font = Some(font.clone());
        runtime.host.load_data(client);
        runtime.host.options = client.read_system_text(OPTION_FILE).map(|text| killer_ui::ini::parse_ini(&text)).ok();
        for (_, name) in WINDOWS {
            if let Some(window) = xdat.window(name) {
                runtime.host.initial_shown.insert(name.to_string(), window.hidden == 0);
            }
        }
        for window in &xdat.windows {
            for node in window.nodes() {
                if let l2_xdat::Kind::ListCtrl(ctrl) = &node.kind {
                    let spec = killer_ui::xdat_paint_lists::ListCtrlSpec::from_xdat(ctrl);
                    runtime
                        .host
                        .controls
                        .list_limits
                        .insert(format!("{}.{}", window.base.name, node.base.name), (spec.max_row, spec.show_row));
                }
            }
        }
        let world_map_package = font_package(client, bank, &format!("{}1", xdat_view::world_map_prefix()));
        let town_probe = own_town_maps(client, FONT_PACKAGE).values().next().map(|town| town.texture.trim_start_matches("L2Font.").to_string());
        let town_package = town_probe.map_or(FONT_PACKAGE, |probe| font_package(client, bank, &probe));
        let town_maps = own_town_maps(client, town_package);
        log::info!("interface: world map in {world_map_package}, town maps in {town_package}");
        let font_package = world_map_package;
        log::info!("interface: {} sysstrings of the client itself", sysstrings.len());
        let mut positions = Vec::new();
        let mut layouts = Vec::new();
        let mut missing = Vec::new();
        let nested: Vec<(WindowId, &Window)> = NESTED
            .iter()
            .filter_map(|(id, top, horizontal, vertical)| {
                let name = if vertical_shortcut { vertical } else { horizontal };
                let node = xdat.window(top)?.children.iter().find(|node| node.base.name == *name)?;
                match &node.kind {
                    Kind::Window(window) => Some((*id, window.as_ref())),
                    _ => None,
                }
            })
            .collect();
        let windows = WINDOWS
            .iter()
            .map(|(id, name)| (*id, xdat.window(name), *name))
            .chain(nested.iter().map(|(id, window)| (*id, Some(*window), window.base.name.as_str())));
        for (id, window, name) in windows {
            let Some(window) = window else {
                log::warn!("interface.xdat: no window {name}");
                continue;
            };
            if window.base.size.as_ref().is_none_or(|size| size.width <= 0 || size.height <= 0) {
                log::info!("interface.xdat: {name} has no fixed size; the C4 window stays");
                continue;
            }
            let textures = textures_of(window);
            register_system_packages(client, &textures);
            for file in textures {
                bank.texture(client.catalog(), &file);
                if bank.texture_available(&file) == Some(false) {
                    log::warn!("interface.xdat: {name} uses the texture {file}, which this client does not have");
                    missing.push(file);
                }
            }
            let saved = info.saved(name);
            let xdat_size = window.base.size.as_ref().map_or((0, 0), |size| (size.width, size.height));
            let layout = xdat_view::layout_sized(window, xdat_view::saved_size(window, xdat_size, saved.size));
            if let Some(position) = saved.position.filter(|_| window.save_position == 1) {
                positions.push((id, position));
            }
            if !layout.unsupported.is_empty() {
                log::info!(
                    "interface.xdat: {name} uses {:?}, which has no painter yet; the C4 window stays",
                    layout.unsupported
                );
                continue;
            }
            log::info!(
                "interface.xdat: {name} {}x{} with {} controls",
                layout.size.0,
                layout.size.1,
                layout.placed.len()
            );
            layouts.push((id, layout));
        }
        let native: Vec<String> = NATIVE_TEXTURES.iter().map(|name| name.to_string()).collect();
        register_system_packages(client, &native);
        for file in native {
            bank.texture(client.catalog(), &file);
            if bank.texture_available(&file) == Some(false) {
                log::warn!("NPC window: texture {file} does not exist in this client");
                missing.push(file);
            }
        }
        if let Some(window) = xdat.window(slide_show::WINDOW) {
            name_controls(&mut runtime.host.control_names, window, &xdat_view::layout(window));
            runtime.host.window_fades.extend(slide_show::fades(window));
            // looked up only: the pictures are large and most players never see them
            missing.extend(textures_of(window).into_iter().filter(|file| client.catalog().object_class(file).is_none()));
        }
        let mut generic = Vec::new();
        let reserved: Vec<&str> = WINDOWS
            .iter()
            .map(|(_, name)| *name)
            .chain(MAIN_TARGETS.into_iter().filter(|name| *name != CLAN_WINDOW))
            .chain(NATIVE_WINDOWS)
            .chain(NESTED.iter().map(|(_, top, _, _)| *top))
            .collect();
        for window in &xdat.windows {
            let name = window.base.name.as_str();
            if reserved.contains(&name) || window.base.size.as_ref().is_none_or(|size| size.width <= 0 || size.height <= 0) {
                continue;
            }
            let textures = textures_of(window);
            register_system_packages(client, &textures);
            for file in textures {
                bank.texture(client.catalog(), &file);
                if bank.texture_available(&file) == Some(false) {
                    missing.push(file);
                }
            }
            let saved = info.saved(name);
            let xdat_size = window.base.size.as_ref().map_or((0, 0), |size| (size.width, size.height));
            let layout = xdat_view::layout_sized(window, xdat_view::saved_size(window, xdat_size, saved.size));
            let (w, h) = layout.size;
            let rect = match saved.position.filter(|_| window.save_position == 1) {
                Some((x, y)) => Rect::new(x, y, w, h),
                None => Rect::new(-1, -1, w, h),
            };
            let placed = rect.x >= 0;
            let grip = grip_of(window, &layout);
            generic.push(GenericWindow { name: name.to_string(), layout, rect, grip, placed, rearrange_scale: (0, 0), anchor: None });
        }
        log::info!("interface.xdat: {} generic windows ready for scripts", generic.len());
        // the sorts keep the order of the file; the page of the main window lies below the windows
        generic.sort_by_key(|entry: &GenericWindow| xdat.window(&entry.name).is_some_and(|window| window.base.always_on_top > 0));
        generic.sort_by_key(|entry| entry.name != CLAN_WINDOW);
        let mut animations = HashMap::new();
        for entry in &generic {
            let Some(window) = xdat.window(&entry.name) else { continue };
            name_controls(&mut runtime.host.control_names, window, &entry.layout);
            for part in &entry.layout.placed {
                let key = format!("{}.{}", entry.name, xdat_view::key_of(window, &part.path, &part.name));
                if let Some(Kind::ComboBox(combo)) = xdat_view::node_at(window, &part.path).map(|node| &node.kind)
                    && !combo.values.is_empty()
                {
                    runtime.host.controls.combos.insert(key.clone(), ComboState::from_xdat(combo));
                }
                if let Some(Kind::EditBox(edit)) = xdat_view::node_at(window, &part.path).map(|node| &node.kind)
                    && edit.max_length > 0
                {
                    runtime.host.controls.edits.entry(key.clone()).or_default().max_length = edit.max_length;
                }
                if let Some(Kind::Texture(texture)) = xdat_view::node_at(window, &part.path).map(|node| &node.kind)
                    && texture.anim_tex == 1
                {
                    animations.insert(key, Animation::load(client, &texture.file));
                }
            }
        }
        let status_page = xdat.window(STATUS_PAGE).map(|window| {
            let textures = textures_of(window);
            register_system_packages(client, &textures);
            for file in textures {
                bank.texture(client.catalog(), &file);
                if bank.texture_available(&file) == Some(false) {
                    missing.push(file);
                }
            }
            let layout = xdat_view::layout(window);
            name_controls(&mut runtime.host.control_names, window, &layout);
            layout
        });
        let nested: Vec<(WindowId, Window)> = nested.into_iter().map(|(id, window)| (id, window.clone())).collect();
        Ok(InterludeUi {
            script,
            drawers: Vec::new(),
            extra_visible: Vec::new(),
            icon_held: None,
            invite_request: None,
            edit_focus: None,
            edit_input: Default::default(),
            edit_drag: false,
            chat_scroll: TailScroll::default(),
            system_scroll: TailScroll::default(),
            edit_text_x: 0,
            generic,
            generic_drag: None,
            list_drag: None,
            tree_drag: None,
            combo: None,
            buff_size,
            sysstrings,
            town_maps,
            town_zoom: true,
            song_dance_row,
            system_msg_shown,
            chat_alpha,
            font_package,
            positions,
            xdat,
            nested,
            layouts,
            status_page,
            status_page_of: None,
            chat_tabs_of: None,
            missing,
            saved: Vec::new(),
            state: State::default(),
            enabled: false,
            script_clock: None,
            script_frame: 0.0,
            script_timers: Vec::new(),
            animations,
            runtime,
        })
    }

    pub fn sync(&mut self, world: &World) {
        let host = &mut self.runtime.host;
        host.adena = world.inventory.adena();
        host.carried = world.inventory.items.iter().map(|item| (item.object_id, item.count)).collect();
        host.party_members = world.party.members.iter().map(|member| member.object_id).collect();
        host.party_locations = world
            .party
            .members
            .iter()
            .map(|member| {
                let position = world.party.positions.get(&member.object_id).copied().unwrap_or([0, 0, 0]);
                crate::interlude_script::Vector { x: position[0] as f32, y: position[1] as f32, z: position[2] as f32 }
            })
            .collect();
        for member in &world.party.members {
            host.users.insert(
                member.object_id,
                crate::interlude_script::UserInfo {
                    id: member.object_id,
                    name: member.name.clone(),
                    level: member.level,
                    class_id: member.class_id,
                    cur_hp: member.hp,
                    max_hp: member.max_hp,
                    cur_mp: member.mp,
                    max_mp: member.max_mp,
                    cur_cp: member.cp,
                    max_cp: member.max_cp,
                    ..Default::default()
                },
            );
        }
        host.target = world.target_entity().map(|entity| crate::interlude_script::UserInfo {
            id: entity.object_id,
            name: entity.name.clone(),
            cur_hp: entity.hp.map_or(0, |hp| hp.0),
            max_hp: entity.hp.map_or(0, |hp| hp.1),
            cur_mp: entity.mp.map_or(0, |mp| mp.0),
            max_mp: entity.mp.map_or(0, |mp| mp.1),
            clan_id: entity.clan_id,
            user_rank: entity.pledge_class,
            npc: !matches!(entity.kind, killer_world::EntityKind::Player { .. }),
            class_id: match entity.kind {
                killer_world::EntityKind::Player { class_id, .. } => class_id,
                killer_world::EntityKind::Npc { npc_id, .. } => npc_id,
                killer_world::EntityKind::Item { .. } => 0,
            },
            can_be_attacked: matches!(entity.kind, killer_world::EntityKind::Npc { attackable: true, .. }),
            pet: world.pet.as_ref().is_some_and(|pet| pet.info.object_id == entity.object_id),
            loc: crate::interlude_script::Vector { x: entity.position.x, y: entity.position.y, z: entity.position.z },
            ..Default::default()
        });
        for clan_id in world.target_entity().map(|entity| entity.clan_id).into_iter().chain(world.me.as_ref().map(|me| me.clan_id)) {
            if clan_id > 0
                && let Some(name) = world.pledge_name(clan_id)
            {
                let entry = host.clans.entry(clan_id).or_default();
                entry.name = name.to_string();
                entry.alliance_name = world.ally_name(clan_id).unwrap_or_default().to_string();
                let record = world.pledges.get(&clan_id);
                entry.crest_texture = record
                    .filter(|record| world.pledge_window.crests.contains_key(&record.crest_id))
                    .map(|record| crate::ui2d::crest_texture(record.crest_id));
                entry.alliance_crest_texture = record
                    .filter(|record| world.pledge_window.ally_crests.contains_key(&record.ally_crest_id))
                    .map(|record| crate::ui2d::ally_crest_texture(record.ally_crest_id));
            }
        }
        host.player = world.me.as_ref().map(|me| player_info(world, me));
        host.player_move_type = world.me.as_ref().map_or(0, |me| if me.running { MOVE_FAST } else { MOVE_SLOW });
        host.player_environment = world.me.as_ref().map_or(0, |me| if me.swimming { ENVIRONMENT_WATER } else { ENVIRONMENT_GROUND });
    }

    /// The script of the status page is no window of its own here: it runs when the page opens and when the player changes.
    pub fn refresh_status_page(&mut self, world: &World, open: bool) {
        let host = &self.runtime.host;
        let page = host.player.as_ref().filter(|_| open).map(|player| StatusPageOf {
            player: crate::interlude_script::UserInfo { loc: Default::default(), ..player.clone() },
            clan: host.clans.get(&player.clan_id).cloned(),
            movement: (host.player_move_type, host.player_environment),
            symbols: world.henna.info.clone(),
        });
        if page == self.status_page_of {
            return;
        }
        if self.status_page_of.is_none() {
            self.runtime.show(STATUS_PAGE);
        } else if page.is_some() {
            self.runtime.event(crate::interlude_script::events::EVENT_USER_INFO, "");
        }
        self.status_page_of = page;
    }

    /// The script of the chat switches the tabs of the clan and of the alliance on and off.
    pub fn refresh_chat_tabs(&mut self) {
        let player = self.runtime.host.player.as_ref().map(|player| (player.clan_id, player.alliance_id));
        if player != self.chat_tabs_of {
            self.runtime.event(crate::interlude_script::events::EVENT_PARTY_COUNT_CHAT, "");
            self.chat_tabs_of = player;
        }
    }

    pub fn script_event(&mut self, event_id: i32, param: &str) -> Vec<crate::interlude_script::host_impl::HostEvent> {
        self.deliver(event_id, param);
        self.drain()
    }

    /// The option of the game page that turns every challenge to a duel down.
    pub fn refuses_duels(&self) -> bool {
        use crate::interlude_script::UiApi;
        self.runtime.host.get_option_bool("Game", "IsRejectingDuel")
    }

    /// The windows that hear `event_id` and have no native one.
    pub fn script_only_hears(&self, event_id: i32) -> bool {
        self.runtime.host.events.listeners(event_id).iter().any(|name| SCRIPT_ONLY_WINDOWS.contains(&name.as_str()))
    }

    /// The slides are laid out anew when the size of the screen changes.
    pub fn set_screen(&mut self, size: (i32, i32)) {
        if std::mem::replace(&mut self.runtime.host.screen, size) != size && self.slide_show().is_some() {
            let param = format!("NewWidth={} NewHeight={}", size.0, size.1);
            self.runtime.event(crate::interlude_script::events::EVENT_RESOLUTION_CHANGED, &param);
        }
    }

    /// The voice of the slides while they are on the screen.
    pub fn slide_show(&self) -> Option<&str> {
        let host = &self.runtime.host;
        host.slide_voice.as_deref().filter(|_| host.ui_state == slide_show::UI_STATE)
    }

    pub fn paint_slide_show(&self, list: &mut DrawList) {
        if let Some(window) = self.xdat.window(slide_show::WINDOW) {
            slide_show::paint(list, window, &self.runtime.host.overlay, self.runtime.host.screen, &self.missing);
        }
    }

    /// Runs the scripts that hear an event. A script window without a native one measures its parts and sizes itself.
    pub fn deliver(&mut self, event_id: i32, param: &str) {
        let sizes_itself = self.script_only_hears(event_id);
        if sizes_itself {
            self.measure_script_windows();
        }
        self.runtime.event(event_id, param);
        if sizes_itself {
            self.settle_script_windows();
        }
    }

    /// Takes over what the scripts asked of their windows: the size, the place on the screen and the keyboard.
    fn settle_script_windows(&mut self) {
        let host = &mut self.runtime.host;
        for entry in self.generic.iter_mut().filter(|entry| SCRIPT_ONLY_WINDOWS.contains(&entry.name.as_str())) {
            if let Some(&size) = host.overlay.sizes.get(&entry.name)
                && size != entry.layout.size
                && let Some(window) = self.xdat.window(&entry.name)
            {
                entry.layout = xdat_view::layout_sized(window, size);
                entry.grip = grip_of(window, &entry.layout);
                (entry.rect.w, entry.rect.h) = size;
            }
            if host.overlay.anchors.get(&entry.name).is_some_and(|(window, ..)| window.is_empty())
                && let Some((_, relative, own, x, y)) = host.overlay.anchors.remove(&entry.name)
            {
                entry.anchor = Some(Anchor { parent: alignment(&own), this: alignment(&relative), ctrl: String::new(), x, y });
                entry.placed = false;
            }
        }
        if let Some(name) = host.focus.take_if(|name| host.controls.edits.contains_key(name))
            && host.control_name(&name).is_some()
        {
            self.edit_focus = Some(name);
        }
        let shown = |window: &str| host.overlay.shown.get(window).copied().unwrap_or(false);
        if let Some(name) = &self.edit_focus {
            let text = host.controls.edit(name).map(|edit| edit.text.as_str()).unwrap_or_default();
            if !shown(name.split('.').next().unwrap_or(name)) {
                self.edit_focus = None;
            } else if self.edit_input.text != text {
                self.edit_input = killer_ui::chat::TextInput::new(text);
            }
        }
        // the question goes away with the window that asked it
        if shown(DIALOG_WINDOW)
            && !shown(REFINERY_WINDOW)
            && self.runtime.script_text(DIALOG_WINDOW, "m_strTargetScript").is_some_and(|name| name.ends_with(REFINERY_WINDOW))
        {
            self.runtime.click(DIALOG_WINDOW, "CancelButton");
            self.edit_focus = None;
        }
    }

    /// Runs what the scripts left to do, and returns what is for the rest of the client.
    /// A script asks for the keyboard in `OnShow`.
    pub fn drain(&mut self) -> Vec<crate::interlude_script::host_impl::HostEvent> {
        self.take_script_timers(self.script_clock.unwrap_or_else(killer_platform::time::Instant::now));
        let pending = self.runtime.drain();
        if pending.iter().any(|event| matches!(event, crate::interlude_script::host_impl::HostEvent::ShowWindow(_))) {
            self.settle_script_windows();
        }
        pending
    }

    /// Lets the scripts hear that the player wrote in an edit box.
    pub fn tell_edit_changes(&mut self) {
        self.measure_script_windows();
        self.runtime.tell_edit_changes();
        self.settle_script_windows();
    }

    pub fn close(&mut self, name: &str) {
        self.runtime.host.overlay.shown.insert(name.to_string(), false);
        self.runtime.hide(name);
    }

    /// The answer came after the player closed the window that asked. Its script would go on, and not open again later.
    pub fn answer_is_late(&self, event_id: i32) -> bool {
        use crate::interlude_script::events::{EVENT_VARIATION_CANCEL_ITEM, EVENT_VARIATION_CANCELLED, EVENT_VARIATION_MADE, EVENT_VARIATION_TARGET};
        let window = match event_id {
            EVENT_VARIATION_TARGET..=EVENT_VARIATION_MADE => REFINERY_WINDOW,
            EVENT_VARIATION_CANCEL_ITEM..=EVENT_VARIATION_CANCELLED => UNREFINERY_WINDOW,
            _ => return false,
        };
        !self.runtime.host.overlay.shown.get(window).copied().unwrap_or(false)
    }

    /// Presses the button that closes the window, so that its script starts anew the next time.
    pub fn close_augmentation(&mut self) {
        for (window, button) in [(DIALOG_WINDOW, "CancelButton"), (REFINERY_WINDOW, "btnClose"), (UNREFINERY_WINDOW, "btnClose")] {
            if self.runtime.host.overlay.shown.get(window).copied().unwrap_or(false) {
                self.runtime.click(window, button);
            }
        }
        self.runtime.host.queue.retain(|event| !matches!(event, crate::interlude_script::host_impl::HostEvent::Sound(_)));
        self.settle_script_windows();
    }

    /// An item of the inventory was let go at a point of the screen over a script window.
    pub fn drop_item(&mut self, index: usize, x: i32, y: i32, item: &l2_net::game::InventoryItem) {
        let Some(entry) = self.generic.get(index) else { return };
        let Some(window) = self.xdat.window(&entry.name) else { return };
        let state = State::default();
        let Some(hit) = self.shown_layout(window, entry).hit(window, &state, x - entry.rect.x, y - entry.rect.y).filter(|hit| hit.class == "ItemWindow").cloned() else {
            return;
        };
        let known = u32::try_from(item.item_id).ok().and_then(|id| self.runtime.host.item_info_of(id)).unwrap_or_default();
        let [first, second] = l2_dat::optiondata::options(item.augmentation);
        let info = crate::interlude_script::ItemInfo {
            server_id: item.object_id,
            class_id: item.item_id,
            item_num: item.count,
            enchanted: i32::from(item.enchant),
            equipped: item.equipped,
            refinery_op1: first as i32,
            refinery_op2: second as i32,
            ..known
        };
        let name = entry.name.clone();
        self.measure_script_windows();
        self.runtime.drop_item(&name, &hit.name, &info, x, y);
        self.settle_script_windows();
    }

    /// The class of the chosen member of the clan page, when a point of the screen is over the member.
    pub fn clan_member_class_at(&self, desktop: &Desktop, x: i32, y: i32) -> Option<i32> {
        use killer_ui::xdat_paint_lists::{LIST_ROW_HEIGHT, ListCtrlSpec};
        let entry = &self.generic[self.generic_at(desktop, x, y).filter(|_| self.open_combo().is_none())?];
        let window = self.xdat.window(&entry.name).filter(|_| entry.name == CLAN_WINDOW)?;
        let hit = entry.layout.hit_list(window, &self.state, x - entry.rect.x, y - entry.rect.y)?;
        let Kind::ListCtrl(ctrl) = &xdat_view::node_at(window, &hit.path)?.kind else { return None };
        let list = self.runtime.host.controls.list_ctrls.get(&self.script_key(CLAN_WINDOW, &hit.name))?;
        let line = y - entry.rect.y - hit.rect.y - ListCtrlSpec::from_xdat(ctrl).header_height + 1;
        let row = list.top + usize::try_from(line).ok()? / LIST_ROW_HEIGHT as usize;
        list.records.get(row).filter(|_| list.selected == Some(row))?.cells.get(2)?.text.parse().ok()
    }

    /// The object id of the item in the slot of a script window at a point of the screen.
    pub fn generic_item_at(&self, desktop: &Desktop, x: i32, y: i32) -> Option<i32> {
        let entry = &self.generic[self.generic_at(desktop, x, y)?];
        let window = self.xdat.window(&entry.name)?;
        let layout = self.shown_layout(window, entry);
        let hit = layout.hit(window, &self.state, x - entry.rect.x, y - entry.rect.y).filter(|hit| hit.class == "ItemWindow")?;
        let key = format!("{}.{}", entry.name, xdat_view::key_of(window, &hit.path, &hit.name));
        self.runtime.host.controls.item_window(&key)?.get(0).map(|item| item.server_id)
    }

    /// Without what the script of the window hides: the mouse does not find it.
    fn shown_layout(&self, window: &Window, entry: &GenericWindow) -> Layout {
        let mut layout = entry.layout.clone();
        let hidden = |part: &xdat_view::Placed| {
            let key = format!("{}.{}", entry.name, xdat_view::key_of(window, &part.path, &part.name));
            self.runtime.host.overlay.shown.get(&key) == Some(&false)
        };
        let hidden: Vec<Vec<usize>> = layout.placed.iter().filter(|part| hidden(part)).map(|part| part.path.clone()).collect();
        layout.placed.retain(|part| !hidden.iter().any(|path| part.path.starts_with(path)));
        layout
    }

    /// The gauges and the moving pictures of the windows on the screen. Their scripts go on when one is at its end.
    fn advance_script_clocks(&mut self, seconds: f32) {
        let host = &mut self.runtime.host;
        let shown = |key: &str| host.overlay.shown.get(key.split('.').next().unwrap_or(key)).copied().unwrap_or(false);
        let mut times_up = Vec::new();
        for (key, progress) in host.controls.progress.iter_mut().filter(|(key, progress)| progress.running && shown(key)) {
            progress.pos += seconds * 1000.0;
            if progress.pos >= progress.time as f32 {
                progress.pos = progress.time as f32;
                progress.running = false;
                times_up.push(key.clone());
            }
        }
        let mut played = Vec::new();
        for (key, anim) in host.controls.anims.iter_mut().filter(|(key, anim)| anim.playing && !anim.paused && shown(key)) {
            let Some(animation) = self.animations.get(key) else { continue };
            anim.passed += seconds;
            let rounds = anim.loop_count.unwrap_or(0).max(0) as f32;
            if rounds > 0.0 && anim.passed >= animation.seconds * rounds {
                anim.playing = false;
                played.push(key.clone());
            }
        }
        for (key, anim) in host.controls.anims.iter().filter(|(_, anim)| anim.playing) {
            if let Some(animation) = self.animations.get(key) {
                host.overlay.textures.insert(key.clone(), animation.frame(anim.passed).to_string());
            }
        }
        if times_up.is_empty() && played.is_empty() {
            return;
        }
        self.measure_script_windows();
        for key in times_up {
            if let Some((window, _)) = key.split_once('.') {
                self.runtime.progress_time_up(window, leaf(&key));
            }
        }
        for key in played {
            if let Some((window, _)) = key.split_once('.') {
                self.runtime.texture_anim_end(window, &key);
            }
        }
        self.settle_script_windows();
    }

    fn screen_message_shown(&self) -> bool {
        self.runtime.host.overlay.shown.iter().any(|(name, shown)| *shown && is_screen_message(name) && !name.contains('.'))
    }

    fn zone_text_shown(&self) -> bool {
        self.runtime.host.overlay.shown.get(ZONE_TEXT_WINDOW).is_some_and(|shown| *shown)
    }

    /// Lets the scripts take their texts away. Their counters would not fit the next text if this one were only hidden.
    pub fn finish_script_frames(&mut self, mut now: killer_platform::time::Instant) {
        for _ in 0..16 {
            if self.script_timers.is_empty() && !self.screen_message_shown() && !self.zone_text_shown() {
                break;
            }
            now = self.script_timers.iter().map(|(.., due)| *due).fold(now, |last, due| last.max(due)) + std::time::Duration::from_secs_f32(LONGEST_SCRIPT_PAUSE);
            self.advance_script_frames(now);
        }
        self.script_clock = None;
    }

    /// Both scripts count their fades in frames, and the one of the screen messages the time of a message with a timer, which goes on until
    /// the script ends it.
    pub fn advance_script_frames(&mut self, now: killer_platform::time::Instant) {
        let since = self.script_clock.replace(now).map_or(0.0, |last| now.saturating_duration_since(last).as_secs_f32());
        self.runtime.host.overlay.advance(since);
        self.advance_script_clocks(since);
        for index in 0..self.script_timers.len() {
            let Some((window, id, period, due)) = self.script_timers.get_mut(index) else { break };
            if now >= *due {
                *due = now + std::time::Duration::from_millis(u64::try_from(*period).unwrap_or(0));
                self.runtime.timer(window, *id);
            }
        }
        self.script_frame += since.min(LONGEST_SCRIPT_PAUSE);
        while self.script_frame >= SCRIPT_FRAME {
            self.script_frame -= SCRIPT_FRAME;
            if self.screen_message_shown() {
                self.runtime.tick_window(SCREEN_MESSAGE_SCRIPT);
            }
            if self.zone_text_shown() {
                self.runtime.tick_window(ZONE_SCRIPT);
            }
        }
        self.take_script_timers(now);
    }

    fn take_script_timers(&mut self, now: killer_platform::time::Instant) {
        use crate::interlude_script::host_impl::HostEvent;
        let timers = &mut self.script_timers;
        self.runtime.host.queue.retain(|event| {
            let (HostEvent::SetTimer(window, id, _) | HostEvent::KillTimer(window, id)) = event else { return true };
            if !TIMED_SCRIPTS.contains(&window.as_str()) {
                return true;
            }
            timers.retain(|(owner, known, ..)| owner != window || known != id);
            if let HostEvent::SetTimer(.., period) = event {
                let due = now + std::time::Duration::from_millis(u64::try_from(*period).unwrap_or(0));
                timers.push((window.clone(), *id, *period, due));
            }
            false
        });
    }

    /// `GetRect` answers from here: the window on the screen and the windows inside it, where `Move` took them.
    fn measure_script_windows(&mut self) {
        let crate::interlude_script::host::Overlay { rects, offsets, .. } = &mut self.runtime.host.overlay;
        for entry in self.generic.iter().filter(|entry| SCRIPT_ONLY_WINDOWS.contains(&entry.name.as_str())) {
            let script_rect = |rect: Rect| crate::interlude_script::Rect { x: rect.x, y: rect.y, width: rect.w, height: rect.h };
            rects.insert(entry.name.clone(), script_rect(entry.rect));
            for part in entry.layout.placed.iter().filter(|part| part.class == "Window") {
                let name = format!("{}.{}", entry.name, part.name);
                let (x, y) = offsets.get(&name).copied().unwrap_or_default();
                rects.insert(name, script_rect(part.rect.offset(entry.rect.x + x, entry.rect.y + y)));
            }
        }
    }

    pub fn script_load(&mut self, visible: &[WindowId]) -> Vec<crate::interlude_script::host_impl::HostEvent> {
        self.runtime.load();
        let names: Vec<String> = WINDOWS
            .iter()
            .filter(|(id, _)| visible.contains(id))
            .map(|(_, name)| name.to_string())
            .collect();
        for name in names {
            self.runtime.show(&name);
        }
        self.drain()
    }

    pub fn html_window(id: WindowId) -> bool {
        NATIVE_HTML.contains(&id)
    }

    pub fn handles(&self, id: WindowId) -> bool {
        Self::html_window(id) || self.layouts.iter().any(|(known, _)| *known == id)
    }

    pub fn ids(&self) -> Vec<WindowId> {
        self.layouts.iter().map(|(id, _)| *id).chain(NATIVE_HTML).collect()
    }

    pub fn starts_hidden(&self, id: WindowId) -> Option<bool> {
        if Self::html_window(id) {
            return Some(true);
        }
        if id == WindowId::SYSTEM_MSG {
            return Some(!self.system_msg_shown);
        }
        entry(&self.xdat, &self.nested, &self.layouts, id).map(|(window, _)| window.hidden != 0)
    }

    pub fn size(&self, id: WindowId) -> Option<(i32, i32)> {
        if Self::html_window(id) {
            return Some(NPC_VIEWER_SIZE);
        }
        entry(&self.xdat, &self.nested, &self.layouts, id).map(|(_, layout)| layout.size)
    }

    /// The position saved for `id`, in the size the saved layout belongs to.
    pub fn saved_position(&self, id: WindowId) -> Option<(i32, i32)> {
        self.positions.iter().find(|(known, _)| *known == id).map(|(_, position)| *position)
    }

    pub fn position(&self, id: WindowId, viewport: (i32, i32), rect_of: &dyn Fn(WindowId) -> Option<Rect>) -> Option<(i32, i32)> {
        if let Some((_, position)) = self.positions.iter().find(|(known, _)| *known == id) {
            return Some(*position);
        }
        if Self::html_window(id) {
            return Some(npc_viewer_position(viewport.1));
        }
        let (window, layout) = entry(&self.xdat, &self.nested, &self.layouts, id)?;
        let screen = Rect::new(0, 0, viewport.0, viewport.1);
        let reference = window
            .base
            .anchor
            .as_ref()
            .filter(|anchor| !anchor.ctrl.is_empty())
            .and_then(|anchor| self.id_of(&anchor.ctrl))
            .and_then(rect_of)
            .unwrap_or(screen);
        Some(xdat_view::place(window.base.anchor.as_ref(), reference, layout.size))
    }

    pub fn id_of(&self, name: &str) -> Option<WindowId> {
        WINDOWS.iter().find(|(_, known)| *known == name).map(|(id, _)| *id)
    }

    fn has_texture(&self, file: &str) -> bool {
        !self.missing.iter().any(|known| known.eq_ignore_ascii_case(file))
    }

    pub fn html_title(&self, id: WindowId, fallback: &str) -> String {
        if id == WindowId::NPC_HTML
            && let Some(title) = self.sysstrings.get(&NPC_TITLE_SYSSTRING)
        {
            return title.clone();
        }
        fallback.to_string()
    }

    pub fn html_frame(body: &[killer_ui::html::Node], font: &BitmapFont) -> FrameLayout {
        let content = npc_content_rect(NPC_VIEWER_SIZE);
        layout_frame(&from_document(body), align_width(content.w), font)
    }

    pub fn html_scroll_limit(body: &[killer_ui::html::Node], font: &BitmapFont) -> i32 {
        let content = npc_content_rect(NPC_VIEWER_SIZE);
        (content_height(&Self::html_frame(body, font)) - content.h).max(0)
    }

    /// Gives the window the size of its icons and of the bar in front of them, as its script does.
    pub fn fit_abnormal(&mut self, abnormal: &AbnormalView) -> (i32, i32) {
        let rows = buff_rows(self.script, self.song_dance_row, abnormal);
        let (width, height) = xdat_view::status_icon_size(&rows, self.buff_size, &|name| self.has_texture(name));
        let size = (width + crate::interlude_script::abnormal_status_wnd::STATUS_ICON_FRAME_SIZE, height);
        if let Some((_, layout)) = self.layouts.iter_mut().find(|(id, _)| *id == WindowId::ABNORMAL_STATUS) {
            layout.size = size;
        }
        size
    }

    /// The buff under the point (`x`, `y`) of `AbnormalStatusWnd`.
    pub fn abnormal_hit(&self, abnormal: &AbnormalView, x: i32, y: i32) -> Option<AbnormalHit> {
        let (_, layout) = entry(&self.xdat, &self.nested, &self.layouts, WindowId::ABNORMAL_STATUS)?;
        let icons = layout.placed.iter().find(|placed| placed.name == BUFF_ICONS)?.rect;
        let rows = buff_rows(self.script, self.song_dance_row, abnormal);
        let (row, column) = xdat_view::status_icon_at(&rows, self.buff_size, &|name| self.has_texture(name), x - icons.x, y - icons.y)?;
        Some(buff_entries(self.script, self.song_dance_row, abnormal)[row][column].1)
    }

    pub fn html_close_button() -> Rect {
        xdat_view::frame_close_button_rect(NPC_VIEWER_SIZE)
    }

    pub fn html_link_at(body: &[killer_ui::html::Node], scroll: i32, x: i32, y: i32, font: &BitmapFont) -> Option<String> {
        let content = npc_content_rect(NPC_VIEWER_SIZE);
        if !content.contains(x, y) {
            return None;
        }
        xdat_paint_html::link_at(&Self::html_frame(body, font), font, x - content.x, y - content.y + scroll).map(str::to_string)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint_html(
        &self,
        list: &mut DrawList,
        x: i32,
        y: i32,
        title: &str,
        body: &[killer_ui::html::Node],
        scroll: i32,
        font: &BitmapFont,
        alpha: f32,
    ) {
        let has_texture = |name: &str| self.has_texture(name);
        let rect = Rect::new(x, y, NPC_VIEWER_SIZE.0, NPC_VIEWER_SIZE.1);
        let start = list.quads.len();
        if has_texture(NPC_WND_BACK) {
            xdat_paint_html::paint_npc_back(list, rect, NPC_WND_BACK, alpha);
        }
        list.clip_from(start, rect);
        xdat_view::paint_frame_bar(list, &has_texture, Rect::new(x, y, rect.w, NPC_FRAME_HEIGHT), 0, false, Some(title), font, alpha);
        xdat_view::paint_frame_button(list, &has_texture, Self::html_close_button().offset(x, y), FRAME_CLOSE_BTN, alpha);
        let content = npc_content_rect(NPC_VIEWER_SIZE).offset(x, y);
        let frame = Self::html_frame(body, font);
        xdat_paint_html::paint_viewer(list, font, content, None, (0, 0), -scroll, &frame, alpha);
        let total = content_height(&frame);
        if total > content.h {
            xdat_view::paint_scroll_bar(list, &has_texture, content, total, content.h, scroll, alpha);
        }
    }

    pub fn grip(&self, id: WindowId) -> Option<Rect> {
        if Self::html_window(id) {
            return Some(Rect::new(0, 0, NPC_VIEWER_SIZE.0, NPC_FRAME_HEIGHT));
        }
        let (window, layout) = entry(&self.xdat, &self.nested, &self.layouts, id)?;
        Some(grip_of(window, layout))
    }

    /// The new height and grip of the window whose expand button was clicked.
    pub fn expand(&mut self, id: WindowId) -> Option<(i32, Rect)> {
        let window = self.xdat.window(self.name_of(id)?)?;
        let (_, layout) = self.layouts.iter_mut().find(|(known, _)| *known == id)?;
        switch_height(&mut self.runtime, window, layout);
        Some((layout.size.1, grip_of(window, layout)))
    }

    pub fn name_of(&self, id: WindowId) -> Option<&'static str> {
        WINDOWS.iter().find(|(known, _)| *known == id).map(|(_, name)| *name)
    }

    pub fn click(&mut self, window: &str, button: &str) -> Vec<crate::interlude_script::host_impl::HostEvent> {
        self.runtime.click(window, button);
        self.drain()
    }

    /// Script windows keep their place in the free space of a new screen size, as the windows of the desktop do.
    pub fn rearrange_generic(&mut self, old: (i32, i32), new: (i32, i32)) {
        for entry in self.generic.iter_mut().filter(|entry| entry.placed) {
            killer_ui::window::rearrange_alone(&mut entry.rect, &mut entry.rearrange_scale, old, new);
        }
    }

    pub fn place_generic(&mut self, viewport: (i32, i32)) {
        let screen = Rect::new(0, 0, viewport.0, viewport.1);
        for index in 0..self.generic.len() {
            // nothing drags a notice: it follows the size of the screen
            if self.generic[index].placed && !is_notice(&self.generic[index].name) {
                continue;
            }
            let Some(window) = self.xdat.window(&self.generic[index].name) else { continue };
            let size = self.generic[index].layout.size;
            let entry = &mut self.generic[index];
            let (x, y) = xdat_view::place(entry.anchor.as_ref().or(window.base.anchor.as_ref()), screen, size);
            entry.rect.x = x;
            entry.rect.y = y;
            entry.placed = true;
        }
        if self.open_combo().is_none() {
            self.combo = None;
        }
    }

    pub fn glue_drawer(&mut self, name: &str, owner: Option<Rect>, now: killer_platform::time::Instant) {
        let shown = self.runtime.host.overlay.shown.get(name).copied().unwrap_or(false);
        let known = self.drawers.iter().position(|drawer| drawer.name == name);
        let mut drawer = known.map(|index| self.drawers.remove(index));
        let Some(owner) = owner else {
            if shown {
                self.runtime.host.overlay.shown.insert(name.to_string(), false);
                if drawer.as_ref().is_none_or(|drawer| drawer.closing.is_none()) {
                    self.runtime.hide(name);
                }
            }
            return;
        };
        if !shown {
            // hidden by its script: stays on screen while it slides back in
            let Some(open) = drawer.as_mut().filter(|drawer| drawer.closing.is_none()) else { return };
            open.closing = Some(now);
            self.runtime.host.overlay.shown.insert(name.to_string(), true);
        }
        let mut drawer = drawer.unwrap_or(Drawer { name: name.to_string(), opened: now, closing: None, edge: 0 });
        let since = |from: killer_platform::time::Instant| (now.saturating_duration_since(from).as_secs_f32() / DRAWER_SLIDE_SECONDS).min(1.0);
        let out = since(drawer.opened);
        let progress = match drawer.closing {
            Some(closing) => out.min(1.0 - since(closing)),
            None => out,
        };
        if drawer.closing.is_some() && progress <= 0.0 {
            self.runtime.host.overlay.shown.insert(name.to_string(), false);
            return;
        }
        let Some(entry) = self.generic.iter_mut().find(|entry| entry.name == name) else { return };
        drawer.edge = owner.x + owner.w;
        entry.rect.x = drawer.edge - entry.rect.w + (entry.rect.w as f32 * progress) as i32;
        entry.rect.y = owner.y;
        entry.placed = true;
        self.drawers.push(drawer);
    }

    fn drawer(&self, name: &str) -> Option<&Drawer> {
        self.drawers.iter().find(|drawer| drawer.name == name)
    }

    /// The main window shows its clan page, or not: the window of the clan script takes the place of the page.
    pub fn place_clan_page(&mut self, main: Option<Rect>, world: &World) {
        let Some(page) = self.xdat.window(CLAN_WINDOW) else { return };
        let Some(entry) = self.generic.iter_mut().find(|entry| entry.name == CLAN_WINDOW) else { return };
        if let Some(main) = main {
            let (left, top) = page_place(page, &entry.layout);
            (entry.rect.x, entry.rect.y) = (main.x + left, main.y + top);
            entry.placed = true;
        }
        let shown = self.runtime.host.overlay.shown.get(CLAN_WINDOW).copied().unwrap_or(false);
        if shown == main.is_some() {
            return;
        }
        self.runtime.load();
        self.runtime.host.overlay.shown.insert(CLAN_WINDOW.to_string(), !shown);
        if shown {
            self.runtime.hide(CLAN_WINDOW);
        } else {
            self.sync(world);
            self.runtime.show(CLAN_WINDOW);
        }
    }

    pub fn has_clan_page(&self) -> bool {
        self.runtime.is_vm() && self.generic.iter().any(|entry| entry.name == CLAN_WINDOW)
    }

    pub fn has_henna_windows(&self) -> bool {
        let known = |name: &&str| self.generic.iter().any(|entry| entry.name == *name);
        self.enabled && self.runtime.is_vm() && HENNA_WINDOWS.iter().all(known)
    }

    pub fn generic_shown(&self, index: usize) -> bool {
        self.generic.get(index).is_some_and(|entry| {
            entry.placed
                && (self.enabled || SCRIPT_ONLY_WINDOWS.contains(&entry.name.as_str()) || self.drawer(&entry.name).is_some() || self.extra_visible.contains(&entry.name))
                && self.runtime.host.overlay.shown.get(&entry.name).copied().unwrap_or(false)
        })
    }

    pub fn scripts_on_screen(&self) -> bool {
        let shown = |name: &&str| self.runtime.host.overlay.shown.get(*name).copied().unwrap_or(false);
        self.enabled || !self.drawers.is_empty() || !self.extra_visible.is_empty() || SCRIPT_ONLY_WINDOWS.iter().any(shown)
    }

    /// Shows a script window beside `owner` (its right edge, same top) in the classic HUD, and lets its script know.
    pub fn show_beside(&mut self, name: &str, owner: Rect) {
        self.runtime.load();
        if !self.extra_visible.iter().any(|known| known == name) {
            self.extra_visible.push(name.to_string());
        }
        self.place_beside(name, owner);
        self.runtime.host.overlay.shown.insert(name.to_string(), true);
        self.runtime.show(name);
    }

    /// Puts a script window against the right edge of `owner`, level with its top.
    pub fn place_beside(&mut self, name: &str, owner: Rect) {
        if let Some(entry) = self.generic.iter_mut().find(|entry| entry.name == name) {
            entry.rect.x = owner.x + owner.w;
            entry.rect.y = owner.y;
            entry.placed = true;
        }
    }

    pub fn hide_extra(&mut self, name: &str) {
        self.extra_visible.retain(|known| known != name);
        self.runtime.host.overlay.shown.insert(name.to_string(), false);
        self.runtime.hide(name);
    }

    /// The combo box that shows its lines, with their place on the screen and their texts.
    fn open_combo(&self) -> Option<(&OpenCombo, Rect, Vec<String>)> {
        let combo = self.combo.as_ref()?;
        let entry = self.generic.get(combo.window).filter(|_| self.generic_shown(combo.window))?;
        let layout = self.shown_layout(self.xdat.window(&entry.name)?, entry);
        let part = layout.placed.iter().find(|part| part.path == combo.path)?;
        let sysstring = |id: i32| self.sysstrings.get(&u32::try_from(id).ok()?).cloned();
        let (lines, _) = self.runtime.host.controls.combo_items(&combo.name, &sysstring)?;
        let place = part.rect.offset(entry.rect.x, entry.rect.y);
        Some((combo, killer_ui::xdat_paint_lists::combo_lines_rect(place, lines.len()), lines))
    }

    /// Puts a window away behind its icon (`NWindow.dll` 0x1001de60). Its script may choose another picture first.
    pub fn minimize(&mut self, name: &str, (x, y): (i32, i32)) {
        use crate::interlude_script::UiApi;
        self.runtime.minimize(name);
        let owner = self.id_of(name).unwrap_or(WindowId(0));
        let Some(window) = self.xdat.window(name) else { return };
        let host = &mut self.runtime.host;
        let (texture, tooltip) = host.controls.icons.get(name).cloned().unwrap_or_else(|| (window.icon_name.clone(), window.tooltip_idx));
        let title = u32::try_from(tooltip).ok().and_then(|index| host.sysstrings.get(&index)).cloned().unwrap_or_default();
        host.play_sound(interface_sound::TABLE[interface_sound::WINDOW_CLOSE]);
        host.hide_window(name);
        let mut icon = IconView::new(owner, texture, title);
        icon.show_at(x.max(0), y, false);
        host.controls.minimized.insert(name.to_string(), icon);
    }

    /// The window whose icon is at a point of the screen.
    pub fn icon_at(&self, x: i32, y: i32) -> Option<&str> {
        self.runtime.host.controls.minimized.iter().rev().find(|(_, icon)| icon.hit(x, y)).map(|(name, _)| name.as_str())
    }

    pub fn press_icon(&mut self, x: i32, y: i32) -> bool {
        self.icon_held = self.icon_at(x, y).map(str::to_string);
        let Some(name) = &self.icon_held else { return false };
        if let Some(icon) = self.runtime.host.controls.minimized.get_mut(name) {
            icon.mouse_down(x, y);
        }
        true
    }

    pub fn move_icons(&mut self, x: i32, y: i32) -> bool {
        let over = self.icon_at(x, y).map(str::to_string);
        for (name, icon) in &mut self.runtime.host.controls.minimized {
            icon.mouse_move(x, y, self.icon_held.as_ref() == Some(name));
            icon.update_drag(x, y);
            icon.hovered = over.as_ref() == Some(name);
        }
        over.is_some() || self.icon_held.is_some()
    }

    /// Lets go of the held icon. If it was not dragged, its window opens where the icon is.
    pub fn release_icon(&mut self, desktop: &mut Desktop) -> bool {
        use crate::interlude_script::UiApi;
        let Some(name) = self.icon_held.take() else { return false };
        let id = self.id_of(&name);
        let host = &mut self.runtime.host;
        let Some(icon) = host.controls.minimized.get_mut(&name) else { return true };
        if icon.mouse_up().is_none() {
            return true;
        }
        let (x, y) = (icon.rect.x, icon.rect.y);
        let rect = match id {
            Some(id) => {
                desktop.bring_to_front(id);
                desktop.window_mut(id).map(|window| &mut window.rect)
            }
            None => self.generic.iter_mut().find(|entry| entry.name == name).map(|entry| &mut entry.rect),
        };
        if let Some(rect) = rect {
            (rect.x, rect.y) = (x, y);
        }
        host.play_sound(interface_sound::TABLE[interface_sound::WINDOW_OPEN]);
        host.show_window(&name);
        true
    }

    /// A window of the HUD that a key has opened meanwhile needs no icon.
    pub fn tick_icons(&mut self, desktop: &Desktop, seconds: f32) {
        let open = |name: &str| WINDOWS.iter().any(|(id, known)| *known == name && desktop.window(*id).is_some_and(|window| window.visible));
        let icons = &mut self.runtime.host.controls.minimized;
        icons.retain(|name, _| !open(name));
        icons.values_mut().for_each(|icon| icon.tick(seconds));
    }

    pub fn paint_icons(&self, list: &mut DrawList, font: &BitmapFont, screen_width: i32) {
        for icon in self.runtime.host.controls.minimized.values() {
            icon.paint(list);
            icon.paint_tooltip(list, font, screen_width);
        }
    }

    pub fn generic_at(&self, desktop: &Desktop, x: i32, y: i32) -> Option<usize> {
        if let Some((combo, lines, _)) = self.open_combo()
            && lines.contains(x, y)
        {
            return Some(combo.window);
        }
        let hidden_part = |entry: &GenericWindow| self.drawer(&entry.name).is_some_and(|drawer| x < drawer.edge);
        let covered = |entry: &GenericWindow| {
            entry.name == CLAN_WINDOW && desktop.window_at(x, y).is_some_and(|window| window != WindowId::MAIN)
        };
        (0..self.generic.len()).rev().find(|index| {
            let entry = &self.generic[*index];
            let hit = self.generic_shown(*index) && !is_notice(&entry.name) && entry.rect.contains(x, y);
            hit && !hidden_part(entry) && !covered(entry)
        })
    }

    /// Drags the selection of the focused edit box to the pointer at screen `x`.
    pub fn edit_drag_to(&mut self, x: i32, font: &BitmapFont) {
        if self.edit_drag {
            self.edit_input.drag_to(x - self.edit_text_x, font);
        }
    }

    pub fn mouse_down_generic(&mut self, index: usize, x: i32, y: i32, double: bool, font: &BitmapFont) {
        let keyboard = self.edit_focus.clone().filter(|name| self.generic.get(index).is_some_and(|entry| entry.name == DIALOG_WINDOW) && name.starts_with(DIALOG_WINDOW));
        self.measure_script_windows();
        self.press_generic(index, x, y, double, font);
        // the number pad writes in the same field as the keyboard
        if self.edit_focus.is_none() {
            self.edit_focus = keyboard;
        }
        self.settle_script_windows();
    }

    fn press_generic(&mut self, index: usize, x: i32, y: i32, double: bool, font: &BitmapFont) {
        let Some(entry) = self.generic.get(index) else { return };
        let name = entry.name.clone();
        let (lx, ly) = (x - entry.rect.x, y - entry.rect.y);
        let line = self.open_combo().filter(|(_, lines, _)| lines.contains(x, y));
        let line = line.map(|(_, lines, _)| combo_line(lines, y));
        let open = self.combo.take();
        if let (Some(combo), Some(line)) = (&open, line) {
            if let Some(state) = self.runtime.host.controls.combos.get_mut(&combo.name) {
                state.selected = Some(line);
            }
            self.runtime.select_combo_line(&name, leaf(&combo.name), line);
            return;
        }
        let Some(window) = self.xdat.window(&name) else { return };
        if xdat_view::frame_expand_button(window).is_some_and(|button| button.contains(lx, ly)) {
            let entry = &mut self.generic[index];
            switch_height(&mut self.runtime, window, &mut entry.layout);
            entry.rect.h = entry.layout.size.1;
            entry.grip = grip_of(window, &entry.layout);
            return;
        }
        if xdat_view::frame_mini_button(window, entry.layout.size).is_some_and(|button| button.contains(lx, ly)) {
            let corner = (entry.rect.x, entry.rect.y);
            self.minimize(&name, corner);
            return;
        }
        if xdat_view::frame_close_button(window, entry.layout.size).is_some_and(|button| button.contains(lx, ly)) {
            self.close(&name);
            return;
        }
        let layout = self.shown_layout(window, entry);
        let hit = layout.hit(window, &self.state, lx, ly).cloned();
        let previous = self.edit_focus.take();
        self.edit_drag = false;
        if hit.is_none()
            && let Some(edit) = layout.hit_edit(window, &self.state, lx, ly).cloned()
        {
            let full = self.script_key(&name, &edit.name);
            if previous.as_deref() == Some(full.as_str()) {
                self.edit_input.press_at(lx - edit.rect.x - xdat_view::EDIT_TEXT_INSET, font, double);
                self.edit_drag = !double;
            } else {
                let text = self.runtime.host.controls.edit(&full).map(|edit| edit.text.clone()).unwrap_or_default();
                self.edit_input = killer_ui::chat::TextInput::new(&text);
                if !text.is_empty() {
                    self.edit_input.anchor = Some(0);
                }
            }
            self.edit_text_x = entry.rect.x + edit.rect.x + xdat_view::EDIT_TEXT_INSET;
            self.edit_focus = Some(full);
            return;
        }
        if hit.is_none()
            && let Some(part) = layout.hit_combo(window, &self.state, lx, ly)
        {
            let key = self.script_key(&name, &xdat_view::key_of(window, &part.path, &part.name));
            let closed = open.is_some_and(|open| open.name == key);
            if closed || self.runtime.host.overlay.disabled.get(&key).copied().unwrap_or(false) {
                return;
            }
            self.combo = Some(OpenCombo { window: index, path: part.path.clone(), name: key });
            return;
        }
        if hit.is_none()
            && let Some(hit) = layout.hit_list(window, &self.state, lx, ly).filter(|hit| hit.class == "TreeCtrl")
        {
            let (rect, names) = (hit.rect, script_list_names(&name, &xdat_view::key_of(window, &hit.path, &hit.name)));
            let Some((tree, state)) = filled_tree(&mut self.runtime.host.controls, &names) else { return };
            match state.press((rect.w, rect.h), lx - rect.x, ly - rect.y, font) {
                Some(TreePress::Node(node)) => {
                    self.runtime.click(&name, &node);
                }
                Some(TreePress::Thumb(thumb)) => self.tree_drag = Some(TreeDrag { window: index, tree, top: rect.y, thumb }),
                None => {}
            }
            return;
        }
        if hit.is_none()
            && let Some(list) = layout.hit_list(window, &self.state, lx, ly).cloned()
            && let Some(node) = xdat_view::node_at(window, &list.path)
            && let Kind::ListCtrl(ctrl) = &node.kind
        {
            let spec = killer_ui::xdat_paint_lists::ListCtrlSpec::from_xdat(ctrl);
            let names = script_list_names(&name, &xdat_view::key_of(window, &list.path, &list.name));
            if let Some(grab) = thumb_grab(&mut self.runtime.host.controls, &names, &spec, list.rect, lx, ly) {
                self.list_drag = Some(ListDrag { window: index, names, spec, rect: list.rect, grab });
                return;
            }
            if list_press(&mut self.runtime.host.controls, &names, &spec, list.rect, lx, ly).is_some() {
                self.runtime.click_list(&name, leaf(&list.name));
                if double {
                    self.runtime.double_click_list(&name, leaf(&list.name));
                }
            }
            return;
        }
        if let Some(hit) = hit
            && let Some(node) = xdat_view::node_at(window, &hit.path)
        {
            match &node.kind {
                Kind::CheckBox(_) => {
                    let key = self.script_key(&name, &xdat_view::key_of(window, &hit.path, &hit.name));
                    let overlay = &mut self.runtime.host.overlay;
                    if !overlay.disabled.get(&key).copied().unwrap_or(false) {
                        let checked = overlay.checks.entry(key).or_default();
                        *checked = !*checked;
                        self.runtime.click_check_box(&name, &hit.name);
                    }
                    return;
                }
                Kind::Button(_) | Kind::EffectButton(_) => {
                    if name == crate::ui_keys::WAITING_LIST_WINDOW && hit.name == INVITE_BUTTON {
                        // the script would open its own room window: the classic HUD makes the room with the native popup
                        self.invite_request = selected_candidate(&self.runtime.host.controls, &name);
                        return;
                    }
                    // a script disables a button by its whole name (the waiting list's Next on its last page)
                    if self.runtime.host.overlay.disabled.get(&self.script_key(&name, &hit.name)).copied().unwrap_or(false) {
                        return;
                    }
                    self.state.pressed = Some(hit.name.clone());
                    self.runtime.click(&name, &hit.name);
                    // the Close button of a window the classic HUD opened beside a native one hides it
                    if hit.name == DRAWER_CLOSE_BUTTON && self.extra_visible.contains(&name) {
                        self.hide_extra(&name);
                        return;
                    }
                    // the Close button of a drawer puts it away whatever its script does
                    let drawer = self.drawer(&name).is_some_and(|drawer| drawer.closing.is_none());
                    if drawer && hit.name == DRAWER_CLOSE_BUTTON && self.runtime.host.overlay.shown.get(&name).copied().unwrap_or(false) {
                        self.runtime.host.overlay.shown.insert(name.clone(), false);
                        self.runtime.hide(&name);
                    }
                    return;
                }
                Kind::Tab(tab) => {
                    let key = xdat_view::key_of(window, &hit.path, &hit.name);
                    if let Some(tab_index) = xdat_view::tab_at(tab, hit.rect, lx, ly)
                        && !tab_disabled(&self.runtime.host.overlay, &name, &key, tab_index)
                    {
                        self.state.select_tab(&hit.name, tab_index);
                        // the script hears a tab press as a button named after the tab and its index
                        self.runtime.click(&name, &format!("{}{tab_index}", hit.name));
                    }
                    return;
                }
                _ => {}
            }
        }
        let glued = name == CLAN_WINDOW || self.drawer(&name).is_some();
        if entry.grip.contains(lx, ly) && !glued {
            self.generic_drag = Some((index, lx, ly));
        }
        self.runtime.press(&name, x, y);
    }

    /// The name under which the overlay keeps a control of a script window.
    fn script_key(&self, window: &str, control: &str) -> String {
        let name = format!("{window}.{control}");
        self.runtime.host.control_name(&name).cloned().unwrap_or(name)
    }

    /// The wheel over a list control of a script window moves its first visible row.
    pub fn wheel_generic(&mut self, index: usize, x: i32, y: i32, ticks: f32, font: &BitmapFont) -> bool {
        let Some(entry) = self.generic.get(index) else { return false };
        let name = entry.name.clone();
        let (lx, ly) = (x - entry.rect.x, y - entry.rect.y);
        let Some(window) = self.xdat.window(&name) else { return false };
        let Some(hit) = entry.layout.hit_list(window, &self.state, lx, ly).cloned() else { return false };
        if hit.class == "TreeCtrl" {
            let names = script_list_names(&name, &xdat_view::key_of(window, &hit.path, &hit.name));
            let Some((_, tree)) = filled_tree(&mut self.runtime.host.controls, &names) else { return false };
            tree.wheel((hit.rect.w, hit.rect.h), ticks.round() as i32, font);
            return true;
        }
        let Some(node) = xdat_view::node_at(window, &hit.path) else { return false };
        let Kind::ListCtrl(ctrl) = &node.kind else { return false };
        let spec = killer_ui::xdat_paint_lists::ListCtrlSpec::from_xdat(ctrl);
        let names = script_list_names(&name, &xdat_view::key_of(window, &hit.path, &hit.name));
        list_wheel(&mut self.runtime.host.controls, &names, &spec, ticks.round() as i32)
    }

    pub fn drag_generic(&mut self, x: i32, y: i32) {
        if let Some(drag) = &self.tree_drag
            && let Some(entry) = self.generic.get(drag.window)
        {
            if let Some(tree) = self.runtime.host.controls.trees.get_mut(&drag.tree) {
                tree.scroll = drag.thumb.scroll(y - entry.rect.y - drag.top);
            }
            return;
        }
        if let Some(drag) = &self.list_drag
            && let Some(entry) = self.generic.get(drag.window)
        {
            thumb_drag(&mut self.runtime.host.controls, &drag.names, &drag.spec, drag.rect, drag.grab, y - entry.rect.y);
            return;
        }
        if let Some((index, dx, dy)) = self.generic_drag
            && let Some(entry) = self.generic.get_mut(index)
        {
            entry.rect.x = x - dx;
            entry.rect.y = y - dy;
        }
    }

    pub fn end_drag_generic(&mut self) {
        self.list_drag = None;
        self.tree_drag = None;
        self.generic_drag = None;
    }

    /// Whether `interface.xdat` wants the width of a window kept.
    pub fn keeps_width(&self, name: &str) -> bool {
        self.xdat.window(name).is_some_and(|window| window.save_size == 1)
    }

    /// The places of the script windows that `interface.xdat` wants kept (`save_position`).
    pub fn saved_places(&self) -> impl Iterator<Item = (&str, Rect)> {
        let kept = |name: &str| self.xdat.window(name).is_some_and(|window| window.save_position == 1);
        self.generic.iter().filter(move |entry| entry.placed && kept(&entry.name)).map(|entry| (entry.name.as_str(), entry.rect))
    }

    /// The id under which `GameUi::button_map` keeps the buttons of a script window.
    pub fn button_owner(index: usize) -> WindowId {
        WindowId(SCRIPT_WINDOW_IDS + index as u32)
    }

    /// Paints the script windows and returns the buttons that they show.
    /// `page`: the clan page, painted with the main window, or all the other script windows.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_generic(
        &self,
        page: bool,
        list: &mut DrawList,
        cursor: (i32, i32),
        world: &World,
        party: &PartyView,
        inventory: &InventoryView,
        shortcut: &ShortcutView,
        abnormal: &AbnormalView,
        minimap: MinimapState,
        chat_lists: &[Vec<ChatEntry>; 5],
        system: &[ChatEntry],
        chat_input: &killer_ui::chat::TextInput,
        chat_focused: bool,
        sysstrings: Option<&HashMap<u32, String>>,
        font: &BitmapFont,
        alpha: f32,
    ) -> Vec<(WindowId, ButtonRegion)> {
        let mut buttons = Vec::new();
        let status = world.me.as_ref().map(|me| StatusView { regen: world.regen_fill.amount, ..crate::ui2d::status_view(me) });
        let mut data = WindowData {
            edit_focus: self.edit_focus.as_deref(),
            edit_input: &self.edit_input,
            script: self.script,
            buff_size: self.buff_size,
            song_dance_row: self.song_dance_row,
            abnormal,
            minimap,
            inventory,
            sysstrings: if self.sysstrings.is_empty() { sysstrings } else { Some(&self.sysstrings) },
            missing: &self.missing,
            status,
            target: None,
            party,
            shortcut,
            chat_lists,
            system,
            chat_tab: self.state.tab(CHAT_TABS),
            chat_alpha: self.chat_alpha,
            overlay: &self.runtime.host.overlay,
            chat_lines: &self.runtime.host.chat_lines,
            controls: &self.runtime.host.controls,
            host: &self.runtime.host,
            font_package: self.font_package,
            chat_scroll: &self.chat_scroll,
            system_scroll: &self.system_scroll,
            chat_input,
            chat_focused,
            window: "",
            scripted: true,
        };
        for index in 0..self.generic.len() {
            let entry = &self.generic[index];
            if !self.generic_shown(index) || page != (entry.name == CLAN_WINDOW) {
                continue;
            }
            let Some(window) = self.xdat.window(&entry.name) else { continue };
            if std::env::var_os("KILLER_UI_TRACE").is_some() {
                log::info!("generic window {} visible at {:?}", entry.name, entry.rect);
            }
            let state = State { cursor: Some((cursor.0 - entry.rect.x, cursor.1 - entry.rect.y)), ..self.state.clone() };
            let (start, first_button) = (list.quads.len(), list.buttons.len());
            data.window = &entry.name;
            let alpha = if window.always_full_alpha == 1 { 1.0 } else { alpha };
            xdat_view::paint(list, window, &entry.layout, entry.rect.x, entry.rect.y, &state, &data, font, alpha);
            // the script fades the whole window, its texts too
            if let Some(faded) = self.runtime.host.overlay.alphas.get(&entry.name) {
                list.quads[start..].iter_mut().for_each(|quad| quad.color[3] *= *faded as f32 / 255.0);
            }
            if let Some(drawer) = self.drawer(&entry.name) {
                let visible = (entry.rect.x + entry.rect.w - drawer.edge).max(0);
                list.clip_from(start, Rect::new(drawer.edge, entry.rect.y, visible, entry.rect.h));
            }
            buttons.extend(list.buttons[first_button..].iter().map(|button| (Self::button_owner(index), *button)));
        }
        if !page
            && let Some((_, place, lines)) = self.open_combo()
        {
            let hovered = place.contains(cursor.0, cursor.1).then(|| combo_line(place, cursor.1));
            let has_texture = |name: &str| data.has_texture(name);
            killer_ui::xdat_paint_lists::paint_combo_lines(
                list,
                place,
                &lines,
                hovered,
                font.line_height as i32,
                &has_texture,
                font,
                alpha,
            );
        }
        buttons
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &self,
        id: WindowId,
        list: &mut DrawList,
        x: i32,
        y: i32,
        cursor: (i32, i32),
        main: &MainWndView,
        world: &World,
        target: Option<&TargetView>,
        party: &PartyView,
        inventory: &InventoryView,
        shortcut: &ShortcutView,
        abnormal: &AbnormalView,
        mut minimap: MinimapState,
        zone_id: Option<u32>,
        chat_lists: &[Vec<ChatEntry>; 5],
        system: &[ChatEntry],
        chat_input: &killer_ui::chat::TextInput,
        chat_focused: bool,
        sysstrings: Option<&HashMap<u32, String>>,
        font: &BitmapFont,
        alpha: f32,
    ) -> bool {
        let page = self.xdat.window(STATUS_PAGE).zip(self.status_page.as_ref()).filter(|_| main.tab == MainTab::Status);
        let painted = if id == WindowId::MAIN { page } else { entry(&self.xdat, &self.nested, &self.layouts, id) };
        let Some((window, layout)) = painted else { return false };
        let (left, top) = if id == WindowId::MAIN { page_place(window, layout) } else { (0, 0) };
        let state = State { cursor: Some((cursor.0 - left, cursor.1 - top)), ..self.state.clone() };
        let status = world.me.as_ref().map(|me| StatusView { regen: world.regen_fill.amount, ..crate::ui2d::status_view(me) });
        let target = target.filter(|_| id == WindowId::TARGET);
        minimap.town = zone_id.and_then(|id| self.town_maps.get(&id).cloned()).filter(|_| self.town_zoom);
        let data = WindowData {
            edit_focus: self.edit_focus.as_deref(),
            edit_input: &self.edit_input,
            script: self.script,
            buff_size: self.buff_size,
            song_dance_row: self.song_dance_row,
            abnormal,
            minimap,
            inventory,
            sysstrings: if self.sysstrings.is_empty() { sysstrings } else { Some(&self.sysstrings) },
            missing: &self.missing,
            status,
            target,
            party,
            shortcut,
            chat_lists,
            system,
            chat_tab: self.state.tab(CHAT_TABS),
            chat_alpha: self.chat_alpha,
            overlay: &self.runtime.host.overlay,
            chat_lines: &self.runtime.host.chat_lines,
            controls: &self.runtime.host.controls,
            host: &self.runtime.host,
            font_package: self.font_package,
            chat_scroll: &self.chat_scroll,
            system_scroll: &self.system_scroll,
            chat_input,
            chat_focused,
            window: &window.base.name,
            scripted: false,
        };
        if id == WindowId::MAIN {
            main.paint_chrome(list, x, y, font, alpha);
        }
        xdat_view::paint(list, window, layout, x + left, y + top, &state, &data, font, alpha);
        true
    }

    pub fn mouse_down(&mut self, id: WindowId, x: i32, y: i32) -> Option<Action> {
        let (window, layout) = entry(&self.xdat, &self.nested, &self.layouts, id)?;
        if xdat_view::frame_close_button(window, layout.size).is_some_and(|button| button.contains(x, y)) {
            return Some(Action::Close);
        }
        if xdat_view::frame_mini_button(window, layout.size).is_some_and(|button| button.contains(x, y)) {
            return Some(Action::Minimize);
        }
        if xdat_view::frame_expand_button(window).is_some_and(|button| button.contains(x, y)) {
            return Some(Action::Expand);
        }
        let Some(hit) = layout.hit(window, &self.state, x, y).cloned() else {
            if let Some(edit) = layout.hit_edit(window, &self.state, x, y).filter(|edit| edit.name == CHAT_INPUT) {
                return Some(Action::ChatInput(edit.rect.x + xdat_view::EDIT_TEXT_INSET));
            }
            let area = self.list_scroll_area(id)?;
            return self.list_scroll(id)?.press(area, x, y).then_some(Action::Scroll);
        };
        let node = xdat_view::node_at(window, &hit.path)?;
        match &node.kind {
            Kind::Button(_) | Kind::EffectButton(_) | Kind::CheckBox(_) => {
                self.state.pressed = Some(hit.name.clone());
                Some(if hit.name == CLOSE_BUTTON { Action::Close } else { Action::Button(hit.name) })
            }
            Kind::Tab(tab) => {
                let index = xdat_view::tab_at(tab, hit.rect, x, y)?;
                let key = xdat_view::key_of(window, &hit.path, &hit.name);
                if tab_disabled(&self.runtime.host.overlay, &window.base.name, &key, index) {
                    return None;
                }
                self.state.select_tab(&hit.name, index);
                if hit.name == CHAT_TABS {
                    self.chat_scroll = TailScroll::default();
                }
                Some(Action::Tab(hit.name, index))
            }
            Kind::ItemWindow(item) => {
                let index = xdat_view::cell_at(item, hit.rect, x, y)?;
                Some(Action::Cell(hit.name, index))
            }
            _ => None,
        }
    }

    pub fn mouse_up(&mut self) {
        self.state.pressed = None;
        self.chat_scroll.release();
        self.system_scroll.release();
    }

    fn list_scroll(&mut self, id: WindowId) -> Option<&mut TailScroll> {
        match id {
            WindowId::CHAT => Some(&mut self.chat_scroll),
            WindowId::SYSTEM_MSG => Some(&mut self.system_scroll),
            _ => None,
        }
    }

    /// The bar of the list that the chat or the window of system messages shows, in the window.
    fn list_scroll_area(&self, id: WindowId) -> Option<Rect> {
        let name = match id {
            WindowId::CHAT => *CHAT_WINDOWS.get(self.state.tab(CHAT_TABS))?,
            WindowId::SYSTEM_MSG => SYSTEM_MSG_LIST,
            _ => return None,
        };
        Some(xdat_view::chat_scroll_area(self.control_rect(id, name)?, chat_scroll_bar(self.script, name)))
    }

    /// The place of a control in its window.
    pub fn control_rect(&self, id: WindowId, name: &str) -> Option<Rect> {
        let (_, layout) = entry(&self.xdat, &self.nested, &self.layouts, id)?;
        layout.placed.iter().find(|placed| placed.name == name).map(|placed| placed.rect)
    }

    /// The wheel over the chat or the system messages.
    pub fn wheel_list(&mut self, id: WindowId, lines: i32) -> bool {
        self.list_scroll(id).inspect(|scroll| scroll.scroll_by(lines)).is_some()
    }

    pub fn drag_list(&mut self, id: WindowId, y: i32) -> bool {
        self.list_scroll_area(id).is_some_and(|area| self.list_scroll(id).is_some_and(|scroll| scroll.drag(area, y)))
    }

    /// The custom tooltip a script set (`SetTooltipCustomType`) on the control under a point of a window.
    pub fn tooltip_at(&self, id: WindowId, x: i32, y: i32, font: &BitmapFont) -> Option<ScriptTooltip> {
        let (window, layout) = entry(&self.xdat, &self.nested, &self.layouts, id)?;
        self.tooltip_in(window, layout, x, y, font)
    }

    /// The same for a script window without a native one, at a point of the screen.
    pub fn generic_tooltip_at(&self, desktop: &Desktop, x: i32, y: i32, font: &BitmapFont) -> Option<ScriptTooltip> {
        let entry = &self.generic[self.generic_at(desktop, x, y)?];
        self.tooltip_in(self.xdat.window(&entry.name)?, &entry.layout, x - entry.rect.x, y - entry.rect.y, font)
    }

    fn tooltip_in(&self, window: &Window, layout: &xdat_view::Layout, x: i32, y: i32, font: &BitmapFont) -> Option<ScriptTooltip> {
        let host = &self.runtime.host;
        layout.placed.iter().rev().filter(|placed| placed.rect.contains(x, y)).find_map(|placed| {
            let mut relative = String::new();
            for end in 1..=placed.path.len() {
                let name = &xdat_view::node_at(window, &placed.path[..end])?.base.name;
                if !relative.is_empty() {
                    relative.push('.');
                }
                relative.push_str(name);
                if host.overlay.hidden(&relative) == Some(true) {
                    return None;
                }
            }
            if host.overlay.texture(&relative).is_some_and(str::is_empty) {
                return None;
            }
            let of_node = || {
                let names = script_list_names(&layout.window, &xdat_view::key_of(window, &placed.path, &placed.name));
                let tree = names.iter().find_map(|name| host.controls.tree(name))?;
                tree.tooltip_at((placed.rect.w, placed.rect.h), x - placed.rect.x, y - placed.rect.y, font)
            };
            let tooltip = host.controls.custom_tooltips.get(&format!("{}.{relative}", layout.window)).or_else(of_node)?;
            self.script_tooltip(tooltip)
        })
    }

    /// `None` for a tooltip without anything to show.
    fn script_tooltip(&self, tooltip: &CustomTooltip) -> Option<ScriptTooltip> {
        let items = tooltip.draw_list.iter().map(|item| {
            let kind = match item.kind {
                DrawItemType::Blank => script_tooltip::Kind::Blank(item.height),
                DrawItemType::Text => {
                    let text = u32::try_from(item.text_id).ok().filter(|id| *id > 0).map(|id| self.sysstrings.get(&id).cloned().unwrap_or_default());
                    let text = text.unwrap_or_else(|| item.text.clone());
                    script_tooltip::Kind::Text { text, color: item.color.unwrap_or(tree_view::UNSET_COLOR), one_line: item.draw_one_line }
                }
                DrawItemType::Texture => {
                    let size = (item.texture_width, item.texture_height);
                    // the scripts of the quest windows name no part of the texture
                    let uv = if item.texture_u_width > 0 { (item.texture_u_width, item.texture_u_height) } else { size };
                    script_tooltip::Kind::Texture { size, uv, texture: item.texture.clone() }
                }
            };
            script_tooltip::Item { kind, offset: (item.offset_x, item.offset_y), line_break: item.line_break }
        });
        let tooltip = ScriptTooltip { minimum_width: tooltip.minimum_width, items: items.collect() };
        let shows = |item: &script_tooltip::Item| match &item.kind {
            script_tooltip::Kind::Blank(_) => false,
            script_tooltip::Kind::Text { text, .. } => !text.is_empty(),
            script_tooltip::Kind::Texture { .. } => true,
        };
        tooltip.items.iter().any(shows).then_some(tooltip)
    }
}

/// The window has its new height before its script hears of the click, as in the client.
fn switch_height(runtime: &mut crate::interlude_script::runtime::Runtime, window: &Window, layout: &mut Layout) {
    let expand = !xdat_view::frame_expanded(window, layout.size);
    let height = if expand { window.expand_exp_height } else { window.expand_org_height };
    *layout = xdat_view::layout_sized(window, (layout.size.0, height));
    runtime.expand_frame(&window.base.name, expand);
}

const STATUS_NAME_ORANGE: Argb = Argb(0xFFE6994D);

pub fn buff_rows(script: Script, song_dance_row: bool, abnormal: &AbnormalView) -> Vec<Vec<BuffCell>> {
    let cells = |row: Vec<(BuffCell, AbnormalHit)>| row.into_iter().map(|(cell, _)| cell).collect();
    buff_entries(script, song_dance_row, abnormal).into_iter().map(cells).collect()
}

/// The rows of icons as the script of the window builds them. The one of the client keeps the order of the server
/// (`HandleAddNormalStatus`); the Silent one puts songs and debuffs in rows of their own. Both end with one row of the
/// short buff (`HandleAddShortStatus`) and the charges, weight and the like (`HandleAddEtcStatus`).
fn buff_entries(script: Script, song_dance_row: bool, abnormal: &AbnormalView) -> Vec<Vec<(BuffCell, AbnormalHit)>> {
    let silent = script == Script::Silent;
    let is_debuff = |buff: &BuffIcon| silent && (buff.debuff || SILENT_DEBUFFS.contains(&buff.skill_id));
    let is_song = |buff: &BuffIcon| silent && song_dance_row && SILENT_SONG_DANCE.contains(&buff.skill_id);
    let cell = |buff: &BuffIcon, back: &str| BuffCell {
        icon: buff.icon.clone().unwrap_or_default(),
        back: back.to_string(),
        remaining: buff.remaining,
        short_item: false,
        etc_item: false,
        debuff: buff.debuff,
        alpha: buff.alpha(),
    };
    let (mut buffs, mut songs, mut debuffs) = (Vec::new(), Vec::new(), Vec::new());
    for (index, buff) in abnormal.buffs.iter().enumerate() {
        let (row, back) = match (is_debuff(buff), is_song(buff)) {
            (true, _) => (&mut debuffs, DEBUFF_BACK),
            (_, true) => (&mut songs, BUFF_BACK),
            _ => (&mut buffs, BUFF_BACK),
        };
        row.push((cell(buff, back), AbnormalHit::Buff(index)));
    }
    let short = abnormal.short_buff.iter().map(|buff| (BuffCell { short_item: true, ..cell(buff, BUFF_BACK) }, AbnormalHit::ShortBuff));
    let etc = abnormal.etc.iter().enumerate().map(|(index, icon)| {
        let buff = BuffIcon { icon: icon.clone(), ..Default::default() };
        (BuffCell { etc_item: true, ..cell(&buff, BUFF_BACK) }, AbnormalHit::Etc(index))
    });
    let last = short.chain(etc).collect();
    let mut rows: Vec<_> = buffs.chunks(BUFFS_PER_ROW).map(<[_]>::to_vec).collect();
    rows.extend([songs, debuffs, last].into_iter().filter(|row| !row.is_empty()));
    rows
}

struct WindowData<'a> {
    edit_focus: Option<&'a str>,
    edit_input: &'a killer_ui::chat::TextInput,
    script: Script,
    buff_size: i32,
    song_dance_row: bool,
    minimap: MinimapState,
    abnormal: &'a AbnormalView,
    inventory: &'a InventoryView,
    sysstrings: Option<&'a HashMap<u32, String>>,
    missing: &'a [String],
    status: Option<StatusView>,
    target: Option<&'a TargetView>,
    party: &'a PartyView,
    shortcut: &'a ShortcutView,
    /// Its script names the controls "Window.Control".
    window: &'a str,
    /// Only its script fills the window: windows inside it can have the names of those inside a native one.
    scripted: bool,
    chat_lists: &'a [Vec<ChatEntry>; 5],
    system: &'a [ChatEntry],
    chat_tab: usize,
    chat_alpha: Option<i32>,
    overlay: &'a crate::interlude_script::host::Overlay,
    chat_lines: &'a HashMap<String, Vec<(Argb, String)>>,
    controls: &'a crate::interlude_script::vm_host_controls::ControlState,
    host: &'a crate::interlude_script::host_impl::ScriptHost,
    font_package: &'a str,
    chat_scroll: &'a TailScroll,
    system_scroll: &'a TailScroll,
    chat_input: &'a killer_ui::chat::TextInput,
    chat_focused: bool,
}

fn party_member(key: &str) -> Option<(usize, &str)> {
    let (scope, ctrl) = key.split_once('.')?;
    let index = scope.strip_prefix(PARTY_MEMBER)?.parse::<usize>().ok()?;
    Some((index, ctrl))
}

fn leaf(key: &str) -> &str {
    key.rsplit('.').next().unwrap_or(key)
}

fn shortcut_index(ctrl: &str) -> Option<usize> {
    ctrl.strip_prefix(SHORTCUT_SLOT)?.parse::<usize>().ok().filter(|n| (1..=SLOTS).contains(n)).map(|n| n - 1)
}

fn pair_text(value: Option<(i32, i32)>) -> Option<String> {
    value.map(|(current, max)| format!("{current} / {max}"))
}

impl WindowData<'_> {
    /// What a script set on a control: under the name of its own window first, StatusWnd has a "UserName" too.
    fn set<'a, T>(&self, map: &'a HashMap<String, T>, key: &str) -> Option<&'a T> {
        map.get(&format!("{}.{key}", self.window)).or_else(|| crate::interlude_script::host::Overlay::lookup(map, key))
    }

    /// The painter keys a control by its innermost child window ("QuestTab.QuestListCtrl"); scripts name it from the
    /// top window ("GuideWnd.QuestListCtrl"), by the whole path, or bare when they hold a handle taken inside it.
    fn script_list(&self, key: &str) -> Option<&crate::interlude_script::vm_host_controls::ListCtrlState> {
        let names = self.script_names(key);
        let lists: Vec<_> = names.iter().filter_map(|name| self.controls.list_ctrl(name)).collect();
        lists.iter().find(|list| !list.records.is_empty()).or(lists.first()).copied()
    }

    fn script_names(&self, key: &str) -> Vec<String> {
        let mut names = vec![key.to_string()];
        if !self.window.is_empty() {
            names.push(format!("{}.{}", self.window, leaf(key)));
            names.push(format!("{}.{key}", self.window));
            names.push(leaf(key).to_string());
        }
        names.dedup();
        names
    }
}

/// A combo box of a script window that shows its lines.
pub struct OpenCombo {
    window: usize,
    path: Vec<usize>,
    /// The name under which the scripts' state keeps it.
    name: String,
}

/// The line of an open combo box at screen `y`.
fn combo_line(lines: Rect, y: i32) -> usize {
    ((y - lines.y) / killer_ui::xdat_paint_lists::COMBO_ROW_HEIGHT) as usize
}

/// A list control's scroll thumb held by the pointer: the window it is in, the list's names, and where on the thumb
/// the pointer took hold.
#[derive(Debug, Clone)]
pub struct ListDrag {
    window: usize,
    names: Vec<String>,
    spec: killer_ui::xdat_paint_lists::ListCtrlSpec,
    rect: Rect,
    grab: i32,
}

/// Where on the thumb (from its top) a press at (`lx`, `ly`) of the window took hold, when it is on the thumb.
fn thumb_grab(
    controls: &mut crate::interlude_script::vm_host_controls::ControlState,
    names: &[String],
    spec: &killer_ui::xdat_paint_lists::ListCtrlSpec,
    rect: Rect,
    lx: i32,
    ly: i32,
) -> Option<i32> {
    let list = filled_list(controls, names)?;
    if !spec.use_scroll {
        return None;
    }
    let bar = killer_ui::xdat_paint_lists::list_scroll_bar((rect.w, rect.h), spec.header_height, list.records.len() as i32, spec.show_row, list.top as i32);
    let thumb = bar.thumb?;
    let (x, y) = (lx - rect.x, ly - rect.y);
    thumb.contains(x, y).then_some(y - thumb.y)
}

/// The thumb follows the pointer (`ly`, window coordinates): the first visible row is where that puts the thumb.
fn thumb_drag(
    controls: &mut crate::interlude_script::vm_host_controls::ControlState,
    names: &[String],
    spec: &killer_ui::xdat_paint_lists::ListCtrlSpec,
    rect: Rect,
    grab: i32,
    ly: i32,
) {
    let Some(list) = filled_list(controls, names) else { return };
    let total = list.records.len() as i32;
    let visible = spec.show_row.max(0);
    let bar = killer_ui::xdat_paint_lists::list_scroll_bar((rect.w, rect.h), spec.header_height, total, spec.show_row, list.top as i32);
    let Some(thumb) = bar.thumb else { return };
    let travel = bar.track.h - thumb.h;
    if travel <= 0 || total <= visible {
        return;
    }
    let wanted = (ly - rect.y - grab - bar.track.y).clamp(0, travel);
    list.top = ((wanted * (total - visible) + travel / 2) / travel) as usize;
}

/// The button of the waiting list that invites the selected candidate.
const INVITE_BUTTON: &str = "PartyInviteButton";

/// The selected row of the waiting list: the character's name and level.
fn selected_candidate(controls: &crate::interlude_script::vm_host_controls::ControlState, window: &str) -> Option<(String, i32)> {
    let list = controls.list_ctrl(&format!("{window}.WaitListCtrl"))?;
    let record = list.get_selected()?;
    let name = record.cells.first()?.text.clone();
    (!name.is_empty()).then(|| (name, record.reserved_ints[0]))
}

/// The names a script may know a list by, as `WindowData::script_names` lists them for the painter.
fn script_list_names(window: &str, key: &str) -> Vec<String> {
    let mut names = vec![key.to_string()];
    if !window.is_empty() {
        names.push(format!("{window}.{}", leaf(key)));
        names.push(format!("{window}.{key}"));
        names.push(leaf(key).to_string());
    }
    names.dedup();
    names
}

/// The scroll bar of a tree held by the pointer.
pub struct TreeDrag {
    window: usize,
    tree: String,
    /// The top of the control in its window.
    top: i32,
    thumb: TreeThumb,
}

/// The tree that a script fills under one of the names of a control.
fn filled_tree<'a>(controls: &'a mut ControlState, names: &[String]) -> Option<(String, &'a mut TreeState)> {
    let name = names.iter().find(|name| controls.tree(name).is_some())?;
    controls.trees.get_mut(name).map(|tree| (name.clone(), tree))
}

fn filled_list<'a>(controls: &'a mut crate::interlude_script::vm_host_controls::ControlState, names: &[String]) -> Option<&'a mut crate::interlude_script::vm_host_controls::ListCtrlState> {
    let name = names.iter().find(|name| controls.list_ctrl(name).is_some_and(|list| !list.records.is_empty()))?;
    controls.list_ctrls.get_mut(name)
}

/// A press at (`lx`, `ly`) of the window on a list control: the scroll column moves the top row, a row is selected.
/// Returns the selected row.
fn list_press(
    controls: &mut crate::interlude_script::vm_host_controls::ControlState,
    names: &[String],
    spec: &killer_ui::xdat_paint_lists::ListCtrlSpec,
    rect: Rect,
    lx: i32,
    ly: i32,
) -> Option<usize> {
    use killer_ui::xdat_paint_lists::{LIST_ROW_HEIGHT, list_scroll_bar};
    let list = filled_list(controls, names)?;
    let (x, y) = (lx - rect.x, ly - rect.y);
    let visible = spec.show_row.max(0) as usize;
    let total = list.records.len();
    let last_top = total.saturating_sub(visible);
    if spec.use_scroll && x >= rect.w - killer_ui::xdat_paint_tabs::SCROLL_BAR_WIDTH {
        let bar = list_scroll_bar((rect.w, rect.h), spec.header_height, total as i32, spec.show_row, list.top as i32);
        if bar.up.contains(x, y) {
            list.top = list.top.saturating_sub(1);
        } else if bar.down.contains(x, y) {
            list.top = (list.top + 1).min(last_top);
        } else if bar.track.contains(x, y) {
            match bar.thumb {
                Some(thumb) if y < thumb.y => list.top = list.top.saturating_sub(visible),
                Some(thumb) if y >= thumb.y + thumb.h => list.top = (list.top + visible).min(last_top),
                _ => {}
            }
        }
        return None;
    }
    if y < spec.header_height - 1 {
        return None;
    }
    let index = ((y - spec.header_height + 1) / LIST_ROW_HEIGHT) as usize;
    let row = list.top + index;
    if index >= visible || row >= total {
        return None;
    }
    list.selected = Some(row);
    Some(row)
}

/// The wheel moves the list by `ticks` rows, positive ticks upward. True when a list took it.
fn list_wheel(
    controls: &mut crate::interlude_script::vm_host_controls::ControlState,
    names: &[String],
    spec: &killer_ui::xdat_paint_lists::ListCtrlSpec,
    ticks: i32,
) -> bool {
    let Some(list) = filled_list(controls, names) else { return false };
    let last_top = list.records.len().saturating_sub(spec.show_row.max(0) as usize);
    list.top = (list.top as i64 - i64::from(ticks)).clamp(0, last_top as i64) as usize;
    true
}

fn merge_combos(found: &[(Vec<String>, Option<usize>)]) -> Option<(Vec<String>, Option<usize>)> {
    let items = found.iter().map(|(items, _)| items).find(|items| !items.is_empty()).or(found.first().map(|(items, _)| items))?.clone();
    let selected = found.iter().filter_map(|(_, selected)| *selected).find(|index| *index < items.len());
    Some((items, selected))
}

#[derive(PartialEq)]
struct StatusPageOf {
    player: crate::interlude_script::UserInfo,
    clan: Option<crate::interlude_script::vm_host_data::ClanData>,
    /// How the player moves and in what.
    movement: (i32, i32),
    symbols: Option<l2_net::game::HennaInfo>,
}

/// Every name that a script may give to a control of a window, in lower case, and the one that the overlay has for it.
fn name_controls(names: &mut HashMap<String, String>, window: &Window, layout: &Layout) {
    let own = &window.base.name;
    names.insert(own.to_ascii_lowercase(), own.clone());
    for part in &layout.placed {
        let key = format!("{own}.{}", xdat_view::key_of(window, &part.path, &part.name));
        let mut path = own.clone();
        for end in 1..=part.path.len() {
            if let Some(node) = xdat_view::node_at(window, &part.path[..end]) {
                path = format!("{path}.{}", node.base.name);
            }
        }
        for name in [&key, &path, &format!("{own}.{}", part.name)] {
            names.entry(name.to_ascii_lowercase()).or_insert_with(|| key.clone());
        }
    }
}

fn player_info(world: &World, me: &killer_world::Entity) -> crate::interlude_script::UserInfo {
    let status = crate::ui2d::status_view(me);
    let class_id = if let killer_world::EntityKind::Player { class_id, .. } = me.kind { class_id } else { 0 };
    let (stats, social) = (&world.stats, &world.social);
    crate::interlude_script::UserInfo {
        id: me.object_id,
        name: status.name.clone(),
        nick_name: me.title.clone(),
        level: status.level,
        class_id,
        sub_class: class_id,
        sp: stats.sp,
        user_rank: me.pledge_class,
        cur_hp: status.hp.0,
        max_hp: status.hp.1,
        cur_mp: status.mp.0,
        max_mp: status.mp.1,
        cur_cp: status.cp.0,
        max_cp: status.cp.1,
        cur_exp: status.exp,
        clan_id: me.clan_id,
        alliance_id: me.ally_id,
        carry_weight: stats.max_load,
        carring_weight: stats.load,
        physical_attack: stats.p_atk,
        physical_defense: stats.p_def,
        hit_rate: stats.accuracy,
        critical_rate: stats.critical,
        physical_attack_speed: stats.atk_spd,
        magical_attack: stats.m_atk,
        magic_defense: stats.m_def,
        physical_avoid: stats.evasion,
        water_max_speed: me.swim_run_speed,
        water_min_speed: me.swim_walk_speed,
        ground_max_speed: me.run_speed,
        ground_min_speed: me.walk_speed,
        non_attack_speed_modifier: me.speed_multiplier as f32,
        magic_casting_speed: stats.cast_spd,
        str: stats.str_,
        dex: stats.dex,
        con: stats.con,
        int: stats.int_,
        wit: stats.wit,
        men: stats.men,
        criminal_rate: me.karma,
        dual_count: social.pvp_kills,
        pk_count: social.pk_kills,
        sociality: i32::from(social.recom_have),
        remain_sulffrage: i32::from(social.recom_left),
        hero: social.hero,
        nobless: social.noble,
        loc: crate::interlude_script::Vector { x: me.position.x, y: me.position.y, z: me.position.z },
        ..Default::default()
    }
}

/// The place of a page in the character window.
fn page_place(page: &Window, layout: &Layout) -> (i32, i32) {
    xdat_view::place(page.base.anchor.as_ref(), Rect::new(0, 0, MAIN_SIZE.0, MAIN_SIZE.1), layout.size)
}

fn chat_scroll_bar(script: Script, list: &str) -> (i32, i32, i32) {
    match script {
        _ if !CHAT_WINDOWS.contains(&list) => xdat_view::CHAT_SCROLL_BAR_DEFAULT,
        Script::Silent => CHAT_SCROLL_BAR_SILENT,
        Script::Stock => CHAT_SCROLL_BAR_STOCK,
    }
}

fn tab_disabled(overlay: &crate::interlude_script::host::Overlay, window: &str, key: &str, index: usize) -> bool {
    overlay.disabled_tabs.contains(&(format!("{window}.{key}"), index as i32))
}

impl Data for WindowData<'_> {
    fn hidden(&self, key: &str) -> bool {
        if let Some(shown) = self.set(&self.overlay.shown, key) {
            return !shown;
        }
        if let Some(index) = CHAT_WINDOWS.iter().position(|name| *name == leaf(key)) {
            return index != self.chat_tab;
        }
        key.strip_prefix(PARTY_MEMBER)
            .and_then(|rest| rest.parse::<usize>().ok())
            .is_some_and(|index| index >= self.party.members.len())
    }

    fn tab_disabled(&self, key: &str, index: usize) -> bool {
        tab_disabled(self.overlay, self.window, key, index)
    }

    fn font_package(&self) -> &str {
        self.font_package
    }

    fn text_color(&self, key: &str) -> Option<Argb> {
        let full = format!("{}.{key}", self.window);
        self.overlay.text_colors.get(&full).copied()
    }

    fn alpha_override(&self, key: &str) -> Option<i32> {
        self.set(&self.overlay.alphas, key).copied().or_else(|| self.chat_alpha.filter(|_| CHAT_TRANSPARENT_CTRLS.contains(&key)))
    }

    fn texture_override(&self, key: &str) -> Option<String> {
        self.set(&self.overlay.textures, key).cloned()
    }

    fn script_text(&self, key: &str) -> Option<String> {
        let full = format!("{}.{key}", self.window);
        let button = || self.controls.button_names.get(&full).map(|(_, text)| text);
        self.overlay.texts.get(&full).or_else(button).cloned()
    }

    fn disabled(&self, key: &str) -> bool {
        self.scripted && self.overlay.disabled.get(&format!("{}.{key}", self.window)).copied().unwrap_or(false)
    }

    fn texture_size(&self, key: &str) -> Option<(i32, i32)> {
        self.set(&self.overlay.sizes, key).copied()
    }

    fn position(&self, key: &str) -> Option<(i32, i32)> {
        self.set(&self.overlay.moves, key).copied()
    }

    fn offset(&self, key: &str) -> (i32, i32) {
        self.set(&self.overlay.offsets, key).copied().unwrap_or_default()
    }

    fn checked(&self, key: &str) -> bool {
        self.set(&self.overlay.checks, key).copied().unwrap_or(false)
    }

    fn chat_scroll_bar(&self, key: &str) -> (i32, i32, i32) {
        chat_scroll_bar(self.script, leaf(key))
    }

    fn chat_offset(&self, key: &str, total: usize, visible: usize) -> usize {
        match leaf(key) {
            SYSTEM_MSG_LIST => self.system_scroll.follow(total, visible),
            name if CHAT_WINDOWS.get(self.chat_tab) == Some(&name) => self.chat_scroll.follow(total, visible),
            _ => 0,
        }
    }

    fn edit_input(&self, key: &str) -> Option<&killer_ui::chat::TextInput> {
        if key == CHAT_INPUT {
            return self.chat_focused.then_some(self.chat_input);
        }
        let focused = self.edit_focus.is_some_and(|focus| !self.window.is_empty() && focus == format!("{}.{}", self.window, key));
        focused.then_some(self.edit_input)
    }

    fn text(&self, key: &str) -> Option<String> {
        if let Some(text) = self.overlay.text(key) {
            return Some(text.to_string());
        }
        // a script names a control of its own window by the whole path, the painter by the control
        if !self.window.is_empty() {
            let full = format!("{}.{}", self.window, key);
            if let Some(text) = self.overlay.text(&full) {
                return Some(text.to_string());
            }
            // the text of an edit box a script filled (`SetString`), with a caret while it has the keyboard
            if let Some(edit) = self.controls.edit(&full) {
                return Some(edit.text.clone());
            }
        }
        if let Some((index, ctrl)) = party_member(key) {
            return match ctrl {
                "PlayerName" => self.party.members.get(index).map(|member| member.name.clone()),
                _ => None,
            };
        }
        let ctrl = leaf(key);
        if ctrl == TITLE && !key.starts_with("InventoryWnd.") && key != TITLE {
            return None;
        }
        match ctrl {
            TITLE if key.starts_with("InventoryWnd.") || key == TITLE => Some(self.inventory.title.clone()),
            ITEM_COUNT => Some(format!("({}/{})", self.inventory.counted(), self.inventory.limit)),
            ADENA_TEXT => Some(thousands(self.inventory.adena)),
            "UserName" => self
                .target
                .map(|target| target.name.clone())
                .or_else(|| self.status.as_ref().map(|status| status.name.clone())),
            "StatusWnd_LevelTextBox" => self.status.as_ref().map(|status| status.level.to_string()),
            "txtPledgeName" => self.target.and_then(|target| target.clan.clone()),
            "txtPledgeAllianceName" => self.target.and_then(|target| target.ally.clone()),
            "valHP" | "valHP1" => self.target.and_then(|target| pair_text(target.hp)),
            PAGE_TEXT => Some((self.shortcut.page + 1).to_string()),
            CHAT_INPUT => Some(self.chat_input.text.clone()),
            _ => None,
        }
    }

    fn lines(&self, key: &str) -> Vec<(Argb, String)> {
        if let Some(lines) = self.chat_lines.get(key) {
            return lines.clone();
        }
        let name = leaf(key);
        let entries: &[ChatEntry] = match CHAT_WINDOWS.iter().position(|known| *known == name) {
            Some(index) => &self.chat_lists[index],
            None if name == SYSTEM_MSG_LIST => self.system,
            None => &[],
        };
        entries.iter().map(|entry| (entry.color(), entry.line())).collect()
    }

    fn sysstring(&self, id: i32) -> Option<String> {
        let id = u32::try_from(id).ok()?;
        self.sysstrings?.get(&id).cloned()
    }

    fn system_message(&self, id: i32) -> Option<String> {
        u32::try_from(id).ok().map(|id| self.host.system_message_text(id))
    }

    fn has_texture(&self, file: &str) -> bool {
        !self.missing.iter().any(|known| known.eq_ignore_ascii_case(file))
    }

    fn buff_size(&self) -> i32 {
        self.buff_size
    }

    fn minimap(&self) -> Option<MinimapState> {
        Some(self.minimap.clone())
    }

    fn regen(&self, key: &str) -> f64 {
        if leaf(key) == "HPBar" { self.status.as_ref().map_or(0.0, |status| status.regen) } else { 0.0 }
    }

    fn buff_rows(&self, key: &str) -> Vec<Vec<BuffCell>> {
        if key != BUFF_ICONS {
            return Vec::new();
        }
        buff_rows(self.script, self.song_dance_row, self.abnormal)
    }

    fn name(&self, key: &str) -> Option<(String, TextAlign, Argb)> {
        if let Some((text, _, align, color)) = self.set(&self.overlay.names, key) {
            let align = match align {
                crate::interlude_script::TextAlign::Center => TextAlign::Center,
                crate::interlude_script::TextAlign::Right => TextAlign::Right,
                _ => TextAlign::Left,
            };
            return Some((text.clone(), align, color.unwrap_or(NAME_DEFAULT_COLOR)));
        }
        match (leaf(key), self.target) {
            ("UserName", Some(target)) => Some((target.name.clone(), TextAlign::Center, NAME_DEFAULT_COLOR)),
            ("RankName", Some(_)) => Some((String::new(), TextAlign::Center, NAME_DEFAULT_COLOR)),
            ("UserName", None) => self.status.as_ref().map(|status| match self.script {
                Script::Silent => (status.name.clone(), TextAlign::Center, STATUS_NAME_ORANGE),
                Script::Stock => (status.name.clone(), TextAlign::Left, NAME_DEFAULT_COLOR),
            }),
            _ => None,
        }
    }

    fn weight(&self) -> Option<(i32, i32)> {
        Some((self.inventory.load, self.inventory.max_load))
    }

    fn bar(&self, key: &str) -> Option<BarPoint> {
        if let Some((current, max)) = self.set(&self.overlay.points, key) {
            return Some(BarPoint::point(*current, *max));
        }
        if self.scripted
            && let Some(progress) = self.controls.progress.get(&format!("{}.{key}", self.window))
        {
            return Some(BarPoint::point(progress.pos as i32, progress.time));
        }
        let point = |value: (i32, i32)| BarPoint::point(value.0, value.1);
        if let Some((index, ctrl)) = party_member(key) {
            let member = self.party.members.get(index)?;
            return match ctrl {
                "barCP" => Some(point(member.cp)),
                "barHP" => Some(point(member.hp)),
                "barMP" => Some(point(member.mp)),
                _ => None,
            };
        }
        match leaf(key) {
            "CPBar" => self.status.as_ref().map(|status| point(status.cp)),
            "HPBar" => self.status.as_ref().map(|status| point(status.hp)),
            "MPBar" => self.status.as_ref().map(|status| point(status.mp)),
            "EXPBars" | "EXPBar" => self.status.as_ref().and_then(|status| BarPoint::exp(status.exp, status.level)),
            "barHP" | "barHP1" => self.target.and_then(|target| target.hp).map(point),
            "barMP" => self.target.and_then(|target| target.mp).map(point),
            _ => None,
        }
    }

    fn window_title(&self, window: &str) -> Option<String> {
        self.controls.window_titles.get(window).cloned()
    }

    fn tree(&self, key: &str) -> Option<killer_ui::xdat_paint_tree::Tree<'_>> {
        self.script_names(key).iter().find_map(|name| self.controls.tree(name)).map(|tree| tree.view())
    }

    fn list_records(&self, key: &str) -> Vec<Vec<killer_ui::xdat_paint_lists::ListCell>> {
        self.script_list(key).map(|list| list.painter_records()).unwrap_or_default()
    }

    fn list_selected(&self, key: &str) -> Option<usize> {
        self.script_list(key).and_then(|list| list.selected)
    }

    fn list_scroll_bar_shown(&self, key: &str) -> bool {
        self.script_list(key).and_then(|list| list.scroll_bar).unwrap_or(true)
    }

    fn list_top(&self, key: &str) -> usize {
        self.script_list(key).map_or(0, |list| list.top)
    }

    /// A script may fill a combo by its full name and pick a line through a handle, which lands under another name.
    fn combo_items(&self, key: &str) -> Option<(Vec<String>, Option<usize>)> {
        let found: Vec<(Vec<String>, Option<usize>)> =
            self.script_names(key).iter().filter_map(|name| self.controls.combo_items(name, &|id| self.sysstring(id))).collect();
        merge_combos(&found)
    }

    fn items(&self, key: &str) -> Vec<Cell> {
        let own = self.scripted.then(|| self.controls.item_window(&format!("{}.{key}", self.window))).flatten();
        if let Some(window) = own.or_else(|| self.controls.item_window(key)) {
            return window.cells();
        }
        let ctrl = leaf(key);
        let inventory = self.inventory;
        let cell = |item: &killer_ui::inventory::InventoryItemView| Cell {
            icon: item.icon(0).to_string(),
            selected: inventory.selected == Some(item.object_id),
            count: (item.count > 1).then_some(item.count),
            equipped: item.equipped,
        };
        if let Some(index) = shortcut_index(ctrl) {
            let slot = self.shortcut.slot(self.shortcut.page as usize * SLOTS + index);
            return slot.map(|slot| Cell { icon: slot.icon().to_string(), selected: false, count: None, equipped: false }).into_iter().collect();
        }
        if let Some((_, slot)) = PAPERDOLL.iter().find(|(name, _)| *name == ctrl) {
            return inventory
                .items
                .iter()
                .filter(|item| {
                    item.equipped
                        && body_part_to_slot(item.body_part, item.object_id, &inventory.paperdoll_ids) == *slot
                })
                .map(cell)
                .collect();
        }
        if !ITEM_GRIDS.contains(&ctrl) {
            return Vec::new();
        }
        let quest = ctrl == QUEST_ITEMS;
        inventory.items.iter().filter(|item| !item.equipped && item.quest == quest).map(cell).collect()
    }
}

#[cfg(test)]
mod tests {
    fn list_controls(rows: usize) -> crate::interlude_script::vm_host_controls::ControlState {
        let mut controls = crate::interlude_script::vm_host_controls::ControlState::default();
        let list = controls.list_ctrls.entry("QuestTab.QuestListCtrl".to_string()).or_default();
        list.records = vec![Default::default(); rows];
        controls
    }

    fn quest_spec() -> killer_ui::xdat_paint_lists::ListCtrlSpec {
        killer_ui::xdat_paint_lists::ListCtrlSpec { max_row: 100, show_row: 12, use_scroll: true, contents_height: 17, header_height: 19 }
    }

    #[test]
    fn dragging_the_scroll_thumb_moves_the_top_row_between_its_ends() {
        let (mut controls, spec) = (list_controls(30), quest_spec());
        let names = script_list_names("GuideWnd", "QuestTab.QuestListCtrl");
        let rect = Rect::new(10, 40, 440, 19 + 17 * 12);
        let bar = killer_ui::xdat_paint_lists::list_scroll_bar((rect.w, rect.h), 19, 30, 12, 0);
        let thumb = bar.thumb.unwrap();
        // a press on the thumb takes hold; one on the track above/below it does not
        let (x, y) = (rect.x + thumb.x + 3, rect.y + thumb.y + 4);
        assert_eq!(thumb_grab(&mut controls, &names, &spec, rect, x, y), Some(4));
        assert_eq!(thumb_grab(&mut controls, &names, &spec, rect, x, rect.y + bar.track.y + bar.track.h - 1), None);
        // all the way down puts the last row at the bottom, all the way up the first at the top
        thumb_drag(&mut controls, &names, &spec, rect, 4, rect.y + 10_000);
        assert_eq!(controls.list_ctrl("QuestTab.QuestListCtrl").unwrap().top, 18);
        thumb_drag(&mut controls, &names, &spec, rect, 4, rect.y - 10_000);
        assert_eq!(controls.list_ctrl("QuestTab.QuestListCtrl").unwrap().top, 0);
    }

    #[test]
    fn rm_invite_takes_the_selected_candidate_of_the_waiting_list() {
        use crate::interlude_script::vm_host_controls::{ListData, ListRecord};
        let mut controls = crate::interlude_script::vm_host_controls::ControlState::default();
        let list = controls.list_ctrls.entry("PartyMatchOutWaitListWnd.WaitListCtrl".to_string()).or_default();
        list.records = vec![ListRecord { cells: vec![ListData { text: "Roien".into(), ..Default::default() }], reserved_ints: [40, 0, 0], ..Default::default() }];
        assert_eq!(selected_candidate(&controls, "PartyMatchOutWaitListWnd"), None);
        controls.list_ctrls.get_mut("PartyMatchOutWaitListWnd.WaitListCtrl").unwrap().selected = Some(0);
        assert_eq!(selected_candidate(&controls, "PartyMatchOutWaitListWnd"), Some(("Roien".to_string(), 40)));
    }

    #[test]
    fn pressing_a_list_row_selects_it_and_the_scroll_column_moves_the_top_row() {
        let (mut controls, spec) = (list_controls(30), quest_spec());
        let names = script_list_names("GuideWnd", "QuestTab.QuestListCtrl");
        let rect = Rect::new(10, 40, 440, 19 + 17 * 12);
        // the second row: below the header and one row of 17
        assert_eq!(list_press(&mut controls, &names, &spec, rect, 60, 40 + 19 + 17 + 3), Some(1));
        assert_eq!(controls.list_ctrl("QuestTab.QuestListCtrl").unwrap().selected, Some(1));
        // the header selects nothing
        assert_eq!(list_press(&mut controls, &names, &spec, rect, 60, 45), None);
        // the down arrow of the scroll column
        let bar = killer_ui::xdat_paint_lists::list_scroll_bar((rect.w, rect.h), 19, 30, 12, 0);
        let down = bar.down;
        assert_eq!(list_press(&mut controls, &names, &spec, rect, rect.x + down.x + 2, rect.y + down.y + 2), None);
        assert_eq!(controls.list_ctrl("QuestTab.QuestListCtrl").unwrap().top, 1);
        // the wheel stops at both ends
        assert!(list_wheel(&mut controls, &names, &spec, -50));
        assert_eq!(controls.list_ctrl("QuestTab.QuestListCtrl").unwrap().top, 18);
        assert!(list_wheel(&mut controls, &names, &spec, 50));
        assert_eq!(controls.list_ctrl("QuestTab.QuestListCtrl").unwrap().top, 0);
        assert!(!list_wheel(&mut list_controls(0), &names, &spec, 1));
    }

    use super::*;
    use killer_ui::inventory::{InventoryItemView, InventoryTab, PaperdollIds};

    fn item(object_id: i32, body_part: i32, equipped: bool, quest: bool) -> InventoryItemView {
        InventoryItemView {
            object_id,
            item_id: object_id,
            count: 1,
            enchant: 0,
            body_part,
            equipped,
            quest,
            icons: vec![format!("icon.{object_id}")],
            name: String::new(),
            popup: 0,
            recipe: false,
            crystallizable: false,
            add_name: String::new(),
            description: String::new(),
            weight: 0,
            tip: None,
        }
    }

    fn font() -> BitmapFont {
        use killer_ui::font::{GlyphRect, Glyphs};
        let glyphs = "abcdefghijklmnopqrstuvwxyz -"
            .chars()
            .map(|c| (c, GlyphRect { x: 0, width: if c == ' ' { 3 } else { 6 }, y: 0, height: 10 }))
            .collect();
        BitmapFont::new(String::new(), Glyphs { tex_width: 64, tex_height: 16, glyphs })
    }

    #[test]
    fn a_combo_selection_out_of_range_does_not_hide_a_valid_one_under_another_name() {
        let items = vec!["a".to_string(), "b".to_string()];
        let found = [(items.clone(), Some(5)), (items.clone(), Some(1))];
        assert_eq!(merge_combos(&found), Some((items.clone(), Some(1))));
        let found = [(items.clone(), Some(0)), (items.clone(), Some(1))];
        assert_eq!(merge_combos(&found), Some((items.clone(), Some(0))));
        assert_eq!(merge_combos(&[(items.clone(), Some(5))]), Some((items, None)));
        assert_eq!(merge_combos(&[]), None);
    }

    #[test]
    fn the_npc_dialog_follows_the_native_viewer_geometry_and_finds_links_under_the_cursor() {
        let font = font();
        let doc = killer_ui::html::parse("<html><body>ab<br><a action=\"bypass -h x\">cd</a></body></html>");
        assert_eq!(InterludeUi::html_close_button(), Rect::new(310 - 8 - 15, 3, 15, 15));
        assert_eq!(InterludeUi::html_link_at(&doc.body, 0, 7 + 1, 30 + 32 + 1, &font), Some("bypass -h x".to_string()));
        assert_eq!(InterludeUi::html_link_at(&doc.body, 10, 7 + 1, 30 + 22 + 1, &font), Some("bypass -h x".to_string()));
        assert_eq!(InterludeUi::html_link_at(&doc.body, 0, 7 + 1, 30 + 1, &font), None);
        assert_eq!(InterludeUi::html_link_at(&doc.body, 0, 1, 1, &font), None);
        assert_eq!(InterludeUi::html_scroll_limit(&doc.body, &font), 0);
        let long: String = (0..40).map(|_| "ab<br>").collect();
        let doc = killer_ui::html::parse(&format!("<html><body>{long}</body></html>"));
        assert_eq!(InterludeUi::html_scroll_limit(&doc.body, &font), 39 * 32 + 16 - 364);
    }

    #[test]
    fn the_window_data_feeds_the_paperdoll_slots_grids_texts_and_bars_from_the_c4_views() {
        let inventory = InventoryView {
            title: "Inventory".into(),
            tab: InventoryTab::Item,
            items: vec![
                item(1, 0x0040, true, false),
                item(2, 0, false, false),
                item(3, 0, false, true),
                item(4, 0x0002, true, false),
            ],
            adena: 1234567,
            limit: 80,
            paperdoll_ids: PaperdollIds { r_ear: 4, l_ear: 0, r_finger: 0, l_finger: 0 },
            selected: Some(2),
            ..Default::default()
        };
        let mut sysstrings = HashMap::new();
        sysstrings.insert(144u32, "Inventory".to_string());
        let status = StatusView {
            name: "Killer".into(),
            level: 52,
            hp: (400, 900),
            mp: (200, 300),
            cp: (100, 100),
            exp: 0,
            regen: 0.0,
        };
        let shortcut = ShortcutView::new(false);
        let party = PartyView {
            members: vec![killer_ui::party::PartyMemberView {
                object_id: 7,
                name: "Luzal".into(),
                cp: (1, 2),
                hp: (3, 4),
                mp: (5, 6),
                leader: true,
                class_id: 10,
                buffs: Vec::new(),
            }],
            ..Default::default()
        };
        let abnormal = AbnormalView::default();
        let controls = crate::interlude_script::vm_host_controls::ControlState::default();
        let data = WindowData {
            edit_focus: None,
            edit_input: &killer_ui::chat::TextInput::default(),
            song_dance_row: false,
            minimap: MinimapState::default(),
            buff_size: 24,
            abnormal: &abnormal,
            script: Script::Silent,
            inventory: &inventory,
            sysstrings: Some(&sysstrings),
            missing: &["Was.Gone".to_string()],
            status: Some(status),
            target: None,
            shortcut: &shortcut,
            chat_lists: &[vec![ChatEntry::new(0, "Killer", "hi")], Vec::new(), Vec::new(), Vec::new(), Vec::new()],
            system: &[],
            chat_tab: 0,
            chat_alpha: None,
            overlay: &crate::interlude_script::host::Overlay::default(),
            chat_lines: &HashMap::new(),
            controls: &controls,
            host: &Default::default(),
            font_package: FONT_PACKAGE,
            chat_scroll: &TailScroll::default(),
            system_scroll: &TailScroll::default(),
            chat_input: &killer_ui::chat::TextInput::new("ol"),
            chat_focused: false,
            party: &party,
            window: "",
            scripted: false,
        };
        assert_eq!(data.items("EquipItem_Head"), vec![Cell { icon: "icon.1".into(), selected: false, count: None, equipped: true }]);
        assert_eq!(data.items("EquipItem_REar"), vec![Cell { icon: "icon.4".into(), selected: false, count: None, equipped: true }]);
        assert_eq!(data.items("EquipItem_LEar"), vec![]);
        assert_eq!(data.items("InventoryItem"), vec![Cell { icon: "icon.2".into(), selected: true, count: None, equipped: false }]);
        assert_eq!(data.items("QuestItem"), vec![Cell { icon: "icon.3".into(), selected: false, count: None, equipped: false }]);
        assert_eq!(data.items("HennaItem"), vec![]);
        assert_eq!(data.text(ITEM_COUNT).as_deref(), Some("(4/80)"));
        assert_eq!(data.text(ADENA_TEXT).as_deref(), Some("1,234,567"));
        assert_eq!(data.text(TITLE).as_deref(), Some("Inventory"));
        assert_eq!(data.text("UserName").as_deref(), Some("Killer"));
        assert_eq!(data.text("StatusWnd_LevelTextBox").as_deref(), Some("52"));
        assert_eq!(data.bar("HPBar"), Some(BarPoint::point(400, 900)));
        assert_eq!(data.bar("CPBar"), Some(BarPoint::point(100, 100)));
        assert_eq!(data.bar("barHP"), None);
        assert_eq!(data.name("UserName"), Some(("Killer".to_string(), TextAlign::Center, STATUS_NAME_ORANGE)));
        let stock = WindowData { script: Script::Stock, status: data.status.clone(), ..data };
        assert_eq!(buff_size(Script::Silent, 3), 22);
        assert_eq!(buff_size(Script::Stock, 0), 24);
        assert_eq!(buff_size(Script::Stock, 3), 0);
        assert_eq!(stock.name("UserName"), Some(("Killer".to_string(), TextAlign::Left, NAME_DEFAULT_COLOR)));
        assert_eq!(stock.name("RankName"), None);
        let data = stock;
        assert_eq!(data.sysstring(144).as_deref(), Some("Inventory"));
        assert_eq!(data.sysstring(-9999), None);
        assert!(!data.has_texture("was.gone"));
        assert!(data.has_texture("Was.Inventory_Back"));
        assert_eq!(data.text(PAGE_TEXT).as_deref(), Some("1"));
        assert_eq!(data.text(CHAT_INPUT).as_deref(), Some("ol"));
        assert_eq!(data.lines("NormalChat")[0].1, "Killer: hi");
        assert_eq!(shortcut_index("Shortcut12"), Some(11));
        assert_eq!(shortcut_index("Shortcut13"), None);
        assert!(data.items("Shortcut1").is_empty());
        assert_eq!(data.text("PartyStatusWnd0.PlayerName").as_deref(), Some("Luzal"));
        assert_eq!(data.bar("PartyStatusWnd0.barHP"), Some(BarPoint::point(3, 4)));
        assert!(!data.hidden("PartyStatusWnd0"));
        assert!(data.hidden("PartyStatusWnd1"));
        assert_eq!(data.text("Container.Title").as_deref(), None);
        assert_eq!(data.text("InventoryWnd.Title").as_deref(), Some("Inventory"));
    }

    #[test]
    fn the_raid_record_goes_to_the_guide_window_with_every_boss() {
        use l2_net::game::interlude::{RaidPoints, RaidRecord};
        let mut record = RaidRecord { rank: 3, season_points: 520, bosses: Vec::new() };
        assert_eq!(raid_record_param(&record), "RaidRank=3 SeasonPoint=520 Count=0");
        record.bosses.push(RaidPoints { npc_id: 25001, season: 120, total: 7 });
        let boss = " MonsterID0=25001 CurrentPoint0=120 TotalPoint0=7";
        assert_eq!(raid_record_param(&record), format!("RaidRank=3 SeasonPoint=520 Count=1{boss}"));
    }

    #[test]
    fn the_script_of_the_client_keeps_the_order_of_the_server_and_both_end_with_the_short_buff_and_the_charges() {
        let buff = |skill_id: i32, debuff: bool| BuffIcon { skill_id, level: 1, icon: Some(format!("icon{skill_id}")), remaining: Some(100), debuff, fade_ticks: 0 };
        let mut buffs: Vec<BuffIcon> = (0..13).map(|index| buff(2000 + index, false)).collect();
        buffs[1] = buff(1069, true);
        let abnormal = AbnormalView { buffs, short_buff: Some(buff(2031, false)), etc: vec![Some("icon4270".into())], etc_skills: vec![(4270, 1)] };
        let hits = |script| buff_entries(script, false, &abnormal).iter().map(|row| row.iter().map(|(_, hit)| *hit).collect()).collect::<Vec<Vec<_>>>();
        let last = vec![AbnormalHit::ShortBuff, AbnormalHit::Etc(0)];
        assert_eq!(hits(Script::Stock), [(0..12).map(AbnormalHit::Buff).collect(), vec![AbnormalHit::Buff(12)], last.clone()]);
        assert_eq!(hits(Script::Silent), [(0..13).filter(|index| *index != 1).map(AbnormalHit::Buff).collect(), vec![AbnormalHit::Buff(1)], last]);
        let rows = buff_rows(Script::Stock, false, &abnormal);
        assert_eq!((rows[0][1].back.as_str(), rows[0][1].debuff, rows[2][0].short_item, rows[2][1].etc_item), (BUFF_BACK, true, true, true));
        // 26 pixels with a frame, 24 without
        assert_eq!(xdat_view::status_icon_at(&rows, 24, &|_| true, 27, 53), Some((2, 1)));
        assert_eq!(xdat_view::status_icon_at(&rows, 24, &|_| false, 25, 49), Some((2, 1)));
        assert_eq!(xdat_view::status_icon_at(&rows, 24, &|_| true, 53, 53), None);
    }
}
