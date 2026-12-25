//! The real `animations/skill.usk` of the client folder, read by `skill_visual`.

use killer_assets::skill_visual::{self, SkillVisualEffect};
use std::path::PathBuf;

fn interlude_client() -> PathBuf {
    PathBuf::from(std::env::var_os("KILLER_CLIENT_DIR").expect("KILLER_CLIENT_DIR"))
}

fn phases(effect: &SkillVisualEffect) -> [&[skill_visual::SkillActionRef]; 5] {
    [&effect.casting, &effect.channeling, &effect.preshot, &effect.shot, &effect.explosion]
}

#[test]
#[ignore]
fn the_interlude_client_skill_usk_loads_with_the_expected_shape() {
    let table = skill_visual::SkillVisualTable::load(&interlude_client()).expect("skill.usk");
    assert_eq!(table.len(), 244);
    let mut casting = 0;
    let mut shot = 0;
    let mut explosion = 0;
    let mut channeling = 0;
    let mut flying = 0;
    let mut actions = 0;
    let mut empty_classes = 0;
    for (_key, effect) in table.effects() {
        casting += (!effect.casting.is_empty()) as usize;
        shot += (!effect.shot.is_empty()) as usize;
        explosion += (!effect.explosion.is_empty()) as usize;
        channeling += (!effect.channeling.is_empty()) as usize;
        flying += effect.flying_time.is_some() as usize;
        for phase in phases(effect) {
            actions += phase.len();
            empty_classes += phase.iter().filter(|action| action.locate_effect.effect_class.is_empty()).count();
        }
    }
    assert_eq!((casting, shot, explosion, channeling), (241, 159, 17, 3));
    assert_eq!(flying, 16);
    assert_eq!(actions, 524);
    assert_eq!(empty_classes, 2);

    let cure = table.get("skill.wh.1012").expect("skill.wh.1012");
    assert_eq!(cure.desc.as_deref(), Some("큐어 포이즌"));
    assert_eq!(cure.casting.len(), 1);
    assert_eq!(cure.shot.len(), 1);
    assert!(cure.explosion.is_empty() && cure.channeling.is_empty());
    assert_eq!(cure.shot[0].locate_effect.effect_class, "LineageEffect.wh_cure_poison_ta");

    // Paths of `skillgrp.dat` that name another group than the file: 365, 406, 1350 and 1352.
    for path in ["skill.ph.271", "skill.wh.1043", "skill.sp.1069", "skill.sp.1040"] {
        assert!(table.get(path).is_some_and(|effect| !effect.casting.is_empty()), "{path}");
    }

    let judgement = table.get("skill.attack.401").expect("skill.attack.401");
    assert_eq!(judgement.casting.len(), 3);
    assert_eq!(judgement.shot.len(), 1);
    assert_eq!(judgement.casting[0].locate_effect.effect_class, "LineageEffect.at_sting_ca");
}

/// The engine spawns the first class of each pair without a place; the second is the same effect in skill.usk.
#[test]
#[ignore]
fn the_casting_circles_without_a_place_have_twins_at_the_feet() {
    let root = interlude_client();
    let mut client = killer_assets::client::Client::open(&root).unwrap();
    let table = skill_visual::SkillVisualTable::load(&root).unwrap();
    for (class, twin) in [("LineageEffect.e_u011_a", "LineageEffect.su_summon_a_ca"), ("LineageEffect.m_u030_a", "LineageEffect.wh_heal_ca")] {
        let sprites = [class, twin].map(|class| client.emitter_class(class).unwrap().sprites);
        assert_eq!(sprites[0], sprites[1], "{class}");
        let places: Vec<_> = table
            .effects()
            .flat_map(|(_, effect)| &effect.casting)
            .map(|action| &action.locate_effect)
            .filter(|effect| effect.effect_class.eq_ignore_ascii_case(twin))
            .collect();
        assert!(!places.is_empty(), "{twin}");
        assert!(places.iter().all(|effect| effect.relative_to_cylinder && effect.offset == [0.0, 0.0, -1.0]), "{twin}");
    }
}
