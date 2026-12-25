use super::{DrawKind, LightmapGroup, MeshDraw, Vertex, ZoneLighting, draw_pass, resolve_material, sun_affect};
use crate::client::Client;
use crate::pace::Pace;
use std::collections::BTreeMap;
use ue2_level::{BspRender, BspSection, BspTree, HIDDEN_SURFACE_FLAGS, NodeDraw};

const PF_UNLIT: u32 = 0x0040_0000;
const PF_TWO_SIDED_OR_PORTAL: u32 = 0x0400_0100;
const TEXF_DXT1: u8 = 3;
const COLOR_MODIFIER: &str = "colormodifier";

pub fn fan_indices(corners: usize, base: u32) -> Vec<u32> {
    (1..corners.saturating_sub(1) as u32).flat_map(|i| [base, base + i, base + i + 1]).collect()
}

pub fn lightmap_groups(render: &BspRender) -> Vec<LightmapGroup> {
    render
        .groups
        .iter()
        .map(|group| {
            let first = group.textures.first();
            let dxt1 = group.textures.iter().all(|texture| texture.format == TEXF_DXT1);
            LightmapGroup {
                width: first.map_or(0, |texture| texture.width),
                height: first.map_or(0, |texture| texture.height),
                format: crate::textures::TextureFormatKind::Bc1,
                slices: if dxt1 { group.textures.iter().map(|texture| texture.mips.clone()).collect() } else { Vec::new() },
            }
        })
        .collect()
}

/// Adds the polygon of a node with only its own vertices: a draw is culled by the sphere around all of its vertices.
fn push_polygon(section: &BspSection, node: &NodeDraw, vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>) {
    let corners = usize::from(node.num_vertices);
    let polygon = usize::try_from(node.first_vertex).ok().and_then(|first| section.vertices.get(first..first + corners));
    let Some(polygon) = polygon else { return };
    indices.extend(fan_indices(corners, vertices.len() as u32));
    vertices.extend(polygon.iter().map(|vertex| Vertex {
        position: vertex.position,
        normal: vertex.normal,
        uv: vertex.uv,
        mask_uv: vertex.lightmap_uv,
        color: [1.0; 4],
    }));
}

pub async fn build(
    pace: &Pace,
    client: &mut Client,
    tree: &BspTree,
    render: &BspRender,
    zones: &[ZoneLighting],
) -> Vec<MeshDraw> {
    let mut by_section: Vec<Vec<usize>> = vec![Vec::new(); render.sections.len()];
    for (index, draw) in render.node_draws.iter().enumerate() {
        if let Ok(section) = usize::try_from(draw.section)
            && let Some(nodes) = by_section.get_mut(section)
            && draw.num_vertices >= 3
            && draw.surface_flags & HIDDEN_SURFACE_FLAGS == 0
        {
            nodes.push(index);
        }
    }
    let sections: Vec<_> = render.sections.iter().zip(&by_section).filter(|(_, nodes)| !nodes.is_empty()).collect();
    let read = |client: &mut Client, (section, _): &(&BspSection, &Vec<usize>)| {
        resolve_material(client, section.material.as_deref().unwrap_or_default())
    };
    let materials = pace.read_each(client, &sections, read).await;
    let mut draws = Vec::new();
    for ((section, nodes), mut material) in sections.into_iter().zip(materials) {
        let unlit = section.poly_flags & PF_UNLIT != 0;
        if unlit {
            for pass in &mut material.passes {
                pass.lit = false;
            }
        }
        if section.poly_flags & PF_TWO_SIDED_OR_PORTAL != 0 {
            for pass in &mut material.passes {
                pass.two_sided = true;
            }
        }
        let modulate_2x = material.root_class != COLOR_MODIFIER;
        let lightmap = (!unlit).then(|| usize::try_from(section.light_map_texture).ok()).flatten().filter(|group| *group < render.groups.len());
        let node_zone = |node: usize| tree.nodes.get(node).map_or(0, |node| node.zone_front);
        let node_sun = |node: usize| sun_affect(zones, node_zone(node));
        let mut groups: BTreeMap<(bool, u8), (Vec<Vertex>, Vec<u32>)> = BTreeMap::new();
        for &node in nodes {
            let (vertices, indices) = groups.entry((node_sun(node), node_zone(node))).or_default();
            push_polygon(section, &render.node_draws[node], vertices, indices);
        }
        let pass = draw_pass(&material);
        for ((sun, zone), (vertices, indices)) in groups {
            draws.push(MeshDraw {
                instances: Vec::new(),
                vertices,
                indices,
                material: material.clone(),
                mask: None,
                kind: DrawKind::Bsp,
                sun_affect: sun,
                pass,
                zone,
                lightmap,
                modulate_2x,
                sector: None,
                fade: None,
                tint: None,
                actor: None,
            });
        }
    }
    draws
}

#[cfg(test)]
mod tests {
    use super::*;
    use ue2_level::BspVertex;

    #[test]
    fn a_node_on_a_hidden_surface_is_not_drawn() {
        let corner = |x: f32, y: f32| BspVertex {
            position: [x, y, 0.0],
            uv: [0.0; 2],
            lightmap_uv: [0.0; 2],
            normal: [0.0, 0.0, 1.0],
        };
        let section = BspSection {
            vertices: [corner(0.0, 0.0), corner(64.0, 0.0), corner(0.0, 64.0)].repeat(2),
            num_nodes: 2,
            material: None,
            poly_flags: PF_UNLIT,
            light_map_texture: -1,
        };
        let node = |first_vertex, surface_flags| NodeDraw {
            section: 0,
            first_vertex,
            num_vertices: 3,
            light_map: -1,
            surface_flags,
        };
        let mut client = Client::open(&std::env::temp_dir()).unwrap();
        // The first value is what the shells around the catacombs have.
        for hidden in [0x0040_A000, 0x0000_2000, 0x0000_0001, 0x0000_0080, 0x0400_0000] {
            let node_draws = vec![node(0, PF_UNLIT), node(3, hidden)];
            let render = BspRender { sections: vec![section.clone()], node_draws, ..Default::default() };
            let tree = BspTree::default();
            let draws = crate::pace::at_once(async |pace| build(pace, &mut client, &tree, &render, &[]).await);
            let triangles: usize = draws.iter().map(|draw| draw.indices.len() / 3).sum();
            assert_eq!(triangles, 1, "surface flags {hidden:#x}");
        }
    }

    #[test]
    fn convex_polygon_fans_from_the_first_corner() {
        let idx = fan_indices(5, 100);
        assert_eq!(idx, vec![100, 101, 102, 100, 102, 103, 100, 103, 104]);
    }

    #[test]
    fn a_polygon_brings_only_its_own_vertices() {
        let vertex = |x: f32| BspVertex {
            position: [x, 0.0, 0.0],
            uv: [0.0; 2],
            lightmap_uv: [0.0; 2],
            normal: [0.0, 0.0, 1.0],
        };
        let vertices = (0..10).map(|x| vertex(x as f32)).collect();
        let section = BspSection { vertices, num_nodes: 2, material: None, poly_flags: 0, light_map_texture: -1 };
        let node = |first_vertex, num_vertices| {
            NodeDraw { section: 0, first_vertex, num_vertices, light_map: -1, surface_flags: 0 }
        };
        let (mut vertices, mut indices) = (Vec::new(), Vec::new());
        push_polygon(&section, &node(6, 4), &mut vertices, &mut indices);
        push_polygon(&section, &node(1, 3), &mut vertices, &mut indices);
        let along: Vec<_> = vertices.iter().map(|vertex| vertex.position[0]).collect();
        assert_eq!(along, [6.0, 7.0, 8.0, 9.0, 1.0, 2.0, 3.0]);
        assert_eq!(indices, [0, 1, 2, 0, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn lightmap_groups_keep_every_slice_and_its_mips() {
        let texture = |value: u8| ue2_level::StaticLightMap { width: 512, height: 512, format: 3, mips: vec![vec![value; 4], vec![value; 2]] };
        let render = BspRender { groups: vec![ue2_level::LightMapGroup { textures: vec![texture(1), texture(2)] }], ..BspRender::default() };
        let groups = lightmap_groups(&render);
        assert_eq!(groups.len(), 1);
        assert_eq!((groups[0].width, groups[0].height, groups[0].format), (512, 512, crate::textures::TextureFormatKind::Bc1));
        assert_eq!(groups[0].slices, vec![vec![vec![1; 4], vec![1; 2]], vec![vec![2; 4], vec![2; 2]]]);
    }
}
