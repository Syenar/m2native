//! Replays a tools/oracle/record_mana.js recording (Game::Mana: the first
//! sighting, level-up notify 0x35/7 in 0x569630, regeneration 0x442fe0,
//! set 0x5694d0; research: Inventor update 0x478300) against
//! m2_game::magic::{level_up_mana, regen_mana} and
//! m2_game::buildings::hire::research::inventor_step. Set
//! M2_MANA_RECORDING to the jsonl file (several joined by `;`); without it
//! the test does nothing.

mod common;

use common::{ev, f, u, Tally};
use m2_game::buildings::hire::research::inventor_step;
use m2_game::magic::{level_up_mana, regen_mana};

#[test]
fn mana_matches_recording() {
    let Ok(var) = std::env::var("M2_MANA_RECORDING") else { return };
    let mut t = Tally::default();
    for path in var.split(';').filter(|p| !p.is_empty()) {
        for v in common::read(path) {
            match ev(&v) {
                "mfirst" => {
                    // A mage's Mana starts at 1 of 1 before its first level
                    // notify sets the RPG maximum (full, the ratio being 1).
                    assert_eq!((f(&v["v"]), f(&v["max"])), (1.0, 1.0), "{v}");
                    t.add("first sighting 1/1");
                }
                "mlevel" => {
                    let (v0, m0, v1, m1) = (f(&v["v0"]), f(&v["max0"]), u(&v["v1"]), f(&v["max1"]));
                    let id = u(&v["id"]);
                    if id == 0x35 {
                        assert_eq!(level_up_mana(v0, m0, m1).to_bits(), v1, "level-up {v}");
                        t.add("level-up ratio (notify 0x35)");
                    } else {
                        // Notify 7 re-reads the same maximum: no change.
                        assert_eq!((v0.to_bits(), m0.to_bits()), (v1, m1.to_bits()), "{v}");
                        t.add("notify 7 unchanged");
                    }
                }
                "regen" => {
                    let got = regen_mana(f(&v["v0"]), f(&v["max"]), f(&v["d"]));
                    assert_eq!(got.to_bits(), u(&v["v1"]), "regen {v}");
                    t.add("regen per quant");
                }
                "mset" => {
                    let want = f(&v["arg"]).clamp(f(&v["min"]), f(&v["max"]));
                    assert_eq!(want.to_bits(), u(&v["v1"]), "set {v}");
                    t.add("mana set (clamped)");
                }
                "inv" => {
                    let got = inventor_step(f(&v["p0"]), f(&v["dt"]), f(&v["time"]));
                    assert_eq!(got.to_bits(), u(&v["p1"]), "inventor {v}");
                    t.add("inventor step");
                }
                _ => {}
            }
        }
    }
    t.print("mana");
}
