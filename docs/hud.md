# The in-game panels, bars and options

How `crates/m2` shows the HUD panels that `GAME_WINDOW` holds besides the
action and magic panels (`hud.rs`), the scene's health bars and selection
marker, the quest log and the options window. Everything is filled the way
the exe fills it: by setting the layout's link aliases (`select_obj_*`,
`card_*`, `quest_*`, ...; `m2_ui::Window::set_var`), with the game's
templates as list rows (`ListItem::vars`) and its textures. None of it
touches the world: a click asks for a selection, a camera move or a
window, and player actions still go through `Command`s.

Labels: [O] read from the binary or data through REA, [R] read from REA's
decompiled output, [I] inferred or chosen by the port.

Evidence: decompile-all of Majesty2.exe (sha256 76655838…, REA evidence
`ev_9aafb6b411f7bd09c1e4f4b31e51c855a5c83c6e4214b91b5f92cf9f66ac2f97`),
plus the live REA calls named below.

## Selection panel (`panel_sel_obj`)

Dispatch 0x5d8690 (flag 0x5d5330, unit 0x5d78b0, building 0x5d7c30) [R].
`select_obj_name`, `select_obj_img` = `IMG_<RawId>` (the rule at 0x888b94),
`select_obj_hp_pbar_value` = hp / max × 100, `select_obj_hp_text`,
`select_obj_mana_panel_visible` / `_pbar_value` / `_text`,
`select_obj_lvl_pbar_value` (experience into the next level, 0x56a140 [I]),
`select_obj_lvl_text`, `select_obj_gold_text` (a building's income as
`<green>+N</green>`), `select_obj_task_text`, `PANEL_RIP` for the dead,
`BUT_hero_info_vis`. The task text and the level caption are still the
port's English words; the game's task icon (`panel_marker_task`) is not set.

Progress bars are drawn as the GUI's ProgressBar does (registration
0x7e90a0, value clamped to 0..100 at 0x7e9c80, inner width = width −
2·`bar_hspace`, 0x7e9da0/0x7ea150) [R]: `texture_bar` tinted by
`bar_color` over the filled part, `texture_frame` over all
(`m2_ui::gui::progress_rect`).

## Health and mana bars (SceneBars, `bars.rs`)

Healthbar.cpp: ctor 0x5ac920, per-entity bars 0x5abe70
(`TMP_INGAME_HEALTHBAR`, `TMP_INGAME_MANABAR`), colour by diplomacy 0x5aa920
(`M2_BAR_HEALTH_PLAYER/ALLY/ENEMY/NEUTRAL`), per frame 0x5ab3e0 [R].

* Shown for the selection, for every entity in mode `all`, for the one
  under the cursor in mode `cursor` (0x5ac210); Alt held shows all
  (ReplaceHealthBarMode 0x628570/0x628590) [R]. Hidden inside a building
  (0x5aad90), out of view, fogged (0x5ac7f0), at zero health [R].
* Anchor: the entity's position plus its radius along the ground towards
  the bottom of the screen (two `ScreenToWorld` calls at the top and bottom
  centre, 0x5ab3e0), projected; the bar centred on it, its top at the
  anchor + `m2HpBarVOffset`; the mana bar two bar heights lower [R]. The
  port takes the ground direction as the camera's horizontal view direction
  reversed [I].
* Only `width` is scaled (0x5ab3e0 sets `width` = layout width × scale):
  0x5aac30 gives max(1, radius / `m2HpBarBuildScaleStd`) for a building, 1
  for a unit, times, with `m2HpBarScaleEnable`, `Max + (Min − Max)·t` where t
  is the camera-to-entity distance's share of `cam_distanceMin..Max`
  (clamped) [R].
* Cvars: static defaults mode `all`, enable 1 (`mov byte [0xacc764],1`,
  `ev_09d288cf65f42fc9ffcb569c4f8cd591f2fd1c57489566383bf0d22730f0bb7d`),
  min 0.5 (float at 0x880130,
  `ev_4f1e00823c8ae7e926d67d8c676f153494d324a79724dce5627d3bdef423f484`),
  max and building standard 4.0 (float at 0x882d88,
  `ev_75443bd1e012d7ac060942e009fc9684fbb35167200755a79d3e8335585aa244`,
  `ev_6fc158ae77786b37c2d60cec510aa9f10fc9ee71a93ca4b13d3b2bf5ce7d262e`)
  [O]; the scale-enable flag is read only by 0x5aac30
  (`ev_cf0a4fbf7583480213245369cc47381600f12f3089727711e0d0929877e08bc3`)
  [O]; the cvar names at 0x89fb60.. (`ev_6ef7b3b2…`) [O]. The shipped
  `/interface/cs/unitbars.con` (run by `m2startup.con`) sets mode `cursor`,
  0.33 .. 1.3, building standard 1.3, offset 0 [O, data]; the port reads it.
  The player's `healthbar_mode` (options) replaces the mode.

## Selection marker (`selection.rs`)

The game spawns `selection_unit` (0x476a30, on the unit's root bone) or
`selection_building` (0x476800, sized from the building's `selection_area`
zone) [R]; the texture variant follows the relation (0x476710/0x476790):
`#neutral`, `#enemy`, else the plain one [R]. The port lays the unit decal
(`entity/utilities/selection_unit/selection_unit.def`, size by
`DecalDef::quad`) on the land as an 8×8 grid in the ground-decal layer,
blended and unlit; under a building it draws the `selection_building` mesh
(an outline, material `{blend blend}`) with the relation's
`select_building*.dds`, scaled to twice the def's radius [I: the game
sizes it by the `selection_area` zone, which the port does not read].

## Hero list (EntityListPanel)

`/set/ui_entity_list_panel.set`: update every 1 s [R]. Rebuild 0x5d19b0:
the player's living heroes by RawId, rows `TMP_LIST_INDEX` with
`unit_image` = `IMG_<RawId>`, `unit_lvl`, `unit_hp_pbar`,
`unit_state_RIP_vis`, `unit_marker_task` (`IMG_InBuilding` inside,
`img_state_homeless` without a home), tag = entity id [R]. Left click
selects and centres (0x5d09a0), right click opens the card (0x5dd930) [R].
`but_entity_index_open` slides the list away; the port hides
`PANEL_entity_index` instead [I]. Parties (`party_LIST`, `BUTTON_party`)
are not done.

## Event log (EventLogPanel)

Ctor 0x5cf630, `/set/ui_event_log_panel.set`: `time_fade` 15 s,
`max_messages` 5 [R]. Add 0x5cc3c0 (the same key replaces its row, the
oldest goes past five, newest last), tick 0x5cc880 [R]. Rows
`TMP_EVENT_LOG` (`event_text`, `event_image_texture`,
`event_image_visible`). Texts [R]: own unit died
`#ui_Log_death<block>name</block>`, building done `#ui_Log_build<block>…`,
upgraded `#ui_Log_upgrade<block>name #uiLevel <font …>n</font></block>`,
hero joined `#ui_Log_herojoin`, research `#ui_Log_research`, quests
`#ui_Log_newquest` / `#ui_Log_questcomp` / `#ui_Log_QuestFailed` with
`ICON_QUEST_STATUS_*`, building lost `#TempleDestroyed_Adviser_text1` /
`#GuildDestroyed_…` / `#BuildingDestroyed_…`. A click selects and centres
the entity (EventFocusEntity 0x5cfc40) or moves the camera to the spot.
Not done: gold income (`#ui_Log_gold`), castle attacked, low treasury
(`min_catle_money`, `treasure_day`, `attack_day`), lords. The port fades by
game time [I].

## Entity card (EntityCardPanel)

Ctor 0x5d9d70, tabs 0x5d96f0 with the title table 0x9be050 (0
`#uiCardText`, 1 `#uiCardActions`, 2/4 `#uiCardSats`, 3 `#uiCardInventory`,
5 `#uiCardVisitors`, 6 `#uiCardMerchendize`, 7 `#uiCardTenants`), open
0x5dd930 → 0x5dd790 from BUT_hero_info, I, or a right click on a hero row
[R]. Fill 0x5da300 [R]: `card_name`, `card_type`, `card_hp_prog` (health
rounded up to whole percent), `card_hp_text`, mana, `card_lvl_text` /
`card_lvl_prog`, `entity_portrait` = `CARD_<RawId>` for units,
`building_portrait_img` = `IMG_<RawId>`, `card_desc` = `#<RawId>_text`, the
pages' `card_*_visible`. The stats page fills `rpg_ttx_LIST`
(`IMG_TTX_str/agi/int/sta`), `rpg_atack_LIST` (melee/ranged/magic above
zero, then `IMG_TTX_speed`), `rpg_defence_LIST`, `owngold_LIST`
(`ICON_COUNTER_GOLD`); a value off its base is green or red. Visitors and
tenants list the units inside / living there. Not done: backpack, actions,
merchandise, perks, tax collector page, lord/leader marks; personal hero
names (the card shows the class name).

## Tool tips and the hint panel

GUI::HintWindow (ctor 0x7ed780): the `HINT` layout with `hint_text`, for a
component with `show_hint` and a `hint`/`inactive_hint`; placed by 0x7edbe0
right of/below the component when its centre is in the left/top half of
the screen, else left/above, 10 px inside the screen [R]
(`m2_ui::hint`). Dynamic action buttons with `autoHint` get `#<texture>_hint` and
`#<texture>_inactive_hint` (ControlDesc ctor 0x45b930, the strings built at
0x45bd04..0x45bdc2; live REA
`ev_bd3c6f6b629fa1084ae4937b8ef26def53f1d3da7680c9eadbdd5459013232dd`) [R];
for an auto-masked button the texture is the icon. HintPanel (ctor
0x5c4260, ShowInterfaceHint 0x5c5010, fields 0x5c4ad0) [R]: over an action
button the port shows `PANEL_hint` with `hint_header_name`
(`#<userdata>_name`), the hint's `about` (or the whole text), `hotkey`,
`extra`, and the price in green or red (0x5c1c80). Not done: the panel's
pre/hold times and slide (`/set/ui_hint_panel.set`), the panel's
background in the shots, entity hints
(0x5c4dd0), perk and zone hints; the tool tip's width is the layout's.

## Quest log (QuestlogWindow, `questlog.rs`)

Ctor 0x609ac0; QuestlogOpenAction 0x60a3f0 (`but_qlog`, J); fill 0x60a5e0;
QuestSelectAction 0x60a410 → 0x609b60; Enter/Escape/J close (0x60a280) [R].
Launched, visible quests of the player; main ones in `LIST_mainquest`, the
rest in `LIST_quest`; active first [R]. Rows: `quest_name`,
`quest_name_color` `GUI_QUEST_STATUS_ACTIVE/COMPLETE/FAILED`,
`quest_status_icon` `ICON_QUEST_STATUS_*`, hint `#uiQuestStatus*` [R]. The
picked quest: `quest_name`, `quest_status_text`, `quest_status_color`,
`quest_text` (description), `quest_counter_text` [R]. Not done: the
counter's remaining value (`quest_counter_remain`, its tags/days/raws
counter), the focus button.

## Options (`options.rs`, `optionswin.rs`)

The game keeps M2Options in `Documents\majesty2\profiles\<n>\m2_options.set`;
the port writes the same SDL blocks (`video`, `audio`, `game_specific`)
plus `key_bindings` to its own profile, `%APPDATA%\m2native\profiles\0\`
(or `M2NATIVE_PROFILE`), never the game's. Defaults are
`/interface/cs/default_options.set` + `default_audio.set` (SetDefaults
0x65f6e0) [R]; presets `/interface/cs/{low,medium,high}_video_options.set`.

OptionsWindow (ctor 0x60da80; actions 0x60e480; pages 0x60fca0) [R]: every
change applies at once; Accept (0x60dd40) saves, Cancel (0x60dd70) and
Escape restore what the window opened with, Enter accepts. Opened from
`MENU_INGAME` (IngameOpenOptionsAction) and `MENU_MAIN`
(OpenOptionsWindowAction). The controls and their options are listed in
`optionswin.rs`. What the port applies: volumes (`Engine::apply_options`,
the channel mix of 0x65f4a0) at once; windowed / full screen (borderless,
as Alt+Enter, which keeps working) and the window size when windowed;
`healthbar_mode`; `shadow_quality`'s shadow type (the map size stays);
grass and water reflection at the next mission load. Stored but not yet
used by the renderer: gamma, texture quality and filtering, anisotropy,
antialiasing, lights, FX and model quality, glow, refraction, vsync;
startup videos, emotions, auto pause, update check.

`OptionsSlider` and `Counter` are drawn and stepped by `m2_ui::controls`
(track = width − 2·`slider_hspace`, dents at the `option_values`, buttons
`button_width` wide) [I: the GUI classes' own code was not traced].

### Hot keys

The game has no rebinding: KeyBinder (0x40d8e0) holds debug Alt+Shift
bindings only, and the hot-key page is fixed text (`#uiHKeys…`, 0x60dd90)
[R]. Its keys are hard-coded: WASD/arrows, F5 quick save, F9 quick load,
Space pause, +/− speed, F castle and build, ~ focus the selection, J quest
log, B build, Enter/Y and Esc/N, I info, V visitors, G graveyard, 1–4 the
flags, E/Q flag reward +100/+500 [R]. The port keeps these as defaults in
`options::KeyMap` and reads `{key_bindings {quest_log "J"} …}` from
`m2_options.set`, so they can be changed in the file; the hot-key page shows
the game's text and then the bindings in use. There is no in-window
rebinding.
