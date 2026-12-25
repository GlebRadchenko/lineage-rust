use killer_assets::cache::{SceneCache, SourceStamp};
use killer_assets::client::Client;
use std::time::UNIX_EPOCH;

/// The cache in the folder of the player. A test build has none: a test that loads a map would write into it and
/// trim it.
pub fn of_the_player() -> Option<SceneCache> {
    if cfg!(test) { None } else { SceneCache::default_dir() }
}

pub fn stamp(client: &mut Client, raw: &[u8]) -> SourceStamp {
    with_pack(client, raw, env!("KILLER_GIT_HASH"), killer_assets::texture_pack::revision())
}

#[cfg(test)]
fn with_revision(client: &mut Client, raw: &[u8], revision: &str) -> SourceStamp {
    with_pack(client, raw, revision, 0)
}

/// `pack` is `texture_pack::revision()`: the cache holds the scene's textures, and those of another state of the
/// texture pack (none, half built, rebuilt) are not the ones to show.
fn with_pack(client: &mut Client, raw: &[u8], revision: &str, pack: u64) -> SourceStamp {
    let mut stamp = SourceStamp::of(raw);
    stamp.include(b"scene-cache-context-v2");
    stamp.include(revision.as_bytes());
    stamp.include(&pack.to_le_bytes());
    for name in ["option.ini", "l2.ini", "env.int"] {
        stamp.include(name.as_bytes());
        match client.read_system_text(name) {
            Ok(text) => { stamp.include(b"present"); stamp.include(text.as_bytes()); }
            Err(_) => stamp.include(b"absent"),
        }
    }
    let mut paths: Vec<_> = client.catalog().source_paths().collect();
    paths.sort_unstable();
    for path in paths {
        stamp.include(path.to_string_lossy().as_bytes());
        match std::fs::metadata(path) {
            Ok(metadata) => {
                stamp.include(b"present");
                stamp.include(&metadata.len().to_le_bytes());
                let modified = metadata.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok());
                stamp.include(&modified.map(|time| time.as_nanos()).unwrap_or_default().to_le_bytes());
            }
            Err(_) => stamp.include(b"absent"),
        }
    }
    stamp
}

#[cfg(test)]
mod tests {
    use super::*;
    use killer_assets::cache::CachedScene;
    use killer_assets::scene::Scene;

    #[test]
    fn cache_rejects_other_builds_options_and_changed_resource_packages() {
        let root = std::env::temp_dir().join(format!("killer-scene-context-{}", std::process::id()));
        std::fs::create_dir_all(root.join("system")).unwrap();
        std::fs::create_dir_all(root.join("Textures")).unwrap();
        let package = root.join("Textures/alpha.utx");
        std::fs::write(&package, b"initial").unwrap();
        let mut client = Client::open(&root).unwrap();
        let map = root.join("map.unr");
        let cache = SceneCache::at(root.join("cache"));
        let stamp = with_revision(&mut client, b"map", "build-a");
        let scene = CachedScene { scene: Scene::default(), textures: Vec::new(), alpha_maps: Vec::new() };
        cache.write(&map, &stamp, &scene).unwrap();
        assert_eq!(cache.read(&map, &with_revision(&mut client, b"map", "build-a")), Some(scene));
        assert!(cache.read(&map, &with_revision(&mut client, b"map", "build-b")).is_none());
        assert!(cache.read(&map, &with_revision(&mut client, b"other-map", "build-a")).is_none());
        std::fs::write(root.join("system/option.ini"), b"[Video]\nIsKeepMinFrameRate=True\n").unwrap();
        assert!(cache.read(&map, &with_revision(&mut client, b"map", "build-a")).is_none());
        std::fs::remove_file(root.join("system/option.ini")).unwrap();
        assert_eq!(with_revision(&mut client, b"map", "build-a"), stamp);
        std::fs::write(&package, b"updated-resource").unwrap();
        assert!(cache.read(&map, &with_revision(&mut client, b"map", "build-a")).is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn cache_rejects_another_state_of_the_texture_pack() {
        // The cache holds the textures a scene was built with: one written before a texture reached the pack
        // kept showing the client's own for as long as nothing else changed.
        let root = std::env::temp_dir().join(format!("killer-scene-pack-{}", std::process::id()));
        std::fs::create_dir_all(root.join("system")).unwrap();
        let mut client = Client::open(&root).unwrap();
        let map = root.join("map.unr");
        let cache = SceneCache::at(root.join("cache"));
        let scene = CachedScene { scene: Scene::default(), textures: Vec::new(), alpha_maps: Vec::new() };
        let without = with_pack(&mut client, b"map", "build-a", 0);
        cache.write(&map, &without, &scene).unwrap();
        assert_eq!(cache.read(&map, &with_pack(&mut client, b"map", "build-a", 0)), Some(scene));
        assert!(cache.read(&map, &with_pack(&mut client, b"map", "build-a", 7)).is_none());
        assert_ne!(with_pack(&mut client, b"map", "build-a", 7), with_pack(&mut client, b"map", "build-a", 8));
        std::fs::remove_dir_all(root).unwrap();
    }
}
