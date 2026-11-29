//! A scene cache keeps a texture of the texture pack by name only and reads it back from the pack.

use killer_assets::cache::{CachedScene, SourceStamp, decode, encode_to_vec};
use killer_assets::scene::Scene;
use killer_assets::textures::{TextureData, TextureFormatKind, dds_bytes};
use std::sync::Arc;

#[test]
fn a_pack_texture_is_kept_by_name_and_comes_back_from_the_pack() {
    let root = std::env::temp_dir().join(format!("killer-scene-cache-pack-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let packed = TextureData { width: 64, height: 64, format: TextureFormatKind::Bc1, mips: vec![vec![7; 2048]] };
    std::fs::write(root.join("packtest.group.wall01.dds"), dds_bytes(&packed)).unwrap();
    killer_assets::texture_pack::set_texture_pack(&root).unwrap();

    let original = TextureData { width: 4, height: 4, format: TextureFormatKind::Rgba8, mips: vec![vec![1; 64]] };
    let cached = CachedScene {
        scene: Scene::default(),
        textures: vec![("PackTest.Group.Wall01".into(), Arc::new(packed.clone())), ("Other.Wall".into(), Arc::new(original.clone()))],
        alpha_maps: Vec::new(),
    };
    let stamp = SourceStamp { size: 1, hash: 2 };
    let bytes = encode_to_vec(&stamp, &cached);
    assert!(!bytes.is_empty());
    assert!(bytes.len() < 2048, "the pack texture's 2 KB must not be in the file ({} bytes)", bytes.len());
    let back = decode(&bytes[..], &stamp).unwrap();
    assert_eq!(back.textures, cached.textures);

    std::fs::remove_file(root.join("packtest.group.wall01.dds")).unwrap();
    assert!(decode(&bytes[..], &stamp).is_err(), "a pack texture that is gone makes the cached scene stale");
    std::fs::remove_dir_all(&root).unwrap();
}
