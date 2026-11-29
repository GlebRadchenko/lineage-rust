use killer_assets::client::Client;
use ue2_assets::TextureFormat;
use std::path::PathBuf;

fn client() -> Option<Client> {
    let root = std::env::var_os("KILLER_CLIENT_DIR").map(PathBuf::from)?;
    Client::open(&root).ok()
}

#[test]
#[ignore]
fn tile_21_19_lightmap_slices_mean_hue_by_group() {
    let Some(mut client) = client() else { return };
    let loaded = client.load_level("21_19").unwrap();
    let render = &loaded.level.bsp_render;
    for (group_index, group) in render.groups.iter().enumerate().take(6) {
        let slices = group.textures.len();
        let mut line = format!("grupo {group_index}: {slices} fatias, {}x{}", group.textures[0].width, group.textures[0].height);
        for (slice_index, texture) in group.textures.iter().enumerate() {
            let mip = ue2_assets::Mip { width: texture.width, height: texture.height, data: &texture.mips[0] };
            let rgba = ue2_assets::decode_rgba(TextureFormat::Dxt1, &mip, None).unwrap();
            let mut sum = [0u64; 3];
            let mut lit = 0u64;
            let mut count = 0u64;
            for texel in rgba.chunks_exact(4) {
                let (r, g, b) = (u32::from(texel[0]), u32::from(texel[1]), u32::from(texel[2]));
                if r + g + b >= 24 {
                    sum[0] += u64::from(r);
                    sum[1] += u64::from(g);
                    sum[2] += u64::from(b);
                    lit += 1;
                }
                count += 1;
            }
            if lit > 0 {
                let mean = sum.map(|total| total as f64 / lit as f64);
                line.push_str(&format!(" | f{slice_index} ({:.0},{:.0},{:.0})×{:.0}%", mean[0], mean[1], mean[2], 100.0 * lit as f64 / count as f64));
            }
        }
        eprintln!("{line}");
    }
}
