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
use std::sync::{Mutex, OnceLock};

pub const EXTENSION: &str = "dds";

struct Pack {
    root: PathBuf,
    names: HashSet<String>,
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
    fn new(root: PathBuf, names: HashSet<String>) -> Self {
        let mut by_name: HashMap<String, Option<String>> = HashMap::new();
        for stem in &names {
            if let Some(short) = short_name(stem) {
                by_name.entry(short).and_modify(|known| *known = None).or_insert_with(|| Some(stem.clone()));
            }
        }
        Self { root, names, by_name }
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

/// Makes `root` the process's texture pack and returns how many textures it holds. Only the first call takes effect.
pub fn set_texture_pack(root: &Path) -> std::io::Result<usize> {
    let mut names = HashSet::new();
    for entry in std::fs::read_dir(root)? {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION))
            && let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
        {
            names.insert(stem.to_lowercase());
        }
    }
    let count = names.len();
    let _ = PACK.set(Pack::new(root.to_owned(), names));
    Ok(count)
}

pub fn active() -> bool {
    PACK.get().is_some_and(|pack| !pack.names.is_empty())
}

/// The pack's texture for an object path, when it has one that can be read.
pub(crate) fn load(path: &str) -> Option<TextureData> {
    let pack = PACK.get()?;
    let stem = pack.stem_for(path)?;
    let file = pack.root.join(format!("{stem}.{EXTENSION}"));
    let bytes = std::fs::read(&file).map_err(|error| log::warn!("texture pack {}: {error}", file.display())).ok()?;
    let data = dds_texture_data(&bytes).map_err(|error| log::warn!("texture pack {}: {error}", file.display())).ok()?;
    (data.width > 0 && data.height > 0 && !data.mips.is_empty()).then_some(data)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(logical_size("PackTest.Group.Wall01"), None);
        remember_size("packtest.group.wall01", [2.0, 2.0]);
        assert_eq!(logical_size("PackTest.Group.Wall01"), Some([2.0, 2.0]));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
