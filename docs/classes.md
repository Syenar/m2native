# Majesty2.exe class inventory

Class names from the RTTI type descriptors in Majesty2.exe, grouped by
namespace. Classes and structs (MSVC `.?AV...@@` and `.?AU...@@`) are listed by
name. Enums (`.?AW4...@@`, 65 of them) are listed as `4Name`. Templates and
classes local to a function (3) are left out. It lists what the native game
code is made of, and is the map for tracing the simulation (M4) with REA.

REA evidence: the names are the `<Class>::RTTI_Type_Descriptor` symbols that
REA (Ghidra 12.2) reports for Majesty2.exe, MCP `list_names`
ev_b16760060ca39eb3f2e049122036847061f0d44caa14bfaf5373a571d5c11ff2 (2,983
type descriptors; 2,076 after leaving out templates, function-local classes and
the 4 basic types). Every name below is one of them, and every one of them is
below. The decorated names are also in the REA string inventory, MCP
`list_strings` ev_ac522c6693ad350a6b396bd7891b1ed6f08441792a0068deccde294db24ce372.
An earlier version came from a script (`tools/rtti.ts`) that read the file
directly; that is not REA evidence. It had misread the back-reference in
`.?AVDiplomacy@0Game@@` as a namespace `0Game`; REA names it
`Game::Diplomacy::Diplomacy`.

## Game::TriggerSystem (369)

`4AITaskType`, `4AnnihilatedEntityType`, `4ObserveType`, `4SC_AttackType`, `4SC_BuildingUpgradeType`, `4SC_CastSpellType`, `4SC_ChangeFractionType`, `4SC_CheckAIType`, `4SC_CheckLevelType`, `4SC_DeleteType`, `4SC_ExperienceType`, `4SC_FlagExistMode`, `4SC_FlagType`, `4SC_FogOfWarType`, `4SC_GoSafetyBuildingType`, `4SC_InventionExistType`, `4SC_LOCK_GUI_TYPE`, `4SC_LinkFxMode`, `4SC_LinkFxType`, `4SC_LinkZoneType`, `4SC_LinkedTrajectoryTriggerType`, `4SC_MakeGuardPointType`, `4SC_PerkExistType`, `4SC_PlayMusicType`, `4SC_PocketType`, `4SC_ProtectType`, `4SC_REGAL_ARTEFACT_WORK_MODE`, `4SC_SetSpawnProgramType`, `4SC_SpawnerState`, `4SC_UnitActionModeType`, `4SC_UnitActionType`, `4SC_UnitArtefactModeType`, `4SC_UnitArtefactType`, `4SC_UnitElixirModeType`, `4SC_UnitElixirType`, `4SC_UnitHealthLockType`, `4SC_UnitHelthLockMode`, `4SC_UnitPerkModeType`, `4SC_UnitPerkType`, `4SC_UpdateBehaviourType`, `4SC_UpdateSpawnerType`, `4SC_WaypointType`, `4SpawnerCommandType`, `AIChecker`, `AgressiveTaskChecker`, `AllTagAnnihilationObserver`, `BuildingAnnihilationObserver`, `BuildingSpawnerCommand`, `EntityAnnihilationObserver`, `EntityArrivalObserver`, `EntityNameArrivalObserver`, `EntityNameExtenderArrivalObserver`, `EntityTagArrivalObserver`, `ExcludeItem`, `FXSpawner`, `IncludeItem`, `LairSpawnerCommand`, `LockGUITrigger`, `NameAnnihilationObserver`, `PlayerUnitArrivalObserver`, `ProtectTaskChecker`, `RandomZoneSpawnerCommand`, `SC_AnnihilationCondition`, `SC_Arrival`, `SC_Attack`, `SC_Attack_Raw`, `SC_Attack_Tag`, `SC_Attack_Zone`, `SC_Autolaunch`, `SC_CastSpell`, `SC_ChangeFraction`, `SC_ChangeFractionName`, `SC_ChangeFractionRaw`, `SC_ChangeFractionTag`, `SC_ChangeKingdomsDiplomacy`, `SC_ChangePlayerGold`, `SC_ChangePlayerGold2`, `SC_CheckAITask`, `SC_CheckAITaskTypeAllTag`, `SC_CheckAITaskTypeAnyTag`, `SC_CheckCityValueParams`, `SC_CheckHealth`, `SC_CheckLevelTypeName`, `SC_CheckLevelTypeRaw`, `SC_CheckLevelTypeTag`, `SC_CheckUnitLevel`, `SC_CheckUpgrade`, `SC_CheckUpgradeTypeClass`, `SC_CheckUpgradeTypeTag`, `SC_Counter`, `SC_DaysDelay`, `SC_DeleteEntity`, `SC_DeleteEntityTypeClass`, `SC_DeleteEntityTypeName`, `SC_DeleteEntityTypeScript`, `SC_DeleteEntityTypeTag`, `SC_Eperience`, `SC_ExperienceTypeClass`, `SC_ExperienceTypeName`, `SC_ExperienceTypeTag`, `SC_ExperienceTypeZone`, `SC_FlagExist`, `SC_FlagExistRaw`, `SC_FlagExistTag`, `SC_FlagExistZone`, `SC_FogOfWar`, `SC_FogTypeName`, `SC_FogTypeScript`, `SC_FogTypeTag`, `SC_FogTypeZones`, `SC_GoSafetyBuilding`, `SC_GoSafetyBuildingTypeName`, `SC_GoSafetyBuildingTypeTag`, `SC_GoSafetyBuildingTypeZone`, `SC_HealthLock`, `SC_InventionExist`, `SC_InventionExistRaw`, `SC_InventionExistTag`, `SC_LinkFx`, `SC_LinkFxTypeRaw`, `SC_LinkFxTypeScript`, `SC_LinkFxTypeTag`, `SC_LinkZone`, `SC_LinkZoneTypeName`, `SC_LinkZoneTypeTag`, `SC_LinkedCameraTrajectory`, `SC_LocalizeMessageText`, `SC_LocalizeText`, `SC_LoseMission`, `SC_MakeGuardPoint`, `SC_MakeGuardPointName`, `SC_MakeGuardPointTag`, `SC_MessageBox`, `SC_PalyerSpellCasted`, `SC_PerkExist`, `SC_PerkExistAllTag`, `SC_PerkExistAnyTag`, `SC_PerkExistZone`, `SC_PlayAmbient`, `SC_PlayCSS`, `SC_PlayMusic`, `SC_Play_ActionMusic_Params`, `SC_Play_FallbackMusic_Params`, `SC_PlayerRegalArtefact`, `SC_PlayerSpellCastedParams`, `SC_Pocket`, `SC_PocketTypeClass`, `SC_PocketTypeName`, `SC_PocketTypeTag`, `SC_Protect`, `SC_Protect_Raw`, `SC_Protect_Tag`, `SC_QuestComplete`, `SC_SetGameSpeed`, `SC_SetProg_Name`, `SC_SetProg_Raw`, `SC_SetProg_Tag`, `SC_SetRndProg_Name`, `SC_SetRndProg_Raw`, `SC_SetRndProg_Tag`, `SC_SetRndSpawnProg`, `SC_SetSpawnProg`, `SC_ShowAdvosor`, `SC_Spawn`, `SC_SpellCastTypeName`, `SC_SpellCastTypeScript`, `SC_SpellCastTypeTag`, `SC_SpellCastTypeZones`, `SC_TrajectoryTypeRaw`, `SC_TrajectoryTypeScript`, `SC_TrajectoryTypeTag`, `SC_TriggerComplete`, `SC_TypeBase`, `SC_UnitAction`, `SC_UnitActionTypeClass`, `SC_UnitActionTypeName`, `SC_UnitActionTypeTag`, `SC_UnitActionTypeZone`, `SC_UnitArtefact`, `SC_UnitArtefactTypeClass`, `SC_UnitArtefactTypeName`, `SC_UnitArtefactTypeTag`, `SC_UnitArtefactTypeZone`, `SC_UnitElixir`, `SC_UnitElixirTypeClass`, `SC_UnitElixirTypeTag`, `SC_UnitHealthLockTypeClass`, `SC_UnitHealthLockTypeName`, `SC_UnitHealthLockTypeTag`, `SC_UnitHealthLockTypeZone`, `SC_UnitPerk`, `SC_UnitPerkTypeClass`, `SC_UnitPerkTypeName`, `SC_UnitPerkTypeTag`, `SC_UnitPerkTypeZone`, `SC_UpdateBehaviour`, `SC_UpdateBehaviourTypeClass`, `SC_UpdateBehaviourTypeName`, `SC_UpdateBehaviourTypeTag`, `SC_UpdateSpawner`, `SC_UpdateSpawnerTypeName`, `SC_UpdateSpawnerTypeRaw`, `SC_UpdateSpawnerTypeTag`, `SC_UpdateTrigger`, `SC_Waypoint`, `SC_WaypointTypeName`, `SC_WaypointTypeRaw`, `SC_WaypointTypeScript`, `SC_WaypointTypeTag`, `SC_WinMission`, `SC_unitElixirTypeScript`, `ST_Building_Exist`, `ST_CheckCityValue`, `ST_CheckGoldParams`, `ST_CheckPlayerGold`, `ST_Random`, `ST_RandomParams`, `ST_Randomization`, `ST_TagsCount`, `ST_TagsCountParams`, `ST_TestTerm`, `SelectingEngineItem`, `SelectionGatherer`, `SelectionGathererAmount`, `SelectionGathererKingdom`, `SelectionGathererLevel`, `SelectionGathererRaw`, `SelectionGathererTag`, `SelectionGathererZone`, `SelectionGatherers`, `SleepTaskChecker`, `SpawnerCommand`, `TagAnnihilationObserver`, `TriggerParamBaseExtender`, `UnitAnnihilationObserver`, `ZoneSpawnerCommand`, `eASE_StepSelect`, `eAtomDayDelay`, `eAtom_Lose_mission`, `eAtom_Message_Box`, `eAtom_SC_AllTagAnnihilation`, `eAtom_SC_Annihilation`, `eAtom_SC_Autolaunch`, `eAtom_SC_Change_pl_gold`, `eAtom_SC_ConcreteEntityObserver`, `eAtom_SC_NameAnnihilation`, `eAtom_SC_NamedEntityObserver`, `eAtom_SC_PlayerUnitEntityObserver`, `eAtom_SC_QuestComplete`, `eAtom_SC_Regal_Artefact`, `eAtom_SC_SpawnFX`, `eAtom_SC_SpawnInBuilding`, `eAtom_SC_SpawnInLair`, `eAtom_SC_SpawnInRandomZone`, `eAtom_SC_SpawnInZone`, `eAtom_SC_TagAnnihilation`, `eAtom_SC_TaggedEntityObserver`, `eAtom_SC_TriggerComplete`, `eAtom_SC_change_kingdoms_diplomacy`, `eAtom_SC_check_health`, `eAtom_ST_Building_Exist`, `eAtom_ST_Building_Exist_v2`, `eAtom_Update_trigger`, `eAtom_Win_Mission`, `eAtom_is_mission_started`, `eAtom_is_randomization_started`, `eAtom_sc_attack_raw`, `eAtom_sc_attack_tag`, `eAtom_sc_attack_zone`, `eAtom_sc_building_upgrade_class`, `eAtom_sc_building_upgrade_tag`, `eAtom_sc_cast_name`, `eAtom_sc_cast_script`, `eAtom_sc_cast_tag`, `eAtom_sc_cast_zones`, `eAtom_sc_chack_city_value`, `eAtom_sc_change_fraction_name`, `eAtom_sc_change_fraction_raw`, `eAtom_sc_change_fraction_tag`, `eAtom_sc_check_ai_task_all_tag`, `eAtom_sc_check_ai_task_any_tag`, `eAtom_sc_check_level_name`, `eAtom_sc_check_level_raw`, `eAtom_sc_check_level_tag`, `eAtom_sc_delete_entity_class`, `eAtom_sc_delete_entity_name`, `eAtom_sc_delete_entity_script`, `eAtom_sc_delete_entity_tag`, `eAtom_sc_everyday_behaviour_class`, `eAtom_sc_everyday_behaviour_name`, `eAtom_sc_everyday_behaviour_tag`, `eAtom_sc_experience_class`, `eAtom_sc_experience_name`, `eAtom_sc_experience_tag`, `eAtom_sc_experience_zone`, `eAtom_sc_flag_exist_raw`, `eAtom_sc_flag_exist_tag`, `eAtom_sc_flag_exist_zone`, `eAtom_sc_fog_name`, `eAtom_sc_fog_script`, `eAtom_sc_fog_tag`, `eAtom_sc_fog_zones`, `eAtom_sc_go_safety_building_name`, `eAtom_sc_go_safety_building_tag`, `eAtom_sc_go_safety_building_zone`, `eAtom_sc_guard_point_name`, `eAtom_sc_guard_point_tag`, `eAtom_sc_invention_exist_raw`, `eAtom_sc_invention_exist_tag`, `eAtom_sc_link_fx_raw`, `eAtom_sc_link_fx_script`, `eAtom_sc_link_fx_tag`, `eAtom_sc_linked_camera_trajectory_raw`, `eAtom_sc_linked_camera_trajectory_script`, `eAtom_sc_linked_camera_trajectory_tag`, `eAtom_sc_lock_gui_item`, `eAtom_sc_perk_exist_all_tag`, `eAtom_sc_perk_exist_any_tag`, `eAtom_sc_perk_exist_zone`, `eAtom_sc_play_action_music`, `eAtom_sc_play_ambient_music`, `eAtom_sc_play_css`, `eAtom_sc_play_fallback_music`, `eAtom_sc_player_spell_casted_cls`, `eAtom_sc_pocket_name`, `eAtom_sc_pocket_tag`, `eAtom_sc_pocket_zone`, `eAtom_sc_protect_raw`, `eAtom_sc_protect_tag`, `eAtom_sc_set_game_speed`, `eAtom_sc_set_rnd_spawn_prog_name`, `eAtom_sc_set_rnd_spawn_prog_raw`, `eAtom_sc_set_rnd_spawn_prog_tag`, `eAtom_sc_set_spawn_prog_name`, `eAtom_sc_set_spawn_prog_raw`, `eAtom_sc_set_spawn_prog_tag`, `eAtom_sc_unit_action_class`, `eAtom_sc_unit_action_name`, `eAtom_sc_unit_action_tag`, `eAtom_sc_unit_action_zone`, `eAtom_sc_unit_artefact_class`, `eAtom_sc_unit_artefact_name`, `eAtom_sc_unit_artefact_tag`, `eAtom_sc_unit_artefact_zone`, `eAtom_sc_unit_elixir_class`, `eAtom_sc_unit_elixir_script`, `eAtom_sc_unit_elixir_tag`, `eAtom_sc_unit_health_lock_class`, `eAtom_sc_unit_health_lock_name`, `eAtom_sc_unit_health_lock_tag`, `eAtom_sc_unit_health_lock_zone`, `eAtom_sc_unit_perk_class`, `eAtom_sc_unit_perk_name`, `eAtom_sc_unit_perk_tag`, `eAtom_sc_unit_perk_zone`, `eAtom_sc_update_spawner_name`, `eAtom_sc_update_spawner_raw`, `eAtom_sc_update_spawner_tag`, `eAtom_sc_waypoint_name`, `eAtom_sc_waypoint_raw`, `eAtom_sc_waypoint_script`, `eAtom_sc_waypoint_tag`, `eAtom_sc_zone_name`, `eAtom_sc_zone_tag`, `eAtom_show_advisor`, `eAtom_st_check_player_gold`, `eAtom_st_random`, `eAtom_st_tags_count`, `eLocalizeBox`

## Game::Ui (364)

`4HealthBarsViewMode`, `ActivateBuildSpellAction`, `ActivateMTowerAction`, `AddPartyMemberAction`, `AddPartyMemberUserAction`, `AdvisorPanelClick`, `AftermathWindow`, `AftermathWindowDoneLevel`, `AftermathWindowReplyLevel`, `ApprovePartyAction`, `ApprovePartyUserAction`, `BackAction`, `BackToMainMenu`, `BackToMainMenuAction`, `BasicWindow`, `BeginArtefactCastAction`, `BeginSpellCastAction`, `BriefingWindow`, `BuildInZoneAction`, `BuildRewardsClickAction`, `BuildSpellAction`, `BuildTTXClickAction`, `BuildUpgradeAction`, `BuildVisitorClickAction`, `BuildingControl`, `BuildingUserAction`, `BuyTmpActionUserAction`, `CampaignSelectWindow`, `CampaignWindow`, `CancelMultiplayerGameAction`, `CastleMenuBuildCancelAction`, `CastleMenuItemClickAction`, `ChatRoomCreationWindow`, `CheckActivateBuildSpellAction`, `CheckActivateMTowerAction`, `CheckAddPartyMemberAction`, `CheckApprovePartyAction`, `CheckBuildAvailableAction`, `CheckBuildInZoneAction`, `CheckBuildSpellAction`, `CheckBuildUpgradebleAction`, `CheckBuildUpgradebleActionSmithy`, `CheckDisbandPartyAction`, `CheckFlagHasTargetAction`, `CheckGatherPartyAction`, `CheckGraveyardResurrectAction`, `CheckHallOfLordsOpenLordListAction`, `CheckInventionAction`, `CheckMoneyAction`, `CheckRecruitAction`, `CheckRndAddPartyMemberAction`, `CheckUpgradeUnitAction`, `ClearPartyUserAction`, `ClientLoginWindow`, `Client_CancelSessionAction`, `Client_JoinSessionAction`, `CloseM2MsgBox`, `CommodityInfoWindow`, `CommodityInfo_Close`, `CommodityInfo_SetUsingVP`, `CommodityInfo_UsingVP`, `Control`, `ControlList_MouseEnter`, `ControlList_MouseExit`, `CreateChatRoomAction`, `CreateFlagAction`, `CreateSessionAction`, `CreditsWindow`, `CreditsWindow_Cancel`, `DeleteFlagAction`, `DeleteProductionRequestUserAction`, `DisbandPartyAction`, `DisbandPartyUserAction`, `DisbandSelectedPartyAction`, `DoSelectFlagDelayedEvent`, `EntityBuilding`, `EntityCardPanel`, `EntityCardPanel_Close`, `EntityCardPanel_Open`, `EntityCardPanel_ShowAction`, `EntityCardPanel_ShowBackpack`, `EntityCardPanel_ShowDescription`, `EntityCardPanel_ShowMerchandise`, `EntityCardPanel_ShowStatistics`, `EntityCardPanel_ShowTenants`, `EntityCardPanel_ShowVisitors`, `EntityFlag`, `EntityInfoPanel`, `EntityListPanel`, `EntityListPanel_EntityItemSelect`, `EntityListPanel_EntityMouseEnter`, `EntityListPanel_EntityMouseExit`, `EntityListPanel_PartyItemSelect`, `EntityListPanel_Show`, `EntityListPanel_ShowAllHero`, `EntityListPanel_ShowParty`, `EntityName`, `EntityUnit`, `EventFocusEntity`, `EventLogDestroyEntity`, `EventLogPanel`, `EventLogPanel_ItemSelect`, `ExitGameAction`, `Fake_ProductionGUIExtender`, `FlagControl`, `FlagListPanel`, `FlagListPanel_Close`, `FocusCameraOnSelectionAction`, `FocusOnFlagTargetAction`, `FractionItemClickAction`, `GUIActionHint`, `GUIInventaryHint`, `GUIMagicPanel`, `GUIPerkHint`, `GUIProductionPrerequisite`, `GUIStandartHint`, `GamePauser`, `GameSpeedSwitcher`, `GatherPartyAction`, `GatherPartyUserAction`, `GraveyardClose`, `GraveyardPanel`, `GraveyardResurrectAction`, `GraveyardResurrectHero`, `GraveyardSelectItem`, `GraveyardSortByCost`, `GraveyardSortByRawId`, `HallOfLordsOpenLordListAction`, `HideCompleteQuestsAction`, `HideFailedQuestsAction`, `HintPanel`, `IEntityHintSubscriber`, `IEventLogAction`, `IGUIHintSubscriber`, `IMainWindow`, `IZoneHintSubscriber`, `IncreaseFlagRewardAction`, `IngameChatPanel`, `IngameChat_Close`, `IngameChat_SendMessage`, `IngameLoadMissionAction`, `IngameMenuWindow`, `IngameOpenOptionsAction`, `IngameSaveMissionAction`, `InternetStatisticsWindow`, `InternetStatistics_Close`, `InternetStatistics_Open`, `Internet_CancelConnect`, `Internet_ConnectGameSpy`, `Internet_RegistrateGameSpy`, `Internet_VisitGameSpy`, `InventAction`, `InventUserAction`, `JoinSessionAction`, `KickPlayer`, `KickWaitPlayer`, `LeaveLobbyAction`, `LoadDlgDeleteSelectedGameAction`, `LoadDlgItemSelectedAction`, `LoadDlgLoadSelectedGameAction`, `LoadingScreenWindow`, `LobbyCreateModeAction`, `LobbySelectModeAction`, `LogicNewCampaing`, `LoginInternetWindow`, `LordsListSelectItem`, `LordsPanelClose`, `LordsTransferWindow`, `LordsTransferWindowBack`, `LordsTransferWindowClose`, `LordsTransferWindowListItemClick`, `LordsTransferWindowListItemDbClick`, `LordsTransferWindowProcessBack`, `LordsTransferWindowProcessClose`, `LordsTransferWindowRename`, `LordsTransferWindowTransfer`, `LordsTransferWindowUnlord`, `M2MessageBox`, `MagicPanel`, `MagicPanel_PlaySound`, `MainGameWindow`, `MainMenuWindow`, `MakeUpgradeAction`, `MissionInfoSaver`, `MissionLoadBackAction`, `MissionLoadWindow`, `MissionRestartAction`, `MissionSaveLoadBaseWindow`, `MissionSaveWindow`, `MouseLocks`, `MultiplayerFractionWindow`, `MultiplayerLobbyWindow`, `MultiplayerMenuWindow`, `MultiplayerWindowBase`, `OnCreateNewProfile`, `OnExitGameAction`, `OnLoadDlgDeleteSelectedGameAction`, `OnOpenMainMenuAction`, `OnQuickSave`, `OnSaveDlgSaveGameAction`, `OnStartMultiplayerGameAction`, `OnStartNewCampaignAction`, `OpenCampaignLoadDlgAction`, `OpenCampaignMenuAction`, `OpenCampaignSelectWindowAction`, `OpenCampaignStrategicMapAction`, `OpenCreditsWindowAction`, `OpenIngameMenuAction`, `OpenLoadWindowAction`, `OpenMainMenuAction`, `OpenMultiplayerMenuAction`, `OpenOptionsWindowAction`, `OpenProfileWindowAction`, `OpenSelectedCampaignMissionAftermathAction`, `OpenSelectedCampaignMissionBriefingAction`, `OpenSelectedCampaignMissionInfoAction`, `OpenShop`, `OpenSingleMissionSelectAction`, `OptionsWindow`, `OptionsWindow_Accept`, `OptionsWindow_Cancel`, `OptionsWindow_EnvironmentVolumePreset`, `OptionsWindow_Game`, `OptionsWindow_HighVideoPreset`, `OptionsWindow_HotKeys`, `OptionsWindow_InterfaceVolumePreset`, `OptionsWindow_LowVideoPreset`, `OptionsWindow_MedVideoPreset`, `OptionsWindow_ResolutionSelectItem`, `OptionsWindow_SetDefaults`, `OptionsWindow_SfxVolumePreset`, `OptionsWindow_Sound`, `OptionsWindow_Video`, `OptionsWindow_VideoAdd`, `OptionsWindow_VoiceVolumePreset`, `PanelDragAction`, `PanelInfo_onPin`, `PartyControl`, `PartyLeaderIconLMBClick`, `PartyLeaderIconRMBClick`, `PartyPanelItemSelect`, `PartyPanel_Cancel`, `PartyPanel_Clear`, `PartyPanel_ListItemClick`, `PartyPanel_Ok`, `PartyPanel_Rnd`, `ProductionListItemDbClickAction`, `ProductionPanel`, `ProfileWindow`, `ProfilesWindow_Apply`, `ProfilesWindow_Cancel`, `ProfilesWindow_ClearLogin`, `ProfilesWindow_ClearLoginDlg`, `ProfilesWindow_CreateProfile`, `ProfilesWindow_DeleteProfile`, `ProfilesWindow_OnDeleteProfile`, `ProfilesWindow_SelectProfile`, `ProfilesWindow_ShopLogin`, `QuestSelectAction`, `QuestlogOpenAction`, `QuestlogWindow`, `RandomFillPartyUserAction`, `ReadyMultiplayerGameAction`, `RecruitControl`, `RecruitHeroAction`, `RecruitHeroUserAction`, `RemovePartyMemberUserAction`, `RenameEditKeyDownAction`, `ReplaceHealthBarMode`, `RessurectHeroUserAction`, `RndAddPartyMemberAction`, `SaveDlgEditOnSetFocus`, `SaveDlgSaveGameAction`, `SaveReminderDialog`, `SceneBars`, `ScreenList`, `ScreenListManager`, `SelectCampaignBackAction`, `SelectCampaignItemSelectedAction`, `SelectCampaignStartAction`, `SelectMPMissionAction`, `SelectMyCastleAction`, `SelectRaceHuman`, `SelectRaceMonster`, `SelectServerAction`, `SelectShop_1COnline`, `SelectShop_Cancel`, `SelectShop_SecondShop`, `SelectSingleBackAction`, `SelectSingleGameAction`, `SelectSingleMissionWindow`, `SelectedEntityMouseEnterAction`, `SelectedEntityMouseExitAction`, `SendChatMessageAction`, `ServerLoginWindow`, `Server_CancelSessionAction`, `Server_CreateSessionAction`, `SetFlagCostAction`, `ShopInterface`, `ShopLoginWindow`, `ShopLoginWindow_BackToMain`, `ShopLoginWindow_Cancel`, `ShopLoginWindow_CancelForce`, `ShopLoginWindow_ClearLogin`, `ShopLoginWindow_Connect`, `ShopLoginWindow_LoginChange`, `ShopLoginWindow_Open`, `ShopLoginWindow_Registrate`, `ShopLoginWindow_RememberPsw`, `ShopLoginWindow_ReplyConnect`, `ShopLoginWindow_VisitRegistrate`, `ShopLoginWindow_VisitRememberPsw`, `ShopMainWindow`, `ShopSelectWindow`, `ShopStatusTipWindow`, `Shop_ALL`, `Shop_Activate`, `Shop_AdditionContent`, `Shop_Buy`, `Shop_BuyMoney`, `Shop_Checkout`, `Shop_GotoBuyUrl`, `Shop_GotoBuyUrlDlg`, `Shop_Leave`, `Shop_Missions`, `Shop_OpenInfoDialog`, `Shop_Purchased`, `Shop_SelectItem`, `Shop_SetUsingVP`, `Shop_Shopingcart`, `Shop_Synchronize`, `Shop_UsingVP`, `Shop_VisitBuyMoney`, `SingleMenuBack`, `SingleMenuLoad`, `SingleMenuSelect`, `SingleMenu_ContinueGame`, `SingleMissionMenuWinow`, `SoundStopAction`, `SpellCastControl`, `SpellCastUserAction`, `StartGameProcess`, `StartGameSpyAction`, `StartLANAction`, `StartMultiplayerGameAction`, `StartNewCampaignAction`, `StartSelectedCampaignMissionAction`, `StartSingleGameAction`, `StdMessagesQueue`, `StrategicMapWindow`, `SummonSelectedLord`, `SysWaitCancelAction`, `SysWaitWindow`, `TestAction`, `ToggleGamePauseAction`, `TogglePlayerTypeAction`, `UpdateServerListAction`, `UpgradeUnitAction`, `UpgradeUnitActionUserAction`, `Video`, `VideoPlayList`, `WaitingPlayersWindow`, `ZoneName`, `eDefaultSceneIODetector`

## Game (286)

`4ElixirType`, `4SC_Quest_CounterType`, `4SC_Quest_TypeState`, `4ScriptCounterType`, `AISpawnExecutor`, `Ability`, `AfterMatchMultiplayerManager`, `AfterMatchUserAction`, `Application`, `ApplyResolutionMode`, `Armour`, `ArmourCollection`, `Artefact`, `AtomClassCounter`, `AtomDaysCounter`, `AtomRawCounter`, `AtomTagsCounter`, `AttackEntityDefaultAITask`, `AttackInZoneDefaultAITask`, `Attacker`, `AudibleProperty`, `AutofogZoneManagerBar`, `AutofogZones`, `BlackOut`, `Bottle`, `BottleEditor`, `BottleWrap`, `BottlesCollection`, `BuildAreaStorage`, `BuildGround`, `Building`, `BuildingCondition`, `BuildingCondition_AllowedZone`, `BuildingCondition_CheckSpecialZone`, `BuildingCondition_EnoughtMoney`, `BuildingCondition_FogOfWar`, `BuildingCondition_FreeFromBigObjects`, `BuildingCondition_FreeFromOtherBuilding`, `BuildingCondition_FreeFromSewers`, `BuildingCondition_FreeFromUnits`, `BuildingConstructor`, `BuildingCountPrerequisity`, `BuildingDeath`, `BuildingLevelSpawnProgramPrerequsity`, `BuildingLogic`, `BuildingObserver`, `BuildingPiece`, `BuildingPrerequsity`, `BuildingSpawnEffect`, `BuildingSpawnEffect_DonkeyKiller`, `BuildingSpawnEffect_EntityPreparer`, `BuildingSpawnEffect_WoodCutter`, `BuildingSpawnEffects`, `BuildingSpawnPlaceFinder`, `BuildingSpawnPlaceFinderCallbackInterface`, `BuildingUpgradeLimitation`, `CSSDataBase`, `CSSManager`, `Callback`, `CameraSerializer`, `CameraStructure`, `CancelResolutionMode`, `ChangeFlagDefCostUserAction`, `ChangeMinCollectMoneyUserAction`, `ChangeMinDutyMoneyUserAction`, `CheckFakeShopResourcePurchased`, `CitizenOptions`, `CitySpawnProgramExecutor`, `CityValueSpawnProgramPrerequsity`, `ClassScriptCounter`, `ConsoleLogger`, `Cost`, `DDAFunctionsHelper`, `DaysCounter`, `DaysScriptCounter`, `DeadHeroesPrerequsity`, `Death`, `DefCostsAccesor`, `DefaultAITask`, `DefaultSceneLoad`, `DelayedUnitUpgrade`, `DummyImplementation`, `EffectorParams`, `EffectorParamsAccess`, `Elixir`, `EmptyDefaultAITask`, `Enchant`, `EntityClasses`, `EntityDebugInfo`, `EntityListSortByRawId`, `EntityNationality`, `EntityOpacityHelper`, `EntityPrimeCost`, `EntityQuestBanner`, `EntitySpawner`, `FXAttachment`, `FogManager`, `FogOfWar`, `FogOfWarOpener`, `FogVisor`, `FogZones`, `ForcePoints`, `GUICursor`, `GUILocalizer`, `GUI_GEM_InputDriver`, `GUI_GEM_Keyboard`, `GUI_GEM_Mouse`, `GUI_GEM_Render`, `GUI_GEM_RenderListener`, `GUI_GEM_Texture`, `GameEntitySelection`, `GameEntitySelectionControl`, `GameGUIExtender`, `GamePreloadAction`, `GamePreloadAction_PreloadBuildingsPlus`, `GamePreloadAction_PreloadFakeFlags`, `GamePreloadAction_PreloadFxEntities`, `GamePreloadAction_PreloadHeroes`, `GamePreloadManager`, `GameSpecificOptions`, `GameStatistic`, `GameWorkspace`, `GlobalSpawnProgramsDB`, `GoSafetyBuildingDefaultAItask`, `GraveExtender`, `GraveManager`, `GuardPoint`, `Guild`, `GuildEntitiesPrerequsity`, `GuildExtender`, `Health`, `HealthLocker`, `HealthManager`, `HealthPotion`, `Home`, `IM2Options`, `InfrequentQuantManager`, `InfrequentQuantSubscriber`, `Inventions`, `Inventor`, `InventoryItem`, `InventoryItemsCollection`, `InventoryItemsEditor`, `ItemsAttachment`, `Jailer`, `KeepPopulation`, `KeyBinder`, `Kingdom`, `KingdomAI`, `KingdomDescriptor`, `KingdomStatistic`, `Kingdoms`, `Knockback`, `Laboratory`, `LairSpawnProgramExecutor`, `Level`, `LinkedCameraPlayer`, `LoadMemoryStreamProvider`, `LocalizeUnitName`, `LogicPoint`, `LootObserver`, `LootPickup`, `LootPickupStrategy`, `M2CameraControl`, `M2CollisionProcessor`, `M2Fogmap`, `M2Inventory`, `M2Options`, `M2Particle`, `M2TexModManager`, `M2_FileStreamProvider`, `Mana`, `ManaPotion`, `Minimap`, `MinimapCircleSignal`, `MinimapClickAction`, `MinimapFrameSignal`, `MinimapSignal`, `Missile`, `MultiplayerGameOptions`, `MultiplayerGameOptionsFactory`, `NameExtender`, `NameManager`, `NamedEntitySpawn`, `NationalitySelectedSpawn`, `NextUpdateEvent`, `Op_CSSRenderLayer`, `OpenFogOfWarUserAction`, `PerkInstance`, `PerkInstanceCallback`, `PerksStorage`, `PlacerHack`, `Player`, `PlayerManager`, `PopulationManager`, `PopulationPrerequesity`, `Prerequesity`, `ProductionManager`, `ProductionOrderRequest`, `ProhibitedBuildingsNations`, `ProhibitedBuildingsZones`, `ProtectEntityDefaultAITask`, `QuestBanner`, `QuestBannerManager`, `QuestBannerRefCounted`, `QuestThreads`, `Quests`, `RPGModule`, `RPGParamsDB`, `RandomizerLootPickUpStrategy`, `RawScriptCounter`, `RelikPrerequsity`, `ResolutionApply`, `SC_Quest`, `SC_Quest_Data`, `SC_RandomCommand`, `STDLocFileSystem`, `SafetyEmitter`, `SafetyField`, `SaveMemoryStreamProvider`, `SceneCRCCalculator`, `ScreenFader`, `ScriptCounter`, `ScriptQuestActionWrapper`, `ScriptQuestConditionWrapper`, `SearchQuestBanner`, `Sewers`, `ShooterAbility`, `SleepInGuild`, `SmartSpawn`, `SoftDeleter`, `SoundOptions`, `SpawnProgram`, `SpawnProgramCollection`, `SpawnProgramCollectionBase`, `SpawnProgramData`, `SpawnProgramExecutor`, `SpawnProgramPrerequsityBase`, `SpawnProgramPrerequsityCollection`, `SpawnTypeImp`, `SpawnerExtender`, `SpawnerTypeCityBuilding`, `SpawnerTypeUnit`, `SpeedChanged`, `SpeedFactor`, `SpeedProperty`, `SplashHitProperty`, `SyncRestoreSceneLoad`, `TaggedEntitySpawn`, `TagsCollection`, `TagsScriptCounter`, `TemplesObserver`, `TemporaryActionHolder`, `TradepostsObserver`, `Trajectories`, `TrajectoryNamed`, `TreasureKeeper`, `TreasureKeeperExtender`, `TreasuresGenerator`, `Unit`, `UnitDeath`, `UnitsObserver`, `UpgradePrerequsities`, `Upgrades`, `UpgradesLimitations`, `UserAction`, `VideoOptions`, `ViewOptions`, `VisialStateManager`, `VisorFactory`, `VisualPatchesManager`, `VisualPatchesStaticData`, `WASDCameraControl`, `WaypointDefaultAITask`, `Weapon`, `WeaponCollection`, `WeaponEditor`, `ZoneLinker`, `ZoneManagerBar`, `eAtom_Rnd_command`, `eAtom_m2DumpGraveManager`, `eAtom_m2DumpGraveManagerSize`, `eAtom_m2InfrequentQuantManagerSections`, `eAtom_m2InfrequentQuantManagerSubscribers`, `eGameOptions`, `guiMainPage`

## xConsole (178)

`DummyBSPFI`, `SetKingdomTreasureUserAction`, `SpawnCrowdUserAction`, `eAtom_evCallAtAShop`, `eAtom_evShopSetLogin`, `eAtom_evWaitLagged`, `eAtom_eventLogVisible`, `eAtom_hintActive`, `eAtom_m2ActionsDebugInfo`, `eAtom_m2AddProfile`, `eAtom_m2AdvisorTest`, `eAtom_m2AdvisorTestEnd`, `eAtom_m2Anim`, `eAtom_m2BeginCastSpell`, `eAtom_m2BottleEditor`, `eAtom_m2BuildingConstructorReleaseBuildingPattern`, `eAtom_m2BuildingConstructorSetBuildingPattern`, `eAtom_m2Campaign`, `eAtom_m2CheatMoneyGenaratorMulti`, `eAtom_m2ClientReadyToStartGame`, `eAtom_m2ClipCam`, `eAtom_m2CursorAlphaMul`, `eAtom_m2CursorDigit`, `eAtom_m2DeleteAllEntities`, `eAtom_m2DeleteAllTree`, `eAtom_m2DeleteProfile`, `eAtom_m2DeleteSave`, `eAtom_m2DiplomacyEditor`, `eAtom_m2DumpBuildingObserver`, `eAtom_m2DumpBuildingsCorrespondenceDB`, `eAtom_m2DumpCameraAngles`, `eAtom_m2DumpCommoditySize`, `eAtom_m2DumpDiplomacy`, `eAtom_m2DumpEntitiesStatistics`, `eAtom_m2DumpFileSystem`, `eAtom_m2DumpGameObjectsSizes`, `eAtom_m2DumpGameState`, `eAtom_m2DumpPopulationManager`, `eAtom_m2DumpQuestBannerManager`, `eAtom_m2DumpRepository`, `eAtom_m2DumpSatietyField`, `eAtom_m2DumpSavesList`, `eAtom_m2DumpSelRenderInfo`, `eAtom_m2DumpSpawnerExtender`, `eAtom_m2DumpStateManager`, `eAtom_m2DumpStateManagerXGML`, `eAtom_m2DumpSyncerLogs`, `eAtom_m2DumpUiCursorLocks`, `eAtom_m2DumpVisulaPatchesStaticData`, `eAtom_m2EndCastSpell`, `eAtom_m2EntitesCount`, `eAtom_m2EnumAllArtefacts`, `eAtom_m2EnumAllBuildings`, `eAtom_m2EnumAllCSS`, `eAtom_m2EnumAllExtenders`, `eAtom_m2EnumAllLoot`, `eAtom_m2EnumElixirs`, `eAtom_m2EnumEnchants`, `eAtom_m2EnumLootPickUpstrategies`, `eAtom_m2EnumProfiles`, `eAtom_m2ExecuteGUIAction`, `eAtom_m2FadeIn`, `eAtom_m2FadeOut`, `eAtom_m2FlagAnimFrameDelay`, `eAtom_m2FlagEmoteOffset`, `eAtom_m2FlagFadeTime`, `eAtom_m2FlagHiddenAlpha`, `eAtom_m2FlagManyOffset`, `eAtom_m2FlagScale`, `eAtom_m2FlagScaleValue`, `eAtom_m2FlagShowEmote`, `eAtom_m2FlagShowSelection`, `eAtom_m2FlagSize`, `eAtom_m2ForceUnlockUiCursor`, `eAtom_m2GUIVisible`, `eAtom_m2GetActiveProfile`, `eAtom_m2GetCameraSpeed`, `eAtom_m2GetKingdomTreasure`, `eAtom_m2GetMyStats`, `eAtom_m2GetSafetyFieldValue`, `eAtom_m2GlobalHealthLock`, `eAtom_m2GuiShutter`, `eAtom_m2HeavyOpAllowed`, `eAtom_m2HiColor`, `eAtom_m2HiFadeTime`, `eAtom_m2HideEntityDebugInfo`, `eAtom_m2KingdomsEditor`, `eAtom_m2LoadGame`, `eAtom_m2LoadLevel`, `eAtom_m2LockGuiInput`, `eAtom_m2LogSoundDelay`, `eAtom_m2MagicMinimapProps`, `eAtom_m2MagicPanelColor`, `eAtom_m2MagnetCursorArea`, `eAtom_m2MagnetCursorBldAreaScale`, `eAtom_m2MagnetCursorBldHeightScale`, `eAtom_m2MagnetCursorBuildAreaCoeff`, `eAtom_m2MagnetCursorChestArea`, `eAtom_m2MagnetCursorUnitArea`, `eAtom_m2MakeOutOfSync`, `eAtom_m2MakeScreenshot`, `eAtom_m2MakeXmas`, `eAtom_m2MaxHeight`, `eAtom_m2MemoryStat`, `eAtom_m2MinimapSize`, `eAtom_m2MissionTradingEditor`, `eAtom_m2MoveCamera`, `eAtom_m2NATDetect`, `eAtom_m2PartsObserver_CreateParty_2`, `eAtom_m2PartsObserver_CreateParty_3`, `eAtom_m2PartsObserver_CreateParty_4`, `eAtom_m2PartsObserver_DestroyParties`, `eAtom_m2PathMode`, `eAtom_m2PauseMultiplayerGame`, `eAtom_m2PrintGameStatistic`, `eAtom_m2QuestEditor`, `eAtom_m2RecieveSaveData`, `eAtom_m2RefreshSessions`, `eAtom_m2ReplaceBuildings`, `eAtom_m2ReplaceSkeleton`, `eAtom_m2RespawnEntity`, `eAtom_m2RestoreGameSpeed`, `eAtom_m2Rewind`, `eAtom_m2RewindImpl`, `eAtom_m2SaveGame`, `eAtom_m2SaveMinimap`, `eAtom_m2Say`, `eAtom_m2ScanRepository`, `eAtom_m2SelectCampaignMission`, `eAtom_m2SelectKingdom`, `eAtom_m2SendCSSFinishEvent`, `eAtom_m2SetActiveProfile`, `eAtom_m2SetCameraSpeed`, `eAtom_m2SetGameSpeed`, `eAtom_m2SetHpBarsMode`, `eAtom_m2SetKingdomGold`, `eAtom_m2SetKingdomTreasure`, `eAtom_m2SetPlayerGold`, `eAtom_m2ShowActions`, `eAtom_m2ShowAllSaves`, `eAtom_m2ShowAllVisualPatches`, `eAtom_m2ShowCityValue`, `eAtom_m2ShowEntityDebugInfo`, `eAtom_m2ShowTestVideo`, `eAtom_m2ShowVisualPatchesDBSize`, `eAtom_m2Sound`, `eAtom_m2Sound2DMaxCount`, `eAtom_m2SoundDuck`, `eAtom_m2SpawnCrowd`, `eAtom_m2SpawnCss`, `eAtom_m2SpeedProperty_Apply`, `eAtom_m2SpeedProperty_Remove`, `eAtom_m2StartMultiplayerGame`, `eAtom_m2TestBSPF`, `eAtom_m2TestCharPool`, `eAtom_m2TestMatrix34`, `eAtom_m2TestProhibitZone`, `eAtom_m2TestWeaponCost`, `eAtom_m2TradingEditor`, `eAtom_m2ValidateBuildingsCorrespondenceDB`, `eAtom_m2Version`, `eAtom_m2WeaponEditor`, `eAtom_m2aiShowDebugInfo`, `eAtom_m2evBack`, `eAtom_m2evBackToMainMenu`, `eAtom_m2evDone`, `eAtom_m2evGameSpyGame`, `eAtom_m2evLanGame`, `eAtom_m2evMultiplayer`, `eAtom_m2evNewServer`, `eAtom_m2evOpenMainMenu`, `eAtom_m2evSessionLobbyServer`, `eAtom_m2evStartMultiplayerGame`, `eAtom_m2evWaitUsers`, `eAtom_quit`, `eAtom_s_magnetSelectionDbgInfo`, `eAtom_snd_updatesPerSec`, `eOutput`

## Game::AI (174)

`4PurchaseNeed`, `4WaypointTaskType`, `A_CreatePath`, `AttackEntityInZoneStaticParams`, `AttackEntityInZoneTask`, `AttackEntityInZoneTask_Registrator`, `AttackEntityStaticParams`, `AttackEntitySuccess`, `AttackEntityTask`, `AttackEntityTask_Registrator`, `AttackEntityTestFunctor`, `AttackInZoneTestFunctor`, `AttackQuest`, `AttackQuestTestFunctor`, `AttackQuest_Registrator`, `Behaviour`, `BreakCondition`, `BuffEntityStaticParams`, `BuffEntitySuccess`, `BuffEntityTask`, `BuffEntityTask_Registrator`, `BuffEntityTestFunctor`, `CaravanBehaviour`, `CastingTask`, `CastingTask_Registrator`, `CastingTestFunctor`, `CollectDutyMovement`, `CollectDutySuccess`, `CollectDutyTask`, `CollectDutyTask_Registrator`, `CollectDutyTestFunctor`, `CollectLootSuccess`, `CollectLootTask`, `CollectLootTask_Registrator`, `CollectLootTestFunctor`, `CommuteValue`, `DistInfo`, `DynamicParams`, `EmotionsManager`, `ExitCondition`, `ExploreQuest`, `ExploreQuestTestFunctor`, `ExploreQuest_Registrator`, `FootAnimFoot`, `FootFXRender`, `FootMover`, `GoHomeMovement`, `GoHomeStaticParams`, `GoHomeTask`, `GoHomeTask_Registrator`, `GoSafetyBuildingDynamicParams`, `GoSafetyBuildingFearTask`, `GoSafetyBuildingFearTask_Registrator`, `GoSafetyBuildingFearTestFunctor`, `GoSafetyBuildingMovement`, `GoSafetyBuildingStaticParams`, `GoSafetyBuildingSuccess`, `GoSafetyBuildingTask`, `GoSafetyBuildingTask_Registrator`, `GoSafetyBuildingTestFunctor`, `GuardBehaviour`, `GuardTask`, `GuardTask_Registrator`, `GuardTowerBehaviour`, `HealEntitySuccess`, `HealEntityTask`, `HealEntityTask_Registrator`, `HealEntityTestFunctor`, `HealthReflex`, `HeroAllureFactors`, `HeroBehaviour`, `HeroMonsterAllureFactors`, `HeroMonsterBehaviour`, `HeroMonsterTargetManager`, `HeroTargetManager`, `HuntingTask`, `HuntingTask_Registrator`, `IFootAnim`, `ITaskNode`, `MotivationModifier`, `MotivationModifierExtender`, `Motivator`, `Order`, `PartsBuilder`, `PartsObserver`, `Party`, `PartyData`, `PartyMember`, `PathInfo`, `PathsFinder`, `PatrolTask`, `PatrolTask_Registrator`, `PayDutyMovement`, `PayDutyStaticParams`, `PayDutySuccess`, `PayDutyTask`, `PayDutyTask_Registrator`, `PayDutyTestFunctor`, `PeasantBehaviour`, `PeasantTargetManager`, `ProtectEntityStaticParams`, `ProtectEntitySuccess`, `ProtectEntityTask`, `ProtectEntityTask_Registrator`, `ProtectQuest`, `ProtectQuestTestFunctor`, `ProtectQuest_Registrator`, `PurchaseMovement`, `PurchaseSuccess`, `PurchaseTask`, `PurchaseTask_Registrator`, `PurchaseTestFunctor`, `Purchaser`, `PursueStaticParams`, `PursueTask`, `PursueTask_Registrator`, `RandomWalkTask`, `RandomWalkTask_Registrator`, `RepairBuildingStaticParams`, `RepairBuildingSuccess`, `RepairBuildingTask`, `RepairBuildingTask_Registrator`, `RepairBuildingTestFunctor`, `RotateStaticParams`, `RotateTask`, `RotateTask_Registrator`, `SafetyMotivationModifier_Health`, `SafetyReflex`, `SearchAdventureTask`, `SearchAdventureTask_Registrator`, `SecurityGuardMonsterBehaviour`, `SleepTask`, `SleepTask_Registrator`, `StaticParams`, `StationaryAttackSuccess`, `StationaryAttackTask`, `StationaryAttackTask_Registrator`, `StationaryAttackTestFunctor`, `Success`, `TargetManager`, `Task`, `TaskManager`, `TaskRegistrator`, `TaxerBehaviour`, `TaxerTargetManager`, `TestFunctor`, `TheftSuccess`, `TheftTask`, `TheftTask_Registrator`, `TheftTestFunctor`, `UndergoTreatmentMovement`, `UndergoTreatmentSuccess`, `UndergoTreatmentTask`, `UndergoTreatmentTask_Registrator`, `UndergoTreatmentTestFunctor`, `UseBuildingDynamicParams`, `UseBuildingMovement`, `UseBuildingStaticParams`, `UseBuildingTask`, `UseBuildingTask_Registrator`, `Value`, `WaitingStaticParams`, `WaitingTask`, `WaitingTask_Registrator`, `WalkStaticParams`, `WalkTask`, `WalkTask_Registrator`, `WaypointBoldStaticParams`, `WaypointBoldTask`, `WaypointBoldTask_Registrator`, `WaypointTimidStaticParams`, `WaypointTimidTask`, `WaypointTimidTask_Registrator`, `eIMover`

## GUI (86)

`Action`, `ActionScrollToNextItem`, `ActionScrollToPrevItem`, `AutoChangeProperty`, `BaseComponent`, `Button`, `ButtonWithText`, `CloseWindow`, `ControlsList`, `ControlsListOrientationHorizontal`, `ControlsListOrientationStrategy`, `ControlsListOrientationSystemScroll`, `ControlsListOrientationVH`, `ControlsListOrientationVertical`, `Counter`, `CounterListener`, `CounterSubscriber`, `DefaultAction`, `DragSubscriber`, `Edit`, `EmptyInputDriver`, `EmptyKeyboard`, `EmptyLocalizer`, `EmptyMouse`, `EmptyRender`, `EmptyScriptDispatcher`, `EmptySoundManager`, `GUIDirectlyLoadedTexture`, `GUITexture`, `HintWindow`, `ICursor`, `IFileStreamProvider`, `IHotKeyProcessor`, `ILogicDialogBox`, `IWindowAction`, `InputControlSubscriber`, `InputDriverInterface`, `InputEvent`, `InputEventAllState`, `InputMessagesSpy`, `ItemIterationStrategy`, `ItemIterationStrategyCyclic`, `ItemIterationStrategyNormal`, `ItemSelectionStrategy`, `ItemSelectionStrategyCheckbox`, `ItemSelectionStrategyNoSelection`, `ItemSelectionStrategyRadioOff`, `ItemSelectionStrategyRadiogroup`, `KeyboardInterface`, `Label`, `LocalizerInterface`, `LogicDialogBox`, `LogicMessageBox`, `LogicWindow`, `LogicWindowManager`, `MessageBoxDialog`, `MinimapPanel`, `MouseClickSubscriber`, `MouseInterface`, `OpenWindow`, `OptionsSlider`, `Panel`, `ProgressBar`, `RectRegion`, `Region`, `RenderInterface`, `ScriptDispatcherInterface`, `ScrollBar`, `ScrollSubscriber`, `ScrollText`, `SortItemsByName`, `SoundManagerInterface`, `StackWindow`, `StandartDialogHotKeyProcessor`, `TaggedTextFormattingStrategy`, `Template`, `TextFormattingStrategy`, `TextureInterface`, `TextureUnit`, `TexturesManagerInterface`, `TexturesSet`, `VisualComponent`, `VisualWindow`, `_SysMsg_No`, `_SysMsg_OK`, `_SysMsg_Yes`

## GameStates (74)

`ConfirmSyncRestoreClientCancel`, `ConfirmSyncRestoreDialog`, `ConfirmSyncRestoreNo`, `ConfirmSyncRestoreYes`, `EInvalidEntryPointCount`, `EInvalidEvent`, `EInvalidTransition`, `EventSubscription`, `GameStateAftermath`, `GameStateBriefing`, `GameStateCameraInitHelper`, `GameStateCampaignGame`, `GameStateCampaignIntermission`, `GameStateCampaignMissionSelect`, `GameStateCampaignSelect`, `GameStateConfirmSyncRestore`, `GameStateCredits`, `GameStateEditor`, `GameStateEditorMain`, `GameStateEditorSimulation`, `GameStateFinishEditorSimulation`, `GameStateForOfWarInitHelper`, `GameStateGameSpyClient`, `GameStateGameSpyCreateServer`, `GameStateGameSpyLobby`, `GameStateGameSpyServer`, `GameStateGameSpySessionLobbyClient`, `GameStateGameSpySessionLobbyServer`, `GameStateGameSpyStatistics`, `GameStateInitEngine`, `GameStateInitGameHelper`, `GameStateLanClient`, `GameStateLanCreateServer`, `GameStateLanLobby`, `GameStateLanServer`, `GameStateLanSessionLobbyClient`, `GameStateLanSessionLobbyServer`, `GameStateLevel`, `GameStateLevel_Net`, `GameStateLoadLevel`, `GameStateLoadLevel_Net`, `GameStateLoseLevel`, `GameStateLoseSimulatedLevel`, `GameStateMain`, `GameStateMainMenu`, `GameStateMultiplayer`, `GameStateOptions`, `GameStatePlayCampaignGame`, `GameStatePlayGame`, `GameStatePlayGameSimulation`, `GameStateProfile`, `GameStateSelectCampaignSave`, `GameStateSelectMission`, `GameStateSelectMissionDialog`, `GameStateSelectMultiplayerType`, `GameStateSelectSingleMissionSave`, `GameStateShop`, `GameStateShopLogin`, `GameStateShopMain`, `GameStateSingleGame`, `GameStateSyncRandom_Net`, `GameStateUnloadCampaignLevel`, `GameStateUnloadLevel`, `GameStateWaitClients_Net`, `GameStateWinLevel`, `GameStateWinSimulatedLevel`, `IStateTreeItem`, `LoseLevelDlgCloseAction`, `State`, `StateContainer`, `StateManager`, `WinCampLevelDlgCloseAction`, `WinCampaignDlgCloseAction`, `WinLevelDlgCloseAction`

## Game::Trading (55)

`4CommodityType`, `BuyActionOrderCallback`, `BuyArmourOrderCallback`, `BuyArtefactOrderCallback`, `BuyBottleOrderCallback`, `BuyBuildingOrderCallback`, `BuyElixirOrderCallback`, `BuyEnchantOrderCallback`, `BuyRestOrderCallback`, `BuyTemporaryActionOrderCallback`, `BuyUnitUpgradeOrderCallback`, `BuyWeaponOrderCallback`, `Commodity`, `CommodityAction`, `CommodityArmour`, `CommodityArtefact`, `CommodityBuilding`, `CommodityBuildingCountHelper`, `CommodityBuildingHelper`, `CommodityElixir`, `CommodityEnchant`, `CommodityEntity`, `CommodityExperience`, `CommodityHeroesHelper`, `CommodityInvention`, `CommodityInventionHelper`, `CommodityLord`, `CommodityMoneyHelper`, `CommodityPotion`, `CommodityQuestHelper`, `CommodityRest`, `CommodityService`, `CommodityTemporaryAction`, `CommodityUnit`, `CommodityUnitUpgrade`, `CommodityWeapon`, `EntitySeller`, `GlobalTradingEditor`, `InventionOrderCallback`, `KingdomDescriptorDDA`, `KingdomsEditor`, `Kingdoms_DDAVector`, `MissionTradingEditor`, `PriceListBase`, `RecruitHeroOrderCallback`, `Shop`, `ShopTypeSelector`, `ShopVersionSelector`, `Shops`, `ShopsFilter`, `ShopsVector`, `TradeOrder`, `TradeOrderCallback`, `TradingEditor`, `VersionedItem`

## (global) (37)

`4QuestEnabled`, `4TriggerEnabled`, `4_D3DMULTISAMPLE_TYPE`, `ButtonHoldMode`, `DebugStreamBuf`, `FlagViewRender`, `FullScreenVideoLayer`, `GameShopResourcePurchased`, `GuiVideoLayer`, `M2FlagViewPainter`, `SoundPage`, `TiXmlAttribute`, `TiXmlBase`, `TiXmlComment`, `TiXmlDeclaration`, `TiXmlDocument`, `TiXmlElement`, `TiXmlNode`, `TiXmlText`, `TiXmlUnknown`, `Vec2`, `Vec3`, `eEventData`, `eEventable`, `eMinScreenReqs`, `eOptions`, `ePainter__581`, `eRGBAColor`, `eReferenced`, `eResource`, `eResourceShared`, `eSchedulable`, `eSkeleton`, `eSoftLinkable`, `eTag`, `string`, `type_info`

## Game::Sound (18)

`AskManager`, `BaseProp`, `DestroyableBGroup`, `EntitySoundProp`, `GenericGroup`, `GlobalSoundDesc`, `InterfaceSoundManager`, `LogLogic`, `M2Music`, `M2MusicStorer`, `SceneValidListener`, `SceneValidListenerInstantSnd`, `SceneValidListenerInterfaceFixer`, `SoundDesc`, `SoundDescParam`, `SoundGroup`, `VoiceNotifier`, `eSound`

## TXML (17)

`BinaryReader`, `BinaryWriter`, `DOMTextParser`, `DOMTextWriter`, `EFileIOException`, `EInvalidArgument`, `EInvalidType`, `ENodeNameCheckFailed`, `ENodeNotFound`, `ESyntaxError`, `EValueNotFound`, `IReader`, `IWriter`, `Node`, `TXMLException`, `TXMLItem`, `TextSyntaxParser`

## xRender (15)

`4eAnisotropy`, `4eShadowQuality`, `4eTextureFiltering`, `4eVideoDetailPreset`, `FlagLayerFirst`, `FlagLayerSecond`, `GuiRenderCache`, `GuiRenderCacheLayer`, `HiListener`, `eBatch`, `eLayer`, `eLayer2d`, `eOperation`, `ePainter__155`, `eSurface`

## xSceneControl (15)

`M2CameraManager`, `QuestEditor`, `QuestEditorBar`, `SpawnProgramEditorBar`, `eCameraControl`, `eCameraManager`, `eCameraManagerBar`, `eEntityManager`, `ePanelEditor`, `ePanelEditorBar_GC`, `eSceneControl`, `eSceneControlBar`, `eSelectionAbstract`, `eSelectionEntity`, `eZoneManagerBar`

## StdLib (14)

`BaseParser`, `DDSLoader`, `Dx9Loader`, `Dx9Saver`, `FileStreamIn`, `FileStreamOut`, `IBaseStream`, `IRAWLoader`, `IRAWSaver`, `IStreamIn`, `IStreamOut`, `MemoryStreamIn`, `MemoryStreamOut`, `TextStreamOut`

## Game::Flags (13)

`ChangeOrderAction`, `ExploreFlag`, `FearFlag`, `Flag`, `FlagView`, `FlagsObserver`, `Order`, `OrderFlag`, `OrderInfo`, `RemoveOrderAction`, `SetExploreFlagAction`, `SetFearFlagAction`, `SetOrderFlagAction`

## Game::Magic (13)

`AreaSpellWand`, `CostCache`, `CulldownManager`, `GamePreloadAction_MagicFXs`, `M2CursorLoader`, `MagicMissile`, `PointSpellWand`, `Spell`, `SpellBook`, `SpellCastContext`, `SpellCaster`, `Wand`, `Wands`

## Utility (12)

`DDAParamBase`, `EntitiesSelectorTraits`, `EntityChecker`, `EntityNameModifier`, `EntityNameWithIDModifier`, `EntitySmartVector`, `GEMFileStreamIn`, `GEMFileStreamInWrap`, `ISDLSerialized`, `MainTimersStorage`, `OnTimerWork`, `TimerSealed`

## xHelper (11)

`eRemapableId`, `eScriptCommand`, `eScriptCommands`, `eScriptCondition`, `eScriptTerm`, `eScriptTerms`, `eSearch`, `eSearchable`, `eZone`, `eZoneCircle`, `eZones`

## FileSystem::Crypt (10)

`DefaultSetKeyCrypters`, `EncryptorSetKeyCrypters`, `FileCryptStreamPool`, `FileRijndaelStream`, `FileSequentiallyCryptStream`, `IDataCrypterBase`, `ISetKeyCrypters`, `PakSetKeyCrypters`, `Rijndael`, `StreamFactory`

## Game::Diplomacy (10)

`4WarRelation`, `Diplomacy`, `DiplomacyEditorCommand`, `DiplomacyRelation`, `EDublicateKingdom`, `EEqualKingdomRelation`, `EKingdomNotFound`, `EWarRelationStreamReadError`, `PlayerDiplomacy`, `SetWarRelation`

## xScene (9)

`eEventable`, `eExtender`, `eExtenderDDA`, `eFC_Scene`, `eFunctionScene`, `ePaint`, `ePaintEntity`, `eSDF_IF_Fallen`, `eSDF_Spawn`

## FileSystem (8)

`CheckSizeMounterRes`, `GameMounterRes`, `IMounterRes`, `IShopResourcePurchased`, `M2MountFilter`, `M2SaveLoad`, `ModuleCRC`, `XMLFileMerger`

## GUI::Dynamic (8)

`ControlGroupManager`, `ControlGroupManagerSDLHelper`, `ControlsLayout`, `RadialLayout`, `RectangularLayout`, `_GuiDynamicControlAlwaysInactive`, `_GuiDynamicControlAprTransition`, `_GuiDynamicControlTransition`

## Game::Randomizer (8)

`ClonedSuperRandomizibleEntityPainter`, `ExtenderCreatorBase`, `FxHolder`, `RandomizationManager`, `RandomizerFlagPainterBase`, `RandomizerFlagPaintersEnabler`, `RandomizibleEntityPainter`, `SuperRandomizibleEntityPainter`

## SMP::AsyncJob (8)

`Base`, `Buy`, `GetActualStatuses`, `GetCredits`, `GetItemsStatus`, `GetLoginName`, `Login`, `Logout`

## GUI::TaggedText (7)

`CharacterGlyhp`, `Glyph`, `GlyphCompositor`, `GlyphCompositorBase`, `GlyphLine`, `TaggedTextBase`, `TextBlock`

## Game::AI::Vision (7)

`AllyVisor`, `EnemyVisor`, `EntityVisor`, `FellowVisor`, `NeutralVisor`, `Sensor`, `Visor`

## std (7)

`_Container_base`, `ios_base`, `istrstream`, `length_error`, `logic_error`, `out_of_range`, `runtime_error`

## xIo (7)

`ICryptoStreamFactory`, `ISaveLoadProvider`, `eBufferStream`, `eFileStream`, `eMemoryStream`, `eMemoryStreamPacked`, `eStream`

## GUI::TaggedText::GlyphLine (6)

`AlignedDraw`, `CentredAlignedDraw`, `LeftAlignedDraw`, `RightAlignedDraw`, `SimpleAlignedDraw`, `WidthAlignedDraw`

## Game::Animation (6)

`AnimNotifier`, `AnimPage`, `AnimationsFSM`, `CircleMove`, `CreaturesAnim`, `WorkState`

## Game::Utils (6)

`Brownie`, `CashCard`, `CashMachine`, `CastleCashMachine`, `DefaultCashMachine`, `GuardianAngel`

## M2Online (6)

`CheckUpdateDelay`, `CheckUpdateExclude`, `CheckUpdateForce`, `CheckUpdateLookUp`, `CheckUpdateVisitSite`, `eAutoUpdateChecker`

## xPather::xTask (6)

`eAreaInside`, `eAreaTask`, `eGeneric`, `ePoint`, `ePointExact`, `ePointTask`

## Game::AnimatedDoll (5)

`MeleeAttackRequest`, `MoveRequest`, `RequestInterface`, `RotateRequest`, `StandRequest`

## SMP (5)

`AsyncShopProxy`, `DLCShop`, `GGShop`, `Shop`, `StatusDB`

## xEntity (5)

`NS_AnimationEnd`, `eCollisionProcessor`, `eExtender`, `eNotifyScript`, `eProperty`

## xUi (5)

`eBox`, `eDDAEditor`, `eDialog`, `eInput`, `ePage`

## ControlsListWrap (4)

`ItemBeginChangePropertiesFunc`, `ItemChangeFunc`, `ItemRemoveFunc`, `ItemSelectFunc`

## Game::Multiplayer (4)

`GameOptions`, `GameOptionsFactory`, `ICRCCallback`, `ILoadingSceneCallback`

## Game::UnitActions (4)

`ActionManager`, `ActionsDB`, `UnitAction`, `UpdateShopActions`

## xHid (4)

`eDevice`, `eGamepad`, `eKeyboard`, `eMouse`

## xScript (4)

`eAtom`, `eInstance`, `eQuantTimer`, `eTimer`

## Campaigns (3)

`Campaign`, `CorpseUsingError`, `IExtraConditionsChecker`

## GUI::TaggedTextFormattingStrategy (3)

`AlwaysTrue`, `ChangesChecker`, `ComplexChecker`

## Game::Kingdoms (3)

`EDublicateKingdom`, `EIndexOutOfRange`, `EKingdomNotFound`

## Game::SC_Quest (3)

`4QuestState`, `Action`, `Condition`

## Game::Trading::EntitySeller (3)

`ECommodityError`, `ECommodityNotFound`, `TradeOrderWithCallback`

## Localization (3)

`FileSystemInterface`, `IEntityValidator`, `LocalizerText`

## xDda (3)

`eFunction`, `eGenericVector`, `eServer`

## xIo::xRepository (3)

`4FolderType`, `IFileMerger`, `IMountFilter`

## xScene::xFog (3)

`eArea`, `eAreaCircle`, `eFog`

## FileSystem::Secure (2)

`IDecryptPassword`, `PakExeDecryptPassword`

## GUI::GUIPrivate (2)

`LabelUser`, `ScrollBarUser`

## Game::AI::PathFinder (2)

`ePointExactSmart`, `ePointSmart`

## Game::AI::PeasantBehaviour (2)

`GoSafetyBuidingBreakCondition`, `GoSafetyBuidingExitCondition`

## Game::AnimatedDoll::Dolls (2)

`AbstractDoll`, `Human`

## Game::Micropayments (2)

`SellingItemsDBLoader`, `SellingItemsXMLLoader`

## Game::QuestSystem (2)

`SC_UpdateQuest`, `eAtom_Update_Quest`

## Game::SaveLoad (2)

`SaveLoadInfo`, `SceneSaveMiniMapListener`

## Game::TreasureKeeper (2)

`ENegativeValue`, `ENotEnoughTreasures`

## StdLib::LogManager (2)

`FileOutput`, `ILogOutput`

## XMLNotes (2)

`EIvalidData`, `ENotFound`

## XMLUtils (2)

`GraphmlEdge`, `GraphmlNode`

## eOptions (2)

`eGroup`, `eParameter`

## stdext (2)

`bad_alloc`, `exception`

## xEntity::xPhysics (2)

`ePillarSimulator`, `eSimulatorRigidBody`

## xGeometry (2)

`eBoundingObject`, `eObb2`

## xHelper::eTrigger (2)

`eAction`, `eCondition`

## xHelper::xCamera (2)

`ePlayer`, `eTrajectory`

## xIo::xIoProfiler (2)

`AppLogger`, `Logger`

## xRender::xSprite (2)

`eBatch`, `eSprite`

## xTraceable (2)

`eBox`, `eObject`

## GUI::ControlsList (1)

`ISortItems`

## GUI::Label (1)

`DefaultLabelFormattingStrategy`

## Game::AI::Modifiers (1)

`SafetyMotivationModifier_SafetyField`

## Game::AI::PartsObserver (1)

`KingdomParts`

## Game::AI::PursueTask (1)

`PursueSuccess`

## Game::AI::TaxerBehaviour (1)

`GoSafetyBuidingExitCondition`

## Game::CampaignsManager (1)

`LevelConditionsChecker`

## Game::GraveManager (1)

`KingdomDeadUnits`

## Game::Guild (1)

`UnitsList`

## Game::Inventions (1)

`EAlreadyInvented`

## Game::KeyBinder (1)

`CommandHolderBase`

## Game::Nature (1)

`Tree`

## Game::ProhibitedBuildingsNations (1)

`DescriptorWithEntities`

## Game::QuestBannerManager (1)

`EFileAccessError`

## Game::QuestSystem::SC_UpdateQuest (1)

`EditorHelper`

## Game::Sewers (1)

`Level`

## Game::SpawnProgramData (1)

`4SpawnType`

## Game::SpawnerTypeUnit (1)

`4StartupTaskType`

## Game::TemporaryActionHolder (1)

`ActionRecord`

## Game::Trading::Shop (1)

`EPriceListNotFound`

## Game::TriggerSystem::BuildingSpawnerCommand (1)

`NotEmptyName_EntityChecker`

## Game::TriggerSystem::EntityNameExtenderArrivalObserver (1)

`NotEmptyName_EntityChecker`

## Game::TriggerSystem::LockGUITrigger (1)

`EditorHelper`

## Game::TriggerSystem::SC_AnnihilationCondition (1)

`EditorHelper`

## Game::TriggerSystem::SC_Arrival (1)

`EditorHelper`

## Game::TriggerSystem::SC_Attack (1)

`EditorHelper`

## Game::TriggerSystem::SC_CastSpell (1)

`EditorHelper`

## Game::TriggerSystem::SC_ChangeFraction (1)

`EditorHelper`

## Game::TriggerSystem::SC_ChangeKingdomsDiplomacy (1)

`EditorHelper`

## Game::TriggerSystem::SC_ChangePlayerGold (1)

`EditorHelper`

## Game::TriggerSystem::SC_CheckAITask (1)

`EditorHelper`

## Game::TriggerSystem::SC_CheckHealth (1)

`EditorHelper`

## Game::TriggerSystem::SC_CheckUnitLevel (1)

`EditorHelper`

## Game::TriggerSystem::SC_CheckUpgrade (1)

`EditorHelper`

## Game::TriggerSystem::SC_Counter (1)

`EditorHelper`

## Game::TriggerSystem::SC_DeleteEntity (1)

`EditorHelper`

## Game::TriggerSystem::SC_Eperience (1)

`EditorHelper`

## Game::TriggerSystem::SC_FlagExist (1)

`EditorHelper`

## Game::TriggerSystem::SC_FogOfWar (1)

`EditorHelper`

## Game::TriggerSystem::SC_GoSafetyBuilding (1)

`EditorHelper`

## Game::TriggerSystem::SC_HealthLock (1)

`EditorHelper`

## Game::TriggerSystem::SC_InventionExist (1)

`EditorHelper`

## Game::TriggerSystem::SC_LinkFx (1)

`EditorHelper`

## Game::TriggerSystem::SC_LinkZone (1)

`EditorHelper`

## Game::TriggerSystem::SC_LinkedCameraTrajectory (1)

`EditorHelper`

## Game::TriggerSystem::SC_LoseMission (1)

`EditorHelper`

## Game::TriggerSystem::SC_MakeGuardPoint (1)

`EditorHelper`

## Game::TriggerSystem::SC_MessageBox (1)

`EditorHelper`

## Game::TriggerSystem::SC_PalyerSpellCasted (1)

`EditorHelper`

## Game::TriggerSystem::SC_PerkExist (1)

`EditorHelper`

## Game::TriggerSystem::SC_PlayAmbient (1)

`EditorHelper`

## Game::TriggerSystem::SC_PlayCSS (1)

`EditorHelper`

## Game::TriggerSystem::SC_PlayMusic (1)

`EditorHelper`

## Game::TriggerSystem::SC_PlayerRegalArtefact (1)

`EditorHelper`

## Game::TriggerSystem::SC_Pocket (1)

`EditorHelper`

## Game::TriggerSystem::SC_Protect (1)

`EditorHelper`

## Game::TriggerSystem::SC_QuestComplete (1)

`EditorHelper`

## Game::TriggerSystem::SC_SetGameSpeed (1)

`EditorHelper`

## Game::TriggerSystem::SC_SetRndSpawnProg (1)

`EditorHelper`

## Game::TriggerSystem::SC_SetSpawnProg (1)

`EditorHelper`

## Game::TriggerSystem::SC_ShowAdvosor (1)

`EditorHelper`

## Game::TriggerSystem::SC_Spawn (1)

`EditorHelper`

## Game::TriggerSystem::SC_TriggerComplete (1)

`EditorHelper`

## Game::TriggerSystem::SC_UnitAction (1)

`EditorHelper`

## Game::TriggerSystem::SC_UnitArtefact (1)

`EditorHelper`

## Game::TriggerSystem::SC_UnitElixir (1)

`EditorHelper`

## Game::TriggerSystem::SC_UnitPerk (1)

`EditorHelper`

## Game::TriggerSystem::SC_UpdateBehaviour (1)

`EditorHelper`

## Game::TriggerSystem::SC_UpdateSpawner (1)

`EditorHelper`

## Game::TriggerSystem::SC_UpdateTrigger (1)

`EditorHelper`

## Game::TriggerSystem::SC_Waypoint (1)

`EditorHelper`

## Game::TriggerSystem::SC_WinMission (1)

`EditorHelper`

## Game::TriggerSystem::ST_Building_Exist (1)

`EditorHelper`

## Game::TriggerSystem::ST_CheckCityValue (1)

`EditorHelper`

## Game::TriggerSystem::ST_CheckPlayerGold (1)

`EditorHelper`

## Game::TriggerSystem::ST_Random (1)

`EditorHelper`

## Game::TriggerSystem::ST_TagsCount (1)

`EditorHelper`

## Game::TriggerSystem::Utils (1)

`EntityNameModifier_NameExtender`

## Game::UpgradesLimitations (1)

`ENoLimitation`

## Launcher (1)

`LauncherWindow`

## User (1)

`OnLoadSaveName`

## boost::detail (1)

`sp_counted_base`

## boost::noncopyable_ (1)

`noncopyable`

## xApp (1)

`eApplication`

## xApp::xMsw (1)

`eWindow`

## xBone (1)

`eBone`

## xDda::xEditor (1)

`eEditor`

## xDebug (1)

`eErrorHandler`

## xEntity::xFsm (1)

`eFsm`

## xEntity::xLinkage (1)

`ePlacer`

## xHelper::xSelection (1)

`eEngine`

## xParticleSystem (1)

`4eFxQuality`

## xPather::xLocomotion (1)

`eTask`

## xPather::xNetwork::xGoal (1)

`eGeneric`

## xRender::xLight (1)

`4eQuality`

## xRender::xMaterial (1)

`eMaterial`

## xUi::xSkin (1)

`ePalette`
