//! A folder of replacement textures, used instead of the client's own when a texture of the same name is asked for.
//! Not part of the original client: it is how higher-resolution textures (upscaled from the user's own client with
//! `killer-cli texture-pack`) reach the renderer. Each file is `<object path, lower case>.dds`: DXT1 or DXT5 with
//! its mip chain. The object keeps its original size for everything that measures in texels (the interface).
//! The client's tables often name a texture without its group (`LineageMonstersTex.keltir_t00` for the object
//! `LineageMonstersTex.keltir.keltir_t00`), which the catalog answers with the object of that name; the pack does
//! the same when exactly one of its files of that package has the name.
use crate::textures::{TextureData, dds_texture_data};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

pub const EXTENSION: &str = "dds";

struct Pack {
    root: PathBuf,
    names: HashSet<String>,
    /// See `revision`.
    revision: u64,
    /// `package.name` to the one file stem of that package with that object name, or `None` where several groups
    /// hold a texture of the name and a reference without a group cannot tell them apart.
    by_name: HashMap<String, Option<String>>,
}

/// `package.name` of a file stem: its first and last components.
fn short_name(stem: &str) -> Option<String> {
    let (package, object) = stem.split_once('.')?;
    let name = object.rsplit_once('.').map_or(object, |(_, name)| name);
    Some(format!("{package}.{name}"))
}

impl Pack {
    #[cfg(test)]
    fn new(root: PathBuf, names: HashSet<String>) -> Self {
        Self::with_revision(root, names, 0)
    }

    fn with_revision(root: PathBuf, names: HashSet<String>, revision: u64) -> Self {
        let mut by_name: HashMap<String, Option<String>> = HashMap::new();
        for stem in &names {
            if let Some(short) = short_name(stem) {
                by_name.entry(short).and_modify(|known| *known = None).or_insert_with(|| Some(stem.clone()));
            }
        }
        Self { root, names, by_name, revision }
    }

    /// The file stem that answers an object path: the path itself, or, for a path without a group, the only file
    /// of the package with that object name.
    fn stem_for(&self, path: &str) -> Option<String> {
        let stem = file_stem(path);
        if self.names.contains(&stem) {
            return Some(stem);
        }
        if stem.matches('.').count() != 1 {
            return None;
        }
        self.by_name.get(&stem)?.clone()
    }
}

static PACK: OnceLock<Pack> = OnceLock::new();

/// The largest side a pack texture is given to the renderer with, 0 for no limit. See `set_max_size`.
static MAX_SIZE: AtomicU32 = AtomicU32::new(0);

/// Limits the pack's textures to `size` texels on their larger side, 0 for none. A pack texture enlarged four times
/// mostly shows its largest level only up close, and that level takes three quarters of its memory: with a limit the
/// levels above it are left out at loading. Takes effect for textures loaded after the call.
pub fn set_max_size(size: u32) {
    MAX_SIZE.store(size, Ordering::Relaxed);
}

/// `data` without the levels whose larger side is above `max` (0 for no limit); the last level always stays.
pub fn within(mut data: TextureData, max: u32) -> TextureData {
    let mut drop = 0;
    let (mut width, mut height) = (data.width, data.height);
    while max > 0 && width.max(height) > max && drop + 1 < data.mips.len() {
        drop += 1;
        width = (width / 2).max(1);
        height = (height / 2).max(1);
    }
    if drop > 0 {
        data.mips.drain(..drop);
        data.width = width;
        data.height = height;
    }
    data
}

/// The client's own size of every texture the pack has replaced so far, by lower-case object path.
static SIZES: Mutex<Option<HashMap<String, [f32; 2]>>> = Mutex::new(None);

pub(crate) fn remember_size(key: &str, size: [f32; 2]) {
    if let Ok(mut sizes) = SIZES.lock() {
        sizes.get_or_insert_with(HashMap::new).insert(key.to_owned(), size);
    }
}

/// The size the client gives a texture that the pack replaced, for what measures in texels.
pub fn logical_size(path: &str) -> Option<[f32; 2]> {
    SIZES.lock().ok()?.as_ref()?.get(&path.to_lowercase()).copied()
}

/// The file stem of a texture's object path: lower case, with anything a file name cannot hold replaced.
pub fn file_stem(path: &str) -> String {
    path.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') { c } else { '_' }).collect()
}

/// A number that is another one for another pack: its folder and the name, size and time of writing of every
/// file in it. Never 0, which stands for no pack at all.
fn revision_of(root: &Path, mut files: Vec<(String, u64, u128)>) -> u64 {
    files.sort_unstable();
    let mut bytes = root.to_string_lossy().into_owned().into_bytes();
    for (name, size, modified) in files {
        bytes.extend_from_slice(name.as_bytes());
        bytes.push(0);
        bytes.extend_from_slice(&size.to_le_bytes());
        bytes.extend_from_slice(&modified.to_le_bytes());
    }
    crate::cache::fnv1a(&bytes).max(1)
}

/// Makes `root` the process's texture pack and returns how many textures it holds. Only the first call takes effect.
pub fn set_texture_pack(root: &Path) -> std::io::Result<usize> {
    let mut names = HashSet::new();
    let mut files = Vec::new();
    for entry in std::fs::read_dir(root)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION))
            && let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
        {
            let stem = stem.to_lowercase();
            let metadata = entry.metadata().ok();
            let modified = metadata.as_ref().and_then(|metadata| metadata.modified().ok());
            let modified = modified.and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok());
            files.push((stem.clone(), metadata.map_or(0, |metadata| metadata.len()), modified.map_or(0, |time| time.as_nanos())));
            names.insert(stem);
        }
    }
    let count = names.len();
    let revision = revision_of(root, files);
    let _ = PACK.set(Pack::with_revision(root.to_owned(), names, revision));
    Ok(count)
}

/// What tells one state of the process's texture pack from another, 0 without a pack: what was built from
/// textures (a cached scene) is stale when this is no longer what it was built with.
pub fn revision() -> u64 {
    PACK.get().map_or(0, |pack| pack.revision)
}

pub fn active() -> bool {
    PACK.get().is_some_and(|pack| !pack.names.is_empty())
}

/// Whether the pack has a texture for an object path.
pub fn replaces(path: &str) -> bool {
    PACK.get().is_some_and(|pack| pack.stem_for(path).is_some())
}

/// The pack's texture for an object path, when it has one that can be read.
pub(crate) fn load(path: &str) -> Option<TextureData> {
    let pack = PACK.get()?;
    let stem = pack.stem_for(path)?;
    let file = pack.root.join(format!("{stem}.{EXTENSION}"));
    let bytes = std::fs::read(&file).map_err(|error| log::warn!("texture pack {}: {error}", file.display())).ok()?;
    let data = dds_texture_data(&bytes).map_err(|error| log::warn!("texture pack {}: {error}", file.display())).ok()?;
    (data.width > 0 && data.height > 0 && !data.mips.is_empty()).then(|| within(data, MAX_SIZE.load(Ordering::Relaxed)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_revision_of_a_pack_changes_with_any_of_its_files() {
        let files = |list: &[(&str, u64, u128)]| list.iter().map(|(name, size, modified)| (name.to_string(), *size, *modified)).collect::<Vec<_>>();
        let root = Path::new("pack");
        let base = revision_of(root, files(&[("a.x", 10, 100), ("b.y", 20, 200)]));
        assert_ne!(base, 0);
        // The order the folder was listed in does not matter.
        assert_eq!(revision_of(root, files(&[("b.y", 20, 200), ("a.x", 10, 100)])), base);
        // One more file, another size, another time of writing, another folder: another pack.
        assert_ne!(revision_of(root, files(&[("a.x", 10, 100), ("b.y", 20, 200), ("c.z", 1, 1)])), base);
        assert_ne!(revision_of(root, files(&[("a.x", 11, 100), ("b.y", 20, 200)])), base);
        assert_ne!(revision_of(root, files(&[("a.x", 10, 101), ("b.y", 20, 200)])), base);
        assert_ne!(revision_of(Path::new("other"), files(&[("a.x", 10, 100), ("b.y", 20, 200)])), base);
        assert_ne!(revision_of(root, Vec::new()), 0);
    }

    #[test]
    fn a_size_limit_leaves_out_the_levels_above_it() {
        use crate::textures::TextureFormatKind;
        let mips = |sizes: &[u8]| sizes.iter().map(|&size| vec![size; 4]).collect::<Vec<_>>();
        let data = TextureData { width: 2048, height: 1024, format: TextureFormatKind::Bc1, mips: mips(&[0, 1, 2, 3]) };
        assert_eq!(within(data.clone(), 0), data);
        assert_eq!(within(data.clone(), 2048), data);
        let limited = within(data.clone(), 1024);
        assert_eq!((limited.width, limited.height, limited.mips), (1024, 512, mips(&[1, 2, 3])));
        // A limit between two sizes keeps the smaller one.
        let limited = within(data.clone(), 700);
        assert_eq!((limited.width, limited.height, limited.mips), (512, 256, mips(&[2, 3])));
        // The last level stays, whatever the limit.
        let limited = within(data, 1);
        assert_eq!((limited.width, limited.height, limited.mips), (256, 128, mips(&[3])));
    }

    #[test]
    fn file_stems_are_lower_case_and_safe_as_file_names() {
        assert_eq!(file_stem("T_Elven.Wall.Elven_Wall01"), "t_elven.wall.elven_wall01");
        assert_eq!(file_stem("Pack.Group.Name With:Odd/Chars?"), "pack.group.name_with_odd_chars_");
        assert_eq!(file_stem("icon.skill0001-b"), "icon.skill0001-b");
    }

    #[test]
    fn a_path_without_its_group_finds_the_only_file_of_that_name() {
        let names = ["mon.keltir.keltir_t00", "mon.top", "mon.a.twin", "mon.b.twin", "mon.c.both", "mon.both"];
        let pack = Pack::new(PathBuf::new(), names.iter().map(|name| name.to_string()).collect());
        assert_eq!(pack.stem_for("Mon.keltir_t00").as_deref(), Some("mon.keltir.keltir_t00"));
        assert_eq!(pack.stem_for("Mon.Keltir.Keltir_t00").as_deref(), Some("mon.keltir.keltir_t00"));
        assert_eq!(pack.stem_for("Mon.top").as_deref(), Some("mon.top"));
        // Two groups hold a `twin`: a path without a group cannot tell which one the client means.
        assert_eq!(pack.stem_for("Mon.twin"), None);
        assert_eq!(pack.stem_for("Mon.a.twin").as_deref(), Some("mon.a.twin"));
        // The object at the top of the package answers its own path first.
        assert_eq!(pack.stem_for("Mon.both").as_deref(), Some("mon.both"));
        // A group the pack does not have is another texture, even when the name is known.
        assert_eq!(pack.stem_for("Mon.other.keltir_t00"), None);
        assert_eq!(pack.stem_for("Other.keltir_t00"), None);
        assert_eq!(pack.stem_for("keltir_t00"), None);
    }

    #[test]
    fn a_pack_serves_its_files_by_object_path_and_remembers_the_client_size() {
        use crate::textures::{TextureFormatKind, dds_bytes};
        let root = std::env::temp_dir().join(format!("killer-texture-pack-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let data = TextureData { width: 8, height: 8, format: TextureFormatKind::Bc1, mips: vec![vec![7; 32], vec![9; 8]] };
        std::fs::write(root.join("packtest.group.wall01.dds"), dds_bytes(&data)).unwrap();
        std::fs::write(root.join("packtest.broken.dds"), b"not a dds").unwrap();
        std::fs::write(root.join("notes.txt"), b"ignored").unwrap();
        assert_eq!(set_texture_pack(&root).unwrap(), 2);
        assert!(active());
        assert_eq!(load("PackTest.Group.Wall01"), Some(data.clone()));
        assert_eq!(load("PackTest.Wall01"), Some(data));
        assert_eq!(load("PackTest.Broken"), None);
        assert_eq!(load("PackTest.Group.Missing"), None);
        assert!(replaces("PackTest.Group.Wall01") && replaces("PackTest.Wall01"));
        assert!(!replaces("PackTest.Group.Missing") && !replaces("Other.Wall01"));
        assert_eq!(logical_size("PackTest.Group.Wall01"), None);
        remember_size("packtest.group.wall01", [2.0, 2.0]);
        assert_eq!(logical_size("PackTest.Group.Wall01"), Some([2.0, 2.0]));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
