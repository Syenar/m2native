//! Console settings (`m2*` game constants) read by the task code.
//!
//! Every setting is a console object whose value lives at `object + 0x2c`.
//! `addr` below is that value address in Majesty2.exe, `default` is the value
//! compiled into the exe (`S/ai/consts.json`), `shipped` is the override in
//! the shipped `interface/cs/m2gameconst.con` (expansion 3 VFS), if any.
//! The game code always reads the live value, so a port must read the
//! `.con` file (the parent's settings module); [`Settings::shipped`] is the
//! value set a stock install runs with.

/// One console setting as compiled into Majesty2.exe.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setting {
    pub name: &'static str,
    /// Address of the f32 value (console object + 0x2c).
    pub addr: u32,
    pub default: f32,
    /// Value in the shipped `m2gameconst.con`, if it overrides the default.
    pub shipped: Option<f32>,
}

impl Setting {
    /// The value a stock install runs with.
    pub fn stock(&self) -> f32 {
        self.shipped.unwrap_or(self.default)
    }
}

macro_rules! settings {
    ($($id:ident = $name:literal @ $addr:literal, $def:literal, $shipped:expr;)*) => {
        $(pub const $id: Setting = Setting { name: $name, addr: $addr, default: $def, shipped: $shipped };)*
        /// Every setting in this module.
        pub const ALL: &[Setting] = &[$($id),*];
    };
}

settings! {
    HUNTING_UPDATE_TIME = "m2HuntingTask_UpdateTime" @ 0xac7dd4, 0.5, None;
    HUNTING_MIN_DISTANCE = "m2HuntingTask_MinDistance" @ 0xac7e04, 12.0, None;
    HUNTING_MAX_DISTANCE = "m2HuntingTask_MaxDistance" @ 0xac7e34, 20.0, None;
    SEARCH_ADVENTURE_UPDATE_TIME = "m2SearchAdventureTask_UpdateTime" @ 0xac929c, 0.5, None;
    PURSUE_LIMIT_TIME = "m2PursueTask_LimitTime" @ 0xac65dc, 20.0, Some(10.0);
    ATTACK_ENTITY_RESET_DISTANCE = "m2AttackEntityTask_ResetDistance" @ 0xac6ac0, 25.0, None;
    HEAL_ENTITY_PERCENT_HEALTH = "m2HealEntity_PercentHealth" @ 0xac66f0, 95.0, Some(90.0);
    GO_SAFETY_ON_DAMAGE_HEALTH = "m2GoSafetyBuilding_OnDamage_Health" @ 0xac7b04, 50.0, Some(50.0);
    GO_SAFETY_MOVEMENT_DELETE_TIME = "m2GoSafetyBuildingMovement_DeleteTime" @ 0xac7d88, 20.0, Some(450.0);
    PROTECT_ENTITY_UPDATE_TIME = "m2ProtectEntityTask_UpdateTime" @ 0xac838c, 0.6, None;
    PROTECT_ENTITY_DELTA_DISTANCE = "m2ProtectEntityTask_DeltaDistance" @ 0xac83bc, 5.0, None;
    SLEEP_STAND_TIME = "m2SleepTask_StandTime" @ 0xac9a14, 2.0, Some(2.0);
    SLEEP_SLEEP_TIME = "m2SleepTask_SleepTime" @ 0xac9a44, 10.0, Some(220.0);
    UNDERGO_TREATMENT_PERCENT_HEALTH = "m2UndergoTreatmentTask_PercentHealth" @ 0xac9c8c, 80.0, Some(0.0);
    WAYPOINT_BOLD_UPDATE_TIME = "m2WaypointBoldTask_UpdateTime" @ 0xac9f64, 1.0, None;
    WAYPOINT_BOLD_EXTERNAL_RADIUS = "m2WaypointBoldTask_ExternalRadius" @ 0xac9f94, 20.0, Some(20.0);
    WAYPOINT_BOLD_INTERNAL_RADIUS = "m2WaypointBoldTask_InternalRadius" @ 0xac9fc4, 15.0, Some(15.0);
    PURCHASE_BUYING_TIME = "m2PurchaseMovement_BuyingTime" @ 0xabf17c, 2.0, Some(7.0);
    UNIT_DISAPPEARANCE_TIME_IN_BUILDING = "m2Unit_DisappearanceTimeInBuilding" @ 0xabf1b4, 1.0, Some(0.5);
    USE_BUILDING_MIN_VISIBILITY = "m2UseBuildingMovement_MinVisibility" @ 0xabf1e4, 0.0, None;
    USE_BUILDING_MAX_VISIBILITY = "m2UseBuildingMovement_MaxVisibility" @ 0xabf214, 1.0, None;
    CASTING_TASK_TOTAL_ALLURE = "m2HeroTargetManager_CastingTask_TotalAllure" @ 0xabf0c8, 50.0, None;
    PARTY_UPDATE_PERIOD = "m2Party_UpdatePeriod" @ 0xabefd4, 0.8, None;
    PARTY_ACCELERATE_RADIUS = "m2Party_AccelerateRadius" @ 0xabf004, 15.0, None;
    PARTY_TRANQUILLITY_RADIUS = "m2Party_TranquillityRadius" @ 0xabf034, 10.0, None;
    PARTY_GATHER_RADIUS = "m2PartyGatherRadius" @ 0xacca38, 15.0, Some(15.0);
    PARTY_GATHER_COST = "m2PartyGatherCost" @ 0xacca68, 150.0, Some(500.0);
    PROTECT_FLAG_GUARD_RADIUS = "m2ProtectFlag_GuardRadius" @ 0xac521c, 20.0, Some(18.0);
    EXPLORE_FLAG_ACTIVATION_RADIUS = "m2ExploreFlag_ActivationRadius" @ 0xac4db4, 10.0, Some(10.0);
    BEHAVIOUR_HERO_ASK_PERIOD = "m2Behaviour_HeroAskPeriod" @ 0xabedac, 30.0, None;
    REPAIR_SPEED = "m2Repair_Speed" @ 0xac8f2c, 1.0, Some(45.0);
}

/// `m2CheckExactPath` (bool console object 0xac5104, value byte at
/// 0xac5130, default false, not in the shipped `.con`): when set,
/// PurchaseTask::MakeOffer 0x5192f0 also requires a found path to the door.
pub const CHECK_EXACT_PATH_DEFAULT: bool = false;

/// The live values of every setting the tasks read, in one struct so state
/// machines take `&Settings` instead of globals.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub hunting_update_time: f32,
    pub hunting_min_distance: f32,
    pub hunting_max_distance: f32,
    pub search_adventure_update_time: f32,
    pub pursue_limit_time: f32,
    pub attack_entity_reset_distance: f32,
    pub heal_entity_percent_health: f32,
    pub go_safety_on_damage_health: f32,
    pub go_safety_movement_delete_time: f32,
    pub protect_entity_update_time: f32,
    pub protect_entity_delta_distance: f32,
    pub sleep_stand_time: f32,
    pub sleep_sleep_time: f32,
    pub undergo_treatment_percent_health: f32,
    pub waypoint_bold_update_time: f32,
    pub waypoint_bold_external_radius: f32,
    pub waypoint_bold_internal_radius: f32,
    pub purchase_buying_time: f32,
    pub unit_disappearance_time_in_building: f32,
    pub casting_task_total_allure: f32,
    pub party_update_period: f32,
    pub party_accelerate_radius: f32,
    pub party_tranquillity_radius: f32,
    pub party_gather_radius: f32,
    pub protect_flag_guard_radius: f32,
    pub explore_flag_activation_radius: f32,
    pub repair_speed: f32,
    pub check_exact_path: bool,
}

impl Settings {
    fn from(pick: impl Fn(&Setting) -> f32) -> Self {
        Settings {
            hunting_update_time: pick(&HUNTING_UPDATE_TIME),
            hunting_min_distance: pick(&HUNTING_MIN_DISTANCE),
            hunting_max_distance: pick(&HUNTING_MAX_DISTANCE),
            search_adventure_update_time: pick(&SEARCH_ADVENTURE_UPDATE_TIME),
            pursue_limit_time: pick(&PURSUE_LIMIT_TIME),
            attack_entity_reset_distance: pick(&ATTACK_ENTITY_RESET_DISTANCE),
            heal_entity_percent_health: pick(&HEAL_ENTITY_PERCENT_HEALTH),
            go_safety_on_damage_health: pick(&GO_SAFETY_ON_DAMAGE_HEALTH),
            go_safety_movement_delete_time: pick(&GO_SAFETY_MOVEMENT_DELETE_TIME),
            protect_entity_update_time: pick(&PROTECT_ENTITY_UPDATE_TIME),
            protect_entity_delta_distance: pick(&PROTECT_ENTITY_DELTA_DISTANCE),
            sleep_stand_time: pick(&SLEEP_STAND_TIME),
            sleep_sleep_time: pick(&SLEEP_SLEEP_TIME),
            undergo_treatment_percent_health: pick(&UNDERGO_TREATMENT_PERCENT_HEALTH),
            waypoint_bold_update_time: pick(&WAYPOINT_BOLD_UPDATE_TIME),
            waypoint_bold_external_radius: pick(&WAYPOINT_BOLD_EXTERNAL_RADIUS),
            waypoint_bold_internal_radius: pick(&WAYPOINT_BOLD_INTERNAL_RADIUS),
            purchase_buying_time: pick(&PURCHASE_BUYING_TIME),
            unit_disappearance_time_in_building: pick(&UNIT_DISAPPEARANCE_TIME_IN_BUILDING),
            casting_task_total_allure: pick(&CASTING_TASK_TOTAL_ALLURE),
            party_update_period: pick(&PARTY_UPDATE_PERIOD),
            party_accelerate_radius: pick(&PARTY_ACCELERATE_RADIUS),
            party_tranquillity_radius: pick(&PARTY_TRANQUILLITY_RADIUS),
            party_gather_radius: pick(&PARTY_GATHER_RADIUS),
            protect_flag_guard_radius: pick(&PROTECT_FLAG_GUARD_RADIUS),
            explore_flag_activation_radius: pick(&EXPLORE_FLAG_ACTIVATION_RADIUS),
            repair_speed: pick(&REPAIR_SPEED),
            check_exact_path: CHECK_EXACT_PATH_DEFAULT,
        }
    }

    /// The values compiled into the exe (no `.con` loaded).
    pub fn defaults() -> Self {
        Self::from(|s| s.default)
    }

    /// The values a stock install runs with (exe defaults + shipped `.con`).
    pub fn shipped() -> Self {
        Self::from(Setting::stock)
    }

    /// Apply `name value` pairs (e.g. parsed from a `.con` file). Unknown
    /// names are ignored; returns how many were applied.
    pub fn apply<'a>(&mut self, pairs: impl IntoIterator<Item = (&'a str, f32)>) -> usize {
        let mut n = 0;
        for (name, v) in pairs {
            let slot: Option<&mut f32> = match name.to_ascii_lowercase().as_str() {
                "m2huntingtask_updatetime" => Some(&mut self.hunting_update_time),
                "m2huntingtask_mindistance" => Some(&mut self.hunting_min_distance),
                "m2huntingtask_maxdistance" => Some(&mut self.hunting_max_distance),
                "m2searchadventuretask_updatetime" => Some(&mut self.search_adventure_update_time),
                "m2pursuetask_limittime" => Some(&mut self.pursue_limit_time),
                "m2attackentitytask_resetdistance" => Some(&mut self.attack_entity_reset_distance),
                "m2healentity_percenthealth" => Some(&mut self.heal_entity_percent_health),
                "m2gosafetybuilding_ondamage_health" => Some(&mut self.go_safety_on_damage_health),
                "m2gosafetybuildingmovement_deletetime" => Some(&mut self.go_safety_movement_delete_time),
                "m2protectentitytask_updatetime" => Some(&mut self.protect_entity_update_time),
                "m2protectentitytask_deltadistance" => Some(&mut self.protect_entity_delta_distance),
                "m2sleeptask_standtime" => Some(&mut self.sleep_stand_time),
                "m2sleeptask_sleeptime" => Some(&mut self.sleep_sleep_time),
                "m2undergotreatmenttask_percenthealth" => Some(&mut self.undergo_treatment_percent_health),
                "m2waypointboldtask_updatetime" => Some(&mut self.waypoint_bold_update_time),
                "m2waypointboldtask_externalradius" => Some(&mut self.waypoint_bold_external_radius),
                "m2waypointboldtask_internalradius" => Some(&mut self.waypoint_bold_internal_radius),
                "m2purchasemovement_buyingtime" => Some(&mut self.purchase_buying_time),
                "m2unit_disappearancetimeinbuilding" => Some(&mut self.unit_disappearance_time_in_building),
                "m2herotargetmanager_castingtask_totalallure" => Some(&mut self.casting_task_total_allure),
                "m2party_updateperiod" => Some(&mut self.party_update_period),
                "m2party_accelerateradius" => Some(&mut self.party_accelerate_radius),
                "m2party_tranquillityradius" => Some(&mut self.party_tranquillity_radius),
                "m2partygatherradius" => Some(&mut self.party_gather_radius),
                "m2protectflag_guardradius" => Some(&mut self.protect_flag_guard_radius),
                "m2exploreflag_activationradius" => Some(&mut self.explore_flag_activation_radius),
                "m2repair_speed" => Some(&mut self.repair_speed),
                "m2checkexactpath" => {
                    self.check_exact_path = v != 0.0;
                    n += 1;
                    None
                }
                _ => None,
            };
            if let Some(s) = slot {
                *s = v;
                n += 1;
            }
        }
        n
    }
}

/// Parse the `name value ; comment` lines of an `m2gameconst.con` text
/// (already decoded). Lines that do not start with a name followed by a
/// number are skipped.
pub fn parse_con(text: &str) -> Vec<(String, f32)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.split(';').next().unwrap_or("");
        let mut it = line.split_whitespace();
        let (Some(name), Some(val)) = (it.next(), it.next()) else { continue };
        if let Ok(v) = val.parse::<f32>() {
            out.push((name.to_string(), v));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shipped_overrides() {
        let s = Settings::shipped();
        assert_eq!(s.pursue_limit_time, 10.0);
        assert_eq!(s.sleep_sleep_time, 220.0);
        assert_eq!(s.undergo_treatment_percent_health, 0.0);
        assert_eq!(s.protect_flag_guard_radius, 18.0);
        let d = Settings::defaults();
        assert_eq!(d.pursue_limit_time, 20.0);
        assert_eq!(d.heal_entity_percent_health, 95.0);
    }

    #[test]
    fn con_parse_and_apply() {
        let text = "m2PursueTask_LimitTime\t\t12.5\t; note\n; comment\nm2CheckExactPath 1\nbogus\nm2Unknown 3\n";
        let pairs = parse_con(text);
        assert_eq!(pairs.len(), 3);
        let mut s = Settings::defaults();
        let n = s.apply(pairs.iter().map(|(a, b)| (a.as_str(), *b)));
        assert_eq!(n, 2);
        assert_eq!(s.pursue_limit_time, 12.5);
        assert!(s.check_exact_path);
    }
}
