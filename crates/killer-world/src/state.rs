use glam::{Vec2, Vec3};
use std::collections::{HashMap, VecDeque};
use killer_platform::time::Instant;

use l2_net::game::interlude::SharedGroupItem;
use l2_net::game::{
    AcquireSkillInfo, AcquireSkillList, AskJoinAlliance, AskJoinParty, AskJoinPledge, BuyListSeed, DoorStatusUpdate,
    Earthquake, Friend, FriendRecvMsg, HennaEquipList, HennaInfo, HennaItemInfo, Hit, InventoryItem, ManagePledgePower,
    PackageSendableList, PackageToList, PartyBuff, PartyMatchDetail, PartyMatchList, PartyMember,
    PartySmallWindowAdd, PartySmallWindowAll, PetInfo, PetStatusUpdate, PlaySound, PledgeInfo, PledgeMember,
    PledgeShowInfoUpdate, PledgeShowMemberListAll, PrivateStoreListBuy, PrivateStoreListSell,
    PrivateStoreManageListBuy, PrivateStoreManageListSell, QuestState, SetupGauge, ShopList,
    ShopPreviewInfo, ShopPreviewList, ShowBoard, ShowMinimap, ShowTownMap, SpecialCamera, SystemMessage,
    SystemMessageArg, TradeItem, TradeStart, VehicleDeparture, VehicleInfo, WarehouseList,
};
use l2_net::game::{
    CastleSiegeInfo, CropInfo, ManorDefaultInfo, ManorEntry, SeedInfo, SeedSetting, CropSettingInfo, SellCropList, ProcureCropDetail, HeroList, RecipeBookItemList, RecipeItemMakeInfo, RecipeShopItemInfo, RecipeShopManageList,
    RecipeShopSellList, SiegeClanList, SsqStatus,
};

pub const HIT_HISTORY: usize = 64;
pub const SOUND_QUEUE: usize = 32;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Party {
    pub leader_id: i32,
    pub loot_distribution: i32,
    pub members: Vec<PartyMember>,
    pub positions: PositionMap,
    pub spelled: HashMap<i32, Vec<PartyBuff>>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PositionMap {
    pairs: Vec<(i32, [i32; 3])>,
}

impl PositionMap {
    pub fn insert(&mut self, key: i32, value: [i32; 3]) -> Option<[i32; 3]> {
        match self.pairs.iter_mut().find(|pair| pair.0 == key) {
            Some(pair) => Some(std::mem::replace(&mut pair.1, value)),
            None => {
                self.pairs.push((key, value));
                None
            }
        }
    }

    pub fn remove(&mut self, key: &i32) -> Option<[i32; 3]> {
        let index = self.pairs.iter().position(|pair| pair.0 == *key)?;
        Some(self.pairs.remove(index).1)
    }

    pub fn get(&self, key: &i32) -> Option<&[i32; 3]> {
        self.pairs.iter().find(|pair| pair.0 == *key).map(|pair| &pair.1)
    }

    pub fn contains_key(&self, key: &i32) -> bool {
        self.get(key).is_some()
    }

    pub fn len(&self) -> usize {
        self.pairs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&i32, &[i32; 3])> {
        self.pairs.iter().map(|pair| (&pair.0, &pair.1))
    }
}

impl Party {
    pub fn apply_all(&mut self, all: &PartySmallWindowAll) {
        self.leader_id = all.leader_id;
        self.loot_distribution = all.loot_distribution;
        self.members = all.members.clone();
    }

    pub fn apply_add(&mut self, add: &PartySmallWindowAdd) {
        self.leader_id = add.leader_id;
        self.loot_distribution = add.loot_distribution;
        self.upsert(&add.member);
    }

    pub fn update_existing(&mut self, member: &PartyMember) {
        if let Some(known) = self.members.iter_mut().find(|m| m.object_id == member.object_id) {
            *known = member.clone();
        }
    }

    pub fn upsert(&mut self, member: &PartyMember) {
        match self.members.iter_mut().find(|m| m.object_id == member.object_id) {
            Some(known) => *known = member.clone(),
            None => self.members.push(member.clone()),
        }
    }

    pub fn remove(&mut self, object_id: i32) {
        self.members.retain(|m| m.object_id != object_id);
        self.positions.remove(&object_id);
        self.spelled.remove(&object_id);
    }

    pub fn clear(&mut self) {
        *self = Party::default();
    }

    pub fn in_party(&self) -> bool {
        !self.members.is_empty()
    }

    pub fn member(&self, object_id: i32) -> Option<&PartyMember> {
        self.members.iter().find(|m| m.object_id == object_id)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemDropKind {
    Drop,
    Destroy,
    Crystallize,
    GiveToPet,
    GetFromPet,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SiegeDecision {
    Join { castle_id: i32, attacker: bool, join: bool },
    Approve { castle_id: i32, pledge_id: i32, approved: bool },
    SetTime { castle_id: i32, time: i32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialog {
    Siege { message_id: u32, dialog_type: i32, parameter: String, decision: SiegeDecision },
    JoinPledge(AskJoinPledge),
    JoinParty(AskJoinParty),
    JoinAlliance(AskJoinAlliance),
    Confirm(SystemMessage, i32, i32),
    Notice(SystemMessage),
    TradeRequest { requestor_id: i32 },
    FriendRequest { requestor_name: String },
    Duel { challenger: String, party: bool },
    UseItemPopup { object_id: i32, message_id: i32, item_name: String },
    RecipeRegister { object_id: i32, item_name: String },
    OustPledgeMember { name: String },
    AbortQuest { quest_id: i32 },
    SystemMenu { restart: bool },
    GmConfirm { dialog_type: i32, message_id: i32, name: String, command: String },
    GmText { text: String },
    GmNotice { message_id: i32 },
    WithdrawPledge { pledge_name: String },
    /// Confirmation of the macro commands `/allyleave` and `/allydissolve`: the original sends the packet only
    /// after the player accepts the dialog (`FUN_10007b70(0x200)` and `(0x202)` in `FUN_10058330`, whose messages
    /// are "Do you really wish to withdraw from the alliance?" and "Do you really wish to dissolve the
    /// alliance?").
    AllyConfirm { message_id: u32, dissolve: bool },
    AllyDismissName,
    AllyDismissConfirm { pledge_name: String },
    DeleteMacro { id: i32, name: String },
    DeleteRecipe { recipe_id: i32, name: String },
    PetName,
    DropItem { object_id: i32, name: String, message_id: u32, count: Option<i32>, position: [i32; 3], kind: ItemDropKind },
    PledgeWarConfirm { message_id: u32, pledge_name: String, start: bool },
    AllianceWar { start: bool, first: String, second: String },
    GiveTitle { target: String },
    DeleteTitle { target: String },
    PledgeWarName { start: bool },
    JoinMpcc { name: String },
    DeleteCrest,
    DeleteInsignia,
    CrestNotice { large: bool },
    CrestFile { large: bool },
    Disconnected { reason: i32 },
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dialogs {
    pub pending: Vec<Dialog>,
}

impl Dialogs {
    pub fn push(&mut self, dialog: Dialog) {
        self.pending.push(dialog);
    }

    pub fn take(&mut self) -> Option<Dialog> {
        if self.pending.is_empty() { None } else { Some(self.pending.remove(0)) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HitEvent {
    pub attacker_id: i32,
    pub hit: Hit,
    pub at: Instant,
}

#[derive(Debug, Clone, Default)]
pub struct Combat {
    pub auto_attack_target: Option<i32>,
    pub auto_attacking: HashMap<i32, i32>,
    pub auto_soulshots: HashMap<i32, bool>,
    pub hits: VecDeque<HitEvent>,
}

impl Combat {
    pub fn record(&mut self, attacker_id: i32, hits: &[Hit], at: Instant) {
        for hit in hits {
            if self.hits.len() == HIT_HISTORY {
                self.hits.pop_front();
            }
            self.hits.push_back(HitEvent { attacker_id, hit: *hit, at });
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gauge {
    pub setup: SetupGauge,
    pub started: Instant,
}

impl Gauge {
    pub fn remaining(&self, now: Instant) -> i32 {
        let elapsed = now.saturating_duration_since(self.started).as_millis() as i32;
        (self.setup.time - elapsed).max(0)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Door {
    pub info_door_id: Option<i32>,
    pub status_received: bool,
    pub door_id: i32,
    pub closed: bool,
    pub damage: i32,
    pub show_hp: bool,
    pub hp: i32,
    pub max_hp: i32,
}

impl Door {
    pub fn apply(&mut self, update: &DoorStatusUpdate) {
        self.status_received = self.info_door_id.is_some();
        self.door_id = update.door_id;
        self.closed = update.closed;
        self.damage = update.damage;
        self.show_hp = update.show_hp;
        self.hp = update.hp;
        self.max_hp = update.max_hp;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaticTarget {
    pub object_id: i32,
    pub static_object_id: i32,
    pub hp: Option<(i32, i32)>,
}

/// `fMaxHeight` and `fTotalWaveTime` of `LineageVehicle.PassengerShip`.
const WAVE_HEIGHT: f32 = 4.0;
const WAVE_SECONDS: f32 = 6.0;
const ROTATION_UNIT: f32 = std::f32::consts::TAU / 65536.0;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Vehicle {
    pub position: Vec3,
    /// The way of the bow, in rotation units. A fraction of a unit counts at a high frame rate.
    pub heading: f32,
    pub dest: Option<Vec3>,
    pub move_speed: i32,
    pub rotation_speed: i32,
    pub state: i32,
    /// Seconds into the wave that rocks a vehicle without a destination.
    pub wave: f32,
}

impl Vehicle {
    pub fn from_info(info: &VehicleInfo) -> Vehicle {
        Vehicle {
            position: Vec3::new(info.x as f32, info.y as f32, info.z as f32),
            heading: info.heading as f32,
            ..Default::default()
        }
    }

    pub fn depart(&mut self, departure: &VehicleDeparture) {
        self.move_speed = departure.move_speed;
        self.rotation_speed = departure.rotation_speed;
        self.dest = Some(Vec3::new(departure.to_x as f32, departure.to_y as f32, departure.to_z as f32));
    }

    /// The yaw of the actor, in rotation units: the bow of the mesh is at local -Y.
    pub fn rotation(&self) -> f32 {
        self.heading + 16384.0
    }

    pub fn yaw(&self) -> f32 {
        self.rotation() * ROTATION_UNIT
    }

    /// `PassengerShip.Tick`: it sails where the bow points while it turns to the destination of the last departure, and
    /// rocks on the waves without one. The server sends no position on the way.
    pub fn tick(&mut self, dt: f32) {
        let Some(dest) = self.dest else {
            let height = |time: f32| WAVE_HEIGHT * (time / WAVE_SECONDS * std::f32::consts::TAU).sin();
            let wave = (self.wave + dt) % WAVE_SECONDS;
            self.position.z += height(wave) - height(self.wave);
            self.wave = wave;
            return;
        };
        let way = (dest - self.position).with_z(0.0);
        let advance = self.move_speed as f32 * dt;
        if way.length() < advance {
            self.position = dest.with_z(self.position.z);
            self.dest = None;
            return;
        }
        let most = self.rotation_speed as f32 * dt;
        let turn = (crate::movement::heading_of(way) as f32 - self.heading + 32768.0).rem_euclid(65536.0) - 32768.0;
        self.heading += turn.clamp(-most, most);
        self.position += (Vec2::from_angle(self.heading * ROTATION_UNIT) * advance).extend(0.0);
    }
}

/// Where a pawn stands and walks to on a vehicle, in the coordinates of the deck.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Passenger {
    pub vehicle_id: i32,
    pub position: Vec3,
    pub dest: Option<Vec3>,
}

/// Reuse times of item groups. The client files do not say which items share a group: an item is known to belong to one
/// once the server has named it.
#[derive(Debug, Default)]
pub struct ItemReuse {
    groups: HashMap<i32, i32>,
    running: HashMap<i32, (Instant, SharedGroupItem)>,
}

impl ItemReuse {
    pub fn start(&mut self, reuse: SharedGroupItem, now: Instant) {
        self.groups.insert(reuse.item_id, reuse.group_id);
        self.running.insert(reuse.group_id, (now, reuse));
    }

    /// When the reuse of the item was announced, and its times in seconds.
    pub fn of(&self, item_id: i32) -> Option<(Instant, SharedGroupItem)> {
        self.running.get(self.groups.get(&item_id)?).copied()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Pet {
    pub info: PetInfo,
    pub max_time: i32,
    pub remaining_time: i32,
}

impl Pet {
    pub fn apply_status(&mut self, status: &PetStatusUpdate) {
        let info = &mut self.info;
        info.x = status.x;
        info.y = status.y;
        info.z = status.z;
        info.fed = status.fed;
        info.max_fed = status.max_fed;
        info.hp = status.hp;
        info.max_hp = status.max_hp;
        info.mp = status.mp;
        info.max_mp = status.max_mp;
        info.level = status.level;
        info.exp = status.exp;
        info.exp_this_level = status.exp_this_level;
        info.exp_next_level = status.exp_next_level;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraCommand {
    Special(SpecialCamera),
    Normal,
    Mode(i32),
}

#[derive(Debug, Clone, Default)]
pub struct Effects {
    pub sounds: VecDeque<PlaySound>,
    pub camera_commands: VecDeque<CameraCommand>,
    pub earthquakes: VecDeque<Earthquake>,
    pub firecrackers: VecDeque<i32>,
    pub sweepable_deaths: VecDeque<i32>,
    pub equip_sounds: VecDeque<i32>,
    /// Object ids and `SocialAction` ids the engine answers with an effect of its own (15 level up, 17 cursed weapon).
    pub social_effects: VecDeque<(i32, i32)>,
    /// The winners of monster races, which the engine shows with an effect and a sound.
    pub race_winners: VecDeque<i32>,
    pub enter_effects: VecDeque<crate::enter_event::EnterEffect>,
    pub enter_sounds: VecDeque<crate::enter_event::EnterSound>,
}

impl Effects {
    pub fn take_camera_commands(&mut self) -> Vec<CameraCommand> {
        self.camera_commands.drain(..).collect()
    }

    pub fn take_firecrackers(&mut self) -> Vec<i32> {
        self.firecrackers.drain(..).collect()
    }

    pub fn take_social_effects(&mut self) -> Vec<(i32, i32)> {
        self.social_effects.drain(..).collect()
    }

    pub fn take_race_winners(&mut self) -> Vec<i32> {
        self.race_winners.drain(..).collect()
    }

    pub fn take_equip_sounds(&mut self) -> Vec<i32> {
        self.equip_sounds.drain(..).collect()
    }

    pub fn take_enter_effects(&mut self) -> Vec<crate::enter_event::EnterEffect> {
        self.enter_effects.drain(..).collect()
    }

    pub fn take_enter_sounds(&mut self) -> Vec<crate::enter_event::EnterSound> {
        self.enter_sounds.drain(..).collect()
    }

    pub fn take_sweepable_deaths(&mut self) -> Vec<i32> {
        self.sweepable_deaths.drain(..).collect()
    }

    pub fn take_earthquakes(&mut self) -> Vec<Earthquake> {
        self.earthquakes.drain(..).collect()
    }

    pub fn push_sound(&mut self, sound: PlaySound) {
        if self.sounds.len() == SOUND_QUEUE {
            self.sounds.pop_front();
        }
        self.sounds.push_back(sound);
    }

    pub fn take_sounds(&mut self) -> Vec<PlaySound> {
        self.sounds.drain(..).collect()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Trade {
    pub partner_id: Option<i32>,
    pub mine: Vec<TradeItem>,
    pub theirs: Vec<TradeItem>,
    pub tradable: Vec<TradeItem>,
    pub last_result: Option<bool>,
}

impl Trade {
    pub fn start(&mut self, start: &TradeStart) {
        self.partner_id = Some(start.partner_id);
        self.tradable = start.items.clone();
        self.mine.clear();
        self.theirs.clear();
        self.last_result = None;
    }

    pub fn done(&mut self, success: bool) {
        self.partner_id = None;
        self.mine.clear();
        self.theirs.clear();
        self.tradable.clear();
        self.last_result = Some(success);
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PledgeRecord {
    pub enemy_pledge_id: i32,
    pub surrender_war_id: i32,
    pub pledge_id: i32,
    pub name: String,
    pub ally_name: String,
    pub crest_id: i32,
    pub ally_id: i32,
    pub ally_crest_id: i32,
    pub large_crest_id: i32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pledge {
    pub info: Option<PledgeShowMemberListAll>,
    pub members: Vec<PledgeMember>,
    pub summary: Option<PledgeInfo>,
    pub last_update: Option<PledgeShowInfoUpdate>,
    pub crests: HashMap<i32, Vec<u8>>,
    pub ally_crests: HashMap<i32, Vec<u8>>,
    pub large_crests: HashMap<i32, Vec<u8>>,
    pub joined_pledge_id: Option<i32>,
    pub power: Option<ManagePledgePower>,
    /// The rank whose rights the player asked for last.
    pub asked_rank: i32,
    pub list_reset: u32,
    pub listed: Vec<bool>,
}

impl Pledge {
    fn align_listed(&mut self) {
        self.listed.truncate(self.members.len());
        while self.listed.len() < self.members.len() {
            self.listed.push(self.members[self.listed.len()].online_object_id > 0);
        }
    }

    fn find(&self, name: &str) -> Option<usize> {
        if name.is_empty() {
            return None;
        }
        self.members.iter().position(|m| !m.name.is_empty() && m.name.eq_ignore_ascii_case(name))
    }

    pub fn listed_online(&self, index: usize) -> bool {
        self.listed.get(index).copied().unwrap_or_else(|| self.members.get(index).is_some_and(|m| m.online_object_id > 0))
    }

    /// Takes the members of one unit of the clan. The clan itself is unit 0; the academy, the royal guards and the
    /// orders of knights can follow it with a list of their own.
    pub fn apply_list(&mut self, list: &PledgeShowMemberListAll) {
        if list.pledge_type == 0 {
            self.members.clear();
            self.listed.clear();
            self.list_reset = self.list_reset.wrapping_add(1);
            self.info = Some(list.clone());
        } else {
            let unit = self.members.iter().filter(|member| member.pledge_type == list.pledge_type);
            for name in unit.map(|member| member.name.clone()).collect::<Vec<_>>() {
                self.remove(&name);
            }
        }
        for member in &list.members {
            self.upsert(member);
        }
    }

    pub fn update_existing(&mut self, member: &PledgeMember) {
        self.align_listed();
        let Some(index) = self.find(&member.name) else { return };
        let known = &mut self.members[index];
        known.level = member.level;
        known.has_sponsor = member.has_sponsor;
        if member.online_object_id > 0 {
            if member.class_id > -1 {
                known.class_id = member.class_id;
            }
            known.online_object_id = member.online_object_id;
            known.pledge_type = member.pledge_type;
            self.listed[index] = true;
        } else {
            self.listed[index] = false;
        }
    }

    pub fn clear_header(&mut self) {
        self.list_reset = self.list_reset.wrapping_add(1);
        self.members.clear();
        self.listed.clear();
        if let Some(info) = self.info.as_mut() {
            info.pledge_id = 0;
            info.name.clear();
            info.leader_name.clear();
            info.crest_id = 0;
            info.level = 0;
            info.castle_id = 0;
            info.hideout_id = 0;
            info.my_level = 0;
            info.dissolving = 0;
        }
    }

    pub fn upsert(&mut self, member: &PledgeMember) {
        self.align_listed();
        match self.find(&member.name) {
            Some(index) => {
                let known = &mut self.members[index];
                known.level = member.level;
                if member.class_id > -1 {
                    known.class_id = member.class_id;
                }
                known.pledge_type = member.pledge_type;
                self.listed[index] = member.online_object_id > 0;
            }
            None => {
                self.members.push(member.clone());
                self.listed.push(member.online_object_id > 0);
            }
        }
    }

    pub fn remove(&mut self, name: &str) {
        self.align_listed();
        if let Some(index) = self.members.iter().position(|m| m.name.eq_ignore_ascii_case(name)) {
            self.members.remove(index);
            self.listed.remove(index);
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RadarState {
    pub enabled: bool,
    pub target: Option<[f32; 3]>,
    pub points: Vec<[i32; 3]>,
    pub map_points: Vec<[i32; 3]>,
    pub show_time: bool,
    /// Where the chosen step of a quest sends the player.
    quest: Option<[f32; 3]>,
    /// The arrow has led the player to `quest`.
    quest_reached: bool,
}

fn remove_stepping_past(list: &mut Vec<[i32; 3]>, item: [i32; 3]) {
    let mut index = 0;
    while index < list.len() {
        if list[index] == item {
            list.remove(index);
        }
        index += 1;
    }
}

impl RadarState {
    pub fn apply_control(&mut self, mode: i32, kind: i32, point: [i32; 3]) {
        let radar = matches!(kind, 0 | 2);
        let map = matches!(kind, 1 | 2);
        match mode {
            0 => {
                self.enabled = true;
                self.target = Some(point.map(|v| v as f32));
                if radar {
                    self.points.push(point);
                }
                if map {
                    self.map_points.push(point);
                }
            }
            1 => {
                if radar {
                    remove_stepping_past(&mut self.points, point);
                }
                if map {
                    remove_stepping_past(&mut self.map_points, point);
                }
            }
            2 => {
                self.enabled = false;
                self.points.clear();
                self.map_points.clear();
            }
            _ => {}
        }
    }

    pub fn delete(&mut self, point: [i32; 3]) {
        self.apply_control(1, 2, point);
    }

    pub fn set_quest(&mut self, target: Option<[f32; 3]>) {
        if self.quest != target {
            self.quest = target;
            self.quest_reached = false;
        }
    }

    pub fn quest(&self) -> Option<[f32; 3]> {
        self.quest
    }

    /// The place the arrow points to. One that the server gives goes before the one of a quest.
    pub fn arrow(&self) -> Option<[f32; 3]> {
        if self.enabled {
            Some(self.target.unwrap_or_default())
        } else {
            self.quest.filter(|_| !self.quest_reached)
        }
    }

    /// Ends the arrow at its target.
    pub fn arrived(&mut self) {
        if self.enabled {
            self.apply_control(2, 0, [0; 3]);
        } else {
            self.quest_reached = true;
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PrivateStores {
    pub manage_sell: Option<PrivateStoreManageListSell>,
    pub sell: Option<PrivateStoreListSell>,
    pub manage_buy: Option<PrivateStoreManageListBuy>,
    pub buy: Option<PrivateStoreListBuy>,
    pub sell_messages: HashMap<i32, String>,
    pub buy_messages: HashMap<i32, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tutorial {
    pub html: Option<String>,
    pub question_mark: Option<i32>,
    pub client_event: Option<i32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Henna {
    pub equip_list: Option<HennaEquipList>,
    pub item_info: Option<HennaItemInfo>,
    pub info: Option<HennaInfo>,
    pub unequip_list: Option<HennaEquipList>,
    pub unequip_info: Option<HennaItemInfo>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Friends {
    pub list: Vec<Friend>,
    pub messages: Vec<FriendRecvMsg>,
}

pub const FRIEND_ACTION_ADD: i32 = 1;
pub const FRIEND_ACTION_UPDATE: i32 = 2;
pub const FRIEND_ACTION_REMOVE: i32 = 3;
/// "$s1 has been deleted from your friends list."
pub const SYSMSG_FRIEND_DELETED: i32 = 481;

impl Friends {
    pub fn sort(&mut self) {
        self.list.sort_by(|a, b| {
            b.online.cmp(&a.online).then_with(|| a.name.encode_utf16().cmp(b.name.encode_utf16()))
        });
    }

    pub fn apply_packet(&mut self, packet: &l2_net::game::L2Friend) {
        let friend = Friend {
            object_id: packet.values[1],
            name: packet.name.clone(),
            online: packet.tail[0] != 0,
            tail: packet.tail[1],
        };
        let position = self.list.iter().position(|known| known.name == friend.name);
        match (packet.values[0], position) {
            (FRIEND_ACTION_ADD, Some(index)) | (FRIEND_ACTION_UPDATE, Some(index)) => self.list[index] = friend,
            (FRIEND_ACTION_ADD, None) => self.list.push(friend),
            (FRIEND_ACTION_REMOVE, Some(index)) => {
                self.list.remove(index);
            }
            _ => return,
        }
        self.sort();
    }

    pub fn apply_status(&mut self, status: &l2_net::game::L2FriendStatus) {
        if let Some(friend) = self.list.iter_mut().find(|known| known.name == status.name) {
            friend.online = status.value != 0;
            friend.object_id = status.status;
            self.sort();
        }
    }

    /// The server deletes a friend who is offline with this message alone, without an `L2Friend`. It has the name as the
    /// player typed it.
    pub fn apply_system_message(&mut self, message: &SystemMessage) {
        if let (SYSMSG_FRIEND_DELETED, [SystemMessageArg::Text(name)]) = (message.id, message.args.as_slice()) {
            self.list.retain(|friend| friend.name.to_lowercase() != name.to_lowercase());
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Windows {
    pub sell: Option<ShopList>,
    pub buy: Option<ShopList>,
    pub warehouse: Option<WarehouseList>,
    pub warehouse_deposit: bool,
    pub board: Option<ShowBoard>,
    pub chosen_item_id: Option<i32>,
    pub quests: Vec<QuestState>,
    pub enchant_result: Option<i32>,
    pub learnable: Option<AcquireSkillList>,
    pub skill_info: Option<AcquireSkillInfo>,
    pub party_rooms: Option<PartyMatchList>,
    pub party_room: Option<PartyMatchDetail>,
    pub minimap: Option<ShowMinimap>,
    pub pet_items: Vec<InventoryItem>,
    pub package_targets: Option<PackageToList>,
    pub package_items: Option<PackageSendableList>,
    pub multisell: Option<crate::multisell::MultiSellState>,
    pub town_map: Option<ShowTownMap>,
    pub seeds: Option<BuyListSeed>,
    pub manor: Manor,
    pub hero_tower: HeroTower,
    pub radar: RadarState,
    pub preview_list: Option<ShopPreviewList>,
    pub preview: Option<ShopPreviewInfo>,
    pub party_join_result: Option<i32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Manor {
    pub castles: Vec<ManorEntry>,
    pub seed_info: Option<SeedInfo>,
    pub crop_info: Option<CropInfo>,
    pub default_info: Option<ManorDefaultInfo>,
    pub seed_setting: Option<SeedSetting>,
    pub crop_setting: Option<CropSettingInfo>,
    pub sell_crop_list: Option<SellCropList>,
    pub procure_crop_detail: Option<ProcureCropDetail>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeroTower {
    pub list: Option<HeroList>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Siege {
    pub info: Option<CastleSiegeInfo>,
    pub attackers: Option<SiegeClanList>,
    pub defenders: Option<SiegeClanList>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recipes {
    pub book: Option<RecipeBookItemList>,
    pub make_info: Option<RecipeItemMakeInfo>,
    pub shop_manage: Option<RecipeShopManageList>,
    pub shop_sell: Option<RecipeShopSellList>,
    pub shop_item: Option<RecipeShopItemInfo>,
    pub shop_messages: HashMap<i32, String>,
}

impl Recipes {
    /// The price of the recipe in `info`, from the list of the shop when the packet has none.
    pub fn price(&self, info: &RecipeShopItemInfo) -> i32 {
        let listed = || {
            let shop = self.shop_sell.as_ref().filter(|shop| shop.manufacturer_id == info.manufacturer_id)?;
            Some(shop.items.iter().find(|item| item.recipe_id == info.recipe_id)?.cost)
        };
        info.cost.or_else(listed).unwrap_or(0)
    }
}

/// `FNMonsterRaceInfo` of the Interlude engine: a runner changes its speed after every 100 units of the track.
#[derive(Debug, Clone, PartialEq)]
pub struct Runner {
    pub object_id: i32,
    pub start: Vec3,
    /// The speeds of the packet and the one of the finish behind them.
    speeds: [f32; l2_net::game::RACE_SPEED_STEPS + 1],
    section: usize,
    /// The seconds that the speeds of the packet need for their sections.
    pub time: f32,
}

const RACE_SECTION: f32 = 100.0;
const RACE_FINISH_SPEED: f32 = 150.0;

impl Runner {
    pub fn new(monster: &l2_net::game::RaceMonster) -> Runner {
        let speed = |step| monster.speeds.get(step).map_or(RACE_FINISH_SPEED, |&speed| f32::from(speed));
        let start = Vec3::from(monster.origin.map(|v| v as f32));
        let time = monster.speeds.iter().map(|&speed| RACE_SECTION / f32::from(speed)).sum();
        Runner { object_id: monster.object_id, start, speeds: std::array::from_fn(speed), section: 0, time }
    }

    /// Whether the runner is in the section of the finish (`CheckFinished`, 0x104bc160).
    pub fn finishes(&self) -> bool {
        self.section + 1 == self.speeds.len()
    }

    /// `SetSection` (0x1040bb00) and `SetPawnSpeed` (0x1040bd10). A frame ends behind the border of the section, so the
    /// next speed makes up for the part that was run with the old one. Behind the last section the speed is zero.
    pub fn speed_at(&mut self, distance: f32) -> f32 {
        let over = distance - (self.section + 1) as f32 * RACE_SECTION;
        if over >= 0.0 && self.section < self.speeds.len() {
            if let Some([old, next, ..]) = self.speeds.get_mut(self.section..) {
                *next = RACE_SECTION / (over / *old + (RACE_SECTION - over) / *next);
            }
            self.section += 1;
        }
        self.speeds.get(self.section).copied().unwrap_or(0.0)
    }

    /// How far the runner has come `seconds` after the start (`AdjustLocation`, 0x104bbd60).
    pub fn distance_after(&self, mut seconds: f32) -> f32 {
        let mut distance = 0.0;
        for speed in self.speeds {
            let section = RACE_SECTION / speed;
            if seconds < section {
                return distance + seconds * speed;
            }
            seconds -= section;
            distance += RACE_SECTION;
        }
        distance
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct MonsterRace {
    pub runners: Vec<Runner>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rare {
    pub calculator: Option<i32>,
    pub race: Option<MonsterRace>,
    pub xmas_seal: Option<i32>,
    pub ssq_status: Option<SsqStatus>,
    pub ssq_sky: Option<l2_net::game::packets::SsqInfo>,
    pub agit_deco: Option<i32>,
}

#[cfg(test)]
mod friend_tests {
    use super::*;
    use l2_net::game::{L2Friend, L2FriendStatus};

    fn packet(action: i32, id: i32, name: &str, online: i32, tail: i32) -> L2Friend {
        L2Friend { values: [action, id], name: name.into(), tail: [online, tail] }
    }

    fn names(friends: &Friends) -> Vec<&str> {
        friends.list.iter().map(|friend| friend.name.as_str()).collect()
    }

    #[test]
    fn actions_add_update_and_remove_and_the_list_stays_online_first_then_by_name() {
        let mut friends = Friends::default();
        friends.apply_packet(&packet(FRIEND_ACTION_ADD, 1, "Zed", 0, 0));
        friends.apply_packet(&packet(FRIEND_ACTION_ADD, 2, "Ana", 0, 0));
        friends.apply_packet(&packet(FRIEND_ACTION_ADD, 3, "Bo", 1, 9));
        assert_eq!(names(&friends), vec!["Bo", "Ana", "Zed"]);
        friends.apply_packet(&packet(FRIEND_ACTION_UPDATE, 4, "Zed", 1, 0));
        assert_eq!(names(&friends), vec!["Bo", "Zed", "Ana"]);
        assert_eq!(friends.list[1].object_id, 4);
        friends.apply_packet(&packet(FRIEND_ACTION_UPDATE, 5, "Nobody", 1, 0));
        assert_eq!(friends.list.len(), 3);
        friends.apply_packet(&packet(FRIEND_ACTION_REMOVE, 0, "Bo", 0, 0));
        assert_eq!(names(&friends), vec!["Zed", "Ana"]);
    }

    #[test]
    fn the_status_packet_rewrites_online_and_id_by_name_only() {
        let mut friends = Friends::default();
        friends.apply_packet(&packet(FRIEND_ACTION_ADD, 1, "Ana", 0, 7));
        friends.apply_status(&L2FriendStatus { value: 1, name: "Ana".into(), status: 44 });
        assert_eq!((friends.list[0].online, friends.list[0].object_id, friends.list[0].tail), (true, 44, 7));
        friends.apply_status(&L2FriendStatus { value: 0, name: "Other".into(), status: 1 });
        assert_eq!(friends.list.len(), 1);
    }

    #[test]
    fn the_message_alone_removes_a_friend_who_is_offline() {
        let mut friends = Friends::default();
        friends.apply_packet(&packet(FRIEND_ACTION_ADD, 1, "Alice", 0, 0));
        friends.apply_packet(&packet(FRIEND_ACTION_ADD, 2, "Bob", 0, 0));
        let message = |id, name: &str| SystemMessage { id, args: vec![SystemMessageArg::Text(name.into())] };
        friends.apply_system_message(&message(SYSMSG_FRIEND_DELETED + 1, "alice"));
        assert_eq!(names(&friends), vec!["Alice", "Bob"]);
        friends.apply_system_message(&message(SYSMSG_FRIEND_DELETED, "alice"));
        assert_eq!(names(&friends), vec!["Bob"]);
    }

    #[test]
    fn the_name_order_is_case_sensitive() {
        let mut friends = Friends::default();
        friends.apply_packet(&packet(FRIEND_ACTION_ADD, 1, "bob", 0, 0));
        friends.apply_packet(&packet(FRIEND_ACTION_ADD, 2, "Zoe", 0, 0));
        assert_eq!(names(&friends), vec!["Zoe", "bob"]);
    }

    #[test]
    fn member_positions_keep_insertion_order_like_the_pairs_of_a_tmap() {
        let mut positions = PositionMap::default();
        for key in [9, 3, 7] {
            positions.insert(key, [key, 0, 0]);
        }
        assert_eq!(positions.insert(3, [30, 0, 0]), Some([3, 0, 0]));
        assert_eq!(positions.iter().map(|(k, v)| (*k, v[0])).collect::<Vec<_>>(), vec![(9, 9), (3, 30), (7, 7)]);
        assert_eq!(positions.remove(&9), Some([9, 0, 0]));
        positions.insert(9, [1, 1, 1]);
        assert_eq!(positions.iter().map(|(k, _)| *k).collect::<Vec<_>>(), vec![3, 7, 9]);
        assert!(positions.contains_key(&7) && !positions.contains_key(&8));
        assert_eq!(positions.len(), 3);
    }
}

#[cfg(test)]
mod pledge_rows_tests {
    use super::*;

    fn member(name: &str, level: i32, class_id: i32, online: i32) -> PledgeMember {
        PledgeMember { name: name.into(), level, class_id, online_object_id: online, ..Default::default() }
    }

    #[test]
    fn add_member_1004dc50_on_an_existing_row_keeps_param1_and_only_moves_level_class_and_icon() {
        let mut pledge = Pledge::default();
        pledge.upsert(&member("Alice", 10, 3, 77));
        assert_eq!((pledge.members[0].online_object_id, pledge.listed_online(0)), (77, true));
        pledge.upsert(&member("ALICE", 11, -1, 0));
        assert_eq!(pledge.members.len(), 1);
        assert_eq!((pledge.members[0].level, pledge.members[0].class_id), (11, 3));
        assert_eq!((pledge.members[0].online_object_id, pledge.listed_online(0)), (77, false));
        pledge.upsert(&member("alice", 12, 5, 90));
        assert_eq!((pledge.members[0].class_id, pledge.members[0].online_object_id, pledge.listed_online(0)), (5, 77, true));
    }

    #[test]
    fn update_member_1004df30_offline_keeps_class_and_params_online_replaces_them() {
        let mut pledge = Pledge::default();
        pledge.upsert(&member("Alice", 10, 3, 77));
        pledge.update_existing(&member("alice", 20, 9, 0));
        assert_eq!((pledge.members[0].level, pledge.members[0].class_id, pledge.members[0].online_object_id), (20, 3, 77));
        assert!(!pledge.listed_online(0));
        pledge.update_existing(&member("Alice", 21, -1, 91));
        assert_eq!((pledge.members[0].class_id, pledge.members[0].online_object_id, pledge.listed_online(0)), (3, 91, true));
        pledge.update_existing(&member("Other", 5, 1, 4));
        assert_eq!(pledge.members.len(), 1);
        pledge.upsert(&member("Friend", 5, 1, 0));
        pledge.remove("ALICE");
        assert_eq!(pledge.members.len(), 1);
        assert!(!pledge.listed_online(0));
    }
}
