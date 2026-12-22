//! Console settings (`xSet::eAbstract`, value at object+0x2c) read by the
//! code in this crate. Each field names the setting, the address of its
//! value, the default compiled into the exe and the value the shipped
//! `interface/cs/m2gameconst.con` sets (the effective value at start-up is
//! the .con value when present, else the default).

/// The settings used by target scoring, flags, purchases and the safety field.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    /// `m2StatueAllure` (f32 @0xabf098): default 1.2, shipped 1.5. Multiplies
    /// every flag allure when the hero's kingdom has a statue (kingdom+0x40550).
    pub statue_allure: f32,
    /// `m2HeroTargetManager_CastingTask_TotalAllure` (f32 @0xabf0c8): default
    /// 50.0, not in the shipped .con. The whole score of a CastingTask.
    pub casting_task_total_allure: f32,
    /// `m2TargetManager_maxHeroLevel` (i32 @0xabf13c): default 20, shipped 20.
    /// Level cap used by the flag reward divisor.
    pub max_hero_level: i32,
    /// `m2ProtectFlag_ActivePeriod` (i32 @0xac054c): default 2, shipped 5 (days).
    pub protect_flag_active_period: i32,
    /// `m2FearFlag_ActivePeriod` (i32 @0xac051c): default 2, shipped 10 (days).
    pub fear_flag_active_period: i32,
    /// `m2FearFlag_EmissionPower` (f32 @0xacc464): default 0.2, shipped 0.1.
    pub fear_flag_emission_power: f32,
    /// `m2FearFlag_EmissionRadius` (f32 @0xacc494): default 12.0, shipped 20.0.
    pub fear_flag_emission_radius: f32,
    /// `m2ExploreFlag_FogRadius` (f32 @0xac4d84): default 10.0, shipped 30.0.
    pub explore_flag_fog_radius: f32,
    /// `m2ExploreFlag_ActivationRadius` (f32 @0xac4db4): default 10.0, shipped 10.0.
    pub explore_flag_activation_radius: f32,
    /// `m2ProtectFlag_GuardRadius` (f32 @0xac521c): default 20.0, shipped 18
    /// (x1.5 for buildings, read by 0x502a90).
    pub protect_flag_guard_radius: f32,
    /// `m2Radius_PresentPrize` (f32 @0xac4d24): default 10.0, shipped 17. Radius
    /// around a dead or protected entity in which heroes share a bounty.
    pub radius_present_prize: f32,
    /// `m2Economics_PercentTreasuresForDie` (f32 @0xac4d54): default 20.0,
    /// shipped 20. Percent of a dead unit's gold that stays in its grave.
    pub percent_treasures_for_die: f32,
    /// `m2PurchaseManager_ActionCost` (f32 @0xac518c): default 2.0, not in the
    /// shipped .con. The "action" entry of a hero's wealth vector.
    pub purchase_action_cost: f32,
    /// `m2SafetyField_UpdatePeriod` (f32 @0xac51c0): default 2.0, not in the
    /// shipped .con. Seconds between safety field rebuilds.
    pub safety_field_update_period: f32,
    /// `m2Sensor_ViewSosRadius` (bool @0xacaab4): default false. No code reads
    /// it apart from its static init (0x862681) [O].
    pub sensor_view_sos_radius: bool,
}

impl Settings {
    /// The defaults compiled into the exe (`S/ai/consts.json`).
    pub const DEFAULTS: Settings = Settings {
        statue_allure: 1.2,
        casting_task_total_allure: 50.0,
        max_hero_level: 20,
        protect_flag_active_period: 2,
        fear_flag_active_period: 2,
        fear_flag_emission_power: 0.2,
        fear_flag_emission_radius: 12.0,
        explore_flag_fog_radius: 10.0,
        explore_flag_activation_radius: 10.0,
        protect_flag_guard_radius: 20.0,
        radius_present_prize: 10.0,
        percent_treasures_for_die: 20.0,
        purchase_action_cost: 2.0,
        safety_field_update_period: 2.0,
        sensor_view_sos_radius: false,
    };

    /// The values in effect with the shipped `m2gameconst.con`.
    pub const SHIPPED: Settings = Settings {
        statue_allure: 1.5,
        max_hero_level: 20,
        protect_flag_active_period: 5,
        fear_flag_active_period: 10,
        fear_flag_emission_power: 0.1,
        fear_flag_emission_radius: 20.0,
        explore_flag_fog_radius: 30.0,
        explore_flag_activation_radius: 10.0,
        protect_flag_guard_radius: 18.0,
        radius_present_prize: 17.0,
        percent_treasures_for_die: 20.0,
        ..Settings::DEFAULTS
    };

    /// Apply a console file (`name value ; comment` per line). Unknown names
    /// are ignored. Returns how many of this struct's settings were set.
    pub fn apply_con(&mut self, text: &str) -> usize {
        let mut n = 0;
        for line in text.lines() {
            let line = line.split(';').next().unwrap_or("");
            let mut it = line.split_whitespace();
            let (Some(name), Some(val)) = (it.next(), it.next()) else { continue };
            if self.set(name, val) {
                n += 1;
            }
        }
        n
    }

    /// Set one setting by its console name. Values are parsed the way the
    /// console does for the setting's type (floats via f32; ints accept a
    /// fraction and truncate).
    pub fn set(&mut self, name: &str, val: &str) -> bool {
        let f = || val.parse::<f32>().ok();
        let i = || val.parse::<f64>().ok().map(|v| v.trunc() as i32);
        let b = || match val {
            "1" | "true" | "on" => Some(true),
            "0" | "false" | "off" => Some(false),
            _ => None,
        };
        let lname = name.to_ascii_lowercase();
        macro_rules! put {
            ($field:ident, $parse:expr) => {{
                match $parse {
                    Some(v) => {
                        self.$field = v;
                        true
                    }
                    None => false,
                }
            }};
        }
        match lname.as_str() {
            "m2statueallure" => put!(statue_allure, f()),
            "m2herotargetmanager_castingtask_totalallure" => put!(casting_task_total_allure, f()),
            "m2targetmanager_maxherolevel" => put!(max_hero_level, i()),
            "m2protectflag_activeperiod" => put!(protect_flag_active_period, i()),
            "m2fearflag_activeperiod" => put!(fear_flag_active_period, i()),
            "m2fearflag_emissionpower" => put!(fear_flag_emission_power, f()),
            "m2fearflag_emissionradius" => put!(fear_flag_emission_radius, f()),
            "m2exploreflag_fogradius" => put!(explore_flag_fog_radius, f()),
            "m2exploreflag_activationradius" => put!(explore_flag_activation_radius, f()),
            "m2protectflag_guardradius" => put!(protect_flag_guard_radius, f()),
            "m2radius_presentprize" => put!(radius_present_prize, f()),
            "m2economics_percenttreasuresfordie" => put!(percent_treasures_for_die, f()),
            "m2purchasemanager_actioncost" => put!(purchase_action_cost, f()),
            "m2safetyfield_updateperiod" => put!(safety_field_update_period, f()),
            "m2sensor_viewsosradius" => put!(sensor_view_sos_radius, b()),
            _ => false,
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings::SHIPPED
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn con_overrides() {
        let mut s = Settings::DEFAULTS;
        let n = s.apply_con(
            "m2StatueAllure\t\t1.5\t; c\nm2FearFlag_ActivePeriod\t10\nm2Radius_PresentPrize 17\nm2LongDay 45\n",
        );
        assert_eq!(n, 3);
        assert_eq!(s.statue_allure, 1.5);
        assert_eq!(s.fear_flag_active_period, 10);
        assert_eq!(s.radius_present_prize, 17.0);
        assert_eq!(s.casting_task_total_allure, 50.0);
    }
}
