//! The m2* console settings the economy reads (`xSet::eAbstract`, value at
//! object+0x2c). Defaults are compiled into Majesty2.exe; the shipped
//! `interface/cs/m2gameconst.con` overrides some of them at start-up. The
//! parent crate will replace this with its full settings module.

/// The economy settings, with the address each value is read from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// m2BuildingCostChangeCoefficient @0xac04c4 (default 1.0, .con 2.0).
    pub building_cost_coefficient: f32,
    /// m2UpgradeCostCoefficient_1 @0xabfad4 (0.5, .con 1).
    pub upgrade_cost_k1: f32,
    /// m2UpgradeCostCoefficient_2 @0xabfb04 (0.5, .con 0.2).
    pub upgrade_cost_k2: f32,
    /// m2LordCostCoefficient_1 @0xac0780 (0.5, .con 1).
    pub lord_cost_k1: f32,
    /// m2LordCostCoefficient_2 @0xac07b0 (0.5, .con 0.5).
    pub lord_cost_k2: f32,
    /// m2ResurrectCostCoefficient_1 @0xacc69c (0.5, .con 1).
    pub resurrect_cost_k1: f32,
    /// m2ResurrectCostCoefficient_2 @0xacc6cc (0.5, .con 0.5).
    pub resurrect_cost_k2: f32,
    /// m2PartyGatherCost @0xacca68 (150, .con 500).
    pub party_gather_cost: f32,
    /// m2PartyGatherRadius @0xacca38 (15, .con 15).
    pub party_gather_radius: f32,
    /// m2PurchaseMovement_BuyingTime @0xabf17c (2.0, .con 7.0), seconds in the shop.
    pub purchase_buying_time: f32,
    /// m2PurchaseManager_ActionCost @0xac518c (2.0, not in the .con).
    pub purchase_action_cost: f32,
    /// m2DefaultUpgradedUnitTreasures @0xacb5c4 (100, .con 600).
    pub default_upgraded_unit_treasures: f32,
    /// m2Radius_PresentPrize @0xac4d24 (10, .con 17).
    pub radius_present_prize: f32,
    /// m2Economics_PercentTreasuresForDie @0xac4d54 (20, .con 20).
    pub percent_treasures_for_die: f32,
    /// m2LongDay @0xad08f8 (20, .con 45), seconds per game day.
    pub long_day: f32,
    /// m2TradepostsObserver_SpawnTime @0xad060c (5, not in the .con).
    pub tradeposts_spawn_time: f32,
    /// m2TradepostsObserver_SpawnDelay @0xad063c (10, not in the .con).
    pub tradeposts_spawn_delay: f32,
    /// m2TemplesObserver_SpawnTime @0xad06a4 (5, not in the .con).
    pub temples_spawn_time: f32,
    /// m2TemplesObserver_SpawnDelay @0xad06d4 (10, not in the .con).
    pub temples_spawn_delay: f32,
    /// m2ChestRandomGold @0xa0ee28, int (0, .con 100).
    pub chest_random_gold: i32,
}

impl Settings {
    /// Compiled-in defaults (consts.json).
    pub fn defaults() -> Settings {
        Settings {
            building_cost_coefficient: 1.0,
            upgrade_cost_k1: 0.5,
            upgrade_cost_k2: 0.5,
            lord_cost_k1: 0.5,
            lord_cost_k2: 0.5,
            resurrect_cost_k1: 0.5,
            resurrect_cost_k2: 0.5,
            party_gather_cost: 150.0,
            party_gather_radius: 15.0,
            purchase_buying_time: 2.0,
            purchase_action_cost: 2.0,
            default_upgraded_unit_treasures: 100.0,
            radius_present_prize: 10.0,
            percent_treasures_for_die: 20.0,
            long_day: 20.0,
            tradeposts_spawn_time: 5.0,
            tradeposts_spawn_delay: 10.0,
            temples_spawn_time: 5.0,
            temples_spawn_delay: 10.0,
            chest_random_gold: 0,
        }
    }

    /// Defaults with the values the shipped m2gameconst.con sets.
    pub fn shipped() -> Settings {
        let mut s = Self::defaults();
        s.building_cost_coefficient = 2.0;
        s.upgrade_cost_k1 = 1.0;
        s.upgrade_cost_k2 = 0.2;
        s.lord_cost_k1 = 1.0;
        s.lord_cost_k2 = 0.5;
        s.resurrect_cost_k1 = 1.0;
        s.resurrect_cost_k2 = 0.5;
        s.party_gather_cost = 500.0;
        s.party_gather_radius = 15.0;
        s.purchase_buying_time = 7.0;
        s.default_upgraded_unit_treasures = 600.0;
        s.radius_present_prize = 17.0;
        s.percent_treasures_for_die = 20.0;
        s.long_day = 45.0;
        s.chest_random_gold = 100;
        s
    }

    /// Apply `name value ; comment` lines of a .con file (later lines win;
    /// unknown names are ignored). Values parse like `atof`/`atoi` on the
    /// first token.
    pub fn apply_con(&mut self, text: &str) {
        for line in text.lines() {
            let line = line.split(';').next().unwrap_or("");
            let mut it = line.split_whitespace();
            let (Some(name), Some(val)) = (it.next(), it.next()) else { continue };
            let f = val.trim_matches('"').parse::<f64>().ok();
            let Some(v) = f else { continue };
            let v32 = v as f32;
            match name {
                "m2BuildingCostChangeCoefficient" => self.building_cost_coefficient = v32,
                "m2UpgradeCostCoefficient_1" => self.upgrade_cost_k1 = v32,
                "m2UpgradeCostCoefficient_2" => self.upgrade_cost_k2 = v32,
                "m2LordCostCoefficient_1" => self.lord_cost_k1 = v32,
                "m2LordCostCoefficient_2" => self.lord_cost_k2 = v32,
                "m2ResurrectCostCoefficient_1" => self.resurrect_cost_k1 = v32,
                "m2ResurrectCostCoefficient_2" => self.resurrect_cost_k2 = v32,
                "m2PartyGatherCost" => self.party_gather_cost = v32,
                "m2PartyGatherRadius" => self.party_gather_radius = v32,
                "m2PurchaseMovement_BuyingTime" => self.purchase_buying_time = v32,
                "m2PurchaseManager_ActionCost" => self.purchase_action_cost = v32,
                "m2DefaultUpgradedUnitTreasures" => self.default_upgraded_unit_treasures = v32,
                "m2Radius_PresentPrize" => self.radius_present_prize = v32,
                "m2Economics_PercentTreasuresForDie" => self.percent_treasures_for_die = v32,
                "m2LongDay" => self.long_day = v32,
                "m2TradepostsObserver_SpawnTime" => self.tradeposts_spawn_time = v32,
                "m2TradepostsObserver_SpawnDelay" => self.tradeposts_spawn_delay = v32,
                "m2TemplesObserver_SpawnTime" => self.temples_spawn_time = v32,
                "m2TemplesObserver_SpawnDelay" => self.temples_spawn_delay = v32,
                "m2ChestRandomGold" => self.chest_random_gold = v.trunc() as i32,
                _ => {}
            }
        }
    }

    /// Defaults plus the install's interface/cs/m2gameconst.con.
    pub fn load(vfs: &m2_vfs::Vfs) -> Result<Settings, m2_vfs::VfsError> {
        let mut s = Self::defaults();
        let data = vfs.read("interface/cs/m2gameconst.con")?;
        let text: String = data.iter().map(|&b| b as char).collect();
        s.apply_con(&text);
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn con_lines() {
        let mut s = Settings::defaults();
        s.apply_con("m2LongDay\t\t45\t; day\nm2UpgradeCostCoefficient_2\t0.2\n;m2PartyGatherCost 1\nm2ChestRandomGold 100; x\n");
        assert_eq!(s.long_day, 45.0);
        assert_eq!(s.upgrade_cost_k2, 0.2);
        assert_eq!(s.party_gather_cost, 150.0);
        assert_eq!(s.chest_random_gold, 100);
    }

    #[test]
    fn install_con_matches_shipped() {
        let path = std::env::var("M2_GAME").unwrap_or_else(|_| "D:/SteamLibrary/steamapps/common/Majesty 2 Collection".into());
        if !std::path::Path::new(&path).exists() {
            eprintln!("install not found at {path}; skipping");
            return;
        }
        let vfs = m2_vfs::Vfs::mount_install(std::path::Path::new(&path), m2_vfs::Edition::Expansion(3)).unwrap();
        assert_eq!(Settings::load(&vfs).unwrap(), Settings::shipped());
    }
}
