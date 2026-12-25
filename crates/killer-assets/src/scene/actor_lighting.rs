use glam::{Mat4, Vec3};
use std::collections::{BTreeSet, HashMap};
use ue2_level::{BspTree, Level};

use super::lights::{PointLight, select};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ambient {
    pub vector: [f32; 3],
    pub glow: u8,
}

impl Ambient {
    pub fn color(self, time: f32) -> [u8; 3] {
        ambient_color(Vec3::from(self.vector), self.glow, time)
    }
}

pub fn actor_glow(level: &Level, actor: &ue2_level::Actor) -> u8 {
    let mut current = actor;
    let mut visited = std::collections::HashSet::new();
    while current.use_owner_ambient && visited.insert(&current.name) {
        let Some(owner) = current.owner.as_deref().and_then(|name| level.actors.iter().find(|a| a.name == name)) else { break };
        current = owner;
    }
    current.ambient_glow
}

impl Bounds {
    pub fn transformed(values: [[f32; 3]; 2], world: Mat4) -> Self {
        let mut result = Self { min: Vec3::splat(f32::INFINITY), max: Vec3::splat(f32::NEG_INFINITY) };
        for x in 0..2 {
            for y in 0..2 {
                for z in 0..2 {
                    let p = world.transform_point3(Vec3::new(values[x][0], values[y][1], values[z][2]));
                    result.min = result.min.min(p);
                    result.max = result.max.max(p);
                }
            }
        }
        result
    }

    pub fn union(self, other: Self) -> Self {
        Self { min: self.min.min(other.min), max: self.max.max(other.max) }
    }

    pub fn center(self) -> Vec3 { (self.min + self.max) * 0.5 }
    pub fn extent(self) -> Vec3 { (self.max - self.min) * 0.5 }
}

#[derive(Clone, Copy, Debug)]
pub struct Query {
    pub position: Vec3,
    pub center: Vec3,
    pub radius: f32,
    pub bounds: Bounds,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sample {
    pub lights: Vec<PointLight>,
    pub ambient: [u8; 3],
    pub sun_affect: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LightMap {
    tree: BspTree,
    leaves: Vec<(usize, Vec<PointLight>)>,
    zones: Vec<(Vec3, bool)>,
}

pub fn ambient_color(vector: Vec3, glow: u8, time: f32) -> [u8; 3] {
    let glow = if glow == 255 {
        f64::from(time * 8.0).sin() * f64::from(0.2_f32) + 0.25
    } else {
        f64::from(glow) / 255.0
    };
    vector.to_array().map(|c| (((f64::from(c) + glow) as f32 * 255.0).floor()).clamp(0.0, 255.0) as u8)
}

pub fn box_leaves(tree: &BspTree, bounds: Bounds) -> Vec<usize> {
    let center = bounds.center();
    let extent = bounds.extent();
    let mut result = Vec::new();
    let mut stack = vec![0usize];
    // The walk of a tree reaches each node once at most; a broken one with a cycle ends here.
    for _ in 0..tree.nodes.len() {
        let Some(index) = stack.pop() else { break };
        let Some(node) = tree.nodes.get(index) else { continue };
        let normal = Vec3::new(node.plane[0], node.plane[1], node.plane[2]);
        let distance = normal.dot(center) - node.plane[3];
        let pushout = normal.abs().dot(extent);
        for (touches, child, leaf) in [(distance < pushout, node.back, node.leaf_back), (-distance < pushout, node.front, node.leaf_front)] {
            if !touches { continue; }
            if let Ok(child) = usize::try_from(child) { stack.push(child); }
            else if let Ok(leaf) = usize::try_from(leaf) { result.push(leaf); }
        }
    }
    result
}

/// The leaf a point lies in; none in the solid part of the level.
pub fn point_leaf(tree: &BspTree, point: Vec3) -> Option<usize> {
    let mut next = 0;
    for _ in 0..tree.nodes.len() {
        let node = tree.nodes.get(next)?;
        let in_front = Vec3::new(node.plane[0], node.plane[1], node.plane[2]).dot(point) >= node.plane[3];
        let (child, leaf) = if in_front { (node.front, node.leaf_front) } else { (node.back, node.leaf_back) };
        match usize::try_from(child) {
            Ok(child) => next = child,
            Err(_) => return usize::try_from(leaf).ok(),
        }
    }
    None
}

impl LightMap {
    pub fn new(level: &Level, lights: &[PointLight]) -> Self {
        let mut named: HashMap<&str, Vec<usize>> = HashMap::new();
        for (index, light) in lights.iter().enumerate() {
            if let Some(source) = level.lights.get(light.source) {
                named.entry(&source.name).or_default().push(index);
            }
        }
        let leaves = level.bsp_render.leaves.iter().map(|leaf| {
            let names = usize::try_from(leaf.permeating).ok().into_iter()
                .flat_map(|start| level.bsp_render.lights.iter().skip(start).map_while(Option::as_deref));
            let reaching: BTreeSet<usize> = names.filter_map(|name| named.get(name)).flatten().copied().collect();
            (usize::try_from(leaf.zone).unwrap_or(0), reaching.into_iter().map(|index| lights[index]).collect())
        }).collect();
        let zones = super::zone_lighting(level).iter().map(|zone| (Vec3::from(zone.ambient_vector.unwrap_or([0.0; 3])), zone.sun_affect)).collect();
        Self { tree: level.bsp_tree.clone(), leaves, zones }
    }

    pub fn sample(&self, query: Query, glow: u8, time: f32) -> Sample {
        let mut ambient = Vec3::ZERO;
        let mut sun_affect = false;
        let mut lights = Vec::new();
        for leaf in box_leaves(&self.tree, query.bounds) {
            let Some((zone, candidates)) = self.leaves.get(leaf) else { continue };
            if let Some((vector, sun)) = self.zones.get(*zone) {
                ambient = ambient.max(*vector);
                sun_affect |= sun;
            }
            // A leaf names each light once, so only the lights of the other leaves can repeat.
            let earlier = lights.len();
            for light in candidates {
                if !lights[..earlier].contains(light) { lights.push(*light); }
            }
        }
        Sample { lights: select(&lights, query.center, query.radius, false, 4, false), ambient: ambient_color(ambient, glow, time), sun_affect }
    }

    /// The zone of an actor whose origin lies in the solid part of the level, and so in no zone: one that its box
    /// touches, with the sun if any of them has it, as the ambient of the box takes the sun of all it touches. None
    /// for an origin in the open.
    pub fn zone_outside(&self, origin: Vec3, bounds: Bounds) -> Option<u8> {
        if point_leaf(&self.tree, origin).is_some() {
            return None;
        }
        let mut zones = box_leaves(&self.tree, bounds).into_iter().filter_map(|leaf| self.leaves.get(leaf)).filter_map(|&(zone, _)| u8::try_from(zone).ok());
        let first = zones.next()?;
        let sun = |zone: &u8| self.zones.get(usize::from(*zone)).is_some_and(|&(_, sun)| sun);
        Some(if sun(&first) { first } else { zones.find(sun).unwrap_or(first) })
    }

    pub fn zone_ambient(&self, bounds: Bounds) -> (Vec3, bool) {
        let mut ambient = Vec3::ZERO;
        let mut sun_affect = false;
        for leaf in box_leaves(&self.tree, bounds) {
            if let Some((zone, _)) = self.leaves.get(leaf)
                && let Some((vector, sun)) = self.zones.get(*zone)
            {
                ambient = ambient.max(*vector);
                sun_affect |= sun;
            }
        }
        (ambient, sun_affect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ue2_level::BspNode;

    #[test]
    fn update_render_data_104ffae0_and_fcolor_10371120_preserve_glow_branches() {
        assert_eq!(ambient_color(Vec3::splat(0.27725613), 0, 0.0), [70; 3]);
        assert_eq!(ambient_color(Vec3::ZERO, 128, 0.0), [128; 3]);
        assert_eq!(ambient_color(Vec3::ZERO, 255, 0.0), [63; 3]);
        assert_eq!(ambient_color(Vec3::ZERO, 255, std::f32::consts::FRAC_PI_2 / 8.0), [114; 3]);
        assert_eq!(ambient_color(Vec3::ZERO, 255, 3.0 * std::f32::consts::FRAC_PI_2 / 8.0), [12; 3]);
        assert_eq!(ambient_color(Vec3::new(-2.0, 2.0, 0.5), 0, 0.0), [0, 255, 127]);
    }

    #[test]
    fn a_leaf_has_the_lights_its_list_names_in_the_order_of_the_scene() {
        let named = |name: &str| ue2_level::Light {
            name: name.into(), location: [0.0; 3], radius: 0.0, brightness: 0.0, hue: 0, saturation: 0, light_type: 0,
            effect: 0, emitter_light_type: 0, time_light: false, period: 0, phase: 0, cone: 0, direction: [0.0; 3],
            rotation: [0; 3], special_lit: false, corona: None,
        };
        let leaf = |permeating| ue2_level::Leaf { zone: 0, permeating, volumetric: -1 };
        let lists = ["c", "a", "", "missing", "b"].map(|name| (!name.is_empty()).then(|| name.to_owned()));
        let level = Level {
            lights: ["a", "b", "c", "a"].map(named).into(),
            bsp_render: ue2_level::BspRender {
                leaves: [0, 3, -1].map(leaf).into(),
                lights: lists.into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let lights: Vec<_> = (0..5).map(|source| PointLight { source, ..Default::default() }).collect();
        let map = LightMap::new(&level, &lights);
        let sources = |leaf: usize| map.leaves[leaf].1.iter().map(|light| light.source).collect::<Vec<_>>();
        assert_eq!([0, 1, 2].map(sources), [vec![0, 2, 3], vec![1], vec![]]);
    }

    #[test]
    fn an_actor_with_its_origin_in_the_solid_part_takes_a_zone_its_box_reaches_into() {
        // Solid behind x = 0; in front of it zone 1 where y is positive and zone 2 where it is negative.
        let node = |plane: [f32; 4], front: i32, leaves: [i32; 2]| BspNode { flags: 0, vertices: 0, coplanar: -1, collision_bound: -1, render_bound: -1, surface: -1, plane, front, back: -1, zone_front: 0, zone_back: 0, leaf_front: leaves[0], leaf_back: leaves[1] };
        let tree = BspTree { nodes: vec![node([1.0, 0.0, 0.0, 0.0], 1, [-1, -1]), node([0.0, 1.0, 0.0, 0.0], -1, [0, 1])] };
        let dark = (Vec3::ZERO, false);
        let mut map = LightMap { tree, leaves: vec![(1, Vec::new()), (2, Vec::new())], zones: vec![(Vec3::ZERO, true), dark, dark] };
        let reach = |y: [f32; 2]| Bounds { min: Vec3::new(-3.0, y[0], -1.0), max: Vec3::new(1.0, y[1], 1.0) };
        let (in_the_wall, in_the_room) = (Vec3::new(-2.0, 2.0, 0.0), Vec3::new(0.5, 2.0, 0.0));
        assert_eq!((point_leaf(&map.tree, in_the_wall), point_leaf(&map.tree, in_the_room)), (None, Some(0)));
        assert_eq!(map.zone_outside(in_the_wall, reach([1.0, 3.0])), Some(1));
        assert_eq!(map.zone_outside(in_the_wall, reach([-3.0, -1.0])), Some(2));
        // Of two zones the one with the sun, as the ambient of the box takes the sun of all it touches.
        map.zones[2].1 = true;
        assert_eq!(map.zone_outside(in_the_wall, reach([-3.0, 3.0])), Some(2));
        map.zones[1..].copy_from_slice(&[(Vec3::ZERO, true), dark]);
        assert_eq!(map.zone_outside(in_the_wall, reach([-3.0, 3.0])), Some(1));
        // An origin in the open keeps its own zone, and a box that is all in the solid part has none to take.
        assert_eq!(map.zone_outside(in_the_room, reach([-3.0, 3.0])), None);
        assert_eq!(map.zone_outside(in_the_wall, Bounds { min: Vec3::splat(-3.0), max: Vec3::new(-1.0, 3.0, 3.0) }), None);
    }

    #[test]
    fn box_leaves_105b4d60_and_update_render_data_use_all_touched_zones() {
        let tree = BspTree { nodes: vec![BspNode { flags: 0, vertices: 0, coplanar: -1, collision_bound: -1, render_bound: -1, surface: -1, plane: [1.0, 0.0, 0.0, 0.0], front: -1, back: -1, zone_front: 1, zone_back: 2, leaf_front: 0, leaf_back: 1 }] };
        let map = LightMap { tree, leaves: vec![(0, Vec::new()), (1, Vec::new())], zones: vec![(Vec3::new(0.1, 0.4, 0.2), false), (Vec3::new(0.3, 0.2, 0.1), true)] };
        let query = Query { position: Vec3::ZERO, center: Vec3::ZERO, radius: 1.0, bounds: Bounds { min: -Vec3::ONE, max: Vec3::ONE } };
        let sample = map.sample(query, 0, 0.0);
        assert_eq!(sample.ambient, [76, 102, 51]);
        assert!(sample.sun_affect);
        let front = Bounds { min: Vec3::ZERO, max: Vec3::ONE };
        assert_eq!(box_leaves(&map.tree, front), [0]);
        assert!(box_leaves(&map.tree, Bounds::default()).is_empty());
    }

    #[test]
    fn a_light_of_two_touched_leaves_counts_once() {
        let node = BspNode {
            flags: 0, vertices: 0, coplanar: -1, collision_bound: -1, render_bound: -1, surface: -1,
            plane: [1.0, 0.0, 0.0, 0.0], front: -1, back: -1, zone_front: 1, zone_back: 2, leaf_front: 0, leaf_back: 1,
        };
        let light = |source: usize| PointLight {
            source, position: Vec3::ZERO, radius: 100.0, color: [1.0; 3], brightness: 1.0 - source as f32 * 0.1,
            direction: Vec3::X, effect: 0, cone: 0, special_lit: false,
        };
        let leaves = vec![(0, vec![light(0), light(1)]), (0, vec![light(1), light(2)])];
        let map = LightMap { tree: BspTree { nodes: vec![node] }, leaves, zones: Vec::new() };
        let bounds = Bounds { min: -Vec3::ONE, max: Vec3::ONE };
        let sample = map.sample(Query { position: Vec3::ZERO, center: Vec3::ZERO, radius: 1.0, bounds }, 0, 0.0);
        assert_eq!(sample.lights.iter().map(|light| light.source).collect::<Vec<_>>(), [0, 1, 2]);
    }
}
