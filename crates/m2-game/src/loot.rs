//! Loot chests: RandomizerLootPickUpStrategy (Majesty2.exe 0x414dc0,
//! vtable 0x881d1c), traced with REA (docs/gameplay.md §4.3.5).
//!
//! One synced draw `r = (s >> 8) % 100 + 1` walks the shares
//! `m2RandomChest{Armour,Weapon,Elixir,Potion}Possibility` (10, 10, 30,
//! 43; the artefact takes the rest). The chosen item function makes its
//! own draws and may give nothing; then a second draw gives
//! `(s >> 8) % m2ChestRandomGold + 1` gold (no draw when that setting is 0).

use m2_sim::num::Lcg;

/// What the first draw chose (the item function called).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Share {
    /// 0x414b00.
    Armour,
    /// 0x414330.
    Weapon,
    /// 0x414050.
    Elixir,
    /// 0x413d50.
    Potion,
    /// 0x414880.
    Artefact,
}

/// The shares in per cent (shipped m2gameconst.con).
#[derive(Debug, Clone, Copy)]
pub struct Shares {
    pub armour: i32,
    pub weapon: i32,
    pub elixir: i32,
    pub potion: i32,
}

impl Default for Shares {
    fn default() -> Self {
        Shares { armour: 10, weapon: 10, elixir: 30, potion: 43 }
    }
}

/// The first draw of 0x414dc0.
pub fn share(rng: &mut Lcg, s: &Shares) -> Share {
    let mut i = ((rng.next_raw() >> 8) % 100) as i32 + 1 - s.armour;
    if i < 1 {
        return Share::Armour;
    }
    i -= s.weapon;
    if i < 1 {
        return Share::Weapon;
    }
    i -= s.elixir;
    if i < 1 {
        return Share::Elixir;
    }
    if i - s.potion < 1 {
        Share::Potion
    } else {
        Share::Artefact
    }
}

/// The gold of a chest whose item gave nothing (the second draw).
pub fn gold(rng: &mut Lcg, chest_gold: i32) -> f32 {
    let n = chest_gold.max(0) as u32;
    let g = if n != 0 { (rng.next_raw() >> 8) % n } else { 0 };
    (g + 1) as f32
}

/// 0x414b00: the armour grade a chest offers (1, 2 or 3 by the
/// `m2RandomChestArmour1/2Possibility` shares, 50 and 30 shipped).
pub fn armour_grade(rng: &mut Lcg, p1: i32, p2: i32) -> i32 {
    let r = ((rng.next_raw() >> 8) % 100) as i32 + 1 - p1;
    if r < 1 {
        1
    } else if r - p2 > 0 {
        3
    } else {
        2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_cover_the_draws() {
        let mut rng = Lcg::new(1);
        let mut n = [0; 5];
        for _ in 0..10_000 {
            n[share(&mut rng, &Shares::default()) as usize] += 1;
        }
        // About 10/10/30/43/7 per cent.
        assert!(n.iter().zip([1000, 1000, 3000, 4300, 700]).all(|(a, b)| (*a as i32 - b).abs() < 250), "{n:?}");
        let mut rng = Lcg::new(5);
        for _ in 0..1000 {
            let g = gold(&mut rng, 100);
            assert!((1.0..=100.0).contains(&g));
        }
        let mut rng = Lcg::new(5);
        assert_eq!(gold(&mut rng, 0), 1.0);
        assert_eq!(rng.counter, 0, "no draw without a gold setting");
    }
}
