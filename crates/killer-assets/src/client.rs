use crate::lighting::SceneLighting;
use crate::pace::{Pace, at_once};
use crate::weapon_effects::WeaponVariations;
use l2_catalog::Catalog;
use l2_dat::animnames::{self, AnimSet, decode_text};
use l2_dat::{
    Action, Armor, CharTemplate, EtcItem, HairAccessoryLoc, HairRow, ItemIcons, ItemKind, ItemName, Items, NpcName,
    HennaGrp, NpcTable, QuestName, SkillName, SkillTable, SystemMessage, Weapon, ZoneName, actionname, armorgrp, by_id,
    chargrp, commandname, etcitemgrp, hairaccessorylocgrp, hairgrp, helmetgrp, hennagrp, itemicons, itemname,
    mobskillanimgrp, npcgrp,
    npcname, questname, skillgrp, skillname, sysstring, symbolname, systemmsg, weapongrp, zonename,
};
use std::collections::{HashMap, HashSet};
use killer_platform::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use thiserror::Error;
use ue2_level::Level;
use ue2_package::{Export, ObjectRef, Package};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TrailerClass {
    pub physics: u8,
    pub pre_pivot: bool,
    pub same_rotation: bool,
    pub relative_trail: bool,
    pub no_owner_destroy: bool,
}

pub const PHYS_TRAILER: u8 = 10;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClassRenderDefaults {
    pub lod_bias: Option<f32>,
    pub draw_scale: Option<f32>,
    pub draw_scale_3d: Option<[f32; 3]>,
}

#[derive(Debug, Error)]
pub enum AssetError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("decryption failed: {0}")]
    Crypto(String),
    #[error("invalid package: {0}")]
    Package(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("table {0}: {1}")]
    Table(String, l2_dat::Error),
}

pub const ITEM_ICON_LOAD_FAILED: &str = "NWindow.BlackTexture";

#[derive(Default)]
pub struct DatTables {
    pub npcgrp: NpcTable,
    pub rotation_rates: crate::pawn_rotation::RotationRates,
    pub chargrp: Vec<CharTemplate>,
    pub chargrp_high_five: Vec<l2_dat::chargrp::CharRowHighFive>,
    pub hairgrp: Vec<HairRow>,
    pub helmetgrp: HashMap<u32, Vec<HairRow>>,
    pub hairaccessarygrp: HashMap<u32, Vec<HairRow>>,
    pub accessory_locs: HashMap<String, HairAccessoryLoc>,
    pub armorgrp: HashMap<u32, Armor>,
    pub weapongrp: HashMap<u32, Weapon>,
    pub weapon_variations: WeaponVariations,
    pub etcitemgrp: HashMap<u32, EtcItem>,
    pub skillsound: Vec<l2_dat::skillsoundgrp::SkillSound>,
    pub eula: Option<l2_dat::eula::Eula>,
    pub warning_notice: Option<String>,
    pub credits: Vec<l2_dat::creditgrp::Credit>,
    pub questname: HashMap<(i32, i32), QuestName>,
    pub npcname: HashMap<u32, NpcName>,
    pub systemmsg: HashMap<u32, SystemMessage>,
    /// What some system messages also write on the screen.
    pub screen_texts: HashMap<u32, l2_dat::systemmsg::ScreenText>,
    pub sysstring: HashMap<u32, String>,
    pub symbolname: symbolname::Symbols,
    pub hennagrp: HashMap<u32, HennaGrp>,
    pub recipes: HashMap<i32, l2_dat::recipe::Recipe>,
    pub recipe_order: Vec<i32>,
    pub skillgrp: SkillTable,
    pub skill_visual: crate::skill_visual::SkillVisualTable,
    pub zonename: Vec<ZoneName>,
    pub zone_maps: Vec<(u32, l2_dat::zonename::ZoneMapInfo)>,
    pub castlename: HashMap<u32, l2_dat::castlename::Castle>,
    pub staticobject: HashMap<u32, String>,
    pub anim_names: HashMap<String, AnimSet>,
    pub language_type: i32,
    pub logo_textures: (String, String),
    pub login_ini: crate::login_ini::LoginIni,
    pub item_icons: ItemIcons,
    pub itemname: HashMap<u32, ItemName>,
    /// The items that belong to a set.
    pub item_sets: HashMap<u32, itemname::ItemNameSet>,
    pub skillname: HashMap<(u32, u32), SkillName>,
    pub mobskillanimgrp: HashMap<(u32, u32), String>,
    pub actions: Vec<Action>,
    pub commandname: HashMap<String, u32>,
    pub soulshot: crate::shots::SoulShotData,
    pub musicinfo: HashMap<u32, Vec<String>>,
    pub entereventgrp: HashMap<u32, l2_dat::entereventgrp::EnterEvent>,
    pub obscene: Vec<String>,
    pub search_order: SearchOrder,
    pub debug_ini: String,
}

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct SearchOrder {
    pub npc: HashMap<u32, u32>,
    pub item: HashMap<u32, u32>,
    pub skill: HashMap<(u32, u32), u32>,
}

impl DatTables {
    pub fn search_npc(&self, name: &str) -> Option<u32> {
        let first = |(key, npc): (&u32, &NpcName)| (npc.name == name).then(|| (self.search_order.npc.get(key).copied().unwrap_or(u32::MAX), npc.id));
        self.npcname.iter().filter_map(first).min().map(|(_, id)| id)
    }

    pub fn search_item(&self, name: &str) -> Option<u32> {
        let first = |(key, item): (&u32, &ItemName)| (item.name == name).then(|| (self.search_order.item.get(key).copied().unwrap_or(u32::MAX), item.id));
        self.itemname.iter().filter_map(first).min().map(|(_, id)| id)
    }

    pub fn search_skill(&self, name: &str) -> Option<u32> {
        let first = |(key, skill): (&(u32, u32), &SkillName)| (skill.name == name).then(|| (self.search_order.skill.get(key).copied().unwrap_or(u32::MAX), skill.id));
        self.skillname.iter().filter_map(first).min().map(|(_, id)| id)
    }

    pub fn item_grade(&self, id: u32) -> Option<i32> {
        if let Some(weapon) = self.weapongrp.get(&id) {
            Some(weapon.attributes_dc[0])
        } else if let Some(armor) = self.armorgrp.get(&id) {
            Some(armor.attributes_58c[1])
        } else {
            self.etcitemgrp.get(&id).map(|item| item.grade as i32)
        }
    }

    pub fn item_crystallizable(&self, id: u32) -> bool {
        if let Some(weapon) = self.weapongrp.get(&id) {
            weapon.crystallizable
        } else if let Some(armor) = self.armorgrp.get(&id) {
            armor.crystallizable
        } else {
            self.etcitemgrp.get(&id).is_some_and(|item| item.crystallizable)
        }
    }

    pub fn skill_visual_effect(&self, skill_id: u32, level: u32) -> Option<&crate::skill_visual::SkillVisualEffect> {
        let named = self.skillgrp.lookup(skill_id, level).map_or("", |record| record.visual_effect.as_str());
        (!named.is_empty()).then(|| self.skill_visual.get(named)).flatten()
    }

    pub fn walk_anim_frames(&self) -> HashMap<usize, i32> {
        self.chargrp.iter().enumerate().map(|(row, template)| (row, template.walk_anim_frame as i32)).collect()
    }

    pub fn equip_sound(&self, id: i32) -> Option<&str> {
        let id = u32::try_from(id).ok()?;
        let name = if let Some(weapon) = self.weapongrp.get(&id) {
            &weapon.equip_sound
        } else if let Some(armor) = self.armorgrp.get(&id) {
            &armor.equip_sound
        } else {
            &self.etcitemgrp.get(&id)?.equip_sound
        };
        (!name.is_empty() && !name.eq_ignore_ascii_case("None")).then_some(name.as_str())
    }

    pub fn char_row_high_five(&self, race: i32, sex: i32, class_id: i32) -> Option<&l2_dat::chargrp::CharRowHighFive> {
        chargrp::index_for_high_five(&self.chargrp_high_five, race, sex, class_id).map(|index| &self.chargrp_high_five[index])
    }

    pub fn items(&self) -> Items<'_> {
        Items { armors: &self.armorgrp, weapons: &self.weapongrp }
    }

    pub fn pawn_tables(&self) -> crate::pawn::Tables<'_> {
        crate::pawn::Tables {
            items: self.items(),
            hairgrp: &self.hairgrp,
            helmetgrp: &self.helmetgrp,
            hairaccessarygrp: &self.hairaccessarygrp,
            accessory_locs: &self.accessory_locs,
        }
    }
}

const ANIM_NAME_FILES: [&str; 4] =
    ["lineagewarrior.int", "lineagemonster.int", "lineagemonster2.int", "lineagenpc.int"];
/// Classes of `LineageMonster3` and `LineageNPC2`, such as `Ol_Mahum_Raid`; a Chronicle 4 client lacks the files.
const LATER_ANIM_NAME_FILES: [&str; 2] = ["lineagemonster3.int", "lineagenpc2.int"];
const LOCALIZATION_INI: &str = "localization.ini";
pub const LANGUAGE_KOREA: i32 = 0;

pub struct LoadedLevel {
    pub name: String,
    pub level: Level,
    pub lighting: SceneLighting,
}

static BASE_ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

pub fn set_base_root(root: PathBuf) {
    let _ = BASE_ROOT.set(root);
}

/// The INI files of the game client's `system` folder as plain text (an encrypted one, `l2.ini`, decrypted): what a
/// settings store that keeps them itself takes in.
#[cfg(not(target_arch = "wasm32"))]
pub fn settings_files(client_root: &Path) -> io::Result<Vec<(String, String)>> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(client_root.join("system"))?.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()).filter(|name| killer_platform::config::is_ini(name)) else { continue };
        let raw = std::fs::read(&path)?;
        let plain = l2_crypto::decrypt(&raw, &path).map_err(|e| io::Error::other(format!("{}: {e:?}", path.display())))?;
        files.push((name.to_owned(), decode_text(&plain)));
    }
    Ok(files)
}

const HIGH_FIVE_LICENSEE: u16 = 37;

fn package_licensee(system: &Path, name: &str) -> Option<u16> {
    let path = find_file_by_name(system, name)?;
    let raw = fs::read(&path).ok()?;
    let file = l2_crypto::decrypt(&raw, &path).ok()?;
    file.get(6..8).map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
}

pub fn chronicle_from_evidence(licensee: Option<u16>, has_interface_xdat: bool) -> l2_dat::Chronicle {
    match licensee {
        Some(HIGH_FIVE_LICENSEE..) => l2_dat::Chronicle::HighFive,
        _ if has_interface_xdat => l2_dat::Chronicle::Interlude,
        _ => l2_dat::Chronicle::C4,
    }
}

pub fn detect_chronicle(root: &Path) -> l2_dat::Chronicle {
    let system = client_folder(root, "system");
    let licensee = ["Core.u", "Engine.u", "Fire.u"].iter().find_map(|name| package_licensee(&system, name));
    chronicle_from_evidence(licensee, find_file_by_name(&system, "interface.xdat").is_some())
}

pub struct Client {
    root: PathBuf,
    catalog: Catalog,
    script_packages: HashMap<String, Option<(Vec<u8>, Package)>>,
    scripts: HashMap<String, Arc<l2_uscript::Script>>,
    chronicle: l2_dat::Chronicle,
    base: Option<(PathBuf, l2_dat::Chronicle)>,
}

impl Client {
    pub fn open(root: &Path) -> io::Result<Self> {
        if !killer_platform::is_dir(root) {
            return Err(io::Error::new(io::ErrorKind::NotFound, root.display().to_string()));
        }
        let base = BASE_ROOT.get().filter(|base| killer_platform::is_dir(base) && base.as_path() != root).map(|base| (base.clone(), detect_chronicle(base)));
        let mut catalog = match &base {
            Some((base, _)) => Catalog::open_with_fallback(root, base),
            None => Catalog::open(root),
        };
        if let Some(path) = find_file_by_name(&client_folder(root, "system"), "Engine.u")
            .or_else(|| base.as_ref().and_then(|(base, _)| find_file_by_name(&client_folder(base, "system"), "Engine.u")))
        {
            catalog.register_package("Engine", &path);
        }
        let chronicle = l2_dat::Chronicle::forced().unwrap_or_else(|| detect_chronicle(root));
        Ok(Self {
            root: root.to_path_buf(),
            catalog,
            script_packages: HashMap::new(),
            scripts: HashMap::new(),
            chronicle,
            base,
        })
    }

    pub fn chronicle(&self) -> l2_dat::Chronicle {
        self.chronicle
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn catalog(&mut self) -> &mut Catalog {
        &mut self.catalog
    }

    pub fn begin_attempt(&mut self) {
        self.catalog.begin_attempt();
    }

    pub fn finish_attempt(&mut self, keep: bool) {
        self.catalog.finish_attempt(keep);
        if !keep {
            self.script_packages.retain(|_, loaded| loaded.is_some());
        }
    }

    pub fn level_path(&self, tile: &str) -> Result<PathBuf, AssetError> {
        find_file(&client_folder(&self.root, "maps"), tile, "unr").ok_or_else(|| AssetError::NotFound(format!("maps/{tile}.unr")))
    }

    pub fn load_level(&mut self, tile: &str) -> Result<LoadedLevel, AssetError> {
        at_once(async |pace| self.paced_level(pace, tile).await)
    }

    pub fn parse_level(&mut self, tile: &str, path: &Path, raw: &[u8]) -> Result<LoadedLevel, AssetError> {
        at_once(async |pace| self.paced_parse(pace, tile, path, raw).await)
    }

    pub async fn paced_level(&mut self, pace: &Pace, tile: &str) -> Result<LoadedLevel, AssetError> {
        let path = self.level_path(tile)?;
        let raw = pace.read(self, |_| fs::read(&path)).await?;
        self.paced_parse(pace, tile, &path, &raw).await
    }

    async fn paced_parse(
        &mut self,
        pace: &Pace,
        tile: &str,
        path: &Path,
        raw: &[u8],
    ) -> Result<LoadedLevel, AssetError> {
        let file = l2_crypto::decrypt(raw, path).map_err(|e| AssetError::Crypto(format!("{e:?}")))?;
        pace.rest().await;
        let package = Package::parse(&file).map_err(|e| AssetError::Package(format!("{e:?}")))?;
        pace.rest().await;
        let invalid = |e| AssetError::Package(format!("{e:?}"));
        let mut reader = ue2_level::LevelReader::new(&package, &file, Some(tile));
        for index in 0..package.exports().len() {
            reader.read(index).map_err(invalid)?;
            pace.rest().await;
        }
        let level = reader.finish().map_err(invalid)?;
        self.catalog.register_package(tile, path);
        let lighting = SceneLighting::read(&package, &file);
        Ok(LoadedLevel { name: tile.to_string(), level, lighting })
    }

    pub fn sound(&mut self, name: &str) -> Option<(String, Vec<u8>)> {
        let (package, _) = name.split_once('.')?;
        if !package.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') { return None; }
        if self.catalog.package_status(package) == crate::PackageStatus::Missing {
            let file = format!("{package}.uax");
            let path = find_file_by_name(&client_folder(&self.root, "sounds"), &file)
                .unwrap_or_else(|| client_file(&self.root, "voice", &file));
            self.catalog.register_package(package, &path);
        }
        self.catalog.sound(name)
    }

    fn data_root(&self, name: &str) -> Option<&(PathBuf, l2_dat::Chronicle)> {
        let base = self.base.as_ref()?;
        (name.to_ascii_lowercase().ends_with(".dat") && find_file_by_name(&client_folder(&base.0, "system"), name).is_some()).then_some(base)
    }

    fn chronicle_of(&self, name: &str) -> l2_dat::Chronicle {
        if let Some(base) = self.data_root(name) {
            return base.1;
        }
        match &self.base {
            Some(base) if find_file_by_name(&client_folder(&self.root, "system"), name).is_none() => base.1,
            _ => self.chronicle,
        }
    }

    pub fn read_system_file(&mut self, name: &str) -> Result<Vec<u8>, AssetError> {
        if let Some(text) = killer_platform::config::ini_text(name) {
            return Ok(text.into_bytes());
        }
        let root = self.data_root(name).map_or_else(|| self.root.clone(), |base| base.0.clone());
        let path = find_file_by_name(&client_folder(&root, "system"), name)
            .or_else(|| self.base.as_ref().and_then(|base| find_file_by_name(&client_folder(&base.0, "system"), name)))
            .ok_or_else(|| AssetError::NotFound(format!("system/{name}")))?;
        let raw = fs::read(&path)?;
        let file = l2_crypto::decrypt(&raw, &path).map_err(|e| AssetError::Crypto(format!("{e:?}")))?;
        Ok(file.into_owned())
    }

    pub fn emitter_class(&mut self, path: &str) -> Option<ue2_level::Emitter> {
        let (package_name, class) = path.split_once('.')?;
        let key = package_name.to_ascii_lowercase();
        if !self.script_packages.contains_key(&key) {
            let abandoned = killer_platform::deferred_io::abandoned_reads();
            let loaded = self.read_system_file(&format!("{package_name}.u")).ok().and_then(|file| Package::parse(&file).ok().map(|package| (file, package)));
            if loaded.is_none() && killer_platform::deferred_io::abandoned_reads() != abandoned {
                return None;
            }
            self.script_packages.insert(key.clone(), loaded);
        }
        let (file, package) = self.script_packages.get(&key)?.as_ref()?;
        let export = package.exports().iter().find(|export| package.class_name(export) == "Class" && package.name(export.name).eq_ignore_ascii_case(class))?;
        let mut emitter = ue2_level::class_emitter(package, file, export, Some(package_name)).ok()?;
        // Projectile effects inherit theirs from `Engine.NProjectile`.
        if let Ok(defaults) = self.class_float_defaults(path, &["LifeSpan"])
            && let Some(&life_span) = defaults.get("LifeSpan")
        {
            emitter.life_span = life_span;
        }
        Some(emitter)
    }

    pub fn class_render_defaults(&mut self, path: &str) -> Result<ClassRenderDefaults, AssetError> {
        let mut current = path.to_owned();
        let mut visited = HashSet::new();
        let mut result = ClassRenderDefaults::default();
        loop {
            if !visited.insert(current.to_ascii_lowercase()) {
                return Err(AssetError::Package(format!("cyclic inheritance: {current}")));
            }
            let (package_name, class) = current.split_once('.')
                .filter(|(package, class)| !package.is_empty() && !class.is_empty())
                .ok_or_else(|| AssetError::Package(format!("class without a package: {current}")))?;
            let key = package_name.to_ascii_lowercase();
            if !matches!(self.script_packages.get(&key), Some(Some(_))) {
                let file = self.read_system_file(&format!("{package_name}.u"))?;
                let package = Package::parse(&file)
                    .map_err(|error| AssetError::Package(format!("{package_name}: {error:?}")))?;
                self.script_packages.insert(key.clone(), Some((file, package)));
            }
            let (file, package) = self.script_packages.get(&key).and_then(Option::as_ref)
                .ok_or_else(|| AssetError::NotFound(current.clone()))?;
            let export = package.exports().iter().find(|export| {
                package.class_name(export) == "Class" && package.name(export.name).eq_ignore_ascii_case(class)
            }).ok_or_else(|| AssetError::NotFound(current.clone()))?;
            let properties = ue2_assets::class_default_properties(package, file, export)
                .map_err(|error| AssetError::Package(format!("{current}: {error:?}")))?;
            for (name, target) in [("LODBias", &mut result.lod_bias), ("DrawScale", &mut result.draw_scale)] {
                if let Some(property) = ue2_assets::find(&properties, name) {
                    let value = property.float().ok_or_else(|| AssetError::Package(format!("{current}.{name}: invalid float")))?;
                    target.get_or_insert(value);
                }
            }
            if let Some(property) = ue2_assets::find(&properties, "DrawScale3D") {
                let value = property.vector().ok_or_else(|| AssetError::Package(format!("{current}.DrawScale3D: invalid vector")))?;
                result.draw_scale_3d.get_or_insert(value);
            }
            current = match export.super_class {
                ObjectRef::Null => return Ok(result),
                ObjectRef::Export(_) => format!("{package_name}.{}", package.object_path(export.super_class)),
                ObjectRef::Import(_) => package.object_path(export.super_class),
            };
        }
    }

    pub fn read_help_text(&self, link: &str) -> Result<String, AssetError> {
        let normalized = link.replace('\\', "/");
        let prefix = "../l2text/";
        let name = match normalized.get(..prefix.len()) {
            Some(head) if head.eq_ignore_ascii_case(prefix) => &normalized[prefix.len()..],
            _ => &normalized,
        };
        if name.is_empty() || !name.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
            || !name.to_ascii_lowercase().ends_with(".htm")
        {
            return Err(AssetError::NotFound("HTML path outside L2text".into()));
        }
        let path = client_file(&self.root, "L2text", name);
        let raw = fs::read(&path)?;
        let file = l2_crypto::decrypt(&raw, &path).map_err(|e| AssetError::Crypto(e.to_string()))?;
        Ok(decode_text(&file))
    }

    pub fn read_system_text(&mut self, name: &str) -> Result<String, AssetError> {
        #[cfg(target_arch = "wasm32")]
        if let Some(text)=killer_platform::setting(name) {return Ok(text);}
        Ok(decode_text(&self.read_system_file(name)?))
    }

    pub fn class_boolean_defaults(&mut self, path: &str, names: &[&str]) -> Result<HashMap<String,bool>,AssetError> {
        self.class_property_defaults(path,names,|property,_| property.bool())
    }

    pub fn class_byte_defaults(&mut self, path: &str, names: &[&str]) -> Result<HashMap<String,u8>,AssetError> {
        self.class_property_defaults(path,names,|property,_| property.byte())
    }

    /// Properties of `AActor::physTrailer` (0x105fe4c0) from the class defaults: `Physics` (10 = trailer, the branch
    /// `cmp cl, 0xa`) and the bits `bTrailerPrePivot` (0x40000), `bTrailerSameRotation` (0x20000), `bRelativeTrail`
    /// (0x100000) and `bTrailerNoOwnerDestroy` (0x80000) that this branch tests.
    pub fn trailer_class(&mut self, path: &str) -> Result<TrailerClass,AssetError> {
        let flags = self.class_boolean_defaults(path,&["bTrailerPrePivot","bTrailerSameRotation","bRelativeTrail","bTrailerNoOwnerDestroy"])?;
        let physics = self.class_byte_defaults(path,&["Physics"])?;
        let flag = |name: &str| flags.get(name).copied().unwrap_or(false);
        Ok(TrailerClass {
            physics: physics.get("Physics").copied().unwrap_or(0),
            pre_pivot: flag("bTrailerPrePivot"),
            same_rotation: flag("bTrailerSameRotation"),
            relative_trail: flag("bRelativeTrail"),
            no_owner_destroy: flag("bTrailerNoOwnerDestroy"),
        })
    }

    pub fn class_int_defaults(&mut self, path: &str, names: &[&str]) -> Result<HashMap<String,i32>,AssetError> {
        self.class_property_defaults(path,names,|property,_| property.int())
    }

    pub fn class_vector_defaults(&mut self, path: &str, names: &[&str]) -> Result<HashMap<String,[f32;3]>,AssetError> {
        self.class_property_defaults(path,names,|property,_| property.vector())
    }

    pub fn class_rotator_defaults(&mut self, path: &str, names: &[&str]) -> Result<HashMap<String,[i32;3]>,AssetError> {
        self.class_property_defaults(path,names,|property,_| property.rotator())
    }

    pub fn class_float_defaults(&mut self, path: &str, names: &[&str]) -> Result<HashMap<String,f32>,AssetError> {
        self.class_property_defaults(path,names,|property,_| property.float())
    }

    pub fn class_name_defaults(&mut self, path: &str, names: &[&str]) -> Result<HashMap<String,String>,AssetError> {
        self.class_property_defaults(path,names,|property,package| property.name_value(package).map(str::to_owned))
    }

    /// A class default pointing at another class is stored as a name, a string or an object reference.
    pub fn class_reference_defaults(&mut self, path: &str, names: &[&str]) -> Result<HashMap<String,String>,AssetError> {
        self.class_property_defaults(path,names,|property,package| {
            property.name_value(package).map(str::to_owned).or_else(|| property.string().map(str::to_owned)).or_else(|| {
                property.object(package).filter(|reference| !matches!(reference, ObjectRef::Null)).map(|reference| package.object_path(reference))
            })
        })
    }

    /// The bones that hold the weapons and shields of a pawn class.
    pub fn held_bones(&mut self, path: &str) -> Result<crate::characters::HeldBones, AssetError> {
        let mut names =
            self.class_name_defaults(path, &["RightHandBone", "LeftHandBone", "RightArmBone", "LeftArmBone"])?;
        let mut bone = |property: &str| names.remove(property).unwrap_or_default();
        Ok(crate::characters::HeldBones {
            right_hand: bone("RightHandBone"),
            left_hand: bone("LeftHandBone"),
            right_arm: bone("RightArmBone"),
            left_arm: bone("LeftArmBone"),
        })
    }

    pub fn pawn_class_defaults(&mut self, path: &str) -> Result<crate::damage_act::PawnDefaults,AssetError> {
        let flags = self.class_boolean_defaults(path,&["bSpineRotation"])?;
        let mut names = self.class_name_defaults(path,&["SpineBone","HeadBone"])?;
        Ok(crate::damage_act::PawnDefaults {
            spine_rotation: flags.get("bSpineRotation").copied().unwrap_or(false),
            spine_bone: names.remove("SpineBone"),
            head_bone: names.remove("HeadBone"),
        })
    }

    pub fn pawn_rotation_defaults(&mut self, path: &str) -> Result<crate::pawn_rotation::RotationDefaults,AssetError> {
        let rotators = self.class_rotator_defaults(path,&["RotationRate","KayboardRotationRate"])?;
        let flags = self.class_boolean_defaults(path,&["bRotateToDesired"])?;
        let floats = self.class_float_defaults(path,&["AccelRate"])?;
        Ok(crate::pawn_rotation::RotationDefaults {
            accel_rate: floats.get("AccelRate").copied().unwrap_or_default(),
            rate: rotators.get("RotationRate").copied().unwrap_or_default(),
            keyboard_rate: rotators.get("KayboardRotationRate").copied().unwrap_or_default(),
            rotate_to_desired: flags.get("bRotateToDesired").copied().unwrap_or(false),
        })
    }

    pub fn rotation_rates(&mut self, npcs: &NpcTable) -> crate::pawn_rotation::RotationRates {
        let mut classes: HashMap<String,Option<i32>> = HashMap::new();
        let mut yaw_rate = |client: &mut Self, name: &str| {
            *classes.entry(name.to_owned()).or_insert_with(|| match client.pawn_rotation_defaults(name) {
                Ok(defaults) => Some(defaults.rate[1]),
                Err(error) => {
                    log::warn!("RotationRate de {name}: {error}");
                    None
                }
            })
        };
        let players = (0..).map_while(|row| crate::pawn::ClassSource::Player { row }.name().map(|name| (row,name)))
            .filter_map(|(row,name)| yaw_rate(self,&name).map(|rate| (row,rate))).collect();
        let npcs = npcs.iter().filter(|npc| !npc.class.eq_ignore_ascii_case("None"))
            .filter_map(|npc| yaw_rate(self,&npc.class).map(|rate| (npc.id,rate))).collect();
        crate::pawn_rotation::RotationRates { players, npcs }
    }

    fn class_property_defaults<T>(&mut self, path: &str, names: &[&str], read: impl for<'p> Fn(&ue2_assets::Property<'p>, &'p Package) -> Option<T>) -> Result<HashMap<String,T>,AssetError> {
        let mut current = path.to_owned();
        let mut visited = HashSet::new();
        let mut result = HashMap::new();
        loop {
            if !visited.insert(current.to_ascii_lowercase()) {
                return Err(AssetError::Package(format!("cyclic inheritance: {current}")));
            }
            let (package_name,class) = current.split_once('.')
                .filter(|(package,class)| !package.is_empty() && !class.is_empty())
                .ok_or_else(|| AssetError::Package(format!("class without a package: {current}")))?;
            let key = package_name.to_ascii_lowercase();
            if !matches!(self.script_packages.get(&key),Some(Some(_))) {
                let file = self.read_system_file(&format!("{package_name}.u"))?;
                let package = Package::parse(&file).map_err(|e| AssetError::Package(format!("{package_name}: {e:?}")))?;
                self.script_packages.insert(key.clone(),Some((file,package)));
            }
            let (file,package) = self.script_packages.get(&key).and_then(Option::as_ref)
                .ok_or_else(|| AssetError::NotFound(current.clone()))?;
            let export = package.exports().iter().find(|export| package.class_name(export)=="Class" && package.name(export.name).eq_ignore_ascii_case(class))
                .ok_or_else(|| AssetError::NotFound(current.clone()))?;
            let properties = ue2_assets::class_default_properties(package,file,export)
                .map_err(|e| AssetError::Package(format!("{current}: {e:?}")))?;
            for &name in names {
                if let Some(property) = ue2_assets::find(&properties,name) {
                    let value = read(property,package).ok_or_else(|| AssetError::Package(format!("{current}.{name}: invalid type")))?;
                    result.entry(name.to_owned()).or_insert(value);
                }
            }
            current = match export.super_class {
                ObjectRef::Null => return Ok(result),
                ObjectRef::Export(_) => format!("{package_name}.{}",package.object_path(export.super_class)),
                ObjectRef::Import(_) => package.object_path(export.super_class),
            };
        }
    }

    pub fn class_is_a(&mut self, path: &str, base: &str) -> Result<bool,AssetError> {
        let mut current = path.to_owned();
        let mut visited = HashSet::new();
        loop {
            if current.eq_ignore_ascii_case(base) { return Ok(true); }
            if !visited.insert(current.to_ascii_lowercase()) {
                return Err(AssetError::Package(format!("cyclic inheritance: {current}")));
            }
            let (package, export) = self.class_export(&current)?;
            let Some(parent) = parent_class(&current, package, export) else { return Ok(false) };
            current = parent;
        }
    }

    /// The class and all its parents, when one of them below `bases` (names without package) has one of `functions` in
    /// its script.
    pub fn scripted_classes(
        &mut self,
        path: &str,
        bases: &[&str],
        functions: &[&str],
    ) -> Result<Option<Vec<String>>, AssetError> {
        let mut classes: Vec<String> = Vec::new();
        let (mut scripted, mut below) = (false, true);
        let mut next = Some(path.to_owned());
        while let Some(current) = next {
            if classes.contains(&current) {
                return Err(AssetError::Package(format!("cyclic inheritance: {current}")));
            }
            let (package, class) = self.class_export(&current)?;
            below &= !bases.iter().any(|base| package.name(class.name).eq_ignore_ascii_case(base));
            scripted |= below
                && package.exports().iter().any(|export| {
                    package.class_name(export) == "Function"
                        && matches!(export.outer, ObjectRef::Export(outer) if std::ptr::eq(&package.exports()[outer], class))
                        && functions.iter().any(|name| package.name(export.name).eq_ignore_ascii_case(name))
                });
            next = parent_class(&current, package, class);
            classes.push(current);
        }
        Ok(scripted.then_some(classes))
    }

    /// Kept until `release_scripts`: to parse `Engine.u` takes longer than to run a script.
    pub fn script(&mut self, package: &str) -> Result<Arc<l2_uscript::Script>, AssetError> {
        let key = package.to_ascii_lowercase();
        if let Some(script) = self.scripts.get(&key) {
            return Ok(script.clone());
        }
        let (file, _) = self.script_package(package)?;
        let script = l2_uscript::Script::parse(file);
        let script = Arc::new(script.map_err(|error| AssetError::Package(format!("{package}: {error}")))?);
        self.scripts.insert(key, script.clone());
        Ok(script)
    }

    /// `Engine.u` alone takes 22 MB as objects.
    pub fn release_scripts(&mut self) {
        self.scripts.clear();
    }

    fn script_package(&mut self, name: &str) -> Result<&(Vec<u8>, Package), AssetError> {
        let key = name.to_ascii_lowercase();
        if !matches!(self.script_packages.get(&key), Some(Some(_))) {
            let file = self.read_system_file(&format!("{name}.u"))?;
            let package = Package::parse(&file).map_err(|e| AssetError::Package(format!("{name}: {e:?}")))?;
            self.script_packages.insert(key.clone(), Some((file, package)));
        }
        let package = self.script_packages.get(&key).and_then(Option::as_ref);
        package.ok_or_else(|| AssetError::NotFound(format!("system/{name}.u")))
    }

    fn class_export(&mut self, path: &str) -> Result<(&Package, &Export), AssetError> {
        let (package_name, class) = path
            .split_once('.')
            .filter(|(package, class)| !package.is_empty() && !class.is_empty())
            .ok_or_else(|| AssetError::Package(format!("class without a package: {path}")))?;
        let (_, package) = self.script_package(package_name)?;
        let export = package.exports().iter().find(|export| {
            package.class_name(export) == "Class" && package.name(export.name).eq_ignore_ascii_case(class)
        });
        Ok((package, export.ok_or_else(|| AssetError::NotFound(path.to_owned()))?))
    }

    pub fn write_system_text(&mut self, name: &str, text: &str) -> Result<(), AssetError> {
        #[cfg(target_arch = "wasm32")]
        { killer_platform::set_setting(name,text.into()).map_err(|e|std::io::Error::new(std::io::ErrorKind::PermissionDenied,e))?; Ok(()) }
        #[cfg(not(target_arch = "wasm32"))]
        {
        if killer_platform::config::is_ini(name) {
            killer_platform::config::set_ini_text(name, text)?;
            return Ok(());
        }
        let path = client_file(&self.root, "system", name);
        fs::write(&path, text.as_bytes())?;
        Ok(())
        }
    }

    pub fn class_info(&mut self) -> Result<Vec<l2_dat::ClassInfo>, AssetError> {
        self.table("classinfo-e.dat", l2_dat::classinfo::read)
    }

    pub fn server_names(&mut self) -> Result<Vec<l2_dat::ServerName>, AssetError> {
        self.table("servername-e.dat", l2_dat::servername::read)
    }

    pub fn idc_names(&mut self) -> Result<Vec<l2_dat::ServerName>, AssetError> {
        self.table("idcname-e.dat", l2_dat::servername::read)
    }

    pub fn logongrp(&mut self) -> Result<l2_dat::Logongrp, AssetError> {
        self.table_as("logongrp.dat", l2_dat::logongrp::read_as)
    }

    pub fn tables(&mut self) -> Result<DatTables, AssetError> {
        let language = self.client_language();
        self.tables_for_language(&language)
    }

    fn skill_visual_table(&mut self) -> crate::skill_visual::SkillVisualTable {
        // `KILLER_SKILL_EFFECTS=c4` keeps every skill on the hard-coded path
        if std::env::var("KILLER_SKILL_EFFECTS").is_ok_and(|value| value.eq_ignore_ascii_case("c4")) {
            return crate::skill_visual::SkillVisualTable::default();
        }
        crate::skill_visual::SkillVisualTable::load(&self.root).unwrap_or_else(|error| {
            log::debug!("skill.usk: {error}");
            crate::skill_visual::SkillVisualTable::default()
        })
    }

    pub fn client_language(&mut self) -> crate::language::ClientLanguage {
        let localization = self.base.as_ref().and_then(|base| find_file_by_name(&client_folder(&base.0, "system"), LOCALIZATION_INI)).and_then(|path| {
            let raw = fs::read(&path).ok()?;
            Some(decode_text(&l2_crypto::decrypt(&raw, &path).ok()?))
        });
        let localization = match localization {
            Some(text) => text,
            None => self.read_system_text(LOCALIZATION_INI).unwrap_or_default(),
        };
        crate::language::ClientLanguage::parse(
            &localization,
            &self.read_system_text("option.ini").unwrap_or_default(),
        )
    }

    fn black_texture_for_unloadable_icons(&mut self, icons: &mut ItemIcons) {
        for icon in icons.items.values_mut() {
            if let Some(name) = icon.texture(0)
                && self.catalog().object_class(&name).is_none()
            {
                icon.icons[0] = ITEM_ICON_LOAD_FAILED.to_owned();
            }
        }
    }

    pub fn tables_for_language(&mut self, language: &crate::language::ClientLanguage) -> Result<DatTables, AssetError> {
        let zones = self.table_as(&language.table_name("zonename"), zonename::read_with_maps)?;
        let (system_messages, screen_texts) = self.table_as(&language.table_name("systemmsg"), systemmsg::read_with_screen_texts)?;
        let recipes = self.table_as("Recipe-c.dat", l2_dat::recipe::read_as)?;
        let (weapons, weapon_icons) = self.table_with_icons_as("weapongrp.dat", weapongrp::read_as, ItemKind::Weapon)?;
        let (armors, armor_icons) = self.table_with_icons_as("armorgrp.dat", armorgrp::read_as, ItemKind::Armor)?;
        let (etc_items, etc_icons) = self.table_with_icons_as("etcitemgrp.dat", etcitemgrp::read_as, ItemKind::Etc)?;
        let mut item_icons = ItemIcons::default();
        for icons in [etc_icons, armor_icons, weapon_icons] { item_icons.insert_all(icons); }
        self.black_texture_for_unloadable_icons(&mut item_icons);
        let weapongrp = by_id(weapons, |w| w.id);
        let mut armorgrp = by_id(armors, |a| a.id);
        armorgrp.retain(|id, _| !weapongrp.contains_key(id));
        let mut etcitemgrp = by_id(etc_items, |e| e.id);
        etcitemgrp.retain(|id, _| !weapongrp.contains_key(id) && !armorgrp.contains_key(id));
        let npc_rows = self.table_as("npcgrp.dat", npcgrp::read_as)?;
        let mut search_order = SearchOrder::default();
        for (index, npc) in npc_rows.iter().enumerate() {
            search_order.npc.entry(npc.id).or_insert(index as u32);
        }
        let npcs: NpcTable = npc_rows.into_iter().collect();
        let mut item_names = Vec::new();
        let mut item_sets = HashMap::new();
        for (index, (item, set)) in self.table_as(&language.table_name("itemname"), itemname::read_with_sets)?.into_iter().enumerate() {
            search_order.item.entry(item.id).or_insert(index as u32);
            if set != itemname::ItemNameSet::default() {
                item_sets.insert(item.id, set);
            }
            item_names.push(item);
        }
        let skill_names = self.table(&language.table_name("skillname"), skillname::read)?;
        for (index, skill) in skill_names.iter().enumerate() {
            search_order.skill.entry((skill.id, skill.level)).or_insert(index as u32);
        }
        let npc_names = npcname::npc_records(npcs.iter().map(|npc| npc.id), self.table(&language.table_name("npcname"), npcname::read)?);
        let rotation_rates = self.rotation_rates(&npcs);
        let (chargrp, chargrp_high_five, hairgrp, helmetgrp, hairaccessarygrp) = if self.chronicle_of("chargrp.dat") == l2_dat::Chronicle::HighFive {
            (Vec::new(), self.table("chargrp.dat", chargrp::read_high_five)?, Vec::new(), HashMap::new(), HashMap::new())
        } else {
            (
                self.table("chargrp.dat", chargrp::read)?,
                Vec::new(),
                self.table("hairgrp.dat", hairgrp::read)?,
                self.table("helmetgrp.dat", helmetgrp::read)?.into_iter().map(|h| (h.helmet_index, h.rows)).collect(),
                self.table("hairaccessarygrp.dat", helmetgrp::read)?.into_iter().map(|h| (h.helmet_index, h.rows)).collect(),
            )
        };
        Ok(DatTables {
            rotation_rates,
            npcgrp: npcs,
            chargrp,
            chargrp_high_five,
            hairgrp,
            helmetgrp,
            hairaccessarygrp,
            accessory_locs: hairaccessorylocgrp::by_mesh(
                self.table("hairaccessorylocgrp.dat", hairaccessorylocgrp::read)?,
            ),
            armorgrp,
            weapongrp,
            weapon_variations: self.weapon_variations(language),
            etcitemgrp,
            skillsound: self.table_as("skillsoundgrp.dat", l2_dat::skillsoundgrp::read_as)?,
            eula: self.table_as(&language.table_name("eula"), l2_dat::eula::read_as).ok(),
            warning_notice: self.table(&language.table_name("warningnotice"), l2_dat::warningnotice::read).ok(),
            credits: self.table(&language.table_name("creditgrp"), l2_dat::creditgrp::read).unwrap_or_default(),
            questname: questname::by_id_state(self.table_as(&language.table_name("questname"), questname::read_as)?),
            npcname: npc_names,
            systemmsg: by_id(system_messages, |m| m.id),
            screen_texts,
            sysstring: self.table(&language.table_name("sysstring"), sysstring::read)?.into_iter().map(|s| (s.id, s.text)).collect(),
            symbolname: self.table(&language.table_name("symbolname"), symbolname::read)?.into_iter().collect(),
            hennagrp: by_id(self.table(&language.table_name("hennagrp"), hennagrp::read)?, |h| h.symbol_id),
            recipe_order: recipes.iter().map(|r| r.id).collect(),
            recipes: recipes.into_iter().map(|r| (r.id, r)).collect(),
            skillgrp: skillgrp::by_id_level(self.table_as("skillgrp.dat", skillgrp::read_as)?),
            skill_visual: self.skill_visual_table(),
            zonename: zones.iter().map(|(zone, _)| zone.clone()).collect(),
            zone_maps: zones.iter().filter(|(_, info)| !info.is_empty()).map(|(zone, info)| (zone.id, info.clone())).collect(),
            castlename: by_id(self.table_as(&language.table_name("castlename"), l2_dat::castlename::read_as)?, |castle| castle.id),
            staticobject: self.table(&language.table_name("staticobject"), l2_dat::staticobject::read)?.into_iter().map(|object| (object.id, object.name)).collect(),
            anim_names: self.anim_names()?,
            language_type: language.language_type,
            logo_textures: crate::language::logo_textures(&self.read_system_text(LOCALIZATION_INI).unwrap_or_default(), &language.country),
            login_ini: crate::login_ini::LoginIni::parse(&self.read_system_text("lineage2.ini").unwrap_or_default(), &self.read_system_text("AutoLog.txt").unwrap_or_default()),
            item_icons,
            itemname: by_id(item_names, |n| n.id),
            item_sets,
            skillname: skillname::by_id_level(skill_names),
            search_order,
            debug_ini: self.read_system_text("L2Debug.ini").unwrap_or_default(),
            mobskillanimgrp: mobskillanimgrp::by_npc_skill(self.table("mobskillanimgrp.dat", mobskillanimgrp::read)?),
            actions: self.table(&language.table_name("actionname"), actionname::read)?,
            commandname: self.table(&language.table_name("commandname"), commandname::read).map(commandname::by_name).unwrap_or_else(|error| {
                log::warn!("{error}; macros will not know the chat commands");
                Default::default()
            }),
            soulshot: crate::shots::SoulShotData::parse(&self.read_system_text("soulshot.int").unwrap_or_default()),
            obscene: self.table_as(&language.table_name("obscene"), l2_dat::obscene::read_as).unwrap_or_default(),
            musicinfo: self.table("musicinfo.dat", l2_dat::musicinfo::read).map(|rows| rows.into_iter().map(|row| (row.id, row.titles)).collect()).unwrap_or_default(),
            entereventgrp: self.table("entereventgrp.dat", l2_dat::entereventgrp::read).map(l2_dat::entereventgrp::by_npc).unwrap_or_default(),
        })
    }

    /// Augmentation came with Interlude; an earlier client has neither table.
    fn weapon_variations(&mut self, language: &crate::language::ClientLanguage) -> WeaponVariations {
        let options = self.table(&language.table_name("optiondata_client"), l2_dat::optiondata::read);
        let effects = self.table(&language.table_name("variationeffectgrp"), l2_dat::variationeffectgrp::read);
        WeaponVariations::new(options.unwrap_or_default(), effects.unwrap_or_default())
    }

    fn table_with_icons_as<T>(&mut self, name: &str, read: fn(&[u8], l2_dat::Chronicle) -> Result<Vec<T>, l2_dat::Error>, kind: ItemKind) -> Result<(Vec<T>, Vec<itemicons::ItemIcon>), AssetError> {
        let body = self.read_system_file(name)?;
        let records = read(&body, self.chronicle_of(name)).map_err(|e| AssetError::Table(name.to_string(), e))?;
        let icons = itemicons::read_as(&body, kind, self.chronicle_of(name)).map_err(|e| AssetError::Table(name.to_string(), e))?;
        Ok((records, icons))
    }

    fn anim_names(&mut self) -> Result<HashMap<String, AnimSet>, AssetError> {
        let mut sets = HashMap::new();
        for name in ANIM_NAME_FILES {
            sets.extend(animnames::parse(&decode_text(&self.read_system_file(name)?)));
        }
        for name in LATER_ANIM_NAME_FILES {
            match self.read_system_file(name) {
                Ok(body) => sets.extend(animnames::parse(&decode_text(&body))),
                Err(error) => log::debug!("{name}: {error}"),
            }
        }
        Ok(sets)
    }

    fn table_as<T>(&mut self, name: &str, read: fn(&[u8], l2_dat::Chronicle) -> Result<T, l2_dat::Error>) -> Result<T, AssetError> {
        let body = self.read_system_file(name)?;
        read(&body, self.chronicle_of(name)).map_err(|e| AssetError::Table(name.to_string(), e))
    }

    fn table<T>(&mut self, name: &str, read: fn(&[u8]) -> Result<T, l2_dat::Error>) -> Result<T, AssetError> {
        let body = self.read_system_file(name)?;
        read(&body).map_err(|e| AssetError::Table(name.to_string(), e))
    }
}

fn find_file(dir: &Path, stem: &str, extension: &str) -> Option<PathBuf> {
    fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| {
        p.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(stem))
            && p.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension))
    })
}

/// Folder of the client under the case it has on disk. The client was written for a file system that ignores case, so
/// the names in its own data differ from the names of its files.
pub fn client_folder(root: &Path, folder: &str) -> PathBuf {
    find_file_by_name(root, folder).unwrap_or_else(|| root.join(folder))
}

/// File of a client folder under the case it has on disk, or under `name` when there is none yet.
pub fn client_file(root: &Path, folder: &str, name: &str) -> PathBuf {
    let folder = client_folder(root, folder);
    find_file_by_name(&folder, name).unwrap_or_else(|| folder.join(name))
}

/// `name` in `dir`, or the first entry that differs from it only by case.
pub fn find_file_by_name(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if killer_platform::exists(&exact) {
        return Some(exact);
    }
    fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(name)))
}

/// The path of the class that `path` extends.
fn parent_class(path: &str, package: &Package, class: &Export) -> Option<String> {
    let parent = || package.object_path(class.super_class);
    match class.super_class {
        ObjectRef::Null => None,
        ObjectRef::Export(_) => Some(format!("{}.{}", path.split_once('.')?.0, parent())),
        ObjectRef::Import(_) => Some(parent()),
    }
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn client_files_open_under_the_case_they_have_on_disk() {
        let root = std::env::temp_dir().join(format!("killer-client-case-{}", std::process::id()));
        for (folder, name, text) in [("Animations", "Skill.usk", "x"), ("l2text", "Help.htm", "<html>"), ("SYSTEM", "ZoneName-e.dat", "x")] {
            fs::create_dir_all(root.join(folder)).unwrap();
            fs::write(root.join(folder).join(name), text).unwrap();
        }
        assert!(!matches!(crate::skill_visual::SkillVisualTable::load(&root), Err(crate::skill_visual::Error::Read(_))));
        assert_eq!(Client::open(&root).unwrap().read_help_text("..\\L2text\\help.htm").unwrap(), "<html>");
        assert_eq!(fs::read(client_file(&root, "system", "zonename-e.dat")).unwrap(), b"x");
        assert_eq!(client_file(&root, "SYSTEM", "s_info.ini"), root.join("SYSTEM/s_info.ini"));
        assert_eq!(client_file(&root, "Voice", "a.ogg"), root.join("Voice/a.ogg"));
        // On a file system with both spellings the exact one wins.
        fs::write(root.join("SYSTEM/zonename-e.dat"), "exact").unwrap();
        assert_eq!(fs::read(client_file(&root, "SYSTEM", "zonename-e.dat")).unwrap(), b"exact");
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod search_tests {
    use super::*;

    #[test]
    fn the_gm_searches_return_the_first_record_of_the_file_with_that_name() {
        let mut tables = DatTables::default();
        let npc = |id: u32, name: &str| NpcName { id, name: name.into(), title: String::new(), color: [0; 3] };
        for (index, (id, name)) in [(300, "Dup"), (100, "Dup"), (200, "Other")].into_iter().enumerate() {
            tables.npcname.insert(id, npc(id, name));
            tables.search_order.npc.insert(id, index as u32);
        }
        assert_eq!(tables.search_npc("Dup"), Some(300));
        assert_eq!(tables.search_npc("Missing"), None);
        let item = |id: u32, name: &str| ItemName { id, name: name.into(), add_name: String::new(), description: String::new(), popup: 0 };
        for (index, (id, name)) in [(9, "Sword"), (4, "Sword")].into_iter().enumerate() {
            tables.itemname.insert(id, item(id, name));
            tables.search_order.item.insert(id, index as u32);
        }
        assert_eq!(tables.search_item("Sword"), Some(9));
        let skill = |id: u32, level: u32, name: &str| SkillName { id, level, name: name.into(), description: String::new(), desc_add1: String::new(), desc_add2: String::new() };
        for (index, (id, level)) in [(50, 2), (50, 1), (20, 1)].into_iter().enumerate() {
            tables.skillname.insert((id, level), skill(id, level, "Strike"));
            tables.search_order.skill.insert((id, level), index as u32);
        }
        assert_eq!(tables.search_skill("Strike"), Some(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_package_licensee_tells_high_five_from_interlude_and_c4() {
        assert_eq!(chronicle_from_evidence(Some(37), true), l2_dat::Chronicle::HighFive);
        assert_eq!(chronicle_from_evidence(Some(30), true), l2_dat::Chronicle::Interlude);
        assert_eq!(chronicle_from_evidence(Some(27), false), l2_dat::Chronicle::C4);
        assert_eq!(chronicle_from_evidence(None, true), l2_dat::Chronicle::Interlude);
        assert_eq!(chronicle_from_evidence(None, false), l2_dat::Chronicle::C4);
    }

    #[test]
    #[ignore]
    fn shared_item_bytes_preserve_every_original_record_and_icon() {
        fn verify<T: PartialEq>(client: &mut Client, name: &str, read: fn(&[u8], l2_dat::Chronicle) -> Result<Vec<T>, l2_dat::Error>, kind: ItemKind) {
            let chronicle = client.chronicle_of(name);
            let (records, icons) = client.table_with_icons_as(name, read, kind).unwrap();
            let original = client.read_system_file(name).unwrap();
            let expected = read(&original, chronicle).unwrap();
            assert_eq!(records.len(), expected.len(), "{name}");
            for (index, (actual, expected)) in records.iter().zip(&expected).enumerate() {
                assert!(actual == expected, "{name}: record {index}");
            }
            let expected_icons = itemicons::read_as(&original, kind, chronicle).unwrap();
            assert_eq!(icons.len(), expected_icons.len(), "{name}");
            for (index, (actual, expected)) in icons.iter().zip(&expected_icons).enumerate() {
                assert!(actual == expected, "{name}: icon {index}");
            }
        }
        let root = PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        verify(&mut client, "weapongrp.dat", weapongrp::read_as, ItemKind::Weapon);
        verify(&mut client, "armorgrp.dat", armorgrp::read_as, ItemKind::Armor);
        verify(&mut client, "etcitemgrp.dat", etcitemgrp::read_as, ItemKind::Etc);
    }

    #[test]
    #[ignore]
    fn symbol_info_load_10441130_audits_every_texture_from_the_client() {
        let root = PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        let tables = client.tables().unwrap();
        assert_eq!(tables.symbolname.entries.len(), 11);
        let mut bank = crate::textures::TextureBank::new();
        let mut missing = Vec::new();
        let mut resolved = Vec::new();
        for symbol in tables.symbolname.entries.values() {
            let Some(texture) = client.catalog().texture_raw(&symbol.texture) else {
                missing.push(symbol.id);
                continue;
            };
            resolved.push(symbol.id);
            assert!(!texture.mips.is_empty(), "{}", symbol.texture);
            assert!(texture.mips[0].width >= 12 && texture.mips[0].height >= 12, "{}", symbol.texture);
            let decoded = bank.texture(client.catalog(), &symbol.texture);
            assert!(!decoded.mips[0].is_empty(), "{}", symbol.texture);
        }
        assert_eq!(missing, [1, 2, 3, 4, 5]);
        assert_eq!(resolved, [100, 101, 102, 103, 104, 105]);
    }

    #[test]
    #[ignore]
    fn effect_classes_carry_their_own_or_their_inherited_life_span() {
        let root = PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"));
        let mut client = Client::open(&root).unwrap();
        for (class, life_span) in [("e_u020_c", 1.0), ("e_u093_a", 30.0), ("m_u003_b", 100.0), ("c_u004", 0.0)] {
            let emitter = client.emitter_class(&format!("LineageEffect.{class}")).unwrap();
            assert_eq!(emitter.life_span, life_span, "{class}");
        }
    }
}
