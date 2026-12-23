//! Differential check against hits recorded from the original game
//! (oracle_combat.json): rats spawned on single_01 attacking a 350 HP
//! target. Inputs come from the shipped data: beast_rat `dps_hth` 5 (merged
//! rpg_params.xml), its attack clip `blow` (50 frames, binary clip speed 0.6,
//! work-state entry speed 1), target melee defence 0, and the shipped
//! `m2LevelUpSpeed` 6.

use m2_sim::anim::{clip_fps, duration};
use m2_sim::combat::{compute_hit, Channel, Health, Rpg, Stats};

fn doc() -> serde_json::Value {
    serde_json::from_str(include_str!("oracle_combat.json")).unwrap()
}

fn stats(dps_hth: f32, defence_hth: f32) -> Stats {
    Stats { dps: [dps_hth, 0.0, 0.0], defence: [defence_hth, 0.0, 0.0], ..Stats::ZERO_ADD }
}

#[test]
fn rat_hit_matches_recorded_damage_and_experience() {
    let d = doc();
    let i = &d["inputs"];
    let g = |k: &str| i[k].as_f64().unwrap() as f32;
    let rat = Rpg::new(stats(g("dps_hth"), 0.0), false, 1);
    let target = Rpg::new(stats(0.0, g("target_defence_hth")), false, 1);
    let fps = clip_fps(g("clip_speed"));
    let anim = duration(i["blow_frames"].as_u64().unwrap() as u32 - 1, fps, g("entry_speed"));
    let hit = compute_hit(&rat, &target, Channel::Melee, 1.0, 1.0, anim as f64, g("level_up_speed"));
    let hits = d["hits"].as_array().unwrap();
    assert!(!hits.is_empty());
    for h in hits {
        let h: Vec<f32> = h.as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
        assert_eq!(hit.dmg.to_bits(), h[0].to_bits(), "damage");
        assert_eq!(hit.exp.to_bits(), h[1].to_bits(), "experience");
    }
}

#[test]
fn target_health_drops_by_the_hit_damage() {
    let d = doc();
    let seq: Vec<f32> = d["target_health"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
    let mut drops = 0;
    for w in seq.windows(2) {
        if w[1] < w[0] {
            // every decrease is one rat hit of 5
            let mut h = Health::new(350.0);
            h.value = w[0];
            h.add(-5.0);
            assert_eq!(h.value.to_bits(), w[1].to_bits(), "{} -> {}", w[0], w[1]);
            drops += 1;
        } else {
            assert!(w[1] <= 350.0, "regeneration stops at the maximum");
        }
    }
    assert!(drops >= 10);
}
