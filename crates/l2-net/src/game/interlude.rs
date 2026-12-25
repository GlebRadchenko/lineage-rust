//! Interlude (protocol 746) as spoken by L2J Mobius CT0.
//!
//! Interlude keeps the C4 opcode numbering; only some packet layouts changed.
//! Every reader here returns the C4 structure the rest of the client consumes.

use super::packets::{
    self as c4, CharInfo, CharSelectEntry, InventoryItem, InventoryUpdate, ItemChange, ItemList, PetInfo,
    PetStatusUpdate, ShortCutInit, Shortcut, ShortcutKind, SkillEntry, SkillList, SystemMessage, SystemMessageArg,
    UserInfoHead, counted, read_up_to,
};
use crate::wire::{Reader, Result, WireError, Writer};

pub const PROTOCOL_VERSION: i32 = 746;
pub const KEY_PACKET_LEN: usize = 23;
/// `VehicleStarted`, 0xba in C4.
pub const OP_VEHICLE_START: u8 = 0xc0;

const USER_AUGMENTATION_BLOCK: usize = 68;
const CHAR_AUGMENTATION_BLOCK: usize = 48;
/// Both blocks hold four bytes per paperdoll slot. These are the right hand and the two-handed slot in each order.
const USER_WEAPON_SLOTS: [usize; 2] = [7, 14];
const CHAR_WEAPON_SLOTS: [usize; 2] = [c4::EQUIP_RHAND, c4::EQUIP_LRHAND];
/// `UserInfo` and `CharInfo` end with the title colour and the level of the cursed weapon.
const TITLE_COLOR_FROM_END: usize = 2 * 4;
const PLEDGE_CLASS_FROM_END: usize = 4 * 4;
const ITEM_SIZE: usize = 36;
/// Follows an item in the lists that show its augmentation.
const ITEM_AUGMENTATION: usize = 8;

const SHORTCUT_ITEM: i32 = 1;
const SHORTCUT_SKILL: i32 = 2;
const SHORTCUT_ACTION: i32 = 3;
const SHORTCUT_MACRO: i32 = 4;
const SHORTCUT_RECIPE: i32 = 5;

pub fn protocol_version() -> Vec<u8> {
    let mut w = Writer::new();
    w.write_c(c4::OP_PROTOCOL_VERSION);
    w.write_d(PROTOCOL_VERSION);
    w.into_bytes()
}

/// The server reads 104 bytes after the opcode and ignores their content.
pub fn enter_world() -> Vec<u8> {
    let mut body = vec![0u8; 105];
    body[0] = c4::OP_ENTER_WORLD;
    body
}

/// Interlude appends the "moved with the mouse" flag to the C4 layout.
pub fn move_backward_to_location(target: [i32; 3], origin: [i32; 3]) -> Vec<u8> {
    let mut body = c4::move_backward_to_location(target, origin);
    body.extend_from_slice(&1i32.to_le_bytes());
    body
}

pub fn key_packet_is_protocol_refusal(body: &[u8]) -> bool {
    body.first() == Some(&c4::OP_KEY_PACKET) && body.get(1) == Some(&0)
}

/// Mobius CT0 `RestartResponse` writes the result only, without the C4 message string.
pub fn read_restart_response(body: &[u8]) -> Result<c4::RestartResponse> {
    let mut r = Reader::new(body);
    r.read_c()?;
    let result = r.read_d()?;
    let message = if r.remaining() > 0 { r.read_s()? } else { String::new() };
    Ok(c4::RestartResponse { result, message })
}

pub fn read_char_select_info(body: &[u8]) -> Result<Vec<CharSelectEntry>> {
    let mut r = Reader::new(body);
    r.read_c()?;
    let count = r.read_d()?.clamp(0, 32) as usize;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let name = r.read_s()?;
        let char_id = r.read_d()?;
        let login = r.read_s()?;
        r.read_d()?;
        let clan_id = r.read_d()?;
        r.read_d()?;
        let sex = r.read_d()?;
        let race = r.read_d()?;
        let base_class_id = r.read_d()?;
        let active = r.read_d()?;
        let x = r.read_d()?;
        let y = r.read_d()?;
        let z = r.read_d()?;
        let hp = r.read_f()?;
        let mp = r.read_f()?;
        let sp = r.read_d()?;
        let exp = r.read_q()?;
        let level = r.read_d()?;
        let karma = r.read_d()?;
        for _ in 0..9 {
            r.read_d()?;
        }
        let mut paperdoll_objects = [0i32; c4::PAPERDOLL_SLOTS];
        for slot in &mut paperdoll_objects {
            *slot = r.read_d()?;
        }
        let mut paperdoll_items = [0i32; c4::PAPERDOLL_SLOTS];
        for slot in &mut paperdoll_items {
            *slot = r.read_d()?;
        }
        let hair_style = r.read_d()?;
        let hair_color = r.read_d()?;
        let face = r.read_d()?;
        let max_hp = r.read_f()?;
        let max_mp = r.read_f()?;
        let delete_days = r.read_d()?;
        let class_id = r.read_d()?;
        let last_used = r.read_d()?;
        let enchant_effect = r.read_c()?;
        let weapon_augmentation = r.read_d()?;
        entries.push(CharSelectEntry {
            name,
            char_id,
            login,
            clan_id,
            sex,
            race,
            base_class_id,
            active,
            x,
            y,
            z,
            hp,
            mp,
            sp,
            exp,
            level,
            karma,
            paperdoll_objects,
            paperdoll_items,
            hair_style,
            hair_color,
            face,
            max_hp,
            max_mp,
            delete_days,
            class_id,
            last_used,
            enchant_effect,
            weapon_augmentation,
        });
    }
    Ok(entries)
}

struct Splice<'a> {
    source: &'a [u8],
    at: usize,
    out: Vec<u8>,
}

impl<'a> Splice<'a> {
    fn new(source: &'a [u8]) -> Self {
        Self { source, at: 0, out: Vec::with_capacity(source.len() + 32) }
    }

    fn keep(&mut self, n: usize) -> Result<()> {
        let end = self.at.checked_add(n).filter(|end| *end <= self.source.len()).ok_or(WireError::Short)?;
        self.out.extend_from_slice(&self.source[self.at..end]);
        self.at = end;
        Ok(())
    }

    fn skip(&mut self, n: usize) -> Result<()> {
        self.at = self.at.checked_add(n).filter(|end| *end <= self.source.len()).ok_or(WireError::Short)?;
        Ok(())
    }

    fn keep_string(&mut self) -> Result<()> {
        let mut end = self.at;
        loop {
            let pair = self.source.get(end..end + 2).ok_or(WireError::Short)?;
            end += 2;
            if pair == [0, 0] {
                break;
            }
        }
        self.keep(end - self.at)
    }

    fn peek_h(&self) -> Result<usize> {
        let pair = self.source.get(self.at..self.at + 2).ok_or(WireError::Short)?;
        Ok(usize::from(u16::from_le_bytes([pair[0], pair[1]])))
    }

    fn peek_d_at(&self, offset: usize) -> Result<i32> {
        let quad = self.source.get(offset..offset + 4).ok_or(WireError::Short)?;
        Ok(i32::from_le_bytes([quad[0], quad[1], quad[2], quad[3]]))
    }

    fn keep_rest(&mut self) {
        self.out.extend_from_slice(&self.source[self.at..]);
        self.at = self.source.len();
    }
}

/// The server may fill the two-handed slot, the right hand or both.
fn weapon_augmentation(s: &Splice<'_>, slots: [usize; 2]) -> Result<i32> {
    let [right, two_handed] = slots.map(|slot| s.peek_d_at(s.at + slot * 4));
    Ok(match right? {
        0 => two_handed?,
        augmentation => augmentation,
    })
}

pub fn read_user_info(body: &[u8]) -> Result<UserInfoHead> {
    let mut s = Splice::new(body);
    s.keep(1 + 5 * 4)?;
    s.keep_string()?;
    s.keep(4 * 4)?;
    let exp = s.take_exp()?;
    s.keep(14 * 4)?;
    let mut hair2 = [0; 2];
    for id in &mut hair2 {
        s.keep(c4::PAPERDOLL_HAIR2 * 4)?;
        *id = s.peek_d_at(s.at)?;
        s.skip(4)?;
    }
    let weapon_augmentation = weapon_augmentation(&s, USER_WEAPON_SLOTS)?;
    s.skip(USER_AUGMENTATION_BLOCK)?;
    s.keep(10 * 4 + 2 * 4 + 8 * 4 + 4 * 8 + 4 * 4)?;
    s.keep_string()?;
    s.keep(5 * 4 + 3 + 2 * 4)?;
    let cubics = s.peek_h()?;
    s.keep(2 + cubics * 2)?;
    s.keep(1 + 4 + 1)?;
    let privileges = s.peek_d_at(s.at)?;
    s.skip(4)?;
    s.out.extend(powers_of_privileges(privileges as u32));
    s.keep_rest();
    let title_color = s.peek_d_at(body.len() - TITLE_COLOR_FROM_END)?;
    let pledge_class = s.peek_d_at(body.len() - PLEDGE_CLASS_FROM_END)?;
    let mut head = UserInfoHead { exp, weapon_augmentation, title_color, pledge_class, ..c4::read_user_info_head(&s.out)? };
    head.paperdoll[c4::PAPERDOLL_HAIR2] = c4::PaperdollSlot { object_id: hair2[0], item_id: hair2[1] };
    Ok(head)
}

/// The privileges of a clan rank and the bits that the C4 window uses for them. The Interlude bits are in the order of
/// `ClanDrawerWnd` of the client; High Five has the same first ones.
const PRIVILEGE_BITS: [(u32, usize); 11] =
    [(1, 0), (2, 1), (3, 2), (7, 3), (10, 4), (11, 5), (13, 6), (15, 7), (18, 8), (19, 9), (5, 10)];
/// The privileges without a C4 bit are kept here, so that they survive a change of the others.
const OTHER_PRIVILEGES: std::ops::Range<usize> = 4..8;

pub fn powers_of_privileges(privileges: u32) -> [u8; c4::PLEDGE_POWER_BYTES] {
    let mut powers = [0; c4::PLEDGE_POWER_BYTES];
    let mut others = privileges;
    for (bit, power) in PRIVILEGE_BITS {
        powers[power / 8] |= u8::from(privileges >> bit & 1 != 0) << (power % 8);
        others &= !(1 << bit);
    }
    powers[OTHER_PRIVILEGES].copy_from_slice(&others.to_le_bytes());
    powers
}

pub fn privileges_of_powers(powers: &[u8; c4::PLEDGE_POWER_BYTES]) -> u32 {
    let others = u32::from_le_bytes([powers[4], powers[5], powers[6], powers[7]]);
    PRIVILEGE_BITS.iter().fold(others, |all, (bit, power)| all | u32::from(powers[power / 8] >> (power % 8) & 1) << bit)
}

/// Interlude has the unit of the clan after its id, and a number before it that repeats whether it is a unit. Each
/// member ends with whether there is a sponsor.
pub fn read_pledge_show_member_list_all(body: &[u8]) -> Result<c4::PledgeShowMemberListAll> {
    let mut s = Splice::new(body);
    s.keep(1)?;
    s.skip(4)?;
    s.keep(4)?;
    let pledge_type = s.peek_d_at(s.at)?;
    s.skip(4)?;
    s.keep_string()?;
    s.keep_string()?;
    s.keep(9 * 4)?;
    s.keep_string()?;
    s.keep(2 * 4)?;
    let count = s.peek_d_at(s.at)?;
    s.keep(4)?;
    let mut sponsors = Vec::new();
    for _ in 0..count {
        s.keep_string()?;
        s.keep(5 * 4)?;
        sponsors.push(s.peek_d_at(s.at)? != 0);
        s.skip(4)?;
    }
    let mut list = c4::read_pledge_show_member_list_all(&s.out)?;
    list.pledge_type = pledge_type;
    for (member, has_sponsor) in list.members.iter_mut().zip(sponsors) {
        member.pledge_type = pledge_type;
        member.has_sponsor = has_sponsor;
    }
    Ok(list)
}

pub fn read_pledge_show_member_list_add(body: &[u8]) -> Result<c4::PledgeMember> {
    let mut r = Reader::new(body);
    r.read_c()?;
    let member = c4::read_pledge_member(&mut r)?;
    Ok(c4::PledgeMember { pledge_type: r.read_d()?, ..member })
}

pub fn read_pledge_show_member_list_update(body: &[u8]) -> Result<c4::PledgeMember> {
    let mut r = Reader::new(body);
    r.read_c()?;
    let member = c4::read_pledge_member(&mut r)?;
    Ok(c4::PledgeMember { pledge_type: r.read_d()?, has_sponsor: r.read_d()? != 0, ..member })
}

/// Interlude has the kind of the clan unit after the id of the clan, and whether a member has a sponsor.
pub fn read_gm_view_pledge_info(body: &[u8]) -> Result<c4::GmViewPledgeInfo> {
    let mut s = Splice::new(body);
    s.keep(1)?;
    s.keep_string()?;
    s.keep(4)?;
    s.skip(4)?;
    s.keep_string()?;
    s.keep_string()?;
    s.keep(9 * 4)?;
    s.keep_string()?;
    s.keep(2 * 4)?;
    let count = s.peek_d_at(s.at)?;
    s.keep(4)?;
    for _ in 0..count {
        s.keep_string()?;
        s.keep(5 * 4)?;
        s.skip(4)?;
    }
    c4::read_gm_view_pledge_info(&s.out)
}

/// The rank of a clan member, 1 to 9, and what this rank may do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PledgeMemberPower {
    pub rank: i32,
    pub name: String,
    pub powers: [u8; c4::PLEDGE_POWER_BYTES],
}

pub const EX_PLEDGE_RECEIVE_POWER_INFO: u16 = 0x3c;

pub fn read_ex_pledge_receive_power_info(body: &[u8]) -> Result<PledgeMemberPower> {
    let mut r = Reader::new(body);
    r.read_c()?;
    r.read_h()?;
    let rank = r.read_d()?;
    let name = r.read_s()?;
    let powers = powers_of_privileges(r.read_d()? as u32);
    Ok(PledgeMemberPower { rank, name, powers })
}

/// Asks for [`PledgeMemberPower`]. The first int is the kind of the clan unit; the clan itself is 0.
pub fn request_pledge_member_power_info(name: &str) -> Vec<u8> {
    let mut w = Writer::new();
    w.write_c(0xd0);
    w.write_h(0x1b);
    w.write_d(0);
    w.write_s(name);
    w.into_bytes()
}

/// Gives a rank its powers. C4 has the member in place of the rank, another action, and 32 bytes.
pub fn request_pledge_rank_power(rank: i32, powers: &[u8; c4::PLEDGE_POWER_BYTES]) -> Vec<u8> {
    let mut w = Writer::new();
    w.write_c(c4::OP_REQUEST_PLEDGE_POWER);
    w.write_d(rank);
    w.write_d(2);
    w.write_d(privileges_of_powers(powers) as i32);
    w.into_bytes()
}

/// In the C4 window's bits, as [`PledgeMemberPower`].
pub fn read_manage_pledge_power(body: &[u8]) -> Result<c4::ManagePledgePower> {
    let power = c4::read_manage_pledge_power(body)?;
    let privileges = u32::from_le_bytes([power.powers[0], power.powers[1], power.powers[2], power.powers[3]]);
    Ok(c4::ManagePledgePower { powers: powers_of_privileges(privileges), ..power })
}

pub const EX_PLEDGE_SKILL_LIST: u16 = 0x39;
pub const EX_PLEDGE_SKILL_LIST_ADD: u16 = 0x3a;
pub const EX_PLEDGE_POWER_GRADE_LIST: u16 = 0x3b;
pub const EX_PLEDGE_RECEIVE_MEMBER_INFO: u16 = 0x3d;
pub const EX_PLEDGE_RECEIVE_WAR_LIST: u16 = 0x3e;
pub const EX_PLEDGE_RECEIVE_SUB_PLEDGE_CREATED: u16 = 0x3f;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PledgeSkill {
    pub id: i32,
    pub level: i32,
}

/// `kind` is 0 for a war that only the clan declared, 1 for one that was only declared on it and 2 for both. L2J Mobius
/// writes the side of the list into both numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PledgeWar {
    pub clan: String,
    pub kind: i32,
    pub period: i32,
}

/// What the server says about the clan beside its members and the powers of a rank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PledgeEvent {
    Skills(Vec<PledgeSkill>),
    SkillAdded(PledgeSkill),
    /// Each rank with the number of its members.
    Ranks(Vec<[i32; 2]>),
    /// `partner` is the apprentice or the sponsor.
    Member { pledge_type: i32, name: String, title: String, rank: i32, unit: String, partner: String },
    /// `side` is 0 for the wars that the clan declared and 1 for those declared on it.
    Wars { side: i32, page: i32, clans: Vec<PledgeWar> },
    /// L2J Mobius writes 1 in place of the clan id.
    Unit { pledge_id: i32, pledge_type: i32, name: String, leader: String },
}

pub fn read_ex_pledge(body: &[u8]) -> Result<PledgeEvent> {
    let mut r = Reader::new(body);
    r.read_c()?;
    Ok(match r.read_h()? {
        EX_PLEDGE_SKILL_LIST => {
            let declared = r.read_d()?;
            let count = counted(&r, declared, 8)?;
            let skills = (0..count).map(|_| Ok(PledgeSkill { id: r.read_d()?, level: r.read_d()? }));
            PledgeEvent::Skills(skills.collect::<Result<_>>()?)
        }
        EX_PLEDGE_SKILL_LIST_ADD => PledgeEvent::SkillAdded(PledgeSkill { id: r.read_d()?, level: r.read_d()? }),
        EX_PLEDGE_POWER_GRADE_LIST => {
            let declared = r.read_d()?;
            let ranks = (0..counted(&r, declared, 8)?).map(|_| Ok([r.read_d()?, r.read_d()?]));
            PledgeEvent::Ranks(ranks.collect::<Result<_>>()?)
        }
        EX_PLEDGE_RECEIVE_MEMBER_INFO => PledgeEvent::Member {
            pledge_type: r.read_d()?,
            name: r.read_s()?,
            title: r.read_s()?,
            rank: r.read_d()?,
            unit: r.read_s()?,
            partner: r.read_s()?,
        },
        EX_PLEDGE_RECEIVE_WAR_LIST => {
            let (side, page, declared) = (r.read_d()?, r.read_d()?, r.read_d()?);
            let clans = (0..counted(&r, declared, 10)?)
                .map(|_| Ok(PledgeWar { clan: r.read_s()?, kind: r.read_d()?, period: r.read_d()? }));
            PledgeEvent::Wars { side, page, clans: clans.collect::<Result<_>>()? }
        }
        _ => PledgeEvent::Unit {
            pledge_id: r.read_d()?,
            pledge_type: r.read_d()?,
            name: r.read_s()?,
            leader: r.read_s()?,
        },
    })
}

/// What the clan windows ask for. A `rank` is 1 to 9.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PledgeRequest {
    /// `set` makes the two members sponsor and apprentice; without it they part.
    Partner { set: bool, member: String, partner: String },
    Ranks,
    RankPowers { rank: i32 },
    SetRank { member: String, rank: i32 },
    Member { pledge_type: i32, name: String },
    Wars { page: i32, side: i32 },
    /// `chosen` is 0 when no member of the other unit is chosen to change places with.
    ChangeUnit { chosen: i32, member: String, pledge_type: i32, other: String },
}

pub fn request_pledge(request: &PledgeRequest) -> Vec<u8> {
    let mut w = Writer::new();
    let mut ex = |sub: u16| {
        w.write_c(0xd0);
        w.write_h(sub);
    };
    match request {
        PledgeRequest::Partner { set, member, partner } => {
            ex(0x19);
            w.write_d(i32::from(*set));
            w.write_s(member);
            w.write_s(partner);
        }
        PledgeRequest::Ranks => ex(0x1a),
        PledgeRequest::RankPowers { rank } => {
            w.write_c(c4::OP_REQUEST_PLEDGE_POWER);
            w.write_d(*rank);
            w.write_d(1);
        }
        PledgeRequest::SetRank { member, rank } => {
            ex(0x1c);
            w.write_s(member);
            w.write_d(*rank);
        }
        PledgeRequest::Member { pledge_type, name } => {
            ex(0x1d);
            w.write_d(*pledge_type);
            w.write_s(name);
        }
        PledgeRequest::Wars { page, side } => {
            ex(0x1e);
            w.write_d(*page);
            w.write_d(*side);
        }
        PledgeRequest::ChangeUnit { chosen, member, pledge_type, other } => {
            ex(0x24);
            w.write_d(*chosen);
            w.write_s(member);
            w.write_d(*pledge_type);
            w.write_s(other);
        }
    }
    w.into_bytes()
}

pub fn read_char_info(body: &[u8]) -> Result<CharInfo> {
    let mut s = Splice::new(body);
    s.keep(1 + 5 * 4)?;
    s.keep_string()?;
    s.keep(3 * 4 + c4::EQUIP_HAIR2 * 4)?;
    let hair2 = s.peek_d_at(s.at)?;
    s.skip(4)?;
    let weapon_augmentation = weapon_augmentation(&s, CHAR_WEAPON_SLOTS)?;
    s.skip(CHAR_AUGMENTATION_BLOCK)?;
    s.keep_rest();
    let mut info = c4::read_char_info(&s.out)?;
    info.weapon_augmentation = weapon_augmentation;
    // the int C4 reads as the heading is the vehicle here;
    // Interlude appends heading, pledge class, pledge type, title colour and cursed weapon level to the C4 tail.
    info.vehicle_id = info.heading;
    let tail = 5 * 4;
    if body.len() >= tail {
        info.heading = s.peek_d_at(body.len() - tail)?;
        info.title_color = s.peek_d_at(body.len() - TITLE_COLOR_FROM_END)?;
        info.pledge_class = s.peek_d_at(body.len() - PLEDGE_CLASS_FROM_END)?;
    }
    // the three ints are class id, max CP and CP here; C4 reads the first as the mount
    info.active_class_id = info.mount_npc_id;
    info.mount_npc_id = 0;
    info.equipped[c4::EQUIP_HAIR2] = hair2;
    Ok(info)
}

impl Splice<'_> {
    /// Reads a 64-bit experience field and leaves an empty 32-bit one in its place for the C4 reader.
    fn take_exp(&mut self) -> Result<i64> {
        let low = i64::from(self.peek_d_at(self.at)? as u32);
        let high = i64::from(self.peek_d_at(self.at + 4)?);
        self.skip(8)?;
        self.out.extend_from_slice(&[0; 4]);
        Ok(low | (high << 32))
    }
}

/// The three experience fields are 64-bit in Interlude.
pub fn read_pet_info(body: &[u8]) -> Result<PetInfo> {
    let mut s = Splice::new(body);
    s.keep(1 + 19 * 4 + 4 * 8 + 3 * 4 + 5)?;
    s.keep_string()?;
    s.keep_string()?;
    s.keep(11 * 4)?;
    let (exp, exp_this_level, exp_next_level) = (s.take_exp()?, s.take_exp()?, s.take_exp()?);
    s.keep_rest();
    Ok(PetInfo { exp, exp_this_level, exp_next_level, ..c4::read_pet_info(&s.out)? })
}

pub fn read_pet_status_update(body: &[u8]) -> Result<PetStatusUpdate> {
    let mut s = Splice::new(body);
    s.keep(1 + 5 * 4)?;
    s.keep_string()?;
    s.keep(7 * 4)?;
    let (exp, exp_this_level, exp_next_level) = (s.take_exp()?, s.take_exp()?, s.take_exp()?);
    s.keep_rest();
    Ok(PetStatusUpdate { exp, exp_this_level, exp_next_level, ..c4::read_pet_status_update(&s.out)? })
}

const ARGUMENT_LONG_NUMBER: i32 = 6;
const ARGUMENT_ZONE_NAME: i32 = 7;
const ARGUMENT_PLAYER_NAME: i32 = 12;

/// Interlude adds 64-bit numbers, zone names and several id-only argument kinds.
pub fn read_system_message(body: &[u8]) -> Result<SystemMessage> {
    let mut r = Reader::new(body);
    r.read_c()?;
    let id = r.read_d()?;
    let declared = r.read_d()?;
    let args = read_up_to(&mut r, declared, |r| {
        let kind = r.read_d()?;
        Ok(match kind {
            c4::ARGUMENT_TEXT | ARGUMENT_PLAYER_NAME => SystemMessageArg::Text(r.read_s()?),
            c4::ARGUMENT_NUMBER => SystemMessageArg::Number(r.read_d()?),
            c4::ARGUMENT_NPC_NAME => SystemMessageArg::NpcName(r.read_d()?),
            c4::ARGUMENT_ITEM_NAME => SystemMessageArg::ItemName(r.read_d()?),
            c4::ARGUMENT_CASTLE_NAME => SystemMessageArg::CastleName(r.read_d()?),
            c4::ARGUMENT_SKILL_NAME => {
                let id = r.read_d()?;
                let level = r.read_d()?;
                SystemMessageArg::SkillName { id, level }
            }
            ARGUMENT_LONG_NUMBER => {
                SystemMessageArg::Number(r.read_q()?.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32)
            }
            ARGUMENT_ZONE_NAME => SystemMessageArg::ZoneName([r.read_d()?, r.read_d()?, r.read_d()?]),
            _ => {
                r.read_d()?;
                SystemMessageArg::Unknown { kind }
            }
        })
    })?;
    Ok(SystemMessage { id, args })
}

/// A requirement count is 64-bit on L2J Mobius and 32-bit in the original packet. The rows fill the rest of the body,
/// so its length tells them apart.
pub fn read_acquire_skill_info(body: &[u8]) -> Result<c4::AcquireSkillInfo> {
    let mut r = Reader::new(body);
    r.read_c()?;
    let (id, level, sp_cost, mode) = (r.read_d()?, r.read_d()?, r.read_d()?, r.read_d()?);
    let declared = r.read_d()?;
    let count = counted(&r, declared, 16)?;
    let wide = r.remaining() != count * 16;
    let requirements = (0..count)
        .map(|_| {
            Ok(c4::SkillRequirement {
                kind: r.read_d()?,
                item_id: r.read_d()?,
                count: if wide { i32::try_from(r.read_q()?).unwrap_or(i32::MAX) } else { r.read_d()? },
                unknown: r.read_d()?,
            })
        })
        .collect::<Result<_>>()?;
    Ok(c4::AcquireSkillInfo { id, level, sp_cost, mode, requirements })
}

/// The experience cost is 64-bit in Interlude.
pub fn read_ex_enchant_skill_list(body: &[u8]) -> Result<c4::EnchantSkillList> {
    let mut r = Reader::new(body);
    r.read_c()?;
    r.read_h()?;
    let declared = r.read_d()?;
    let count = counted(&r, declared, 20)?;
    let entries = (0..count)
        .map(|_| Ok([r.read_d()?, r.read_d()?, r.read_d()?, i32::try_from(r.read_q()?).unwrap_or(i32::MAX)]))
        .collect::<Result<_>>()?;
    Ok(c4::EnchantSkillList { entries })
}

/// The experience cost is 64-bit in Interlude.
pub fn read_ex_enchant_skill_info(body: &[u8]) -> Result<c4::EnchantSkillInfo> {
    let mut r = Reader::new(body);
    r.read_c()?;
    r.read_h()?;
    let (id, level, sp_cost) = (r.read_d()?, r.read_d()?, r.read_d()?);
    let exp_cost = i32::try_from(r.read_q()?).unwrap_or(i32::MAX);
    let header = [id, level, sp_cost, exp_cost, r.read_d()?];
    let declared = r.read_d()?;
    let count = counted(&r, declared, 16)?;
    let entries =
        (0..count).map(|_| Ok([r.read_d()?, r.read_d()?, r.read_d()?, r.read_d()?])).collect::<Result<_>>()?;
    Ok(c4::EnchantSkillInfo { header, entries })
}

pub const EX_CURSED_WEAPON_LIST: u16 = 0x45;
pub const EX_CURSED_WEAPON_LOCATION: u16 = 0x46;
pub const EX_SHOW_SCREEN_MESSAGE: u16 = 0x38;
pub const EX_PC_CAFE_POINT_INFO: u16 = 0x31;
pub const EX_SET_COMPASS_ZONE_CODE: u16 = 0x32;
pub const EX_RED_SKY: u16 = 0x40;
pub const EX_SHOW_PC_CAFE_COUPON: u16 = 0x43;
pub const EX_USE_SHARED_GROUP_ITEM: u16 = 0x49;
pub const EX_DUEL_ASK_START: u16 = 0x4b;
pub const EX_DUEL_READY: u16 = 0x4c;
pub const EX_DUEL_START: u16 = 0x4d;
pub const EX_DUEL_END: u16 = 0x4e;
pub const EX_DUEL_UPDATE_USER_INFO: u16 = 0x4f;
pub const EX_SHOW_VARIATION_MAKE_WINDOW: u16 = 0x50;
pub const EX_SHOW_VARIATION_CANCEL_WINDOW: u16 = 0x51;
pub const EX_PUT_ITEM_RESULT_FOR_VARIATION_MAKE: u16 = 0x52;
pub const EX_PUT_INTENSIVE_RESULT_FOR_VARIATION_MAKE: u16 = 0x53;
pub const EX_PUT_COMMISSION_RESULT_FOR_VARIATION_MAKE: u16 = 0x54;
pub const EX_VARIATION_RESULT: u16 = 0x55;
pub const EX_PUT_ITEM_RESULT_FOR_VARIATION_CANCEL: u16 = 0x56;
pub const EX_VARIATION_CANCEL_RESULT: u16 = 0x57;
/// `ExShowSlideshowKamael`: nothing follows the number.
pub const EX_SHOW_SLIDESHOW_KAMAEL: u16 = 0x5B;

pub fn request_cursed_weapon_list() -> Vec<u8> {
    vec![0xd0, 0x22, 0x00]
}

pub fn request_cursed_weapon_location() -> Vec<u8> {
    vec![0xd0, 0x23, 0x00]
}

pub fn read_ex_cursed_weapon_list(body: &[u8]) -> Result<Vec<i32>> {
    let mut r = Reader::new(body);
    r.read_c()?;
    r.read_h()?;
    let count = usize::try_from(r.read_d()?).map_err(|_| WireError::Short)?;
    if count > r.remaining() / 4 {
        return Err(WireError::Short);
    }
    (0..count).map(|_| r.read_d()).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CursedWeaponLocation {
    pub item_id: i32,
    /// 1 while a player wields it, 0 while it lies on the ground.
    pub activated: i32,
    pub position: [i32; 3],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaidPoints {
    pub npc_id: i32,
    pub season: i32,
    pub total: i32,
}

/// The raid bosses that the player took part in killing. Rank 0 is no rank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaidRecord {
    pub rank: i32,
    pub season_points: i32,
    pub bosses: Vec<RaidPoints>,
}

pub const EX_GET_BOSS_RECORD: u16 = 0x33;

pub fn read_ex_get_boss_record(body: &[u8]) -> Result<RaidRecord> {
    let mut r = Reader::new(body);
    r.read_c()?;
    r.read_h()?;
    let rank = r.read_d()?;
    let season_points = r.read_d()?;
    let declared = r.read_d()?;
    let bosses = (0..counted(&r, declared, 3 * 4)?)
        .map(|_| Ok(RaidPoints { npc_id: r.read_d()?, season: r.read_d()?, total: r.read_d()? }))
        .collect::<Result<_>>()?;
    Ok(RaidRecord { rank, season_points, bosses })
}

pub fn request_get_boss_record() -> Vec<u8> {
    let mut w = Writer::new();
    w.write_c(0xd0);
    w.write_h(0x18);
    w.write_d(0);
    w.into_bytes()
}

pub fn read_ex_cursed_weapon_location(body: &[u8]) -> Result<Vec<CursedWeaponLocation>> {
    let mut r = Reader::new(body);
    r.read_c()?;
    r.read_h()?;
    let count = usize::try_from(r.read_d()?).map_err(|_| WireError::Short)?;
    if count > r.remaining() / 20 {
        return Err(WireError::Short);
    }
    (0..count)
        .map(|_| {
            Ok(CursedWeaponLocation {
                item_id: r.read_d()?,
                activated: r.read_d()?,
                position: [r.read_d()?, r.read_d()?, r.read_d()?],
            })
        })
        .collect()
}

/// A text on the screen. The numbers are those that `OnScreenMessageWnd` of the client reads, in its order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScreenMessage {
    /// 0 = the system message `message_id`, 1 = `text`.
    pub kind: i32,
    pub message_id: i32,
    /// The place, 1 to 8: top left, top, top right, left, middle, right, bottom, bottom right.
    pub window: i32,
    pub font_size: i32,
    /// 0 = with a shadow, 1 = small.
    pub font: i32,
    pub color: i32,
    pub shadow: i32,
    pub background: i32,
    pub life_time_ms: i32,
    /// How it fades: 0 = at once, 1 and 11 to 13 = by steps.
    pub animation: i32,
    pub text: String,
}

pub fn read_ex_show_screen_message(body: &[u8]) -> Result<ScreenMessage> {
    let mut r = Reader::new(body);
    r.read_c()?;
    r.read_h()?;
    Ok(ScreenMessage {
        kind: r.read_d()?,
        message_id: r.read_d()?,
        window: r.read_d()?,
        font_size: r.read_d()?,
        font: r.read_d()?,
        color: r.read_d()?,
        shadow: r.read_d()?,
        background: r.read_d()?,
        life_time_ms: r.read_d()?,
        animation: r.read_d()?,
        text: r.read_s()?,
    })
}

/// The kind of the place where the player stands: 8 and 9 altered, 11 siege, 12 peace, 13 Seven Signs, 14 PvP,
/// 15 field.
pub fn read_ex_set_compass_zone_code(body: &[u8]) -> Result<i32> {
    let mut r = Reader::new(body);
    r.read_c()?;
    r.read_h()?;
    r.read_d()
}

/// How many seconds the sky is red: a cursed weapon has appeared.
pub fn read_ex_red_sky(body: &[u8]) -> Result<i32> {
    let mut r = Reader::new(body);
    r.read_c()?;
    r.read_h()?;
    r.read_d()
}

/// The points of the PC cafe event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PcCafePoints {
    pub total: i32,
    /// How many came or went just now.
    pub added: i32,
    /// 0 = no event, 1 = points are given, 2 = points can be spent.
    pub period: u8,
    pub hours_left: i32,
    /// The color of `added`: 0 = usual, 1 = bonus, 2 = spent.
    pub kind: u8,
}

/// `ExPCCafePointInfo`. The number after these is not read by the window.
pub fn read_ex_pc_cafe_point_info(body: &[u8]) -> Result<PcCafePoints> {
    let mut r = Reader::new(body);
    r.read_c()?;
    r.read_h()?;
    Ok(PcCafePoints { total: r.read_d()?, added: r.read_d()?, period: r.read_c()?, hours_left: r.read_d()?, kind: r.read_c()? })
}

/// Somebody on the other side of a duel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuelOpponent {
    pub name: String,
    pub object_id: i32,
    pub class_id: i32,
    pub level: i32,
    /// Current and maximum.
    pub hp: (i32, i32),
    pub mp: (i32, i32),
    pub cp: (i32, i32),
}

/// What the server says about a duel. `party` tells a duel of two parties from one of two characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DuelEvent {
    Ask { challenger: String, party: bool },
    Ready { party: bool },
    Start { party: bool },
    End { party: bool },
    Opponent(DuelOpponent),
}

pub fn read_ex_duel(body: &[u8]) -> Result<DuelEvent> {
    let mut r = Reader::new(body);
    r.read_c()?;
    Ok(match r.read_h()? {
        EX_DUEL_ASK_START => DuelEvent::Ask { challenger: r.read_s()?, party: r.read_d()? != 0 },
        EX_DUEL_READY => DuelEvent::Ready { party: r.read_d()? != 0 },
        EX_DUEL_START => DuelEvent::Start { party: r.read_d()? != 0 },
        EX_DUEL_END => DuelEvent::End { party: r.read_d()? != 0 },
        _ => DuelEvent::Opponent(DuelOpponent {
            name: r.read_s()?,
            object_id: r.read_d()?,
            class_id: r.read_d()?,
            level: r.read_d()?,
            hp: (r.read_d()?, r.read_d()?),
            mp: (r.read_d()?, r.read_d()?),
            cp: (r.read_d()?, r.read_d()?),
        }),
    })
}

/// The number of a coupon that the player typed in the window which `EX_SHOW_PC_CAFE_COUPON` opens.
pub fn request_pc_cafe_coupon_use(coupon: &str) -> Vec<u8> {
    let mut w = Writer::new();
    w.write_c(0xd0);
    w.write_h(0x20);
    w.write_s(coupon);
    w.into_bytes()
}

pub fn request_duel_start(name: &str, party: bool) -> Vec<u8> {
    let mut w = Writer::new();
    w.write_c(0xd0);
    w.write_h(0x27);
    w.write_s(name);
    w.write_d(i32::from(party));
    w.into_bytes()
}

/// `refusing` is the option that turns every challenge down.
pub fn request_duel_answer_start(party: bool, refusing: bool, accept: bool) -> Vec<u8> {
    let mut w = Writer::new();
    w.write_c(0xd0);
    w.write_h(0x28);
    for value in [party, refusing, accept] {
        w.write_d(i32::from(value));
    }
    w.into_bytes()
}

pub fn request_duel_surrender() -> Vec<u8> {
    vec![0xd0, 0x30, 0x00]
}

/// What the server answers to the two windows that augment a weapon and take its augmentation away. A `result` of 0 is a
/// refusal; L2J Mobius sends no answer at all for an item that does not fit, only a system message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariationEvent {
    MakeWindow,
    CancelWindow,
    Target { object_id: i32, item_id: i32, result: i32 },
    /// The life stone, and the gemstones that it takes.
    Refiner { object_id: i32, item_id: i32, gemstone_item_id: i32, gemstone_count: i32, result: i32 },
    /// `item_id` and `missing` are 0 from L2J Mobius.
    Gemstone { object_id: i32, item_id: i32, count: i32, missing: i32, result: i32 },
    Made { options: [i32; 2], result: i32 },
    /// L2J Mobius fills in only the price; the object id is where the item id belongs.
    CancelItem { object_id: i32, item_id: i32, options: [i32; 2], price: i64, result: i32 },
    Cancelled { result: i32 },
}

pub fn read_ex_variation(body: &[u8]) -> Result<VariationEvent> {
    let mut r = Reader::new(body);
    r.read_c()?;
    Ok(match r.read_h()? {
        EX_SHOW_VARIATION_MAKE_WINDOW => VariationEvent::MakeWindow,
        EX_SHOW_VARIATION_CANCEL_WINDOW => VariationEvent::CancelWindow,
        EX_PUT_ITEM_RESULT_FOR_VARIATION_MAKE => {
            VariationEvent::Target { object_id: r.read_d()?, item_id: r.read_d()?, result: r.read_d()? }
        }
        EX_PUT_INTENSIVE_RESULT_FOR_VARIATION_MAKE => VariationEvent::Refiner {
            object_id: r.read_d()?,
            item_id: r.read_d()?,
            gemstone_item_id: r.read_d()?,
            gemstone_count: r.read_d()?,
            result: r.read_d()?,
        },
        EX_PUT_COMMISSION_RESULT_FOR_VARIATION_MAKE => VariationEvent::Gemstone {
            object_id: r.read_d()?,
            item_id: r.read_d()?,
            count: r.read_d()?,
            missing: r.read_d()?,
            result: r.read_d()?,
        },
        EX_VARIATION_RESULT => VariationEvent::Made { options: [r.read_d()?, r.read_d()?], result: r.read_d()? },
        EX_PUT_ITEM_RESULT_FOR_VARIATION_CANCEL => VariationEvent::CancelItem {
            object_id: r.read_d()?,
            item_id: r.read_d()?,
            options: [r.read_d()?, r.read_d()?],
            price: r.read_q()?,
            result: r.read_d()?,
        },
        _ => {
            r.read_d()?;
            VariationEvent::Cancelled { result: r.read_d()? }
        }
    })
}

/// What the player asks for in these windows. Items are given by their object ids.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariationRequest {
    ConfirmTarget { target: i32 },
    ConfirmRefiner { target: i32, refiner: i32 },
    ConfirmGemstone { target: i32, refiner: i32, gemstone: i32, count: i32 },
    Make { target: i32, refiner: i32, gemstone: i32, count: i32 },
    ConfirmCancel { target: i32 },
    Cancel { target: i32 },
}

pub fn request_variation(request: VariationRequest) -> Vec<u8> {
    let (sub, values) = match request {
        VariationRequest::ConfirmTarget { target } => (0x29, vec![target]),
        VariationRequest::ConfirmRefiner { target, refiner } => (0x2a, vec![target, refiner]),
        VariationRequest::ConfirmGemstone { target, refiner, gemstone, count } => (0x2b, vec![target, refiner, gemstone, count]),
        VariationRequest::Make { target, refiner, gemstone, count } => (0x2c, vec![target, refiner, gemstone, count]),
        VariationRequest::ConfirmCancel { target } => (0x2d, vec![target]),
        VariationRequest::Cancel { target } => (0x2e, vec![target]),
    };
    let mut w = Writer::new();
    w.write_c(0xd0);
    w.write_h(sub);
    for value in values {
        w.write_d(value);
    }
    w.into_bytes()
}

/// The items of a group cannot be used again before the time of the one that was used is over. Times are in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SharedGroupItem {
    pub item_id: i32,
    pub group_id: i32,
    pub remaining: i32,
    pub total: i32,
}

pub fn read_ex_use_shared_group_item(body: &[u8]) -> Result<SharedGroupItem> {
    let mut r = Reader::new(body);
    r.read_c()?;
    r.read_h()?;
    Ok(SharedGroupItem { item_id: r.read_d()?, group_id: r.read_d()?, remaining: r.read_d()?, total: r.read_d()? })
}

pub fn read_etc_status_update(body: &[u8]) -> Result<c4::EtcStatusUpdate> {
    let mut r = Reader::new(body);
    r.read_c()?;
    let mut values = [0; c4::ETC_STATUS_VALUES];
    for value in &mut values {
        *value = r.read_d()?;
    }
    Ok(c4::EtcStatusUpdate { values })
}

/// A system message followed by the timeout in milliseconds (0 when the server sets none) and the id of whoever asked,
/// which the answer carries back.
pub fn read_confirm_dlg(body: &[u8]) -> Result<(SystemMessage, i32, i32)> {
    let message = read_system_message(body)?;
    let mut tail = Reader::new(&body[body.len().checked_sub(8).ok_or(WireError::Short)?..]);
    Ok((message, tail.read_d()?, tail.read_d()?))
}

pub fn dlg_answer(message_id: i32, answer: i32, requester: i32) -> Vec<u8> {
    let mut body = c4::dlg_answer(message_id, answer);
    body.extend_from_slice(&requester.to_le_bytes());
    body
}

/// L2J Mobius writes the room's limit before its member count, the reverse of the original order. The limit is never
/// the smaller one.
pub fn read_party_match_list(body: &[u8]) -> Result<c4::PartyMatchList> {
    let mut list = c4::read_party_match_list(body)?;
    for room in &mut list.rooms {
        (room.members, room.max_members) =
            (room.members.min(room.max_members), room.members.max(room.max_members));
    }
    Ok(list)
}

/// L2J Mobius ends every member with a fifth int that is always 0; the original packet has four. The form that fits the
/// body to its end is the right one.
pub fn read_ex_party_room_member(body: &[u8]) -> Result<c4::PartyRoomMember> {
    let read = |ints: usize| {
        let mut r = Reader::new(body);
        r.read_c()?;
        r.read_h()?;
        let header = [r.read_d()?, r.read_d()?];
        let count = counted(&r, header[1], 4 + 2 + ints * 4)?;
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            let id = r.read_d()?;
            let name = r.read_s()?;
            let values = [r.read_d()?, r.read_d()?, r.read_d()?, r.read_d()?];
            r.read_b((ints - 4) * 4)?;
            entries.push(c4::PartyRoomMemberEntry { id, name, values });
        }
        Ok::<_, WireError>((c4::PartyRoomMember { header, entries }, r.remaining()))
    };
    let whole = |ints| read(ints).ok().filter(|(_, rest)| *rest == 0);
    whole(5).or_else(|| whole(4)).map(|(room, _)| room).ok_or(WireError::Short)
}

/// The seller and the adena come before the kind of the recipe book, which C4 has first.
pub fn read_recipe_shop_manage_list(body: &[u8]) -> Result<c4::RecipeShopManageList> {
    let mut r = Reader::new(body);
    r.read_c()?;
    let _seller = r.read_d()?;
    let _adena = r.read_d()?;
    let common = r.read_d()? != 0;
    let declared = r.read_d()?;
    let recipes = (0..counted(&r, declared, 8)?).map(|_| Ok((r.read_d()?, r.read_d()?))).collect::<Result<_>>()?;
    let declared = r.read_d()?;
    let items = (0..counted(&r, declared, 12)?)
        .map(|_| Ok(c4::ManufactureItem { recipe_id: r.read_d()?, unknown: r.read_d()?, cost: r.read_d()? }))
        .collect::<Result<_>>()?;
    Ok(c4::RecipeShopManageList { common, mp: 0, max_mp: 0, recipes, items })
}

/// C4 has neither the loot type nor the object id of each party leader.
pub fn read_ex_multi_party_command_channel_info(body: &[u8]) -> Result<c4::MultiPartyChannelInfo> {
    let mut r = Reader::new(body);
    r.read_c()?;
    r.read_h()?;
    let leader = r.read_s()?;
    let loot_type = r.read_d()?;
    let member_count = r.read_d()?;
    let declared = r.read_d()?;
    let count = counted(&r, declared, 10)?;
    let mut parties = Vec::with_capacity(count);
    for _ in 0..count {
        parties.push(c4::MultiPartyChannelParty {
            leader: r.read_s()?,
            leader_id: r.read_d()?,
            member_count: r.read_d()?,
        });
    }
    Ok(c4::MultiPartyChannelInfo { leader, loot_type, member_count, parties })
}

pub const EX_MPCC_SHOW_PARTY_MEMBER_INFO: u16 = 0x4a;

/// Asks for the members of the party that `leader_id` leads.
pub fn request_ex_mpcc_show_party_members_info(leader_id: i32) -> Vec<u8> {
    let mut w = Writer::new();
    w.write_c(0xd0);
    w.write_h(0x26);
    w.write_d(leader_id);
    w.into_bytes()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultiPartyChannelMember {
    pub name: String,
    pub object_id: i32,
    pub class_id: i32,
}

pub fn read_ex_mpcc_show_party_member_info(body: &[u8]) -> Result<Vec<MultiPartyChannelMember>> {
    let mut r = Reader::new(body);
    r.read_c()?;
    r.read_h()?;
    let declared = r.read_d()?;
    let count = counted(&r, declared, 10)?;
    (0..count)
        .map(|_| Ok(MultiPartyChannelMember { name: r.read_s()?, object_id: r.read_d()?, class_id: r.read_d()? }))
        .collect()
}

/// C4 has no kind of pledge.
pub fn request_join_pledge(object_id: i32, pledge_type: i32) -> Vec<u8> {
    let mut body = c4::request_join_pledge(object_id);
    body.extend_from_slice(&pledge_type.to_le_bytes());
    body
}

/// Interlude sends two ints more than C4; both are 0 when a room is picked from the list.
pub fn request_join_party_room(room_id: i32, location: i32) -> Vec<u8> {
    let mut body = c4::request_join_party_room(room_id, location);
    body.extend_from_slice(&[0; 8]);
    body
}

/// The game time in minutes: the value before the count that ends the fixed part of `CharacterSelectedPacket`
/// (engine 1040fde0), which hands it to `OnReceiveServerTime`.
pub fn read_char_selected_time(body: &[u8]) -> Result<i32> {
    let mut r = Reader::new(body);
    r.read_c()?;
    r.read_s()?;
    r.read_d()?;
    r.read_s()?;
    // The session, clan, look, class and position, then the health, mana, skill points and experience.
    r.read_b(10 * 4 + 2 * 8 + 4 + 8)?;
    r.read_b(41 * 4)?;
    r.read_d()
}

/// Three ints and three bytes where C4 sent five ints; the heading is gone.
pub fn read_observer_start(body: &[u8]) -> Result<c4::ObserverStart> {
    let mut r = Reader::new(body);
    r.read_c()?;
    let (x, y, z) = (r.read_d()?, r.read_d()?, r.read_d()?);
    for _ in 0..3 {
        r.read_c()?;
    }
    Ok(c4::ObserverStart { values: [x, y, z, 0, 0] })
}

/// Each entry gains a "disabled" byte.
pub fn read_gm_view_skill_info(body: &[u8]) -> Result<c4::GmViewSkillInfo> {
    let mut s = Splice::new(body);
    s.keep(1)?;
    s.keep_string()?;
    let count = usize::try_from(s.peek_d_at(s.at)?).map_err(|_| WireError::Short)?;
    s.keep(4)?;
    for _ in 0..count {
        s.keep(12)?;
        s.skip(1)?;
    }
    c4::read_gm_view_skill_info(&s.out)
}

/// Against C4 the experience is 64-bit, the paper doll has seventeen slots (hair and face, with the two-handed slot
/// repeated), 34 shorts follow it, a word sits between the class and the CP, and the noblesse and hero flags close
/// it. The values land where the C4 reader puts them.
pub fn read_gm_view_character_info(body: &[u8]) -> Result<c4::GmViewCharacterInfo> {
    let mut r = Reader::new(body);
    r.read_c()?;
    let header = [r.read_d()?, r.read_d()?, r.read_d()?, r.read_d()?, r.read_d()?];
    let name = r.read_s()?;
    let mut values = [0i32; 71];
    for value in &mut values[..4] {
        *value = r.read_d()?;
    }
    let exp = r.read_q()?;
    values[4] = i32::try_from(exp).unwrap_or(i32::MAX);
    // STR..MEN, HP, MP, SP, load, max load and the PK count.
    for value in &mut values[5..19] {
        *value = r.read_d()?;
    }
    // Object ids then item ids of the paper doll: C4 keeps sixteen of each, without the face.
    let mut doll = [0i32; 34];
    for value in &mut doll {
        *value = r.read_d()?;
    }
    values[19..35].copy_from_slice(&doll[..16]);
    values[35..51].copy_from_slice(&doll[17..33]);
    for _ in 0..34 {
        r.read_h()?;
    }
    // P. Atk to M. Def, PvP flag, karma and the eight speeds.
    for value in &mut values[51..71] {
        *value = r.read_d()?;
    }
    let floats = [r.read_f()?, r.read_f()?, r.read_f()?, r.read_f()?];
    let post_values = [r.read_d()?, r.read_d()?, r.read_d()?, r.read_d()?];
    let title = r.read_s()?;
    let tail_values = [r.read_d()?, r.read_d()?, r.read_d()?];
    let flags = [r.read_c()?, r.read_c()?, r.read_c()?];
    let kills = [r.read_d()?, r.read_d()?];
    let short_values = [r.read_h()?, r.read_h()?];
    let class_id = r.read_d()?;
    r.read_d()?;
    let final_values = [class_id, r.read_d()?, r.read_d()?];
    r.read_c()?;
    r.read_c()?;
    r.read_d()?;
    let noble = r.read_c()? != 0;
    let hero = r.read_c()? != 0;
    Ok(c4::GmViewCharacterInfo {
        header,
        name,
        values,
        floats,
        post_values,
        title,
        tail_values,
        flags,
        kills,
        short_values,
        final_values,
        exp,
        noble,
        hero,
    })
}

/// Items carry augmentation and mana.
pub fn read_gm_view_item_list(body: &[u8]) -> Result<c4::GmViewItemList> {
    let mut s = Splice::new(body);
    s.keep(1)?;
    s.keep_string()?;
    s.keep(4 + 2)?;
    let count = s.peek_h()?;
    s.keep(2)?;
    for _ in 0..count {
        s.keep(ITEM_SIZE - 8)?;
        s.skip(8)?;
    }
    c4::read_gm_view_item_list(&s.out)
}

/// Two more ints in each entry; augmentation and mana after each item.
pub fn read_multi_sell_list(body: &[u8]) -> Result<c4::MultiSellList> {
    let mut s = Splice::new(body);
    s.keep(1 + 4 * 4)?;
    let entries = s.peek_d_at(s.at)?;
    s.keep(4)?;
    for _ in 0..entries {
        s.keep(4)?;
        s.skip(2 * 4)?;
        s.keep(1)?;
        let products = s.peek_h()?;
        s.keep(2)?;
        let ingredients = s.peek_h()?;
        s.keep(2)?;
        for _ in 0..products {
            s.keep(14)?;
            s.skip(ITEM_AUGMENTATION)?;
        }
        for _ in 0..ingredients {
            s.keep(10)?;
            s.skip(ITEM_AUGMENTATION)?;
        }
    }
    c4::read_multi_sell_list(&s.out)
}

/// Both lists of a warehouse, for deposit and for withdrawal.
pub fn read_warehouse_list(body: &[u8]) -> Result<c4::WarehouseList> {
    let mut s = Splice::new(body);
    s.keep(1 + 2 + 4)?;
    let items = s.peek_h()?;
    s.keep(2)?;
    let mut augmentations = Vec::new();
    for _ in 0..items {
        s.keep(32)?;
        // two ints, the low and the high half of the value in the item lists
        augmentations.push(s.peek_d_at(s.at)? & 0xFFFF | s.peek_d_at(s.at + 4)? << 16);
        s.skip(ITEM_AUGMENTATION)?;
    }
    let mut list = c4::read_warehouse_deposit_list(&s.out)?;
    for (item, augmentation) in list.items.iter_mut().zip(augmentations) {
        item.augmentation = augmentation;
    }
    Ok(list)
}

pub fn read_gm_view_warehouse_withdraw_list(body: &[u8]) -> Result<c4::GmViewWarehouseWithdrawList> {
    let mut s = Splice::new(body);
    s.keep(1)?;
    s.keep_string()?;
    s.keep(4)?;
    let items = s.peek_h()?;
    s.keep(2)?;
    for _ in 0..items {
        let equipable = s.peek_h()? <= 3;
        s.keep(18)?;
        if equipable {
            s.keep(10)?;
            s.skip(ITEM_AUGMENTATION)?;
        }
        s.keep(4)?;
    }
    c4::read_gm_view_warehouse_withdraw_list(&s.out)
}

fn read_item(r: &mut Reader) -> Result<InventoryItem> {
    let type1 = r.read_h()? as i16;
    let object_id = r.read_d()?;
    let item_id = r.read_d()?;
    let count = r.read_d()?;
    let type2 = r.read_h()? as i16;
    let custom_type1 = r.read_h()? as i16;
    let equipped = r.read_h()? != 0;
    let body_part = r.read_d()?;
    let enchant = r.read_h()? as i16;
    let custom_type2 = r.read_h()? as i16;
    let augmentation = r.read_d()?;
    let mana = r.read_d()?;
    Ok(InventoryItem {
        type1,
        object_id,
        item_id,
        count,
        type2,
        custom_type1,
        equipped,
        body_part,
        enchant,
        custom_type2,
        augmentation,
        mana: (mana >= 0).then_some(mana),
    })
}

pub fn read_item_list(body: &[u8]) -> Result<ItemList> {
    let mut r = Reader::new(body);
    r.read_c()?;
    let show_window = r.read_h()? != 0;
    let declared = r.read_h()?;
    let count = counted(&r, i32::from(declared), ITEM_SIZE)?;
    let mut items = Vec::with_capacity(count);
    for _ in 0..count {
        items.push(read_item(&mut r)?);
    }
    Ok(ItemList { show_window, items })
}

pub fn read_inventory_update(body: &[u8]) -> Result<InventoryUpdate> {
    let mut r = Reader::new(body);
    r.read_c()?;
    let declared = r.read_h()?;
    let count = counted(&r, i32::from(declared), 2 + ITEM_SIZE)?;
    let mut changes = Vec::with_capacity(count);
    for _ in 0..count {
        let change = r.read_h()?;
        let item = read_item(&mut r)?;
        changes.push(ItemChange { change, item });
    }
    Ok(InventoryUpdate { changes })
}

pub fn read_skill_list(body: &[u8]) -> Result<SkillList> {
    let mut r = Reader::new(body);
    r.read_c()?;
    let declared = r.read_d()?;
    let count = counted(&r, declared, 13)?;
    let mut skills = Vec::with_capacity(count);
    for _ in 0..count {
        let passive = r.read_d()? != 0;
        let level = r.read_d()?;
        let id = r.read_d()?;
        r.read_c()?;
        skills.push(SkillEntry { passive, level, id });
    }
    Ok(SkillList { skills })
}

fn read_shortcut(r: &mut Reader, registering: bool) -> Result<Shortcut> {
    let kind = r.read_d()?;
    let slot = r.read_d()?;
    let mut character_type = 1;
    let kind = match kind {
        SHORTCUT_ITEM => {
            let object_id = r.read_d()?;
            if !registering {
                character_type = r.read_d()?;
                r.read_d()?;
                r.read_d()?;
                r.read_d()?;
                r.read_h()?;
                r.read_h()?;
            }
            ShortcutKind::Item { object_id }
        }
        SHORTCUT_SKILL => {
            let skill_id = r.read_d()?;
            let level = r.read_d()?;
            r.read_c()?;
            if !registering {
                character_type = r.read_d()?;
            }
            ShortcutKind::Skill { skill_id, level }
        }
        SHORTCUT_ACTION | SHORTCUT_MACRO | SHORTCUT_RECIPE => {
            let id = r.read_d()?;
            if !registering {
                character_type = r.read_d()?;
            }
            match kind {
                SHORTCUT_ACTION => ShortcutKind::Action { id },
                SHORTCUT_MACRO => ShortcutKind::Macro { id },
                _ => ShortcutKind::Recipe { id },
            }
        }
        kind => ShortcutKind::Other { kind },
    };
    if registering && r.remaining() >= 4 {
        character_type = r.read_d()?;
    }
    Ok(Shortcut { slot, kind, character_type })
}

pub fn read_short_cut_init(body: &[u8]) -> Result<ShortCutInit> {
    let mut r = Reader::new(body);
    r.read_c()?;
    let declared = r.read_d()?;
    let count = counted(&r, declared, 12)?;
    let mut shortcuts = Vec::with_capacity(count);
    for _ in 0..count {
        shortcuts.push(read_shortcut(&mut r, false)?);
    }
    Ok(ShortCutInit { shortcuts })
}

pub fn read_short_cut_register(body: &[u8]) -> Result<Shortcut> {
    let mut r = Reader::new(body);
    r.read_c()?;
    read_shortcut(&mut r, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recipe_shop_names_the_seller_and_the_adena_before_the_kind() {
        let body = |common| {
            let mut w = Writer::new();
            w.write_c(c4::OP_RECIPE_SHOP_MANAGE_LIST);
            [268_480_001, 5000, common, 1, 31, 1, 1, 31, 0, 700].into_iter().for_each(|value| w.write_d(value));
            w.into_bytes()
        };
        let list = read_recipe_shop_manage_list(&body(0)).unwrap();
        assert!(!list.common, "a dwarven recipe book");
        assert_eq!(list.recipes, [(31, 1)]);
        assert_eq!(list.items, [c4::ManufactureItem { recipe_id: 31, unknown: 0, cost: 700 }]);
        assert!(read_recipe_shop_manage_list(&body(1)).unwrap().common);
        assert!(read_recipe_shop_manage_list(&body(0)[..40]).is_err());
    }

    #[test]
    fn char_selected_carries_the_game_time_before_its_last_count() {
        let mut w = Writer::new();
        w.write_c(0x15);
        w.write_s("Spectator");
        w.write_d(268_480_001);
        w.write_s("title");
        (0..10).for_each(|value| w.write_d(value));
        w.write_f(100.0);
        w.write_f(50.0);
        w.write_d(7);
        w.write_q(1_000_000);
        (0..41).for_each(|value| w.write_d(value));
        w.write_d(1110);
        w.write_d(0);
        let body = w.into_bytes();
        assert_eq!(read_char_selected_time(&body).unwrap(), 1110);
        assert!(read_char_selected_time(&body[..body.len() - 8]).is_err());
    }

    #[test]
    fn experience_above_the_32_bit_range_is_kept() {
        let exp = [4_300_000_000i64, 4_200_000_000, 6_300_000_000];
        let mut w = Writer::new();
        w.write_c(c4::OP_PET_INFO);
        (0..19).for_each(|_| w.write_d(0));
        (0..4).for_each(|_| w.write_f(1.0));
        (0..3).for_each(|_| w.write_d(0));
        (0..5).for_each(|_| w.write_c(0));
        w.write_s("Wolf");
        w.write_s("Alice");
        (0..11).for_each(|_| w.write_d(0));
        exp.iter().for_each(|value| w.write_q(*value));
        (0..13).for_each(|_| w.write_d(0));
        w.write_h(1);
        w.write_c(0);
        w.write_h(0);
        w.write_c(2);
        w.write_d(3);
        w.write_d(4);
        let pet = read_pet_info(&w.into_bytes()).unwrap();
        assert_eq!([pet.exp, pet.exp_this_level, pet.exp_next_level], exp);
        assert_eq!((pet.mountable, pet.team, pet.soulshots_per_hit, pet.spiritshots_per_hit), (1, 2, 3, 4));

        let mut w = Writer::new();
        w.write_c(c4::OP_PET_STATUS_UPDATE);
        (0..5).for_each(|_| w.write_d(0));
        w.write_s("Alice");
        (0..7).for_each(|_| w.write_d(0));
        exp.iter().for_each(|value| w.write_q(*value));
        let pet = read_pet_status_update(&w.into_bytes()).unwrap();
        assert_eq!([pet.exp, pet.exp_this_level, pet.exp_next_level], exp);
    }

    #[test]
    fn observer_start_is_three_ints_and_three_bytes() {
        let mut w = Writer::new();
        w.write_c(0xdf);
        for v in [-52750, 138120, -2920] {
            w.write_d(v);
        }
        for v in [0, 0xc0, 0] {
            w.write_c(v);
        }
        let body = w.into_bytes();
        assert_eq!(body.len(), 16);
        assert_eq!(read_observer_start(&body).unwrap().values, [-52750, 138120, -2920, 0, 0]);
        assert!(read_observer_start(&body[..15]).is_err());
        assert!(c4::read_observer_start(&body).is_err());
    }

    #[test]
    fn protocol_version_is_five_bytes_of_746() {
        assert_eq!(protocol_version(), [0x00, 0xea, 0x02, 0, 0]);
    }

    #[test]
    fn char_info_drops_the_twelfth_slot_and_the_augmentation_block() {
        let mut w = Writer::new();
        w.write_c(0x03);
        for v in [10, 20, 30, 268, 777] {
            w.write_d(v);
        }
        w.write_s("Bot");
        for v in [1, 0, 12] {
            w.write_d(v);
        }
        for slot in 0..12 {
            w.write_d(100 + slot);
        }
        let mut augmentations = [0; CHAR_AUGMENTATION_BLOCK / 4];
        augmentations[c4::EQUIP_LRHAND] = 0x38f1_0bb8;
        for v in augmentations {
            w.write_d(v);
        }
        for v in [0, 0, 333, 444, 0, 0, 120, 80, 50, 50, 0, 0, 0, 0] {
            w.write_d(v);
        }
        for v in [1.0f64, 1.0, 8.0, 23.0] {
            w.write_f(v);
        }
        for v in [1, 2, 3] {
            w.write_d(v);
        }
        w.write_s("Title");
        for v in [5, 6, 7, 8, 0] {
            w.write_d(v);
        }
        w.write_b(&[1, 1, 0, 0, 0, 0, 0]);
        w.write_h(0);
        w.write_c(0);
        w.write_d(0);
        w.write_c(0);
        w.write_h(0);
        for v in [12, 900, 800] {
            w.write_d(v);
        }
        w.write_b(&[3, 0]);
        w.write_d(0);
        w.write_b(&[0, 0, 0]);
        for v in [0, 0, 0, 0x00ff_ffff] {
            w.write_d(v);
        }
        for v in [4096, 5, 0, 0x00ff_ff77, 0] {
            w.write_d(v);
        }
        let info = read_char_info(&w.into_bytes()).unwrap();
        assert_eq!((info.object_id, info.name.as_str(), info.class_id), (777, "Bot", 12));
        assert_eq!(info.equipped, [100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111]);
        assert_eq!((info.m_atk_speed, info.p_atk_speed, info.run_speed, info.walk_speed), (333, 444, 120, 80));
        assert_eq!((info.title.as_str(), info.clan_id, info.heading), ("Title", 5, 4096));
        assert_eq!(info.vehicle_id, 268);
        assert_eq!((info.active_class_id, info.mount_npc_id, info.enchant_effect), (12, 0, 3));
        assert_eq!((info.name_color, info.title_color, info.pledge_class), (0x00ff_ffff, 0x00ff_ff77, 5));
        assert_eq!(info.weapon_augmentation, 0x38f1_0bb8);
    }

    #[test]
    fn user_info_has_the_second_hair_slot_and_the_title_color() {
        let mut w = Writer::new();
        w.write_c(c4::OP_USER_INFO);
        w.write_b(&[0; 5 * 4]);
        w.write_s("Alice");
        w.write_b(&[0; 4 * 4 + 8 + 14 * 4]);
        for first in [100, 200] {
            (first..first + c4::PAPERDOLL_SLOTS as i32).for_each(|id| w.write_d(id));
        }
        w.write_b(&[0; USER_AUGMENTATION_BLOCK + 20 * 4 + 4 * 8 + 4 * 4]);
        w.write_s("Title");
        w.write_b(&[0; 5 * 4 + 3 + 2 * 4 + 2 + 6 + 4 + 2 * 2 + 4 + 2 + 4 * 4 + 2 + 4 + 3 + 3 * 4]);
        w.write_d(0x00ff_ffff);
        w.write_c(1);
        for v in [2, 3, 0x00ec_f9a2, 9] {
            w.write_d(v);
        }
        let head = read_user_info(&w.into_bytes()).unwrap();
        assert_eq!((head.title.as_str(), head.name_color, head.title_color, head.pledge_class), ("Title", 0x00ff_ffff, 0x00ec_f9a2, 2));
        assert_eq!(head.paperdoll[c4::PAPERDOLL_HAIR], c4::PaperdollSlot { object_id: 115, item_id: 215 });
        assert_eq!(head.paperdoll[c4::PAPERDOLL_HAIR2], c4::PaperdollSlot { object_id: 116, item_id: 216 });
    }

    #[test]
    fn user_info_translates_the_rights_in_the_clan() {
        let body = |clan_id: i32, privileges: u32| {
            let mut w = Writer::new();
            w.write_c(c4::OP_USER_INFO);
            w.write_b(&[0; 5 * 4]);
            w.write_s("Alice");
            w.write_b(&[0; 4 * 4 + 8 + 14 * 4 + 2 * 17 * 4 + USER_AUGMENTATION_BLOCK + 20 * 4 + 4 * 8 + 4 * 4]);
            w.write_s("Title");
            w.write_d(clan_id);
            w.write_b(&[0; 4 * 4 + 3 + 2 * 4 + 2 + 6]);
            w.write_d(privileges as i32);
            w.write_b(&[0; 60]);
            read_user_info(&w.into_bytes()).unwrap().social
        };
        // invite, titles, crest, war
        for (right, bit) in [1, 2, 7, 5].into_iter().enumerate() {
            assert_eq!(body(7, 1 << bit).pledge_rights(), std::array::from_fn(|other| other == right));
        }
        let all = 0x00ff_fffe;
        assert_eq!(privileges_of_powers(&body(7, all).pledge_powers), all);
        assert_eq!(body(0, all).pledge_rights(), [false; 4]);
    }

    #[test]
    fn user_info_carries_the_augmentation_of_either_weapon_slot() {
        for slot in USER_WEAPON_SLOTS {
            let mut block = [0u8; USER_AUGMENTATION_BLOCK];
            block[slot * 4..slot * 4 + 4].copy_from_slice(&77i32.to_le_bytes());
            assert_eq!(weapon_augmentation(&Splice::new(&block), USER_WEAPON_SLOTS).unwrap(), 77);
        }
    }

    #[test]
    fn acquire_skill_info_reads_both_widths_of_a_requirement_count() {
        let body = |wide: bool| {
            let mut w = Writer::new();
            w.write_c(c4::OP_ACQUIRE_SKILL_INFO);
            [1234, 3, 250_000, 0, 2].into_iter().for_each(|v| w.write_d(v));
            for (item_id, count) in [(8399, 1), (57, 7000)] {
                w.write_d(99);
                w.write_d(item_id);
                if wide { w.write_q(count) } else { w.write_d(count as i32) }
                w.write_d(50);
            }
            w.into_bytes()
        };
        for wide in [true, false] {
            let body = body(wide);
            let info = read_acquire_skill_info(&body).unwrap();
            assert_eq!((info.id, info.level, info.sp_cost, info.mode), (1234, 3, 250_000, 0));
            let rows: Vec<_> = info.requirements.iter().map(|r| (r.kind, r.item_id, r.count, r.unknown)).collect();
            assert_eq!(rows, [(99, 8399, 1, 50), (99, 57, 7000, 50)]);
            assert!(read_acquire_skill_info(&body[..body.len() - 1]).is_err());
        }
    }

    #[test]
    fn the_experience_cost_of_an_enchant_is_64_bit() {
        let mut w = Writer::new();
        w.write_c(c4::OP_EX_PACKET);
        w.write_h(c4::EX_ENCHANT_SKILL_LIST);
        w.write_d(2);
        for id in [1234, 1235] {
            [id, 101, 500_000].into_iter().for_each(|v| w.write_d(v));
            w.write_q(1_500_000);
        }
        let list = read_ex_enchant_skill_list(&w.into_bytes()).unwrap();
        assert_eq!(list.entries, [[1234, 101, 500_000, 1_500_000], [1235, 101, 500_000, 1_500_000]]);

        let mut w = Writer::new();
        w.write_c(c4::OP_EX_PACKET);
        w.write_h(c4::EX_RECEIVE_ENCHANT_SKILL_INFO);
        [1234, 101, 500_000].into_iter().for_each(|v| w.write_d(v));
        w.write_q(1_500_000);
        [82, 1, 4, 6622, 1, 0].into_iter().for_each(|v| w.write_d(v));
        let info = read_ex_enchant_skill_info(&w.into_bytes()).unwrap();
        assert_eq!(info.header, [1234, 101, 500_000, 1_500_000, 82]);
        assert_eq!(info.entries, [[4, 6622, 1, 0]]);
    }

    #[test]
    fn items_carry_augmentation_and_mana_after_the_c4_fields() {
        let mut w = Writer::new();
        w.write_c(0x1b);
        w.write_h(1);
        w.write_h(2);
        for id in [57, 1835] {
            w.write_h(4);
            w.write_d(1000 + id);
            w.write_d(id);
            w.write_d(5);
            w.write_h(5);
            w.write_h(0);
            w.write_h(0);
            w.write_d(0);
            w.write_h(0);
            w.write_h(0);
            w.write_d(id << 16);
            w.write_d(if id == 57 { -1 } else { 45 });
        }
        let list = read_item_list(&w.into_bytes()).unwrap();
        assert!(list.show_window);
        assert_eq!(list.items.iter().map(|item| item.item_id).collect::<Vec<_>>(), [57, 1835]);
        assert_eq!(list.items.iter().map(|item| item.augmentation >> 16).collect::<Vec<_>>(), [57, 1835]);
        assert_eq!(list.items.iter().map(|item| item.mana).collect::<Vec<_>>(), [None, Some(45)]);
    }

    #[test]
    fn a_system_message_without_a_parameter_the_server_did_not_fill_keeps_its_text() {
        let mut w = Writer::new();
        w.write_c(c4::OP_SYSTEM_MESSAGE);
        w.write_d(29);
        w.write_d(2);
        let unfilled = w.into_bytes();
        let empty = SystemMessage { id: 29, args: vec![] };
        for read in [read_system_message, c4::read_system_message, super::super::high_five_world::read_system_message] {
            assert_eq!(read(&unfilled), Ok(empty.clone()));
            let half = [&unfilled[..], &c4::ARGUMENT_NUMBER.to_le_bytes(), &[7, 0]].concat();
            assert_eq!(read(&half), Err(WireError::Short));
        }
    }

    #[test]
    fn system_message_reads_long_numbers_and_zone_names() {
        let mut w = Writer::new();
        w.write_c(0x64);
        w.write_d(95);
        w.write_d(4);
        w.write_d(6);
        w.write_q(5_000_000_000);
        w.write_d(7);
        for v in [1, 2, 3] {
            w.write_d(v);
        }
        w.write_d(12);
        w.write_s("Bot");
        w.write_d(1);
        w.write_d(42);
        let message = read_system_message(&w.into_bytes()).unwrap();
        assert_eq!(message.id, 95);
        assert_eq!(
            message.args,
            [
                SystemMessageArg::Number(i32::MAX),
                SystemMessageArg::ZoneName([1, 2, 3]),
                SystemMessageArg::Text("Bot".into()),
                SystemMessageArg::Number(42),
            ]
        );
    }

    #[test]
    fn gm_view_character_info_follows_the_mobius_interlude_layout() {
        // the order of GMViewCharacterInfo.writeImpl of L2J Mobius CT0
        let mut w = Writer::new();
        w.write_c(0x8f);
        for value in [1, 2, 3, 4, 0x1000_0001] {
            w.write_d(value);
        }
        w.write_s("Ksorc13");
        for value in [0, 0, 0, 26] {
            w.write_d(value);
        }
        w.write_q(3_000_000_000);
        for value in [40, 30, 43, 21, 11, 25] {
            w.write_d(value);
        }
        for value in [580, 539, 295, 280, 337, 1200, 79_000, 2] {
            w.write_d(value);
        }
        for slot in 0..34 {
            w.write_d(100 + slot);
        }
        for _ in 0..34 {
            w.write_h(0);
        }
        for value in [120, 330, 96, 33, 33, 44, 58, 213, 330, 74, 0, 7, 126, 88, 50, 50, 0, 0, 0, 0] {
            w.write_d(value);
        }
        for value in [1.0, 1.1, 9.0, 23.0] {
            w.write_f(value);
        }
        for value in [1, 2, 0, 0] {
            w.write_d(value);
        }
        w.write_s("title");
        for value in [0, 0, 0] {
            w.write_d(value);
        }
        for value in [0, 0, 1] {
            w.write_c(value);
        }
        w.write_d(2);
        w.write_d(5);
        w.write_h(3);
        w.write_h(4);
        w.write_d(1);
        w.write_d(0);
        w.write_d(363);
        w.write_d(350);
        w.write_c(1);
        w.write_c(321u16 as u8);
        w.write_d(0);
        w.write_c(1);
        w.write_c(0);
        w.write_d(0xffffff);
        w.write_d(0xffff77);
        let info = read_gm_view_character_info(&w.into_bytes()).unwrap();
        let v = &info.values;
        assert_eq!((info.name.as_str(), v[3], info.exp), ("Ksorc13", 26, 3_000_000_000));
        assert_eq!([v[5], v[10]], [40, 25]);
        assert_eq!([v[11], v[12], v[13], v[14], v[15], v[16], v[17]], [580, 539, 295, 280, 337, 1200, 79_000]);
        assert_eq!([v[19], v[34], v[35], v[50]], [100, 115, 117, 132]);
        assert_eq!([v[51], v[52], v[53], v[60], v[62], v[63]], [120, 330, 96, 74, 7, 126]);
        assert_eq!(info.title, "title");
        assert_eq!((info.kills, info.short_values), ([2, 5], [3, 4]));
        assert_eq!(info.final_values, [1, 363, 350]);
        assert!(info.noble && !info.hero);
    }

    #[test]
    fn the_reuse_of_a_shared_group_names_the_used_item() {
        let mut w = Writer::new();
        w.write_c(0xfe);
        w.write_h(EX_USE_SHARED_GROUP_ITEM);
        for value in [8627, 6, 280, 300] {
            w.write_d(value);
        }
        let reuse = SharedGroupItem { item_id: 8627, group_id: 6, remaining: 280, total: 300 };
        assert_eq!(read_ex_use_shared_group_item(&w.into_bytes()).unwrap(), reuse);
    }

    #[test]
    fn a_raid_record_has_the_rank_the_points_and_the_bosses() {
        let packet = |values: &[i32]| {
            let mut w = Writer::new();
            w.write_c(0xfe);
            w.write_h(EX_GET_BOSS_RECORD);
            values.iter().for_each(|value| w.write_d(*value));
            w.into_bytes()
        };
        let body = packet(&[3, 520, 2, 25001, 120, 0, 25004, 400, 7]);
        let bosses =
            vec![RaidPoints { npc_id: 25001, season: 120, total: 0 }, RaidPoints { npc_id: 25004, season: 400, total: 7 }];
        assert_eq!(read_ex_get_boss_record(&body), Ok(RaidRecord { rank: 3, season_points: 520, bosses }));
        assert!(read_ex_get_boss_record(&body[..body.len() - 1]).is_err());
        // a player without points: a server may send more zeros than the empty list needs
        let none = RaidRecord { rank: 0, season_points: 0, bosses: Vec::new() };
        assert_eq!(read_ex_get_boss_record(&packet(&[0, 0, 0, 0, 0, 0])), Ok(none));
        assert_eq!(request_get_boss_record(), [0xd0, 0x18, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn cursed_weapons_are_listed_and_located() {
        assert_eq!(request_cursed_weapon_list(), [0xd0, 0x22, 0x00]);
        assert_eq!(request_cursed_weapon_location(), [0xd0, 0x23, 0x00]);
        let mut w = Writer::new();
        w.write_c(0xfe);
        w.write_h(0x45);
        w.write_d(2);
        w.write_d(8190);
        w.write_d(8689);
        assert_eq!(read_ex_cursed_weapon_list(&w.into_bytes()).unwrap(), [8190, 8689]);
        let mut w = Writer::new();
        w.write_c(0xfe);
        w.write_h(0x46);
        w.write_d(1);
        for value in [8689, 1, 83_400, 148_000, -3_400] {
            w.write_d(value);
        }
        assert_eq!(
            read_ex_cursed_weapon_location(&w.into_bytes()).unwrap(),
            [CursedWeaponLocation { item_id: 8689, activated: 1, position: [83_400, 148_000, -3_400] }]
        );
        // with nothing out in the world the server still sends a count and one stray zero
        let mut w = Writer::new();
        w.write_c(0xfe);
        w.write_h(0x46);
        w.write_d(0);
        w.write_d(0);
        assert_eq!(read_ex_cursed_weapon_location(&w.into_bytes()).unwrap(), []);
    }

    #[test]
    fn a_screen_message_has_ten_numbers_and_a_text() {
        let mut w = Writer::new();
        w.write_c(0xfe);
        w.write_h(EX_SHOW_SCREEN_MESSAGE);
        for value in [1, -1, 8, 0, 1, 0, 0, 1, 5000, 11] {
            w.write_d(value);
        }
        w.write_s("Blue: 3");
        w.write_s("Blue: 3");
        let message = ScreenMessage { kind: 1, message_id: -1, window: 8, font: 1, background: 1, life_time_ms: 5000, animation: 11, text: "Blue: 3".into(), ..Default::default() };
        assert_eq!(read_ex_show_screen_message(&w.into_bytes()).unwrap(), message);
    }

    #[test]
    fn the_points_of_the_pc_cafe_are_read() {
        let mut w = Writer::new();
        w.write_c(0xfe);
        w.write_h(EX_PC_CAFE_POINT_INFO);
        w.write_d(1250);
        w.write_d(-50);
        w.write_c(1);
        w.write_d(42);
        w.write_c(2);
        w.write_d(9);
        let points = PcCafePoints { total: 1250, added: -50, period: 1, hours_left: 42, kind: 2 };
        assert_eq!(read_ex_pc_cafe_point_info(&w.into_bytes()), Ok(points));
    }

    #[test]
    fn the_packets_of_an_augmentation_are_read_and_written() {
        let packet = |sub: u16, before: &[i32], price: Option<i64>, after: &[i32]| {
            let mut w = Writer::new();
            w.write_c(0xfe);
            w.write_h(sub);
            before.iter().for_each(|value| w.write_d(*value));
            price.into_iter().for_each(|price| w.write_q(price));
            after.iter().for_each(|value| w.write_d(*value));
            read_ex_variation(&w.into_bytes()).unwrap()
        };
        assert_eq!(packet(0x50, &[], None, &[]), VariationEvent::MakeWindow);
        assert_eq!(packet(0x51, &[], None, &[]), VariationEvent::CancelWindow);
        assert_eq!(packet(0x52, &[7, 6364, 1], None, &[]), VariationEvent::Target { object_id: 7, item_id: 6364, result: 1 });
        assert_eq!(
            packet(0x53, &[8, 8723, 2131, 25, 1], None, &[]),
            VariationEvent::Refiner { object_id: 8, item_id: 8723, gemstone_item_id: 2131, gemstone_count: 25, result: 1 }
        );
        assert_eq!(
            packet(0x54, &[9, 0, 25, 0, 1], None, &[]),
            VariationEvent::Gemstone { object_id: 9, item_id: 0, count: 25, missing: 0, result: 1 }
        );
        assert_eq!(packet(0x55, &[3000, 16341, 1], None, &[]), VariationEvent::Made { options: [3000, 16341], result: 1 });
        assert_eq!(
            packet(0x56, &[1, 7, 39, 8198], Some(480_000), &[1]),
            VariationEvent::CancelItem { object_id: 1, item_id: 7, options: [39, 8198], price: 480_000, result: 1 }
        );
        assert_eq!(packet(0x57, &[1, 0], None, &[]), VariationEvent::Cancelled { result: 0 });

        let (target, refiner, gemstone, count) = (7, 8, 9, 25);
        let requests = [
            VariationRequest::ConfirmTarget { target },
            VariationRequest::ConfirmRefiner { target, refiner },
            VariationRequest::ConfirmGemstone { target, refiner, gemstone, count },
            VariationRequest::Make { target, refiner, gemstone, count },
            VariationRequest::ConfirmCancel { target },
            VariationRequest::Cancel { target },
        ];
        for (request, (sub, items)) in requests.into_iter().zip([(0x29, 1), (0x2a, 2), (0x2b, 4), (0x2c, 4), (0x2d, 1), (0x2e, 1)]) {
            let mut expected = vec![0xd0, sub, 0];
            expected.extend([7, 8, 9, 25][..items].iter().flat_map(|value: &i32| value.to_le_bytes()));
            assert_eq!(request_variation(request), expected);
        }
    }

    #[test]
    fn the_compass_zone_is_one_number() {
        let mut w = Writer::new();
        w.write_c(0xfe);
        w.write_h(EX_SET_COMPASS_ZONE_CODE);
        w.write_d(12);
        let body = w.into_bytes();
        assert_eq!(read_ex_set_compass_zone_code(&body), Ok(12));
        assert!(read_ex_set_compass_zone_code(&body[..body.len() - 1]).is_err());
    }

    #[test]
    fn the_red_sky_is_a_number_of_seconds() {
        let mut w = Writer::new();
        w.write_c(0xfe);
        w.write_h(EX_RED_SKY);
        w.write_d(10);
        let body = w.into_bytes();
        assert_eq!(read_ex_red_sky(&body), Ok(10));
        assert!(read_ex_red_sky(&body[..body.len() - 1]).is_err());
    }

    #[test]
    fn a_duel_is_asked_for_followed_and_given_up() {
        let packet = |sub: u16, name: &str, values: &[i32]| {
            let mut w = Writer::new();
            w.write_c(0xfe);
            w.write_h(sub);
            if !name.is_empty() {
                w.write_s(name);
            }
            for value in values {
                w.write_d(*value);
            }
            read_ex_duel(&w.into_bytes()).unwrap()
        };
        assert_eq!(packet(0x4b, "Alice", &[1]), DuelEvent::Ask { challenger: "Alice".into(), party: true });
        assert_eq!(packet(0x4c, "", &[0]), DuelEvent::Ready { party: false });
        assert_eq!(packet(0x4d, "", &[1]), DuelEvent::Start { party: true });
        assert_eq!(packet(0x4e, "", &[0]), DuelEvent::End { party: false });
        assert_eq!(
            packet(0x4f, "Bob", &[7, 88, 76, 900, 1000, 300, 400, 50, 60]),
            DuelEvent::Opponent(DuelOpponent {
                name: "Bob".into(),
                object_id: 7,
                class_id: 88,
                level: 76,
                hp: (900, 1000),
                mp: (300, 400),
                cp: (50, 60),
            })
        );
        assert_eq!(request_duel_start("Al", true), [0xd0, 0x27, 0, b'A', 0, b'l', 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(request_duel_answer_start(true, false, true), [0xd0, 0x28, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
        assert_eq!(request_duel_surrender(), [0xd0, 0x30, 0]);
        assert_eq!(request_pc_cafe_coupon_use("A1"), [0xd0, 0x20, 0, b'A', 0, b'1', 0, 0, 0]);
    }

    #[test]
    fn confirm_dialog_keeps_the_requester_for_the_answer() {
        let mut w = Writer::new();
        w.write_c(0xed);
        w.write_d(1842);
        w.write_d(1);
        w.write_d(0);
        w.write_s("Observer");
        w.write_d(15000);
        w.write_d(268_480_001);
        let (message, time_ms, requester) = read_confirm_dlg(&w.into_bytes()).unwrap();
        assert_eq!((message.id, time_ms, requester), (1842, 15000, 268_480_001));
        assert_eq!(message.args, [SystemMessageArg::Text("Observer".into())]);
        let answer = dlg_answer(1842, 1, requester);
        assert_eq!(answer.len(), 13);
        assert_eq!(answer[9..], 268_480_001i32.to_le_bytes());
    }

    #[test]
    fn multi_sell_list_skips_the_two_entry_ints_and_the_augmentation() {
        let mut w = Writer::new();
        w.write_c(c4::OP_MULTI_SELL_LIST);
        for v in [311262501, 1, 1, 40, 2] {
            w.write_d(v);
        }
        for (entry_id, prod_id, ing_id) in [(1, 1459u16, 5575u16), (2, 1460, 57)] {
            w.write_d(entry_id);
            w.write_d(0);
            w.write_d(0);
            w.write_c(1);
            w.write_h(1);
            w.write_h(1);
            w.write_h(prod_id);
            w.write_d(0);
            w.write_h(5);
            w.write_d(10);
            w.write_h(0);
            w.write_d(0);
            w.write_d(0);
            w.write_h(ing_id);
            w.write_h(5);
            w.write_d(500);
            w.write_h(0);
            w.write_d(0);
            w.write_d(0);
        }
        let body = w.into_bytes();
        let list = read_multi_sell_list(&body).unwrap();
        assert_eq!((list.list_id, list.page, list.finished, list.page_size), (311262501, 1, true, 40));
        assert_eq!(list.entries.len(), 2);
        assert_eq!(list.entries[0].products[0].item_id, 1459);
        assert_eq!(list.entries[0].ingredients[0].item_id, 5575);
        assert_eq!(list.entries[1].products[0].item_id, 1460);
        assert_eq!(list.entries[1].ingredients[0].item_id, 57);
        assert!(read_multi_sell_list(&body[..body.len() - 1]).is_err());
    }

    #[test]
    fn warehouse_list_skips_augmentation_bytes_per_item() {
        let mut w = Writer::new();
        w.write_c(c4::OP_WAREHOUSE_DEPOSIT_LIST);
        w.write_h(1);
        w.write_d(50_000);
        w.write_h(2);
        for (obj_id, item_id, aug_low, aug_high) in [(1001, 57, 0, 0), (1002, 6364, 0x1234, 0x5678)] {
            w.write_h(0);
            w.write_d(obj_id);
            w.write_d(item_id);
            w.write_d(1);
            w.write_h(0);
            w.write_h(0);
            w.write_d(0x4000);
            w.write_h(3);
            w.write_h(0);
            w.write_h(0);
            w.write_d(obj_id);
            w.write_d(aug_low);
            w.write_d(aug_high);
        }
        let body = w.into_bytes();
        let list = read_warehouse_list(&body).unwrap();
        assert_eq!((list.warehouse_type, list.adena, list.items.len()), (1, 50_000, 2));
        assert_eq!((list.items[0].item.item_id, list.items[0].warehouse_id), (57, 1001));
        assert_eq!((list.items[1].item.item_id, list.items[1].warehouse_id, list.items[1].item.enchant), (6364, 1002, 3));
        assert_eq!([list.items[0].augmentation, list.items[1].augmentation], [0, 0x5678_1234]);
        assert!(read_warehouse_list(&body[..body.len() - 1]).is_err());
    }

    #[test]
    fn gm_view_warehouse_withdraw_list_skips_augmentation_on_equipables() {
        let mut w = Writer::new();
        w.write_c(c4::OP_GM_VIEW_WAREHOUSE_WITHDRAW_LIST);
        w.write_s("Target");
        w.write_d(100_000);
        w.write_h(2);
        w.write_h(0);
        for v in [5001, 6364, 1] {
            w.write_d(v);
        }
        w.write_h(0);
        w.write_h(0);
        w.write_d(0x4000);
        w.write_h(7);
        w.write_h(2);
        w.write_h(2);
        w.write_d(0x1111);
        w.write_d(0x2222);
        w.write_d(0);
        // an item of kind 4 has neither the equipment fields nor the augmentation
        w.write_h(4);
        for v in [5002, 57, 5000] {
            w.write_d(v);
        }
        w.write_h(5);
        w.write_h(0);
        w.write_d(0);
        let body = w.into_bytes();
        let list = read_gm_view_warehouse_withdraw_list(&body).unwrap();
        assert_eq!((list.name.as_str(), list.header_value, list.items.len()), ("Target", 100_000, 2));
        assert_eq!(list.items[0].values, [5001, 6364, 1]);
        assert_eq!(list.items[0].details, Some((0x4000, [7, 2, 2])));
        assert_eq!(list.items[1].values, [5002, 57, 5000]);
        assert_eq!(list.items[1].details, None);
        assert!(read_gm_view_warehouse_withdraw_list(&body[..body.len() - 1]).is_err());
    }

    #[test]
    fn gm_view_of_skills_drops_the_disabled_byte_of_each_entry() {
        let mut w = Writer::new();
        w.write_c(0x91);
        w.write_s("Kelf07");
        w.write_d(2);
        for id in [1177, 1184] {
            w.write_d(0);
            w.write_d(2);
            w.write_d(id);
            w.write_c(0);
        }
        let info = read_gm_view_skill_info(&w.into_bytes()).unwrap();
        assert_eq!(info.name, "Kelf07");
        assert_eq!(info.entries, [[0, 2, 1177], [0, 2, 1184]]);
    }

    #[test]
    fn a_party_room_is_read_in_both_forms() {
        for counters in [[9, 3], [3, 9]] {
            let mut w = Writer::new();
            w.write_c(c4::OP_PARTY_MATCH_LIST);
            [1, 1, 7].into_iter().for_each(|v| w.write_d(v));
            w.write_s("Catacombs");
            [4, 40, 52].into_iter().for_each(|v| w.write_d(v));
            counters.into_iter().for_each(|v| w.write_d(v));
            w.write_s("Alice");
            let list = read_party_match_list(&w.into_bytes()).unwrap();
            assert_eq!((list.rooms[0].id, list.rooms[0].members, list.rooms[0].max_members), (7, 3, 9));
        }
        for tail in [&[0][..], &[]] {
            let mut w = Writer::new();
            w.write_c(c4::OP_EX_PACKET);
            w.write_h(c4::EX_PARTY_ROOM_MEMBER);
            [1, 2].into_iter().for_each(|v| w.write_d(v));
            for (id, name, values) in [(101, "Alice", [12, 40, 1, 1]), (102, "Bob", [16, 42, 1, 2])] {
                w.write_d(id);
                w.write_s(name);
                values.iter().chain(tail).for_each(|v| w.write_d(*v));
            }
            let body = w.into_bytes();
            let room = read_ex_party_room_member(&body).unwrap();
            assert_eq!(room.header, [1, 2]);
            let rows: Vec<_> = room.entries.iter().map(|m| (m.id, m.name.as_str(), m.values)).collect();
            assert_eq!(rows, [(101, "Alice", [12, 40, 1, 1]), (102, "Bob", [16, 42, 1, 2])]);
            assert!(read_ex_party_room_member(&body[..body.len() - 1]).is_err());
        }
    }

    #[test]
    fn a_command_channel_lists_its_parties_and_the_members_of_one() {
        let mut w = Writer::new();
        w.write_c(c4::OP_EX_PACKET);
        w.write_h(c4::EX_MULTI_PARTY_COMMAND_CHANNEL_INFO);
        w.write_s("Alice");
        [1, 14, 2].into_iter().for_each(|v| w.write_d(v));
        for (leader, leader_id, members) in [("Alice", 101, 9), ("Bob", 102, 5)] {
            w.write_s(leader);
            w.write_d(leader_id);
            w.write_d(members);
        }
        let body = w.into_bytes();
        let info = read_ex_multi_party_command_channel_info(&body).unwrap();
        assert_eq!((info.leader.as_str(), info.loot_type, info.member_count), ("Alice", 1, 14));
        let parties: Vec<_> = info.parties.iter().map(|p| (p.leader.as_str(), p.leader_id, p.member_count)).collect();
        assert_eq!(parties, [("Alice", 101, 9), ("Bob", 102, 5)]);
        assert!(read_ex_multi_party_command_channel_info(&body[..body.len() - 1]).is_err());

        assert_eq!(request_ex_mpcc_show_party_members_info(102), [0xd0, 0x26, 0x00, 102, 0, 0, 0]);
        let mut w = Writer::new();
        w.write_c(c4::OP_EX_PACKET);
        w.write_h(EX_MPCC_SHOW_PARTY_MEMBER_INFO);
        w.write_d(1);
        w.write_s("Bob");
        w.write_d(102);
        w.write_d(5);
        assert_eq!(
            read_ex_mpcc_show_party_member_info(&w.into_bytes()).unwrap(),
            [MultiPartyChannelMember { name: "Bob".into(), object_id: 102, class_id: 5 }]
        );
    }

    #[test]
    fn skills_have_a_disabled_byte() {
        let mut w = Writer::new();
        w.write_c(0x58);
        w.write_d(2);
        for id in [1177, 1184] {
            w.write_d(0);
            w.write_d(3);
            w.write_d(id);
            w.write_c(0);
        }
        let list = read_skill_list(&w.into_bytes()).unwrap();
        assert_eq!(list.skills.iter().map(|skill| skill.id).collect::<Vec<_>>(), [1177, 1184]);
    }

    #[test]
    fn the_member_list_names_the_unit_and_the_sponsors() {
        let mut w = Writer::new();
        w.write_c(c4::OP_PLEDGE_SHOW_MEMBER_LIST_ALL);
        for v in [1, 5, -1] {
            w.write_d(v);
        }
        w.write_s("Falcons");
        w.write_s("Alice");
        for v in [10, 6, 3, 4, 2, 1500, 0, 0, 9] {
            w.write_d(v);
        }
        w.write_s("Allies");
        for v in [11, 1, 2] {
            w.write_d(v);
        }
        for (name, sponsor) in [("Bob", 1), ("Carol", 0)] {
            w.write_s(name);
            for v in [40, 18, 1, 2, 900, sponsor] {
                w.write_d(v);
            }
        }
        let body = w.into_bytes();
        let list = read_pledge_show_member_list_all(&body).unwrap();
        assert_eq!((list.pledge_id, list.pledge_type, list.name.as_str()), (5, -1, "Falcons"));
        assert_eq!((list.leader_name.as_str(), list.level, list.castle_id, list.hideout_id), ("Alice", 6, 3, 4));
        assert_eq!((list.ally_id, list.ally_name.as_str(), list.ally_crest_id, list.at_war), (9, "Allies", 11, true));
        let members = list.members.iter().map(|m| (m.name.as_str(), m.online_object_id, m.pledge_type, m.has_sponsor));
        assert_eq!(members.collect::<Vec<_>>(), [("Bob", 900, -1, true), ("Carol", 900, -1, false)]);
        for len in 0..body.len() {
            assert!(read_pledge_show_member_list_all(&body[..len]).is_err(), "{len}");
        }
    }

    #[test]
    fn one_member_comes_with_the_unit_and_an_update_also_with_the_sponsor() {
        let mut w = Writer::new();
        w.write_c(c4::OP_PLEDGE_SHOW_MEMBER_LIST_UPDATE);
        w.write_s("Bob");
        for v in [40, 18, 1, 2, 900, 100, 1] {
            w.write_d(v);
        }
        let body = w.into_bytes();
        let member = read_pledge_show_member_list_update(&body).unwrap();
        assert_eq!((member.online_object_id, member.pledge_type, member.has_sponsor), (900, 100, true));
        assert!(read_pledge_show_member_list_update(&body[..body.len() - 1]).is_err());
        let member = read_pledge_show_member_list_add(&body[..body.len() - 4]).unwrap();
        assert_eq!((member.online_object_id, member.pledge_type, member.has_sponsor), (900, 100, false));
    }

    #[test]
    fn the_clan_of_a_gm_view_has_a_sponsor_flag_for_each_member() {
        let mut w = Writer::new();
        w.write_c(c4::OP_GM_VIEW_PLEDGE_INFO);
        w.write_s("Alice");
        w.write_d(5);
        w.write_d(0);
        w.write_s("Falcons");
        w.write_s("Bob");
        for v in [10, 6, 0, 0, 2, 1500, 0, 0, 9] {
            w.write_d(v);
        }
        w.write_s("Allies");
        for v in [11, 1, 2] {
            w.write_d(v);
        }
        for name in ["Alice", "Bob"] {
            w.write_s(name);
            for v in [40, 18, 1, 2, 900, 1] {
                w.write_d(v);
            }
        }
        let body = w.into_bytes();
        let info = read_gm_view_pledge_info(&body).unwrap();
        assert_eq!(info.header, ("Alice".into(), 5, "Falcons".into(), "Bob".into()));
        assert_eq!(info.details.unwrap().values, [10, 6, 0, 0, 2, 1500, 0, 0, 9]);
        assert_eq!(info.members, [("Alice".into(), [40, 18, 1, 2, 900]), ("Bob".into(), [40, 18, 1, 2, 900])]);
        assert!(read_gm_view_pledge_info(&body[..body.len() - 1]).is_err());
    }

    #[test]
    fn the_packets_of_the_clan_windows_are_read() {
        fn d(value: i32) -> Vec<u8> {
            value.to_le_bytes().to_vec()
        }
        fn s(text: &str) -> Vec<u8> {
            text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
        }
        let packet = |sub: u8, fields: &[Vec<u8>]| [vec![0xfe, sub, 0], fields.concat()].concat();
        let skill = |id, level| PledgeSkill { id, level };
        let war = PledgeWar { clan: "Falcons".into(), kind: 1, period: 3 };
        let cases = [
            (
                packet(0x39, &[d(2), d(370), d(1), d(371), d(3)]),
                PledgeEvent::Skills(vec![skill(370, 1), skill(371, 3)]),
            ),
            (packet(0x3a, &[d(372), d(2)]), PledgeEvent::SkillAdded(skill(372, 2))),
            (packet(0x3b, &[d(2), d(1), d(4), d(9), d(0)]), PledgeEvent::Ranks(vec![[1, 4], [9, 0]])),
            (
                packet(0x3d, &[d(-1), s("Alice"), s("Title"), d(9), s("Academy"), s("Bob")]),
                PledgeEvent::Member {
                    pledge_type: -1,
                    name: "Alice".into(),
                    title: "Title".into(),
                    rank: 9,
                    unit: "Academy".into(),
                    partner: "Bob".into(),
                },
            ),
            (
                packet(0x3e, &[d(1), d(2), d(1), s("Falcons"), d(1), d(3)]),
                PledgeEvent::Wars { side: 1, page: 2, clans: vec![war] },
            ),
            (
                packet(0x3f, &[d(1), d(100), s("Guard"), s("Bob")]),
                PledgeEvent::Unit { pledge_id: 1, pledge_type: 100, name: "Guard".into(), leader: "Bob".into() },
            ),
        ];
        for (body, event) in cases {
            for len in 0..body.len() {
                assert!(read_ex_pledge(&body[..len]).is_err(), "{event:?} {len}");
            }
            assert_eq!(read_ex_pledge(&body).unwrap(), event);
        }
    }

    #[test]
    fn the_requests_of_the_clan_windows_follow_the_server_readers() {
        let fields = |request: PledgeRequest, sub: u8| {
            let body = request_pledge(&request);
            assert_eq!(body[..3], [0xd0, sub, 0]);
            body[3..].to_vec()
        };
        let (member, other) = (String::from("A"), String::from("B"));
        let (a, b) = ([65, 0, 0, 0], [66, 0, 0, 0]);
        let int = |value: i32| value.to_le_bytes();
        let partner = PledgeRequest::Partner { set: true, member: member.clone(), partner: other.clone() };
        assert_eq!(fields(partner, 0x19), [int(1), a, b].concat());
        assert_eq!(fields(PledgeRequest::Ranks, 0x1a), []);
        assert_eq!(fields(PledgeRequest::SetRank { member: member.clone(), rank: 5 }, 0x1c), [a, int(5)].concat());
        let info = PledgeRequest::Member { pledge_type: -1, name: member.clone() };
        assert_eq!(fields(info, 0x1d), [int(-1), a].concat());
        assert_eq!(fields(PledgeRequest::Wars { page: 2, side: 1 }, 0x1e), [int(2), int(1)].concat());
        let change = PledgeRequest::ChangeUnit { chosen: 1, member, pledge_type: 100, other };
        assert_eq!(fields(change, 0x24), [int(1), a, int(100), b].concat());
        assert_eq!(request_pledge(&PledgeRequest::RankPowers { rank: 3 }), [0xc0, 3, 0, 0, 0, 1, 0, 0, 0]);
    }

    #[test]
    fn a_clan_rank_is_asked_by_member_and_written_with_every_privilege() {
        assert_eq!(request_pledge_member_power_info("Bo"), [0xd0, 0x1b, 0, 0, 0, 0, 0, b'B', 0, b'o', 0, 0, 0]);
        let mut w = Writer::new();
        w.write_c(0xfe);
        w.write_h(EX_PLEDGE_RECEIVE_POWER_INFO);
        w.write_d(5);
        w.write_s("Bo");
        // titles, ranks, war and the functions of the clan hall
        let privileges = 1 << 2 | 1 << 4 | 1 << 5 | 1 << 11;
        w.write_d(privileges);
        let body = w.into_bytes();
        let power = read_ex_pledge_receive_power_info(&body).unwrap();
        assert_eq!((power.rank, power.name.as_str()), (5, "Bo"));
        assert_eq!(power.powers[..5], [1 << 1 | 1 << 5, 1 << 2, 0, 0, 1 << 4]);
        assert!(read_ex_pledge_receive_power_info(&body[..body.len() - 1]).is_err());
        let mut expected = vec![0xc0, 5, 0, 0, 0, 2, 0, 0, 0];
        expected.extend(privileges.to_le_bytes());
        assert_eq!(request_pledge_rank_power(5, &power.powers), expected);
        let all = powers_of_privileges(0x007f_fffe);
        assert_eq!((all[0], all[1], privileges_of_powers(&all)), (0xff, 0x07, 0x007f_fffe));
    }
}
