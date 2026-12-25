use glam::Vec3;
use killer_assets::skill_effects::{
    Actor, Context, FLAG_548, Party, Phase, SELF_TARGET, SITES, Site, SiteKind, Step, TARGET_LIST, evaluate_site,
    plan_with_area, steps,
};
use serde_json::Value;

const FIXTURE: &str = include_str!("data/skill_effect_oracle.json");

fn number(value: &Value, key: &str, default: f64) -> f32 {
    value.get(key).and_then(Value::as_f64).unwrap_or(default) as f32
}

fn vec3(value: &Value) -> Vec3 {
    let array = value.as_array().expect("vector");
    Vec3::new(array[0].as_f64().expect("x") as f32, array[1].as_f64().expect("y") as f32, array[2].as_f64().expect("z") as f32)
}

fn phase(name: &str) -> Phase {
    match name {
        "init" => Phase::Cast,
        "preshot" => Phase::PreShot,
        "shot" => Phase::Shot,
        other => panic!("phase {other}"),
    }
}

fn context(geometry: &Value, bits: u8) -> Context {
    let aim = geometry["aim"].as_array().expect("aim");
    let caster = Actor {
        position: vec3(&geometry["location"]),
        rotation: [0, geometry["yaw"].as_i64().expect("yaw") as i32, 0],
        radius: number(geometry, "radius", 20.0),
        height: number(geometry, "height", 40.0),
        aim: [aim[0].as_i64().expect("aim") as i32, aim[1].as_i64().expect("aim") as i32, aim[2].as_i64().expect("aim") as i32],
        skill_rate: number(geometry, "rate", 1.0),
        draw_scale: 1.0,
        mesh_origin_z: None,
        mover: None,
        npc: false,
    };
    let own = bits & SELF_TARGET != 0;
    let target = Actor {
        position: vec3(&geometry["target"]),
        rotation: [0, 0, 0],
        radius: number(geometry, "target_radius", 30.0),
        height: number(geometry, "target_height", 60.0),
        aim: [0, 0, 0],
        skill_rate: 0.0,
        draw_scale: 1.0,
        mesh_origin_z: None,
        mover: None,
        npc: false,
    };
    Context {
        caster: Some(caster),
        target: Some(if own { caster } else { target }),
        area: match bits & (TARGET_LIST | FLAG_548) {
            0 => None,
            FLAG_548 => Some(Actor::default()),
            _ => Some(target),
        },
        cast_time: number(geometry, "cast", 1.5),
        ..Context::default()
    }
}

/// The spawn of `s_u513_b` by skill 362. The engine passes a vector and a rotator that it never set and attaches the
/// effect to the right hand at once, so the recorded values are those of an earlier call.
const HAND_SITE: u16 = 382;

#[test]
fn every_site_expression_equals_the_arguments_the_engine_computed_in_the_oracle() {
    let fixture: Value = serde_json::from_str(FIXTURE).expect("fixture");
    let geometries = fixture["geometries"].as_array().expect("geometries");
    let (mut checked, mut listed) = (0, 0);
    for (key, per_geometry) in fixture["records"].as_object().expect("records") {
        let parts: Vec<&str> = key.split('/').collect();
        let phase = phase(parts[0]);
        let skill = i32::from_str_radix(parts[1].trim_start_matches("0x"), 16).expect("skill");
        let bits: u8 = parts[2].parse().expect("environment");
        let list = steps(phase, skill, bits);
        let sites: Vec<u16> = list
            .iter()
            .filter_map(|step| if let Step::Spawn { site, .. } = step { Some(*site) } else { None })
            .collect();
        for (index, geometry) in geometries.iter().enumerate() {
            let Some(expected) = per_geometry.get(index.to_string()).and_then(Value::as_array) else { continue };
            assert_eq!(sites.len(), expected.len(), "{key} geometry {index}: number of spawns");
            let context = context(geometry, bits);
            let planned = plan_with_area(phase, list, &Context { area: None, ..context }, context.area.as_slice());
            assert_eq!(planned.len(), expected.len(), "{key} geometry {index}: number of planned spawns");
            for (site, want) in sites.iter().zip(expected) {
                let at = format!("{key} geometry {index} site {site}");
                let site_data = &SITES[usize::from(*site)];
                let Site::Known { kind, parent, .. } = site_data else { panic!("{at}: no expression") };
                assert_eq!(want[0], if *kind == SiteKind::SkillEffect { "spawn" } else { "spawn_actor" }, "{at}");
                if *kind == SiteKind::SkillEffect {
                    let want_parent = match parent {
                        Party::Null => "null",
                        Party::Caster => "self",
                        Party::Target if bits & SELF_TARGET != 0 => "self",
                        Party::Target | Party::Area => "target",
                        other => panic!("{at}: parent {other:?}"),
                    };
                    assert_eq!(want[2], want_parent, "{at}: parent");
                }
                if *site == HAND_SITE {
                    continue;
                }
                let values = evaluate_site(site_data, &context).unwrap_or_else(|| panic!("{at}: no value"));
                let want_vector = vec3(&want[3]);
                assert!(
                    (values.vector - want_vector).abs().max_element() < 0.01,
                    "{at}: {:?} != {want_vector:?}",
                    values.vector
                );
                let rotator: Vec<i64> =
                    want[4].as_array().expect("rotator").iter().map(|v| v.as_i64().expect("integer")).collect();
                assert_eq!(values.rotator.map(i64::from), rotator[..], "{at}: rotation");
                if bits & TARGET_LIST != 0 { listed += 1 } else { checked += 1 }
            }
        }
    }
    assert!(checked > 3000 && listed > 10000, "{checked} cases without and {listed} with a target list");
}
