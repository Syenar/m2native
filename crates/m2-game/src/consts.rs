//! Console settings (`xSet::eAbstract` objects built by Majesty2.exe's static
//! initializers, constructor base.dll `xSet::eAbstract::eAbstract` called
//! through 0x87ccb8). Each object keeps its value at +0x2c; game code reads
//! the global directly, so `addr` below is the address to look for in the
//! code (`_DAT_<addr>`). The defaults are the values the initializers store;
//! at start-up the console scripts (`interface/cs/startup.con`,
//! `m2startup.con` and the files they `exec`) override some of them, and
//! every gameplay value the shipped game changes is in
//! `interface/cs/m2gameconst.con`. See docs/gameplay.md section 1.

use std::collections::HashMap;

/// A setting's value. The type comes from the `type_info` the constructor
/// gets: float 0x9afc68, int 0x9af18c, bool 0x9af180.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value {
    F32(f32),
    I32(i32),
    Bool(bool),
}

/// One console setting as compiled into the exe.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setting {
    pub name: &'static str,
    /// Address of the value (object + 0x2c).
    pub addr: u32,
    /// The constructor call in the static initializer.
    pub init: u32,
    pub default: Value,
}

/// Every float, int and bool setting registered through 0x87ccb8 in
/// Majesty2.exe, sorted by name (case-insensitive). All 189 rows were checked
/// against the initializers with REA (docs/gameplay.md section 1). The ten
/// string settings registered through 0x87ccb8 (`type_info` 0x9af198) and the
/// settings registered outside the exe are not here; script lines naming
/// them are kept as raw text.
///
/// `cam_invertMouseWheel`'s default is not a constant: the initializer copies
/// a byte from the imported global `invert_mouse_wheel`, whose start value
/// was not read; false is assumed.
pub const SETTINGS: &[Setting] = &[
    Setting { name: "AdviserMessageMinTime", addr: 0xa13404, init: 0x85cd44, default: Value::F32(8.0) },
    Setting { name: "AutoUpdateChecker", addr: 0xacf084, init: 0x86c3b4, default: Value::Bool(true) },
    Setting { name: "Behaviour_SafetyTimer", addr: 0xabeddc, init: 0x85dd14, default: Value::F32(5.0) },
    Setting { name: "cam_enableArrows", addr: 0xabf6a4, init: 0x85ecb4, default: Value::Bool(true) },
    Setting { name: "cam_enableWASD", addr: 0xabf674, init: 0x85ec64, default: Value::Bool(true) },
    Setting { name: "cam_invertMouseWheel", addr: 0xabf524, init: 0x85ea2c, default: Value::Bool(false) },
    Setting { name: "cam_keybScrollAcceleration", addr: 0xabf5b4, init: 0x85eb24, default: Value::F32(0.01) },
    Setting { name: "cam_keybScrollDelay", addr: 0xabf554, init: 0x85ea84, default: Value::F32(1.0) },
    Setting { name: "cam_keybScrollMaxSpeed", addr: 0xabf584, init: 0x85ead4, default: Value::F32(1.5) },
    Setting { name: "cam_mapLiftingTime", addr: 0xabf4f4, init: 0x85e9d4, default: Value::F32(2.0) },
    Setting { name: "cam_mapShuffleTime", addr: 0xabf4c4, init: 0x85e984, default: Value::F32(0.5) },
    Setting { name: "cam_mouseScrollAcceleration", addr: 0xabf644, init: 0x85ec14, default: Value::F32(0.1) },
    Setting { name: "cam_mouseScrollDelay", addr: 0xabf5e4, init: 0x85eb74, default: Value::F32(0.1) },
    Setting { name: "cam_mouseScrollMaxSpeed", addr: 0xabf614, init: 0x85ebc4, default: Value::F32(1.5) },
    Setting { name: "cam_viewAngleMaxA", addr: 0xabf464, init: 0x85e8e4, default: Value::F32(85.0) },
    Setting { name: "cam_viewAngleMaxB", addr: 0xabf494, init: 0x85e934, default: Value::F32(85.0) },
    Setting { name: "cam_viewAngleMinA", addr: 0xabf404, init: 0x85e844, default: Value::F32(5.0) },
    Setting { name: "cam_viewAngleMinB", addr: 0xabf434, init: 0x85e894, default: Value::F32(5.0) },
    Setting { name: "cam_wndOutScrollZone", addr: 0xabf6d4, init: 0x85ed04, default: Value::I32(5) },
    Setting { name: "debug_syncer", addr: 0xa0e818, init: 0x855d74, default: Value::Bool(false) },
    Setting { name: "eBoolSet", addr: 0xacc538, init: 0x86af54, default: Value::Bool(false) },
    Setting { name: "m2_uiControlPauseTime", addr: 0xac06f4, init: 0x85f354, default: Value::F32(0.6) },
    Setting { name: "m2AIFix1", addr: 0xabee0c, init: 0x85dd64, default: Value::Bool(true) },
    Setting { name: "m2Animation_MoveFactor", addr: 0xabf274, init: 0x85e3e4, default: Value::F32(0.75) },
    Setting { name: "m2AnimSubset", addr: 0xacac08, init: 0x862da4, default: Value::Bool(false) },
    Setting { name: "m2AttackEntityTask_ResetDistance", addr: 0xac6ac0, init: 0x8615e4, default: Value::F32(25.0) },
    Setting { name: "m2Behaviour_HeroAskPeriod", addr: 0xabedac, init: 0x85dcc4, default: Value::F32(30.0) },
    Setting { name: "m2Behaviour_UpdatePeriod", addr: 0xabed1c, init: 0x85dbd4, default: Value::F32(0.1) },
    Setting { name: "m2Behaviour_UseElixirPeriod", addr: 0xabed7c, init: 0x85dc74, default: Value::F32(10.0) },
    Setting { name: "m2Behavoiur_UpdateFrequency", addr: 0xabed4c, init: 0x85dc24, default: Value::F32(1.0) },
    Setting { name: "m2Blend", addr: 0xacb2c8, init: 0x8645c4, default: Value::Bool(false) },
    Setting { name: "m2Brownie_UnhappyTime", addr: 0xabf2dc, init: 0x85e5e4, default: Value::F32(60.0) },
    Setting { name: "m2BSPFCellSize", addr: 0xad0bc0, init: 0x870834, default: Value::F32(3.0) },
    Setting { name: "m2BSPFRandomParts", addr: 0xad0bf0, init: 0x870884, default: Value::F32(3.0) },
    Setting { name: "m2BSPFRepitionCount", addr: 0xad0b90, init: 0x8707e4, default: Value::F32(30.0) },
    Setting { name: "m2Building_CanBeAttacked", addr: 0xacb1cc, init: 0x864384, default: Value::F32(30.0) },
    Setting { name: "m2BuildingCostChangeCoefficient", addr: 0xac04c4, init: 0x85eec4, default: Value::F32(1.0) },
    Setting { name: "m2BuildingsDistance", addr: 0xabf310, init: 0x85e654, default: Value::F32(1.5) },
    Setting { name: "m2BuildingShowVisState", addr: 0xacad10, init: 0x8637d4, default: Value::Bool(false) },
    Setting { name: "m2BuildingSOS", addr: 0xacb07c, init: 0x864154, default: Value::F32(50.0) },
    Setting { name: "m2BuildingSOSCounter", addr: 0xacb0dc, init: 0x8641f4, default: Value::I32(2) },
    Setting { name: "m2BuildingSOSTime", addr: 0xacb0ac, init: 0x8641a4, default: Value::F32(20.0) },
    Setting { name: "m2CalculateSceneCRC", addr: 0xa0ebe8, init: 0x856394, default: Value::Bool(true) },
    Setting { name: "m2CampaignVisible", addr: 0xacf0b4, init: 0x86c404, default: Value::Bool(true) },
    Setting { name: "m2CheckExactPath", addr: 0xac5130, init: 0x860774, default: Value::Bool(false) },
    Setting { name: "m2ChestRandomGold", addr: 0xa0ee28, init: 0x8567c4, default: Value::I32(0) },
    Setting { name: "m2creditsScrollSpeed", addr: 0xacf9f0, init: 0x86c4f4, default: Value::F32(1.0) },
    Setting { name: "m2CSSFadeTime", addr: 0xacb2f8, init: 0x864614, default: Value::F32(1.0) },
    Setting { name: "m2CursorUpdateTime", addr: 0xacb8b4, init: 0x868fe4, default: Value::F32(1.0) },
    Setting { name: "m2DebugInfoAIFunctors", addr: 0xabf244, init: 0x85e394, default: Value::Bool(false) },
    Setting { name: "m2DebugInfoDistributeEntities", addr: 0xac4c64, init: 0x85f634, default: Value::Bool(false) },
    Setting { name: "m2DebugMessageBox", addr: 0xad8ad8, init: 0x872774, default: Value::Bool(false) },
    Setting { name: "m2DefaultUpgradedUnitTreasures", addr: 0xacb5c4, init: 0x865524, default: Value::F32(100.0) },
    Setting { name: "m2DPSGrowLevelFactor", addr: 0xad0540, init: 0x86db84, default: Value::F32(0.07) },
    Setting { name: "m2Economics_PercentTreasuresForDie", addr: 0xac4d54, init: 0x85f7f4, default: Value::F32(20.0) },
    Setting { name: "m2EnableEntityOpacityHelper", addr: 0xad08b0, init: 0x86e464, default: Value::Bool(true) },
    Setting { name: "m2EndCSSSpeedFactor", addr: 0xacb3bc, init: 0x864764, default: Value::F32(20.0) },
    Setting { name: "m2EntityOpacityHelperUpdateTime", addr: 0xad0880, init: 0x86e414, default: Value::F32(3.0) },
    Setting { name: "m2ExploreFlag_ActivationRadius", addr: 0xac4db4, init: 0x85f894, default: Value::F32(10.0) },
    Setting { name: "m2ExploreFlag_FogRadius", addr: 0xac4d84, init: 0x85f844, default: Value::F32(10.0) },
    Setting { name: "m2ExploreFlag_ShowInfo", addr: 0xacc4d0, init: 0x86ae14, default: Value::Bool(false) },
    Setting { name: "m2FearFlag_ActivePeriod", addr: 0xac051c, init: 0x85ef54, default: Value::I32(2) },
    Setting { name: "m2FearFlag_EmissionPower", addr: 0xacc464, init: 0x86ad54, default: Value::F32(0.2) },
    Setting { name: "m2FearFlag_EmissionRadius", addr: 0xacc494, init: 0x86ada4, default: Value::F32(12.0) },
    Setting { name: "m2FsmWorkLog", addr: 0xacac38, init: 0x862df4, default: Value::Bool(false) },
    Setting { name: "m2FXFogVisorRadius", addr: 0xad87bc, init: 0x871634, default: Value::F32(1.0) },
    Setting { name: "m2GoSafetyBuilding_OnDamage_Health", addr: 0xac7b04, init: 0x861934, default: Value::F32(50.0) },
    Setting { name: "m2GoSafetyBuildingMovement_DeleteTime", addr: 0xac7d88, init: 0x861a04, default: Value::F32(20.0) },
    Setting { name: "m2GrassRemoveAreaScale", addr: 0xacb10c, init: 0x864244, default: Value::F32(0.5) },
    Setting { name: "m2GrassRemoveProb", addr: 0xacb13c, init: 0x864294, default: Value::F32(30.0) },
    Setting { name: "m2HealEntity_PercentHealth", addr: 0xac66f0, init: 0x861414, default: Value::F32(95.0) },
    Setting { name: "m2Health_MinPercent", addr: 0xacb6e4, init: 0x8659b4, default: Value::F32(30.0) },
    Setting { name: "m2HeroMonsterTargetManager_DumpInfo", addr: 0xabf0fc, init: 0x85e1a4, default: Value::Bool(false) },
    Setting { name: "m2HeroTargetManager_CastingTask_TotalAllure", addr: 0xabf0c8, init: 0x85e144, default: Value::F32(50.0) },
    Setting { name: "m2HpBarBuildScaleStd", addr: 0xacc7f4, init: 0x86b304, default: Value::F32(4.0) },
    Setting { name: "m2HpBarScaleEnable", addr: 0xacc764, init: 0x86b214, default: Value::Bool(true) },
    Setting { name: "m2HpBarScaleMax", addr: 0xacc7c4, init: 0x86b2b4, default: Value::F32(4.0) },
    Setting { name: "m2HpBarScaleMin", addr: 0xacc794, init: 0x86b264, default: Value::F32(0.5) },
    Setting { name: "m2HpBarVOffset", addr: 0xacc824, init: 0x86b354, default: Value::F32(0.0) },
    Setting { name: "m2HuntingTask_MaxDistance", addr: 0xac7e34, init: 0x861b64, default: Value::F32(20.0) },
    Setting { name: "m2HuntingTask_MinDistance", addr: 0xac7e04, init: 0x861b14, default: Value::F32(12.0) },
    Setting { name: "m2HuntingTask_UpdateTime", addr: 0xac7dd4, init: 0x861ac4, default: Value::F32(0.5) },
    Setting { name: "m2KingdomAI", addr: 0xad07a0, init: 0x86e224, default: Value::Bool(false) },
    Setting { name: "m2KingdomAICameraMove", addr: 0xad07d0, init: 0x86e274, default: Value::Bool(true) },
    Setting { name: "m2KingdomAIDelay", addr: 0xad0770, init: 0x86e1d4, default: Value::F32(2.0) },
    Setting { name: "m2LevelUpSpeed", addr: 0xac05cc, init: 0x85f174, default: Value::F32(1.0) },
    Setting { name: "m2LongDay", addr: 0xad08f8, init: 0x86e4f4, default: Value::F32(20.0) },
    Setting { name: "m2LordCostCoefficient_1", addr: 0xac0780, init: 0x85f3f4, default: Value::F32(0.5) },
    Setting { name: "m2LordCostCoefficient_2", addr: 0xac07b0, init: 0x85f444, default: Value::F32(0.5) },
    Setting { name: "m2MagicRepair_Speed", addr: 0xacb19c, init: 0x864334, default: Value::F32(30.0) },
    Setting { name: "m2Mana_MinPercent", addr: 0xacb658, init: 0x865664, default: Value::F32(30.0) },
    Setting { name: "m2ManaAndHealthGrowLevelFactor", addr: 0xad0510, init: 0x86db34, default: Value::F32(1.2) },
    Setting { name: "m2MaxMmapSignalRadius", addr: 0xac0750, init: 0x85f3a4, default: Value::F32(50.0) },
    Setting { name: "m2MinDPS", addr: 0xad04e0, init: 0x86dae4, default: Value::F32(1.0) },
    Setting { name: "m2MinimapSaveDisable", addr: 0xad05a0, init: 0x86de84, default: Value::Bool(false) },
    Setting { name: "m2Party_AccelerateRadius", addr: 0xabf004, init: 0x85e004, default: Value::F32(15.0) },
    Setting { name: "m2Party_TranquillityRadius", addr: 0xabf034, init: 0x85e054, default: Value::F32(10.0) },
    Setting { name: "m2Party_UpdatePeriod", addr: 0xabefd4, init: 0x85dfb4, default: Value::F32(0.8) },
    Setting { name: "m2PartyGatherCost", addr: 0xacca68, init: 0x86b514, default: Value::F32(150.0) },
    Setting { name: "m2PartyGatherRadius", addr: 0xacca38, init: 0x86b4c4, default: Value::F32(15.0) },
    Setting { name: "m2PathMaxAngle", addr: 0xabef00, init: 0x85def4, default: Value::F32(90.0) },
    Setting { name: "m2PathShowAll", addr: 0xac4ffc, init: 0x85fb44, default: Value::Bool(false) },
    Setting { name: "m2PathShowStruck", addr: 0xabeea0, init: 0x85de54, default: Value::Bool(false) },
    Setting { name: "m2PathStruckCount", addr: 0xabeed0, init: 0x85dea4, default: Value::I32(5) },
    Setting { name: "m2PathUseObstaclesCheck", addr: 0xabee70, init: 0x85de04, default: Value::Bool(true) },
    Setting { name: "m2programCursor", addr: 0xac06bc, init: 0x85f2a4, default: Value::Bool(false) },
    Setting { name: "m2ProhibitFogOfWar", addr: 0xacc568, init: 0x86afa4, default: Value::Bool(false) },
    Setting { name: "m2ProtectEntityTask_DeltaDistance", addr: 0xac83bc, init: 0x861c84, default: Value::F32(5.0) },
    Setting { name: "m2ProtectEntityTask_UpdateTime", addr: 0xac838c, init: 0x861c34, default: Value::F32(0.6) },
    Setting { name: "m2ProtectFlag_ActivePeriod", addr: 0xac054c, init: 0x85efa4, default: Value::I32(2) },
    Setting { name: "m2ProtectFlag_GuardRadius", addr: 0xac521c, init: 0x861094, default: Value::F32(20.0) },
    Setting { name: "m2PTest", addr: 0xabef30, init: 0x85df44, default: Value::I32(0) },
    Setting { name: "m2PurchaseManager_ActionCost", addr: 0xac518c, init: 0x860f34, default: Value::F32(2.0) },
    Setting { name: "m2PurchaseMovement_BuyingTime", addr: 0xabf17c, init: 0x85e254, default: Value::F32(2.0) },
    Setting { name: "m2PursueTask_DumpInfo", addr: 0xac657c, init: 0x8611e4, default: Value::I32(-1) },
    Setting { name: "m2PursueTask_DumpInfoAll", addr: 0xac65ac, init: 0x861234, default: Value::Bool(false) },
    Setting { name: "m2PursueTask_LimitTime", addr: 0xac65dc, init: 0x861284, default: Value::F32(20.0) },
    Setting { name: "m2Radius_PresentPrize", addr: 0xac4d24, init: 0x85f7a4, default: Value::F32(10.0) },
    Setting { name: "m2RandomChestArmour1Possibility", addr: 0xa0ef24, init: 0x856984, default: Value::I32(50) },
    Setting { name: "m2RandomChestArmour2Possibility", addr: 0xa0ef54, init: 0x8569d4, default: Value::I32(30) },
    Setting { name: "m2RandomChestArmour3Possibility", addr: 0xa0ef84, init: 0x856a24, default: Value::I32(20) },
    Setting { name: "m2RandomChestArmourPossibility", addr: 0xa0eef4, init: 0x856934, default: Value::I32(10) },
    Setting { name: "m2RandomChestArtefactPossibility", addr: 0xa0f0d4, init: 0x856c54, default: Value::I32(20) },
    Setting { name: "m2RandomChestElixirPossibility", addr: 0xa0f074, init: 0x856bb4, default: Value::I32(30) },
    Setting { name: "m2RandomChestPotionPossibility", addr: 0xa0f0a4, init: 0x856c04, default: Value::I32(30) },
    Setting { name: "m2RandomChestWeapon1Possibility", addr: 0xa0efe4, init: 0x856ac4, default: Value::I32(50) },
    Setting { name: "m2RandomChestWeapon2Possibility", addr: 0xa0f014, init: 0x856b14, default: Value::I32(30) },
    Setting { name: "m2RandomChestWeapon3Possibility", addr: 0xa0f044, init: 0x856b64, default: Value::I32(20) },
    Setting { name: "m2RandomChestWeaponPossibility", addr: 0xa0efb4, init: 0x856a74, default: Value::I32(10) },
    Setting { name: "m2RandomizerFarRadius", addr: 0xa0ea2c, init: 0x856064, default: Value::F32(1.0) },
    Setting { name: "m2RandomizerNearRadius", addr: 0xa0e9fc, init: 0x856014, default: Value::F32(0.0) },
    Setting { name: "m2RecordVideoFPS", addr: 0xa0e7b8, init: 0x855cd4, default: Value::I32(0) },
    Setting { name: "m2RenderDisableFoneMainMenu", addr: 0xa0e7e8, init: 0x855d24, default: Value::Bool(false) },
    Setting { name: "m2Repair_DeltaMood", addr: 0xacb16c, init: 0x8642e4, default: Value::F32(50.0) },
    Setting { name: "m2Repair_Speed", addr: 0xac8f2c, init: 0x861d54, default: Value::F32(1.0) },
    Setting { name: "m2ResurrectCostCoefficient_1", addr: 0xacc69c, init: 0x86b0d4, default: Value::F32(0.5) },
    Setting { name: "m2ResurrectCostCoefficient_2", addr: 0xacc6cc, init: 0x86b124, default: Value::F32(0.5) },
    Setting { name: "m2SafetyField_UpdatePeriod", addr: 0xac51c0, init: 0x860fa4, default: Value::F32(2.0) },
    Setting { name: "m2SearchAdventureTask_UpdateTime", addr: 0xac929c, init: 0x861e24, default: Value::F32(0.5) },
    Setting { name: "m2Sensor_ViewSosRadius", addr: 0xacaab4, init: 0x862674, default: Value::Bool(false) },
    Setting { name: "m2ShopOn", addr: 0xa12e68, init: 0x859a44, default: Value::Bool(true) },
    Setting { name: "m2ShopVisible", addr: 0xa12e98, init: 0x859a94, default: Value::Bool(true) },
    Setting { name: "m2ShowBuildingConditionFailReason", addr: 0xabf340, init: 0x85e6a4, default: Value::Bool(false) },
    Setting { name: "m2ShowBuildingsSOSArea", addr: 0xabee3c, init: 0x85ddb4, default: Value::Bool(false) },
    Setting { name: "m2ShowBuildingValue", addr: 0xabf2ac, init: 0x85e594, default: Value::Bool(false) },
    Setting { name: "m2ShowDebugBSPF", addr: 0xad0b60, init: 0x870794, default: Value::Bool(false) },
    Setting { name: "m2ShowGameStatisticDebugInfo", addr: 0xad084c, init: 0x86e3a4, default: Value::Bool(false) },
    Setting { name: "m2ShowImpassableAreas", addr: 0xac5100, init: 0x860724, default: Value::Bool(false) },
    Setting { name: "m2ShowInfo_OrderFlags", addr: 0xacc428, init: 0x86ace4, default: Value::Bool(false) },
    Setting { name: "m2ShowInfo_Parts", addr: 0xabf064, init: 0x85e0a4, default: Value::Bool(false) },
    Setting { name: "m2ShowLogicalFogMap", addr: 0xac0584, init: 0x85eff4, default: Value::Bool(false) },
    Setting { name: "m2ShowRandomizerRadius", addr: 0xa0e93c, init: 0x855ed4, default: Value::Bool(false) },
    Setting { name: "m2ShowRandomizerTrajectory", addr: 0xa0e96c, init: 0x855f24, default: Value::Bool(false) },
    Setting { name: "m2ShowRandomizibleObjects", addr: 0xa0e90c, init: 0x855e84, default: Value::Bool(true) },
    Setting { name: "m2ShowSuperRandomizerRadius", addr: 0xa0e99c, init: 0x855f74, default: Value::Bool(false) },
    Setting { name: "m2ShowTempleZoneMinimalDistanceToCastle", addr: 0xa0ebac, init: 0x8562e4, default: Value::Bool(false) },
    Setting { name: "m2ShowZoneRandomizerRadius", addr: 0xa0e9cc, init: 0x855fc4, default: Value::Bool(false) },
    Setting { name: "m2SleepTask_SleepTime", addr: 0xac9a44, init: 0x861f04, default: Value::F32(10.0) },
    Setting { name: "m2SleepTask_StandTime", addr: 0xac9a14, init: 0x861eb4, default: Value::F32(2.0) },
    Setting { name: "m2SpecialBuildingZoneWidening", addr: 0xabf370, init: 0x85e6f4, default: Value::F32(1.0) },
    Setting { name: "m2StatueAllure", addr: 0xabf098, init: 0x85e0f4, default: Value::F32(1.2) },
    Setting { name: "m2SuperRandomizerFarRadius", addr: 0xa0eaec, init: 0x8561a4, default: Value::F32(1.0) },
    Setting { name: "m2SuperRandomizerMaxValue", addr: 0xa0ea8c, init: 0x856104, default: Value::I32(1) },
    Setting { name: "m2SuperRandomizerMinValue", addr: 0xa0ea5c, init: 0x8560b4, default: Value::I32(1) },
    Setting { name: "m2SuperRandomizerNearRadius", addr: 0xa0eabc, init: 0x856154, default: Value::F32(1.0) },
    Setting { name: "m2TargetManager_maxHeroLevel", addr: 0xabf13c, init: 0x85e204, default: Value::I32(20) },
    Setting { name: "m2TemplesObserver_SpawnDelay", addr: 0xad06d4, init: 0x86e0a4, default: Value::F32(10.0) },
    Setting { name: "m2TemplesObserver_SpawnTime", addr: 0xad06a4, init: 0x86e054, default: Value::F32(5.0) },
    Setting { name: "m2TempleZoneMinimalDistanceToCastle", addr: 0xa0eb7c, init: 0x856294, default: Value::F32(60.0) },
    Setting { name: "m2TradepostsObserver_SpawnDelay", addr: 0xad063c, init: 0x86dfc4, default: Value::F32(10.0) },
    Setting { name: "m2TradepostsObserver_SpawnTime", addr: 0xad060c, init: 0x86df74, default: Value::F32(5.0) },
    Setting { name: "m2UISelectionSize", addr: 0xacb920, init: 0x869094, default: Value::I32(7) },
    Setting { name: "m2UndergoTreatmentTask_PercentHealth", addr: 0xac9c8c, init: 0x862214, default: Value::F32(80.0) },
    Setting { name: "m2Unit_DisappearanceTimeInBuilding", addr: 0xabf1b4, init: 0x85e2a4, default: Value::F32(1.0) },
    Setting { name: "m2Unit_ViewRadius", addr: 0xac502c, init: 0x85fb94, default: Value::Bool(false) },
    Setting { name: "m2UnitDeath_ResurrectHealth", addr: 0xacb480, init: 0x864904, default: Value::F32(80.0) },
    Setting { name: "m2UnitDeath_ResurrectMana", addr: 0xacb450, init: 0x8648b4, default: Value::F32(80.0) },
    Setting { name: "m2UnitUpgradeDelay", addr: 0xacba5c, init: 0x869784, default: Value::F32(1.0) },
    Setting { name: "m2UpgradeCostCoefficient_1", addr: 0xabfad4, init: 0x85ede4, default: Value::F32(0.5) },
    Setting { name: "m2UpgradeCostCoefficient_2", addr: 0xabfb04, init: 0x85ee34, default: Value::F32(0.5) },
    Setting { name: "m2UseBuildingMovement_MaxVisibility", addr: 0xabf214, init: 0x85e344, default: Value::F32(1.0) },
    Setting { name: "m2UseBuildingMovement_MinVisibility", addr: 0xabf1e4, init: 0x85e2f4, default: Value::F32(0.0) },
    Setting { name: "m2WaypointBoldTask_ExternalRadius", addr: 0xac9f94, init: 0x862494, default: Value::F32(20.0) },
    Setting { name: "m2WaypointBoldTask_InternalRadius", addr: 0xac9fc4, init: 0x8624e4, default: Value::F32(15.0) },
    Setting { name: "m2WaypointBoldTask_UpdateTime", addr: 0xac9f64, init: 0x862444, default: Value::F32(1.0) },
    Setting { name: "m2ZonesRandomizerFarRadius", addr: 0xa0eb4c, init: 0x856244, default: Value::F32(1.0) },
    Setting { name: "m2ZonesRandomizerNearRadius", addr: 0xa0eb1c, init: 0x8561f4, default: Value::F32(1.0) },
    Setting { name: "mainMenuIdleVideoPeriod", addr: 0xac0630, init: 0x85f214, default: Value::I32(180) },
    Setting { name: "playStartupVideo", addr: 0xac0600, init: 0x85f1c4, default: Value::Bool(true) },
];

/// Look up a setting by name (case-insensitive, as the console does [I]).
pub fn setting(name: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|s| s.name.eq_ignore_ascii_case(name))
}

/// Settings after defaults and console scripts.
#[derive(Debug, Clone)]
pub struct Settings {
    values: Vec<Value>,
    /// Lines naming something not in [`SETTINGS`]: name, then the tokens.
    pub other: Vec<(String, Vec<String>)>,
    index: HashMap<String, usize>,
}

impl Default for Settings {
    fn default() -> Self {
        Self::defaults()
    }
}

impl Settings {
    /// The compiled-in defaults.
    pub fn defaults() -> Self {
        let index = SETTINGS.iter().enumerate().map(|(i, s)| (s.name.to_ascii_lowercase(), i)).collect();
        Settings { values: SETTINGS.iter().map(|s| s.default).collect(), other: Vec::new(), index }
    }

    /// Defaults plus the shipped start-up scripts: `startup.con` then
    /// `m2startup.con` [I order], following their `exec "name"` lines
    /// (`interface/cs/<name>.con`). Missing scripts are skipped.
    pub fn shipped(vfs: &m2_vfs::Vfs) -> Self {
        let mut s = Self::defaults();
        for root in ["startup", "m2startup"] {
            s.run_script(vfs, root, 0);
        }
        s
    }

    fn run_script(&mut self, vfs: &m2_vfs::Vfs, name: &str, depth: u32) {
        if depth > 8 {
            return;
        }
        let path = format!("interface/cs/{}.con", name.to_ascii_lowercase());
        let Ok(bytes) = vfs.read(&path) else { return };
        let text: String = bytes.iter().map(|&b| b as char).collect();
        for exec in self.apply_con(&text) {
            self.run_script(vfs, &exec, depth + 1);
        }
    }

    /// Apply console script text: `name value...` per line, `;` starts a
    /// comment. Returns the scripts named by `exec "name"` lines, in order.
    /// Floats are parsed as f64 and stored as f32; ints and bools take an
    /// integer (bools also `true`/`false`).
    pub fn apply_con(&mut self, text: &str) -> Vec<String> {
        let mut execs = Vec::new();
        for line in text.lines() {
            let line = line.split(';').next().unwrap_or("").trim();
            let mut toks = line.split_whitespace();
            let Some(name) = toks.next() else { continue };
            let rest: Vec<String> = toks.map(|t| t.trim_matches('"').to_string()).collect();
            if name.eq_ignore_ascii_case("exec") {
                if let Some(f) = rest.first() {
                    execs.push(f.clone());
                }
                continue;
            }
            match self.index.get(&name.to_ascii_lowercase()) {
                Some(&i) if rest.len() == 1 => {
                    if let Some(v) = parse(self.values[i], &rest[0]) {
                        self.values[i] = v;
                    }
                }
                _ => self.other.push((name.to_string(), rest)),
            }
        }
        execs
    }

    /// The current value of a setting; None for an unknown name.
    pub fn get(&self, name: &str) -> Option<Value> {
        self.index.get(&name.to_ascii_lowercase()).map(|&i| self.values[i])
    }

    /// Set a value (as the console would); false for an unknown name.
    pub fn set(&mut self, name: &str, v: Value) -> bool {
        match self.index.get(&name.to_ascii_lowercase()) {
            Some(&i) => {
                self.values[i] = v;
                true
            }
            None => false,
        }
    }

    /// A float setting. Panics on an unknown name or another type: callers
    /// name settings from [`SETTINGS`].
    pub fn f32(&self, name: &str) -> f32 {
        match self.get(name) {
            Some(Value::F32(v)) => v,
            other => panic!("{name}: not a float setting ({other:?})"),
        }
    }

    /// An int setting (panics like [`Settings::f32`]).
    pub fn i32(&self, name: &str) -> i32 {
        match self.get(name) {
            Some(Value::I32(v)) => v,
            other => panic!("{name}: not an int setting ({other:?})"),
        }
    }

    /// A bool setting (panics like [`Settings::f32`]).
    pub fn bool(&self, name: &str) -> bool {
        match self.get(name) {
            Some(Value::Bool(v)) => v,
            other => panic!("{name}: not a bool setting ({other:?})"),
        }
    }
}

fn parse(kind: Value, tok: &str) -> Option<Value> {
    match kind {
        Value::F32(_) => tok.parse::<f64>().ok().map(|v| Value::F32(m2_sim::num::st(v))),
        Value::I32(_) => tok.parse::<i64>().ok().map(|v| Value::I32(v as i32)),
        Value::Bool(_) => match tok {
            "true" => Some(Value::Bool(true)),
            "false" => Some(Value::Bool(false)),
            _ => tok.parse::<i64>().ok().map(|v| Value::Bool(v != 0)),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table() {
        assert_eq!(SETTINGS.len(), 189);
        assert_eq!(SETTINGS.iter().filter(|s| s.name.starts_with("m2")).count(), 166);
        let s = setting("m2LongDay").unwrap();
        assert_eq!((s.addr, s.default), (0xad08f8, Value::F32(20.0)));
        assert_eq!(setting("m2behaviour_updateperiod").unwrap().addr, 0xabed1c);
        assert_eq!(setting("m2PursueTask_DumpInfo").unwrap().default, Value::I32(-1));
        assert_eq!(setting("m2AIFix1").unwrap().default, Value::Bool(true));
        // Counts by type_info: float 0x9afc68, bool 0x9af180, int 0x9af18c.
        let count = |f: fn(&Value) -> bool| SETTINGS.iter().filter(|s| f(&s.default)).count();
        assert_eq!(count(|v| matches!(v, Value::F32(_))), 113);
        assert_eq!(count(|v| matches!(v, Value::Bool(_))), 51);
        assert_eq!(count(|v| matches!(v, Value::I32(_))), 25);
        // The initializers lie in 0x855cd4..=0x872774, one per row.
        let mut inits: Vec<u32> = SETTINGS.iter().map(|s| s.init).collect();
        inits.sort();
        inits.dedup();
        assert_eq!(inits.len(), 189);
        assert!(inits[0] == 0x855cd4 && inits[188] == 0x872774);
        // Sorted, unique.
        for w in SETTINGS.windows(2) {
            assert!(w[0].name.to_ascii_lowercase() < w[1].name.to_ascii_lowercase());
        }
    }

    #[test]
    fn con_lines() {
        let mut s = Settings::defaults();
        let ex = s.apply_con("m2LongDay\t\t45 ; day length\n\nexec \"camera\"\nm2AIFix1 0\nm2MagicPanelColor 50 50 50 155 0\nm2Health_MinPercent 33.333\n");
        assert_eq!(ex, vec!["camera".to_string()]);
        assert_eq!(s.f32("m2LongDay"), 45.0);
        assert!(!s.bool("m2AIFix1"));
        assert_eq!(s.f32("m2Health_MinPercent"), 33.333f32);
        assert_eq!(s.other.len(), 1);
    }

    #[test]
    fn shipped_values() {
        let Some(vfs) = super::super::install::vfs() else { return };
        let s = Settings::shipped(&vfs);
        let f = |n| s.f32(n);
        assert_eq!(f("m2LongDay"), 45.0);
        assert_eq!(f("m2LevelUpSpeed"), 6.0);
        assert_eq!(f("m2Repair_Speed"), 45.0);
        assert_eq!(f("m2Radius_PresentPrize"), 17.0);
        assert_eq!(f("m2PurchaseMovement_BuyingTime"), 7.0);
        assert_eq!(f("m2Mana_MinPercent"), 33.333f32);
        assert_eq!(s.i32("m2ProtectFlag_ActivePeriod"), 5);
        assert_eq!(s.i32("m2FearFlag_ActivePeriod"), 10);
        // Untouched by the scripts.
        assert_eq!(f("m2Behaviour_UpdatePeriod"), 0.1);
        // Every script line naming a gameplay setting matched the table; the
        // rest are the vector, string and network settings.
        let mut other: Vec<&str> = s.other.iter().map(|(n, _)| n.as_str()).filter(|n| n.starts_with("m2")).collect();
        other.sort();
        other.dedup();
        for n in &other {
            assert!(setting(n).is_none(), "{n}");
        }
        assert!(other.contains(&"m2TimeBetweenQuantCommands"));
    }
}
