//! Optional smoothing of character and monster meshes. This is an enhancement this client adds on its own: it is
//! not part of the original client and defaults to off (`killer_render::video::Enhancements::model_smoothing`).
//!
//! The characters of the original client are built from few triangles, and their silhouettes read as chains of
//! straight edges. Every level of smoothing splits each triangle of a mesh section into four and pushes the new
//! edge midpoints onto the curved surface the vertex normals imply (Phong tessellation, after Boubekeur & Alexa
//! 2008), which rounds the silhouette. The original vertices never move: the first vertices of the smoothed mesh
//! are the input ones. The skin weights of the midpoints are blended from their two endpoints, so the animation
//! keeps working.
//!
//! A level first welds the vertices by exact position (a UV seam duplicates a vertex with two texture coordinates,
//! and the surface must not crack along it), then derives one normal per welded point, and computes each edge's
//! displacement from its two points and their incident faces alone - never from which wedge asked - so the two
//! sides of a seam land their midpoint on exactly the same spot.

use glam::Vec3;
use std::collections::HashMap;
use ue2_assets::SkinVertex;

/// Subdivision is capped at one level (four times the triangles). Bending an already bent mesh once more folds
/// its thin, sharp parts over (the tips of ears on real models), for a gain the eye barely finds.
pub const MAX_LEVELS: u32 = 1;

/// How strongly the midpoint follows the endpoint normals, on top of the flat middle of the edge.
const PHONG_STRENGTH: f32 = 0.75;
/// Face normals deviating from the point normal by up to this keep the full displacement.
const GUARD_START_DEG: f32 = 50.0;
/// From this deviation on the displacement is zero, so blade edges, shield rims and other sharp creases stay put
/// while a six- or eight-sided limb (22-30 degrees) is rounded.
const GUARD_END_DEG: f32 = 70.0;
/// The displacement of an edge never exceeds this fraction of the edge length.
const MAX_SHIFT: f32 = 0.25;

#[derive(Debug, Clone, PartialEq)]
pub struct Smoothed {
    pub vertices: Vec<SkinVertex>,
    pub indices: Vec<u32>,
    /// `(first_index, index_count)` per input section, same order.
    pub sections: Vec<(u32, u32)>,
}

/// Splits every triangle of every section into four, `levels` times. `sections` are `(first_index, index_count)`
/// ranges into `indices`; triangles outside every section are dropped.
pub fn smooth(vertices: &[SkinVertex], indices: &[u32], sections: &[(u32, u32)], levels: u32) -> Smoothed {
    let mut mesh = Smoothed { vertices: vertices.to_vec(), indices: indices.to_vec(), sections: sections.to_vec() };
    // Which vertices belong to a two-sided sheet, or were made on an edge of one: carried from level to level,
    // as the new vertices of the two layers stop sharing positions where the layers are cut differently.
    let mut sheet = vec![false; vertices.len()];
    for _ in 0..levels.min(MAX_LEVELS) {
        (mesh, sheet) = split_all(&mesh.vertices, &mesh.indices, &mesh.sections, &sheet);
    }
    mesh
}

/// One level: every triangle of every section becomes four; the section ranges of the output are contiguous, in
/// input order. Ranges that run past `indices`, indices past `vertices`, and a trailing one or two indices are
/// skipped without panicking.
fn split_all(
    vertices: &[SkinVertex],
    indices: &[u32],
    sections: &[(u32, u32)],
    known_sheet: &[bool],
) -> (Smoothed, Vec<bool>) {
    // The triangles to split, each tagged with the section it belongs to.
    let mut triangles: Vec<([u32; 3], usize)> = Vec::new();
    for (number, &(first_index, index_count)) in sections.iter().enumerate() {
        let end = (first_index as usize).saturating_add(index_count as usize).min(indices.len());
        let mut at = first_index as usize;
        while at + 3 <= end {
            let triangle = [indices[at], indices[at + 1], indices[at + 2]];
            if triangle.iter().all(|index| (*index as usize) < vertices.len()) {
                triangles.push((triangle, number));
            }
            at += 3;
        }
    }

    // Vertices that share their exact position and face the same way are one point; a vertex has as many wedge
    // copies as the seams ask. Thin two-sided parts (ears, wings, cloaks) put a front and a back layer on the same
    // positions with opposing normals: those are separate points, and such a position is a "sheet" position.
    // The two layers of a sheet are often cut into triangles differently, so bending them, however alike, pushes
    // one through the other; edges that touch a sheet position are split where they are instead.
    let mut point_of = vec![u32::MAX; vertices.len()];
    let mut point_vertex: Vec<u32> = Vec::new();
    let mut sums: Vec<Vec3> = Vec::new();
    let mut welded: HashMap<[u32; 3], Vec<u32>> = HashMap::new();
    for (triangle, _) in &triangles {
        for &index in triangle {
            if point_of[index as usize] != u32::MAX {
                continue;
            }
            let vertex = &vertices[index as usize];
            let normal = Vec3::from_slice(&vertex.normal);
            let here = welded.entry(vertex.position.map(f32::to_bits)).or_default();
            let point = match here.iter().copied().find(|&point| same_side(sums[point as usize], normal)) {
                Some(point) => point,
                None => {
                    let point = point_vertex.len() as u32;
                    point_vertex.push(index);
                    sums.push(Vec3::ZERO);
                    here.push(point);
                    point
                }
            };
            sums[point as usize] += normal;
            point_of[index as usize] = point;
        }
    }
    let mut sheet = vec![false; point_vertex.len()];
    for points in welded.values().filter(|points| points.len() > 1) {
        for &point in points {
            sheet[point as usize] = true;
        }
    }
    for (index, point) in point_of.iter().enumerate() {
        if *point != u32::MAX && known_sheet.get(index).copied().unwrap_or(false) {
            sheet[*point as usize] = true;
        }
    }
    let point_position = |point: u32| Vec3::from_slice(&vertices[point_vertex[point as usize] as usize].position);
    let point_normal = |point: u32| {
        let sum = sums[point as usize];
        if sum.length() > 1e-9 { sum / sum.length() } else { Vec3::ZERO }
    };

    // The unit face normal of every non-degenerate triangle, collected per point edge, so the guard can see how
    // much an edge curves.
    let mut edges: HashMap<(u32, u32), Vec<Vec3>> = HashMap::new();
    for (triangle, _) in &triangles {
        let [a, b, c] = *triangle;
        let cross = (point_position(point_of[b as usize]) - point_position(point_of[a as usize]))
            .cross(point_position(point_of[c as usize]) - point_position(point_of[a as usize]));
        if !cross.length_squared().is_finite() || cross.length_squared() < 1e-12 {
            continue;
        }
        let face_normal = cross / cross.length();
        for (first, second) in [(a, b), (b, c), (c, a)] {
            let key = (
                point_of[first as usize].min(point_of[second as usize]),
                point_of[first as usize].max(point_of[second as usize]),
            );
            edges.entry(key).or_default().push(face_normal);
        }
    }
    // The displacement of every edge, computed once from its two points alone.
    let mut shifts: HashMap<(u32, u32), Vec3> = HashMap::with_capacity(edges.len());
    for (&(first, second), face_normals) in &edges {
        if sheet[first as usize] || sheet[second as usize] {
            shifts.insert((first, second), Vec3::ZERO);
            continue;
        }
        let shift = edge_shift(
            point_position(first),
            point_normal(first),
            point_position(second),
            point_normal(second),
            face_normals,
        );
        shifts.insert((first, second), shift);
    }

    let mut smooth = Smoothed {
        vertices: vertices.to_vec(),
        indices: Vec::with_capacity(triangles.len() * 12),
        sections: Vec::with_capacity(sections.len()),
    };
    let mut midpoints: HashMap<(u32, u32), u32> = HashMap::new();
    let on_sheet = |vertex: u32| point_of[vertex as usize] != u32::MAX && sheet[point_of[vertex as usize] as usize];
    let mut vertex_sheet: Vec<bool> = (0..vertices.len() as u32).map(on_sheet).collect();
    let mut position = 0usize;
    for number in 0..sections.len() {
        let first = smooth.indices.len() as u32;
        while position < triangles.len() && triangles[position].1 == number {
            let [a, b, c] = triangles[position].0;
            let ab = split_edge(a, b, vertices, &point_of, &shifts, &mut midpoints, &mut smooth.vertices);
            let bc = split_edge(b, c, vertices, &point_of, &shifts, &mut midpoints, &mut smooth.vertices);
            let ca = split_edge(c, a, vertices, &point_of, &shifts, &mut midpoints, &mut smooth.vertices);
            for (made, (first, second)) in [(ab, (a, b)), (bc, (b, c)), (ca, (c, a))] {
                if made as usize == vertex_sheet.len() {
                    vertex_sheet.push(on_sheet(first) || on_sheet(second));
                }
            }
            smooth.indices.extend_from_slice(&[a, ab, ca, ab, b, bc, ca, bc, c, ab, bc, ca]);
            position += 1;
        }
        smooth.sections.push((first, smooth.indices.len() as u32 - first));
    }
    (smooth, vertex_sheet)
}

/// Whether a vertex normal belongs with the normals already summed at a point: anything but an opposing direction
/// (a missing normal joins whatever is there).
fn same_side(sum: Vec3, normal: Vec3) -> bool {
    sum.dot(normal) > 0.0 || sum.length_squared() < 1e-18 || normal.length_squared() < 1e-18
}

/// The vertex created halfway along the vertex pair `a, b`, once per pair: position from the pair's points'
/// displacement, everything else averaged from the two vertices. Triangles that share wedges share the midpoint.
fn split_edge(
    a: u32,
    b: u32,
    vertices: &[SkinVertex],
    points: &[u32],
    shifts: &HashMap<(u32, u32), Vec3>,
    midpoints: &mut HashMap<(u32, u32), u32>,
    new_vertices: &mut Vec<SkinVertex>,
) -> u32 {
    let key = (a.min(b), a.max(b));
    if let Some(&id) = midpoints.get(&key) {
        return id;
    }
    let id = new_vertices.len() as u32;
    let edge = (points[a as usize].min(points[b as usize]), points[a as usize].max(points[b as usize]));
    let (uva, uvb) = (&vertices[a as usize], &vertices[b as usize]);
    let middle = (Vec3::from_slice(&uva.position) + Vec3::from_slice(&uvb.position)) / 2.0
        + shifts.get(&edge).copied().unwrap_or(Vec3::ZERO);
    let normal = {
        let sum = Vec3::from_slice(&uva.normal) + Vec3::from_slice(&uvb.normal);
        if sum.length() > 1e-9 { sum / sum.length() } else { Vec3::from_slice(&uva.normal) }
    };
    let (bones, weights) = blended_weights(uva, uvb);
    let midpoint = SkinVertex {
        position: middle.to_array(),
        normal: normal.to_array(),
        uv: [(uva.uv[0] + uvb.uv[0]) / 2.0, (uva.uv[1] + uvb.uv[1]) / 2.0],
        bones,
        weights,
    };
    new_vertices.push(midpoint);
    midpoints.insert(key, id);
    id
}

/// Where the midpoint of an edge moves. Each endpoint projects the edge middle onto its own tangent plane, and the
/// two contributions are weighted down where the incident face normals disagree with the point normal, which keeps
/// sharp creases from puffing up.
fn edge_shift(point_a: Vec3, normal_a: Vec3, point_b: Vec3, normal_b: Vec3, face_normals: &[Vec3]) -> Vec3 {
    let guard = |normal: Vec3| {
        if normal == Vec3::ZERO {
            0.0
        } else {
            let deviation = face_normals.iter().map(|face| deviation_angle(normal, *face)).fold(0.0, f32::max);
            1.0 - smoothstep(GUARD_START_DEG.to_radians(), GUARD_END_DEG.to_radians(), deviation)
        }
    };
    let middle = (point_a + point_b) / 2.0;
    let shift = PHONG_STRENGTH
        * (guard(normal_a) * (point_a - middle).dot(normal_a) * normal_a
            + guard(normal_b) * (point_b - middle).dot(normal_b) * normal_b)
        / 2.0;
    let limit = MAX_SHIFT * (point_b - point_a).length();
    if shift.length() > limit { shift / shift.length() * limit } else { shift }
}

fn deviation_angle(normal: Vec3, face: Vec3) -> f32 {
    normal.dot(face).clamp(-1.0, 1.0).acos()
}

/// `smoothstep` over `start..=end`: 0 at or below `start`, 1 at or above `end`.
fn smoothstep(start: f32, end: f32, value: f32) -> f32 {
    let t = ((value - start) / (end - start)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The skin weights of a midpoint: every (bone, weight) of both endpoints enters halved, equal bones merge, the
/// four largest survive, and they are rescaled so they sum to the average total weight of the endpoints
/// (normally 1).
fn blended_weights(a: &SkinVertex, b: &SkinVertex) -> ([u16; 4], [f32; 4]) {
    let target = a.weights.iter().chain(b.weights.iter()).sum::<f32>() / 2.0;
    let mut merged: Vec<(u16, f32)> = Vec::new();
    let halve = |source: &SkinVertex, merged: &mut Vec<(u16, f32)>| {
        for (&bone, &weight) in source.bones.iter().zip(source.weights.iter()) {
            let weight = weight / 2.0;
            if weight > 0.0 && let Some(kept) = merged.iter_mut().find(|(kept, _)| *kept == bone) {
                kept.1 += weight;
            } else if weight > 0.0 {
                merged.push((bone, weight));
            }
        }
    };
    halve(a, &mut merged);
    halve(b, &mut merged);
    merged.sort_unstable_by(|(_, one), (_, other)| other.total_cmp(one));
    merged.truncate(4);
    let raw: f32 = merged.iter().map(|(_, weight)| weight).sum();
    let scale = if raw > 0.0 && target.is_finite() { target / raw } else { 0.0 };
    let mut bones = [0u16; 4];
    let mut weights = [0.0f32; 4];
    for ((bone, weight), slot) in merged.iter().zip(0usize..4) {
        bones[slot] = *bone;
        weights[slot] = weight * scale;
    }
    (bones, weights)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vertex(position: [f32; 3], normal: [f32; 3], uv: [f32; 2]) -> SkinVertex {
        SkinVertex { position, normal, uv, bones: [0; 4], weights: [1.0, 0.0, 0.0, 0.0] }
    }

    fn weighted(position: [f32; 3], weights: &[(u16, f32)]) -> SkinVertex {
        let mut bones = [0u16; 4];
        let mut all = [0.0f32; 4];
        for ((bone, weight), slot) in weights.iter().zip(0usize..4) {
            bones[slot] = *bone;
            all[slot] = *weight;
        }
        SkinVertex { position, normal: [0.0, 0.0, 1.0], uv: [0.0, 0.0], bones, weights: all }
    }

    #[test]
    fn level_zero_returns_the_input_unchanged() {
        let vertices =
            [vertex([0.0; 3], [0.0, 0.0, 1.0], [0.0; 2]), vertex([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0])];
        let indices = [0u32, 1, 0];
        let smooth = smooth(&vertices, &indices, &[(0, 3)], 0);
        assert_eq!(smooth.vertices, vertices);
        assert_eq!(smooth.indices, indices);
        assert_eq!(smooth.sections, [(0, 3)]);
    }

    #[test]
    fn one_level_quadruples_the_triangles_and_keeps_the_original_vertices() {
        let vertices = [
            vertex([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0]),
            vertex([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0]),
            vertex([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0]),
        ];
        let smooth = smooth(&vertices, &[0, 1, 2], &[(0, 3)], 1);
        assert_eq!(smooth.vertices[..3], vertices);
        assert_eq!(smooth.indices.len(), 12);
        assert_eq!(smooth.vertices.len(), 6);
    }

    #[test]
    fn levels_above_the_maximum_are_capped() {
        let vertices = [
            vertex([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0]),
            vertex([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0]),
            vertex([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0]),
        ];
        let smooth = smooth(&vertices, &[0, 1, 2], &[(0, 3)], 9);
        assert_eq!(smooth.indices.len(), 3 * 4usize.pow(MAX_LEVELS));
    }

    #[test]
    fn output_sections_are_contiguous_in_input_order_and_cover_every_index() {
        // A quad of two triangles, one section per half.
        let vertices = [
            vertex([-1.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0]),
            vertex([1.0, -1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0]),
            vertex([1.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 1.0]),
            vertex([-1.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0]),
        ];
        let indices = [0u32, 1, 2, 0, 2, 3];
        let smooth = smooth(&vertices, &indices, &[(0, 3), (3, 3)], 1);
        assert_eq!(smooth.sections, [(0, 12), (12, 12)]);
        for (previous, current) in smooth.sections.iter().zip(smooth.sections.iter().skip(1)) {
            assert_eq!(previous.0 + previous.1, current.0, "the sections are not contiguous: {smooth:?}");
        }
        assert_eq!(smooth.sections.iter().map(|(_, count)| *count).sum::<u32>(), smooth.indices.len() as u32);
        assert_eq!(smooth.indices.len(), indices.len() * 4);
    }

    #[test]
    fn a_flat_quad_stays_flat_and_midpoint_uvs_are_the_averages() {
        let vertices = [
            vertex([-1.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0]),
            vertex([1.0, -1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0]),
            vertex([1.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 1.0]),
            vertex([-1.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0]),
        ];
        let smooth = smooth(&vertices, &[0, 1, 2, 0, 2, 3], &[(0, 6)], 2);
        assert!(smooth.vertices.iter().all(|v| v.position[2].abs() < 1e-5), "{:?}", smooth.vertices);
        let uv_at = |position: [f32; 3]| {
            smooth.vertices.iter().find(|v| v.position.map(f32::to_bits) == position.map(f32::to_bits)).map(|v| v.uv)
        };
        assert_eq!(uv_at([0.0, -1.0, 0.0]), Some([0.5, 0.0]), "the bottom edge midpoint");
        assert_eq!(uv_at([1.0, 0.0, 0.0]), Some([1.0, 0.5]), "the right edge midpoint");
        assert_eq!(uv_at([0.0, 1.0, 0.0]), Some([0.5, 1.0]), "the top edge midpoint");
    }

    #[test]
    fn an_octahedron_bulges_out_from_the_flat_midpoints_without_passing_the_surface() {
        let corners =
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]];
        let vertices: Vec<SkinVertex> = corners.iter().map(|corner| vertex(*corner, *corner, [0.0, 0.0])).collect();
        let indices = [0u32, 1, 2, 1, 3, 2, 3, 4, 2, 4, 0, 2, 1, 0, 5, 3, 1, 5, 4, 3, 5, 0, 4, 5];
        let smooth = smooth(&vertices, &indices, &[(0, indices.len() as u32)], 1);
        assert_eq!(smooth.indices.len(), indices.len() * 4);
        let flat_midpoint = (0.5f32).sqrt();
        for new in &smooth.vertices[vertices.len()..] {
            let radius = Vec3::from_slice(&new.position).length();
            assert!(radius > flat_midpoint + 1e-4, "{radius} stayed as flat as {flat_midpoint}");
            assert!(radius <= 1.0 + 1e-4, "{radius} left the surface");
        }
    }

    #[test]
    fn a_uv_seam_splits_halfway_and_the_two_sides_meet_exactly() {
        // Two triangles sharing the edge (0,0)-(2,0), whose endpoints are duplicated with different UVs; the
        // normals are not the face normals, so there is a displacement to agree on.
        let tilted = |normal: [f32; 3]| (Vec3::from_slice(&normal) / Vec3::from_slice(&normal).length()).to_array();
        let vertices = [
            vertex([0.0, 0.0, 0.0], tilted([0.3, 0.8, 0.5]), [0.0, 0.0]),
            vertex([2.0, 0.0, 0.0], tilted([0.7, 0.6, 0.3]), [1.0, 0.0]),
            vertex([0.0, 2.0, 0.0], tilted([0.2, 0.2, 0.9]), [0.0, 1.0]),
            vertex([0.0, 0.0, 0.0], tilted([0.3, 0.8, 0.5]), [0.5, 0.0]),
            vertex([2.0, 0.0, 0.0], tilted([0.7, 0.6, 0.3]), [1.5, 0.0]),
            vertex([2.0, -2.0, 0.0], tilted([0.2, 0.2, 0.9]), [1.0, 1.0]),
        ];
        // The second triangle keeps the same winding: (3, 5, 4).
        let smooth = smooth(&vertices, &[0, 1, 2, 3, 5, 4], &[(0, 6)], 1);
        assert_eq!(smooth.vertices[..6], vertices);
        // The two wedges of the shared edge land on exactly the same position, with different UVs.
        let new_vertices = &smooth.vertices[vertices.len()..];
        let seam = new_vertices
            .iter()
            .enumerate()
            .flat_map(|(one, a)| new_vertices.iter().enumerate().skip(one + 1).map(move |other| (a, other.1)))
            .find(|(one, other)| one.position.map(f32::to_bits) == other.position.map(f32::to_bits));
        let (one, other) = seam.expect("the seam midpoints did not share a position");
        assert_ne!(one.uv, other.uv);
        assert_ne!(one.position, [1.0f32, 0.0, 0.0], "the displacement did nothing");
    }

    #[test]
    fn a_sharp_cornered_cube_stays_within_a_quarter_edge_of_its_corners() {
        let vertices: Vec<SkinVertex> = [-1.0f32, 1.0]
            .into_iter()
            .flat_map(|x| [-1.0f32, 1.0].into_iter().map(move |y| (x, y)))
            .flat_map(|(x, y)| [-1.0f32, 1.0].into_iter().map(move |z| (x, y, z)))
            .map(|(x, y, z)| {
                let diagonal = Vec3::new(x, y, z) / 3.0f32.sqrt();
                vertex([x, y, z], diagonal.to_array(), [0.0, 0.0])
            })
            .collect();
        let corner = |x: f32, y: f32, z: f32| {
            ((x + 1.0) / 2.0) as u32 * 4 + ((y + 1.0) / 2.0) as u32 * 2 + ((z + 1.0) / 2.0) as u32
        };
        let mut indices = Vec::new();
        let face = |quad: [(f32, f32, f32); 4], indices: &mut Vec<u32>| {
            let quad = quad.map(|(x, y, z)| corner(x, y, z));
            indices.extend_from_slice(&[quad[0], quad[1], quad[2], quad[0], quad[2], quad[3]]);
        };
        face([(1.0, -1.0, -1.0), (1.0, 1.0, -1.0), (1.0, 1.0, 1.0), (1.0, -1.0, 1.0)], &mut indices);
        face([(-1.0, -1.0, 1.0), (-1.0, 1.0, 1.0), (-1.0, 1.0, -1.0), (-1.0, -1.0, -1.0)], &mut indices);
        face([(-1.0, 1.0, -1.0), (-1.0, 1.0, 1.0), (1.0, 1.0, 1.0), (1.0, 1.0, -1.0)], &mut indices);
        face([(-1.0, -1.0, 1.0), (-1.0, -1.0, -1.0), (1.0, -1.0, -1.0), (1.0, -1.0, 1.0)], &mut indices);
        face([(-1.0, -1.0, 1.0), (1.0, -1.0, 1.0), (1.0, 1.0, 1.0), (-1.0, 1.0, 1.0)], &mut indices);
        face([(1.0, -1.0, -1.0), (-1.0, -1.0, -1.0), (-1.0, 1.0, -1.0), (1.0, 1.0, -1.0)], &mut indices);
        assert_eq!(indices.len(), 36);
        let smooth = smooth(&vertices, &indices, &[(0, indices.len() as u32)], 2);
        assert_eq!(smooth.indices.len(), indices.len() * 4usize.pow(MAX_LEVELS));
        let half_edge = 1.0f32;
        let limit = 3.0f32.sqrt() + 0.25 * half_edge;
        for v in &smooth.vertices {
            let radius = Vec3::from_slice(&v.position).length();
            assert!(radius <= limit + 1e-4, "{radius} moves farther than a quarter edge past the corner");
        }
    }

    #[test]
    fn a_two_sided_sheet_is_split_but_not_bent() {
        // A strip bent around the Y axis: alone it bulges. With a back layer on the same positions whose normals
        // oppose the front's (ears, wings and cloaks are built like this, the two layers often cut along different
        // diagonals), both layers keep to their own flat triangles, so neither can come through the other.
        let front = [
            vertex([-1.0, 0.0, 0.0], [-0.5, 0.0, 0.866], [0.0, 0.0]),
            vertex([1.0, 0.0, 0.0], [0.5, 0.0, 0.866], [1.0, 0.0]),
            vertex([1.0, 2.0, 0.0], [0.5, 0.0, 0.866], [1.0, 1.0]),
            vertex([-1.0, 2.0, 0.0], [-0.5, 0.0, 0.866], [0.0, 1.0]),
        ];
        let back = front.map(|v| {
            let n = Vec3::new(-v.normal[0], 0.4, -v.normal[2]).normalize();
            vertex(v.position, n.to_array(), v.uv)
        });
        let alone = smooth(&front, &[0, 1, 2, 0, 2, 3], &[(0, 6)], 2);
        let bulge = alone.vertices.iter().map(|v| v.position[2]).fold(0.0f32, f32::max);
        assert!(bulge > 0.2, "the front layer alone does not bulge: {bulge}");
        let mut both = front.to_vec();
        both.extend(back);
        // The back layer is cut along the other diagonal.
        let layered = smooth(&both, &[0, 1, 2, 0, 2, 3, 4, 7, 5, 5, 7, 6], &[(0, 12)], 2);
        assert_eq!(layered.indices.len(), 12 * 4usize.pow(MAX_LEVELS));
        assert!(layered.vertices.iter().all(|v| v.position[2] == 0.0));
        // A wider sheet has vertices inside it, and after the first level the layers' new vertices no longer share
        // positions where the diagonals differ; the second level must leave those alone too.
        let grid = |flip: f32| -> Vec<SkinVertex> {
            (0..9).map(|i| {
                let (x, y) = ((i % 3) as f32 - 1.0, (i / 3) as f32);
                vertex([x, y, 0.0], Vec3::new(0.5 * x * flip, 0.0, flip).normalize().to_array(), [x, y])
            }).collect()
        };
        let mut wide = grid(1.0);
        wide.extend(grid(-1.0));
        let mut cut = Vec::new();
        for [a, b, c, d] in [[0u32, 1, 4, 3], [1, 2, 5, 4], [3, 4, 7, 6], [4, 5, 8, 7]] {
            cut.extend([a, b, c, a, c, d]);
        }
        for [a, b, c, d] in [[0u32, 1, 4, 3], [1, 2, 5, 4], [3, 4, 7, 6], [4, 5, 8, 7]] {
            cut.extend([a + 9, d + 9, b + 9, b + 9, d + 9, c + 9]);
        }
        let wide = smooth(&wide, &cut, &[(0, 48)], 2);
        assert!(wide.vertices.iter().all(|v| v.position[2] == 0.0));
    }

    #[test]
    fn a_blade_edge_with_in_plane_normals_stays_exactly_flat() {
        // A quad whose long edge is shared by its two triangles; every vertex normal lies in the plane and points
        // away from the quad, 90 degrees off the face normals, so the guard weight is zero everywhere.
        let vertices = [
            vertex([-1.0, -1.0, 0.0], [-1.0, -1.0, 0.0], [0.0, 0.0]),
            vertex([1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [1.0, 0.0]),
            vertex([1.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, 1.0]),
            vertex([-1.0, 1.0, 0.0], [-1.0, 1.0, 0.0], [0.0, 1.0]),
        ];
        let smooth = smooth(&vertices, &[0, 1, 2, 0, 2, 3], &[(0, 6)], 2);
        for v in &smooth.vertices {
            assert_eq!(v.position[2], 0.0, "{:?} left the plane", v.position);
            assert!(
                v.position[0].abs() <= 1.0 + 1e-4 && v.position[1].abs() <= 1.0 + 1e-4,
                "{:?} left the quad",
                v.position
            );
        }
    }

    #[test]
    fn midpoint_weights_average_the_two_endpoints() {
        let one = weighted([0.0; 3], &[(1, 1.0)]);
        let two = weighted([2.0, 0.0, 0.0], &[(2, 0.6), (3, 0.4)]);
        let smooth = smooth(&[one, two], &[0, 1, 0], &[(0, 3)], 1);
        let midpoint = &smooth.vertices[2];
        // Half of each endpoint's weight, with the bones in descending order of weight.
        assert_eq!(midpoint.bones[0], 1);
        assert_eq!(midpoint.bones[1], 2);
        assert_eq!(midpoint.bones[2], 3);
        for (weight, expected) in midpoint.weights.iter().zip([0.5, 0.3, 0.2, 0.0]) {
            assert!((weight - expected).abs() < 1e-6, "{weight} vs {expected}");
        }
        assert!((midpoint.weights.iter().sum::<f32>() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn merging_two_full_weight_sets_keeps_the_four_largest_bones() {
        let one = weighted([0.0; 3], &[(1, 0.7), (2, 0.2), (3, 0.1)]);
        let two = weighted([2.0, 0.0, 0.0], &[(4, 0.6), (5, 0.4)]);
        let smooth = smooth(&[one, two], &[0, 1, 0], &[(0, 3)], 1);
        let midpoint = &smooth.vertices[2];
        assert_eq!(midpoint.bones, [1, 4, 5, 2], "bone 3 has the smallest weight and is dropped");
        assert!((midpoint.weights.iter().sum::<f32>() - 1.0).abs() < 1e-5, "{:?}", midpoint.weights);
        assert!(midpoint.weights[0] >= midpoint.weights[1] && midpoint.weights[1] >= midpoint.weights[2]);
    }

    #[test]
    fn malformed_input_is_skipped_without_panicking() {
        let vertices =
            [vertex([0.0; 3], [0.0, 0.0, 1.0], [0.0; 2]), vertex([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0])];
        // An index past the vertices, a degenerate triangle, a section range past the indices.
        let indices = [0u32, 1, 2, 0, 0, 1, 5];
        let rough = smooth(&vertices, &indices, &[(0, 5), (5, 9)], 2);
        assert_eq!(rough.vertices[..2], vertices);
        for (previous, current) in rough.sections.iter().zip(rough.sections.iter().skip(1)) {
            assert_eq!(previous.0 + previous.1, current.0);
        }
        for index in rough.indices.iter().copied() {
            assert!((index as usize) < rough.vertices.len());
        }
        // Sections that start past the index buffer, and more levels than exist.
        let late = smooth(&vertices, &[0, 1, 0], &[(9, 9)], 7);
        assert_eq!(late.sections.len(), 1);
    }
}
