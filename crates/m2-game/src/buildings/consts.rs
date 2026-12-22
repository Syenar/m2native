//! Console settings read by the building code.
//!
//! Each setting lists the address of its value in Majesty2.exe, the default
//! compiled into the exe, and the value the shipped `m2gameconst.con` sets
//! (when it sets one). [`BuildingSettings::default`] uses the shipped value,
//! which is what a normal game runs with. The parent module that owns all `m2*`
//! settings can build this struct from its own table.

/// One console setting: name, address of the value, compiled default, shipped `.con` value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setting {
    /// Console name.
    pub name: &'static str,
    /// Address of the value in Majesty2.exe.
    pub address: u32,
    /// Default written by the console init code.
    pub compiled: f32,
    /// Value set by the shipped `m2gameconst.con`, if it sets one.
    pub shipped: Option<f32>,
}

impl Setting {
    /// The value a normal game runs with.
    pub const fn value(&self) -> f32 {
        match self.shipped {
            Some(v) => v,
            None => self.compiled,
        }
    }
}

/// Construction or repair per peasant per second (read in RepairBuildingTask 0x51bdf4).
pub const REPAIR_SPEED: Setting = Setting { name: "m2Repair_Speed", address: 0xac8f2c, compiled: 1.0, shipped: Some(45.0) };
/// Self-construction per second of buildings with class tag `magic_construction` (0x549af5).
pub const MAGIC_REPAIR_SPEED: Setting = Setting { name: "m2MagicRepair_Speed", address: 0xacb19c, compiled: 30.0, shipped: Some(15.0) };
/// Brownie mood added per repair step (0x543c40, 0x543c70).
pub const REPAIR_DELTA_MOOD: Setting = Setting { name: "m2Repair_DeltaMood", address: 0xacb16c, compiled: 50.0, shipped: Some(20.0) };
/// HP percent a building must once exceed before anyone may attack it (0x54b103).
pub const BUILDING_CAN_BE_ATTACKED: Setting = Setting { name: "m2Building_CanBeAttacked", address: 0xacb1cc, compiled: 30.0, shipped: Some(12.0) };
/// HP percent below which a hit building calls for help (0x54b17a).
pub const BUILDING_SOS: Setting = Setting { name: "m2BuildingSOS", address: 0xacb07c, compiled: 50.0, shipped: Some(50.0) };
/// Seconds that own-guild heroes protect a building after an SOS (0x54b4dd).
pub const BUILDING_SOS_TIME: Setting = Setting { name: "m2BuildingSOSTime", address: 0xacb0ac, compiled: 20.0, shipped: Some(12.0) };
/// The SOS reacts to every n-th hit (integer, `idiv` at 0x54b147).
pub const BUILDING_SOS_COUNTER: Setting = Setting { name: "m2BuildingSOSCounter", address: 0xacb0dc, compiled: 2.0, shipped: Some(2.0) };
/// Minimum distance between buildings in build-area sizes (readers 0x4c9d30, 0x4ca090).
pub const BUILDINGS_DISTANCE: Setting = Setting { name: "m2BuildingsDistance", address: 0xabf310, compiled: 1.5, shipped: Some(0.8) };
/// Factor on a special building zone's radius when a wrong building is placed there (no reader found; init 0x85e703).
pub const SPECIAL_BUILDING_ZONE_WIDENING: Setting = Setting { name: "m2SpecialBuildingZoneWidening", address: 0xabf370, compiled: 1.0, shipped: Some(1.4) };
/// Delay before a unit upgrade so the effect can cover it (reader 0x5817c0).
pub const UNIT_UPGRADE_DELAY: Setting = Setting { name: "m2UnitUpgradeDelay", address: 0xacba5c, compiled: 1.0, shipped: Some(0.5) };
/// Gold a hero gets when upgraded to a higher hero (economy; listed for reference).
pub const DEFAULT_UPGRADED_UNIT_TREASURES: Setting = Setting { name: "m2DefaultUpgradedUnitTreasures", address: 0xacb5c4, compiled: 100.0, shipped: Some(600.0) };
/// Seconds for the brownie mood to fall from full to empty at zero health (0x4c91b3).
pub const BROWNIE_UNHAPPY_TIME: Setting = Setting { name: "m2Brownie_UnhappyTime", address: 0xabf2dc, compiled: 60.0, shipped: None };
/// Margin around the construct zone, as a fraction of its size, where grass may survive (0x545980).
pub const GRASS_REMOVE_AREA_SCALE: Setting = Setting { name: "m2GrassRemoveAreaScale", address: 0xacb10c, compiled: 0.5, shipped: None };
/// Percent threshold for clearing a grass cell in the margin ring (0x545980).
pub const GRASS_REMOVE_PROB: Setting = Setting { name: "m2GrassRemoveProb", address: 0xacb13c, compiled: 30.0, shipped: None };

/// Every setting above, for tables and tests.
pub const ALL: [Setting; 14] = [
    REPAIR_SPEED,
    MAGIC_REPAIR_SPEED,
    REPAIR_DELTA_MOOD,
    BUILDING_CAN_BE_ATTACKED,
    BUILDING_SOS,
    BUILDING_SOS_TIME,
    BUILDING_SOS_COUNTER,
    BUILDINGS_DISTANCE,
    SPECIAL_BUILDING_ZONE_WIDENING,
    UNIT_UPGRADE_DELAY,
    DEFAULT_UPGRADED_UNIT_TREASURES,
    BROWNIE_UNHAPPY_TIME,
    GRASS_REMOVE_AREA_SCALE,
    GRASS_REMOVE_PROB,
];

/// The settings the building code reads, as plain values.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BuildingSettings {
    /// m2Repair_Speed (0xac8f2c).
    pub repair_speed: f32,
    /// m2MagicRepair_Speed (0xacb19c).
    pub magic_repair_speed: f32,
    /// m2Repair_DeltaMood (0xacb16c).
    pub repair_delta_mood: f32,
    /// m2Building_CanBeAttacked (0xacb1cc).
    pub can_be_attacked: f32,
    /// m2BuildingSOS (0xacb07c).
    pub sos: f32,
    /// m2BuildingSOSTime (0xacb0ac), seconds.
    pub sos_time: f32,
    /// m2BuildingSOSCounter (0xacb0dc).
    pub sos_counter: i32,
    /// m2BuildingsDistance (0xabf310).
    pub buildings_distance: f32,
    /// m2SpecialBuildingZoneWidening (0xabf370).
    pub special_zone_widening: f32,
    /// m2UnitUpgradeDelay (0xacba5c), seconds.
    pub unit_upgrade_delay: f32,
    /// m2Brownie_UnhappyTime (0xabf2dc), seconds.
    pub brownie_unhappy_time: f32,
    /// m2GrassRemoveAreaScale (0xacb10c).
    pub grass_remove_area_scale: f32,
    /// m2GrassRemoveProb (0xacb13c).
    pub grass_remove_prob: f32,
}

impl Default for BuildingSettings {
    fn default() -> Self {
        BuildingSettings {
            repair_speed: REPAIR_SPEED.value(),
            magic_repair_speed: MAGIC_REPAIR_SPEED.value(),
            repair_delta_mood: REPAIR_DELTA_MOOD.value(),
            can_be_attacked: BUILDING_CAN_BE_ATTACKED.value(),
            sos: BUILDING_SOS.value(),
            sos_time: BUILDING_SOS_TIME.value(),
            sos_counter: BUILDING_SOS_COUNTER.value() as i32,
            buildings_distance: BUILDINGS_DISTANCE.value(),
            special_zone_widening: SPECIAL_BUILDING_ZONE_WIDENING.value(),
            unit_upgrade_delay: UNIT_UPGRADE_DELAY.value(),
            brownie_unhappy_time: BROWNIE_UNHAPPY_TIME.value(),
            grass_remove_area_scale: GRASS_REMOVE_AREA_SCALE.value(),
            grass_remove_prob: GRASS_REMOVE_PROB.value(),
        }
    }
}

impl BuildingSettings {
    /// The values compiled into the exe (a game run without the shipped `.con`).
    pub fn compiled() -> Self {
        BuildingSettings {
            repair_speed: REPAIR_SPEED.compiled,
            magic_repair_speed: MAGIC_REPAIR_SPEED.compiled,
            repair_delta_mood: REPAIR_DELTA_MOOD.compiled,
            can_be_attacked: BUILDING_CAN_BE_ATTACKED.compiled,
            sos: BUILDING_SOS.compiled,
            sos_time: BUILDING_SOS_TIME.compiled,
            sos_counter: BUILDING_SOS_COUNTER.compiled as i32,
            buildings_distance: BUILDINGS_DISTANCE.compiled,
            special_zone_widening: SPECIAL_BUILDING_ZONE_WIDENING.compiled,
            unit_upgrade_delay: UNIT_UPGRADE_DELAY.compiled,
            brownie_unhappy_time: BROWNIE_UNHAPPY_TIME.compiled,
            grass_remove_area_scale: GRASS_REMOVE_AREA_SCALE.compiled,
            grass_remove_prob: GRASS_REMOVE_PROB.compiled,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_values_win() {
        let s = BuildingSettings::default();
        assert_eq!(s.repair_speed, 45.0);
        assert_eq!(s.magic_repair_speed, 15.0);
        assert_eq!(s.repair_delta_mood, 20.0);
        assert_eq!(s.can_be_attacked, 12.0);
        assert_eq!(s.sos_counter, 2);
        assert_eq!(s.brownie_unhappy_time, 60.0);
        assert_eq!(BuildingSettings::compiled().repair_speed, 1.0);
        assert_eq!(ALL.len(), 14);
    }
}
