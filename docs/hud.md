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
`select_obj_hp_pbar_value` = hp / max × 100, `select_obj_hp_text` (`"%i/%i"` of current and max, each rounded up: 0x5d8a20 [O, exe-decomp]; the port rounded to nearest until now),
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
0x476800 is this marker, not a hover highlight: its only callers are the
select handler 0x622fb0 (`FUN_00476800(this + 0xe4, entity)`) and 0x476d70;
the raw is the global string at 0xa12f7c, built from `selection_building`
(0x889444, REA read_bytes ev_558af0f1...; xrefs ev_a156e91d...) and the
zone tag `selection_area` [O]. The game has no separate hover marker.

### Quest banners

QuestBannerManager (`/set/BannerManager.set`, loader 0x668100) names the
banner fx: `{PrimaryQuestEntity "fire"}` [O]. EntityQuestBanner (ctor
0x489720, part of SC_AnnihilationCondition 0x6fd590) spawns that raw at
each target's position plus a height (0x488ea0) when shown and deletes the
spawned entities when hidden (0x4897f0); a failed spawn logs `Can't spawn
quest banner FX! FX name:` and stops [O]. The shipped install has no entity
raw `fire` (no `entity/**/fire.def`; the `banner01..03` raws of the preload
list 0x4a0fc0 are decoration building pieces), so in the shipped game the
spawn fails and no banner shows [O+I: not checked against a recording].
The port shows none either.

## Hero list (EntityListPanel)

`/set/ui_entity_list_panel.set`: update every 1 s [R]. Rebuild 0x5d19b0:
the player's living heroes by RawId, rows `TMP_LIST_INDEX` with
`unit_image` = `IMG_<RawId>`, `unit_lvl`, `unit_hp_pbar`,
`unit_state_RIP_vis`, `unit_marker_task` (`IMG_InBuilding` inside,
`img_state_homeless` without a home), tag = entity id [R]. Left click
selects and centres (0x5d09a0), right click opens the card (0x5dd930) [R].
`but_entity_index_open` slides the list (toggle 0x5d1300, close 0x5d0c10,
tick 0x5d1be0): `ENTITY_INDEX`'s `right` moves to 0 or minus its width at
`speed_up` / `speed_down` px/s (ctor default 500, the skin's 800) and
`entity_index_container` shows or hides at once; ShowAllHero / ShowParty
slide it in [O]. `ENTITY_INDEX` has `can_be_outside` false, so the layout
keeps it inside its parent and only `right` changes on screen [O: 0x7bd220]. `BUTTON_allheroes` /
`BUTTON_party` (EntityListPanel_ShowAllHero / _ShowParty, 0x5d1340 /
0x5d1370) set the mode 0/1 and 0x5d0f80 shows only that list [O]. Mode 1
(0x5d0640) fills `party_LIST` with a `TMP_PARTY_INDEX` row per party of the
player's kingdom, tag `"<party id> name{}"`, its `party_member_<n>` panels
filled like hero rows and the unused ones hidden (0x46dc80) [O]. A click on a
`party_member_<n>` panel takes that member like a hero row (left selects
and centres, right opens the card) [O: EntityListPanel_EntityItemSelect].
The `BUTTON_inhouse` / `BUTTON_local_goods` buttons do nothing in the
original: their actions (ShowInHouse / ShowLocalGoods) are not registered
in the exe, which has only EntityItemSelect, EntityMouseEnter / Exit,
PartyItemSelect, Show, ShowAllHero and ShowParty [O, by search].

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
Extra rows (0x5ccca0 on its events, 0x5cc510; settings read by 0x5cc910
from the same file: `min_catle_money` 400, `treasure_day` 5, `attack_day`
1) [O, strings ev_3b923c6b65098495e1742d2ea9029f47ed5142bbb03b1e4739d4a44816e874b7]:
gold the script gives the player (0x69b030 raises 0x6ad082) `#ui_Log_gold
%d`; the player's castle hurt (0x6ad00a) `#ui_Log_castle`, at most once
every `attack_day` days; on a new day past `treasure_day` days since the
last such row, a treasury at or under `min_catle_money` gives
`#ui_Log_treasure` (the game adds an advisor line #MoreTaxes_Adviser_ask /
#TreasuryEmplty_Adviser_ask drawn from xRnd::std; the port leaves it out
so the world's draws stay untouched [I]). A summoned lord
(0x61a3f0 raises 0x6ad13f) gives `#ui_Log_lord<block>%s</block>` with the
lord's name; a script `change fraction` (0x6988b0 raises 0x6ad0c3) of a
building to the player gives `#ui_Log_buildingjoin` and of a hero
`#ui_Log_herojoin` (handler 0x5ccca0, jump table 0x5cf4b8; tags "building"
0xacb730 / "hero" 0xacb734) [O, `ev_5be45c85…`, `ev_145fe837…`]. The
game's `#LordCame_Adviser_ask` line is left out [I]. The port fades by game
time [I].

## Personal names (NameExtender)

Heroes and taverns with a `"Name"` extender get a name on notify 7: handler
0x568af0 (class `hero` by 0x572060, or raw id `tavern` / `mks_tavern`) runs
the generator 0x568240 [O REA procedure_assembly 0x568240, 0x568af0]. The
name is three loc keys `#<BASE>P<i>`, `#<BASE>N<i>`, `#<BASE>S<i>` (BASE is
the raw id without `hero_` / `mks_hero_`; a tavern keeps its raw id). The
key counts are counted at start (0x745fc0 → 0x745d10) for every hero folder
plus `tavern` and `mks_tavern` [O REA procedure_assembly 0x745fc0
ev_e19e7f2bd918a84793419459e7ff032da33da57910c3bced00363494a6f32061]. The
generator draws from the synced generator an index for P, N, S (each only
when its count is above zero, `(state >> 8) % count + 1`), then fills S, P,
N; a kind with no keys of its own takes one more draw from the hero's unit
upgrade base (0x567ba0, from CommodityUnitUpgrade: hero_paladin takes a
hero_warrior name, hero_marksman a hero_hunter name). 0x567a00 composes
`"%s %s %s"`, localizes, trims and turns `" ,"` into `","`. A warrior or
paladin makes three draws, the other shipped classes one or two, a tavern
one. [R] the spawn stat rolls of heroes hired in one quant
(`combat4a/4b-55792.jsonl`) are five draws apart after a warrior or paladin
and four after the two-draw classes, as these counts plus two draws of the
hire's own predict (test `install_name_draws`).

Port: `world::names` (`NameTable`, `World::name_spawned`), called by
`spawn_unit_at` before the stat roll and by `spawn_building_at`; the name
is kept in `heroes.names` with the lords-window names (no saved-layout
change). The entity card shows it as `card_name` with the type name in
`card_type` (0x5da300 [O]); the graveyard and party rows show it too.
[I] the order of the name draws and the stat roll inside notify 7 (the
`Name` extender comes before `RPGModule` in the defs); [I] map-placed
heroes and taverns get no name, as they get no stat roll. Differences:
the original's unit upgrade copies only N (0x567b80) and recomposes with
the new class's P and S; the port keeps the whole name. The 0x100 bit of
owner+0xb4 that skips the generator is not modelled [U].

## Entity card (EntityCardPanel)

Ctor 0x5d9d70, tabs 0x5d96f0 with the title table 0x9be050 (0
`#uiCardText`, 1 `#uiCardActions`, 2/4 `#uiCardSats`, 3 `#uiCardInventory`,
5 `#uiCardVisitors`, 6 `#uiCardMerchendize`, 7 `#uiCardTenants`), open
0x5dd930 → 0x5dd790 from BUT_hero_info, I, or a right click on a hero row
[R]. Fill 0x5da300 [R]: `card_name`, `card_type`, `card_hp_prog` (health
rounded up to whole percent), `card_hp_text` (0x5bbae0, `"%i/%i"`, both rounded up [O]), mana, `card_lvl_text` /
`card_lvl_prog`, `entity_portrait` = `CARD_<RawId>` for units,
`building_portrait_img` = `IMG_<RawId>`, `card_desc` = `#<RawId>_text`, the
pages' `card_*_visible`. The stats page fills `rpg_ttx_LIST`
(`IMG_TTX_str/agi/int/sta`), `rpg_atack_LIST` (melee/ranged/magic above
zero, then `IMG_TTX_speed`), `rpg_defence_LIST`, `owngold_LIST`
(`ICON_COUNTER_GOLD`); a value off its base is green or red. Visitors and
tenants list the units inside / living there. Not done: backpack, actions,
merchandise, perks, lord/leader marks; personal hero names (the card
shows the class name).

Both the card and the selection panel take a unit's level from the Level
extender (index 0x46e960, +0x1c: 0x46ebc0 in 0x5da300, 0x5d3f30 for
`select_obj_lvl_text`, written `#uiLevel ` + the number by 0x63e170) [O
exe decompile-all]; a building's is its upgrade + 1 (+0x208). The port's
panel read the entity's level mirror, which `--fxdemo` left at the def's
level ("Level 1" beside the card's "Level 8"); both now read
`fighter.level`.

Pages added this round (`panels.rs`) [O, exe-decomp 0x5da300]: the stat
tags are the game's (`name{#Strength_name}about{#Strength_desc}`, Agility,
Intellect, Stamina, DefenceH2H, DefenceDistance, DefenceMagic, Movement,
PersonalMoney, TaxMoney). `backpack_LIST` (TMP_LIST_ICON48) lists the worn
weapon, the armour and the bottles (one row per kind with its count);
`action_LIST` the unit's active actions as `BUT_<action>` with
`action{<name>}`; `perk_LIST` (TMP_LIST_ICON32, `PANEL_perks` shown when
any) `IMG_PERK_<name>` with `perk{<name>}`; `merchandise_LIST` the goods
of the building's shop (potions, weapons, armour, elixirs, artefacts,
enchants; `name{..} about{..}`, the price), and `BUT_merchandise` only
shows for a shop. The icons are matched by name to the skin's `IMG_SELL_*`
textures [I]. `owngold_LIST` and `taxgold_LIST` (0x5da300) both get an
`ICON_COUNTER_GOLD` row when the unit has a purse: PersonalMoney (purse
+0x40) and TaxMoney (+0x3c) [O, ev_4d35ba66f6b766d6d057f07bf4fa47d530f353e7ee600daaece2d0c1c9c2c3c4];
the port keeps one purse, so a `taxer`'s gold shows as its tax and its own
money as 0 [I]. Not done: lord/leader marks.

The castle's `LIST_sitizens` (TMP_LIST_ICON40, filled by 0x5d6520 from the
def's `.citizen_options`: icon, `name{..}` localised, the count of the
kingdom's living units of the listed raws; for an enemy no count and
`hide_for_enemies` rows skipped) [O] and the money line 0x5d7c30: the
money held, then `<green>+N</green>` with the building's daily income
(TreasuresGenerator 0x724bd0(0): `per_day` with the kingdom's bonus) [O];
the real castle showed "+50" [R], the port "5000+50" (the green markup is
not coloured in that caption yet).

## Building windows (`bpanels.rs`)

The building buttons open the game's windows instead of the old one-click
actions; all pages are filled every frame from the world [O, exe-decomp
ev_9aafb6b411f7bd09c1e4f4b31e51c855a5c83c6e4214b91b5f92cf9f66ac2f97;
GraveyardPanel vftable 0x8a18bc
ev_b69a7022b48449c0e53a1b670ccd90a2a01ef087a3682afa36757d872198114c,
ev_e756e26005e970df39a90bce4b6289fc3f1f3c00597f97649d90f2acf20fefc1].

* **Graveyard** (GraveyardPanel ctor 0x5c9320, refresh 0x5c95c0): the
  player's dead heroes in `greveyard_LIST` (TMP_LIST_UNIT48, selection
  TMP_SELECT_QUEST); sort 1 (by price, 0x5cace0) by default, 0 by raw id
  (`GraveyardSortByRawId/Cost`); the selection is kept within the rows and
  is -1 when empty. Row 0x46d330: `obj_name`, `obj_icon`, `obj_level`,
  `obj_money` green when affordable else red, `obj_text`
  `#uiGaveUserAction` / `#uiGaveUserActionGold`. `BUT_holy_res` is active
  iff the treasury covers the price (0x5c8fb0); it sends
  RessurectHeroUserAction (0x5c9400) as Command::Resurrect. G and the
  graveyard's button open it; Escape and `GraveyardClose` close it.
* **Party** (PartyControl 0x4619e0, open 0x5b5ad0, refresh 0x5b5180): the
  tavern's candidates (0x5b4da0, raw-id order) in the TMP_LIST_INDEX pool;
  the chosen in `comander_party_selected_LIST` (the first, the leader) and
  `party_selected_LIST2`. Ok is active iff casting, more than one slot
  filled and the treasury covers the party cost; Rnd iff casting with a free
  slot and candidates; Clear iff members. The hint (0x5b3e40):
  `#uiPartyAddLeader`, `#uiPartyOpen`, `#uiPartyAddHero`, then
  `#uiGatherPartyCost`. Buttons map to Commands 40-48 (AddPartyMember,
  RandomFillParty, ApproveParty ok/cancel, ...).
* **Hall of Lords** (0x5bfc10): `select_lord_LIST` rows 0x46cf60 from the
  lord offers (0x4da110), `BUT_select_lord` reset on refill;
  `SummonSelectedLord` sends Command::SummonLord.
* **Flag list** (FlagListPanel ctor 0x728330, open 0x728760, fill
  0x728440): for the selected flag (fear and kind 4 skipped) the title
  `#uiFlag*_hint` (table 0xa0ba7c: attack, protect, fear, explore) and icon
  `m2_but_flag_*_h` (0xa0ba8c)
  [ev_75531952df9559ed0c722c9b59f08835efc3702dd2aee84567bfdc1dd3eeafbf,
  ev_0b6d092ebb96c7b7f17f9441bf74e8a1ce3c53b18aa951cc0a0a43f69415a4c2];
  `FLAG_LIST_heroes` the heroes following the flag (row 0x46da40 without
  money); a row selects the hero.
* **Production** (rows 0x5af5a0): `img_product` and
  `bar_production_value` for the order in progress, `LIST_production`
  (TMP_LIST_SMALL_ICON) the queued ones (`obj_icon`, `tag`). A double click
  sends DeleteProductionRequestUserAction (ctor 0x636060: refund request
  +0x54 via 0x656080, erase 0x5b0a30) as the new Command 60
  `CancelProduction { building, index }` (MP: the building's owner only).
  The refund is the shop's current price of the hire or research [I: the
  game refunds the stored price; the port keeps no price per order so the
  save layout stays at STATE_VERSION 13].

The party window has no drag and drop in the game: its layout binds only
item clicks (PartyPanel_ListItemClick) and the title bar's
PanelDragAction, whose execute is empty (0x5b3890); the game code names
no MT_DROP handler [O]. The window itself is dragged by its title bar as
every draggable panel (docs/ui.md "Dragging").

There is no 3-D portrait: the GUI classes (the GUI:: vftables of the
exe: Panel, Label, Button, ScrollText, ScrollBar, Edit, ControlsList,
Counter, OptionsSlider, ProgressBar, MinimapPanel and their helpers) have
no model view, no game panel between 0x5b0000 and 0x640000 renders a model
or a camera other than the minimap's, and the graveyard layout has no
portrait component; the card's portraits are textures (`entity_portrait`
→ `portrait_img`.`texture`, `building_portrait_img`) [O].

Not done: the lords' descriptions page.

## Cursor, dimming, card marks

* Game cursor (`cursor.rs`): `interface/cursor/<name>.ebm` (`{cursor 1}
  {Axis X Y} {Frame ...}`) drawn last at the mouse, hot spot at `Axis`;
  the system cursor is hidden. `busy` while loading, `cursor_flag_*`
  while placing a flag, `cursor_magic` while a spell waits for a target,
  `pick` over a selectable thing, else `default` [O names 0x88865c,
  0x8aeb2c; I which when]. The hover pick is the
  magnet cursor (`magnet.rs`, game.rs `pick`), described below.
* Magnet cursor (hover pick 0x575c80 -> 0x574b10/0x574bb0 -> 0x575940 ->
  0x43b000) [O]: the pick box is the mouse square of ± `(int)
  m2MagnetCursorArea` px (0x43ab20 is the only reader of 0x9b1de4; static
  75, `interface/cs/cursor.con` sets 5), depth 0..1. A thing whose pivot is
  in the view is a candidate when its pivot projects into the box
  (0x576a80, edges inclusive), the screen rectangle of one of its model's
  selectable volumes overlaps the box (0x577cd0; a volume `{box X Y Z}` on
  a bone, all of the box taken as its size [I]), or, for a building, its
  `build_area` zone box does (0x577000: each side brought in by
  `BldAreaScale` (0x9bac70) of the half size, height `max(hx, hy) ×
  BldHeightScale` (0x9bac74); cursor.con 0.3 and 0.41). Flags count by
  their sprite rectangle (0x593970/0x593d60/0x593e10). Filter 0x43add0:
  chests always stay, other things under the fog go (0x59bf20) [the port
  fog-tests living units too, I]. Order 0x43c710 with 0x43ad00: class (1
  flag, 2 unit, 4 building, 0x10 chest, 0x40 zone, 0x80 not selectable,
  0x100 other; 0x43d120), then the distance to the near plane rounded to
  3 decimals half away from zero (0x43b1f0 / 0x43b180); the first wins.
  `UnitArea`, `ChestArea` and `BuildAreaCoeff` are only written (setters
  0x43bd30/0x43bd70/0x43bdb0, no reader) [O]. A building site (class
  0x40, 0x575610 -> 0x43d010) is taken when nothing else is, and not when
  a building stands in its circle (0x43af20: `sqrt(dx² + dy² + z²) <
  radius`) [O]. The game sends a building piece on to its building
  (0x5753f0); the port has no piece entities, but tests only the
  building's own model volumes, not its pieces' [I]. The selection
  extender filters (0x464000) are not traced.
* Dimming under message boxes is GAME_MSG's own root (BG_WHITE in
  TRANS50DARK 0x80000000): background luminance 0.498 of the undimmed
  frame, the real game 0.50 [R visual-compare round 3]. Menus dim by their
  layouts (QUEST_LOG M2_RADIALGRAD, MENU_INGAME `spot` BG_GRAD_C, OPTIONS
  M2_BG1 + TRANS50DARK).
* Info card: `infopanel_marker_leader_status` for a party leader,
  `infopanel_marker_lord_status` for a lord (0x5d8690) [O].
* `<green>+50</green>` (0x5d7c30): a tag named after a skin colour pushes
  that colour [I: the game's tag parser 0x7da1a0 reads font/block only].

## Hero, spell and tower buttons (`world/unitup.rs`)

* Hero menus: a hero of the player's shows `<def>_main`
  (`hero_warrior_main`...) [I: named as for buildings]. CheckUpgradeUnitAction
  (vt 0x8a990c, execute 0x621810) [O]: visible when any shop has a
  `unit_upgrade` commodity whose `Base entity` is the hero's def (0x4494b0);
  active when a ready building of the hero's kingdom sells the button's
  commodity (0x449990), the hero is alive and outside, and the treasury holds
  the price: the target's recruit cost scaled by level (0x4cd430).
  UpgradeUnitAction (command 61; UpgradeUnitActionUserAction 0x636c40) pays,
  then after `m2UnitUpgradeDelay` (0.5 s) the hero is swapped for the target
  def with its name, level, tags, lord id and 600 gold (0x564720) [O].
* CheckBuildSpellAction (vt 0x8a9b24, execute 0x627c70) is
  CheckInventionAction while the button has userdata (the warrior guild's
  `magic_call_to_arms`) and CheckActivateBuildSpellAction (vt 0x8a9824,
  0x621160) without; the button's second appearance has none and shows once
  the spell is invented [I]. CheckActivateMTowerAction (0x626040) runs the
  latter. BuildSpellAction (0x627e30) / ActivateMTowerAction buy the
  building's first `temporary_action` (command 62): paid, then the holder's
  `Work time` timer blocks a new purchase [O]. The holder adds the action
  to the ActionManager (0x5657f0 → 0x70d110) and casts it `Pets cast count`
  times; with no casts it spawns the commodity's `FXName` at the building
  (0x5654b0: `magic_towerpower`, the lich tower's `tower_lich_fx_on`). When
  its life ends, 0x5658b0 removes the action (0x70c900) and deletes the fx
  [O]. The port lists every temporary action of the building's shop in its
  def switched off and switches it on for the work time; the magic tower
  thus shoots `magic_tower_guard_attack` for 225 s; the visuals keep the fx
  while `World::temp_action_fx` names it.
* Commodities of an expansion version above the mounted edition, or sold
  by such a shop, are not offered (0x40afa0 through 0x58c8b0, 0x4cf230) [O].
* Leaving a single-player game (Exit to menu / Windows) asks first:
  `#uiIngameExitConfirmHead`, buttons Save / Don't save / Don't exit
  (0x634a80 → 0x630930, SaveReminderDialog 0x6305d0 / 0x630650) [O]; Save
  opens SAVE_GAME [I: whether the game then leaves was not traced].
* The building selection marker is sized by the model's `selection_area`
  zone, else its `build_area` (0x476800: 2 × extent over the marker mesh's
  size, at the zone centre) [O].
* `menu_extraz.xml` is a leftover: no string of the exe names it (REA
  search_strings "extraz": none), so the game never opens it [O].

## Minimap (MinimapPanel, `hud.rs`)

The map's rectangle is `PANEL_minimap` 10 px in on every side (0x5e11f0
passes 10 to 0x5e0880: origin + 10, size − 20) [O assembly]; the draw and
the click both use it. A left click (`MT_MOUSELCLICK` →
MinimapClickAction, vftable 0x8a3a1c, execute 0x5e2f60 → 0x5e1270) maps
the click's point through that rectangle onto the scene clipper's x/y
extents (+0x30..+0x3c), sends 0x6ad0f0 and then 0x6ad0ee (move the camera
there, keeping its height) to the camera control (handlers set by
0x4cc790) [O]; the port moves the camera's target (`Game::look_at`).
There is no drag on the minimap (only the click is bound).

Draw 0x5e1db0 [O]: `minimap.dds` over that rectangle, then, with the fog
on, the render fog map stretched over it with the blend `2 * src * dst`
(0x5e1380). The recording shows unexplored ground black and explored ground
bright yellow with the terrain's grain [R, real single_01 grab b11], which
fits a fog texel of colour (f, f, 0) [I]; the port composes that on the CPU
every frame (`fog_minimap`). Signs (0x5e1940): a building
`SIGN_MINIMAP_BUILD`, a unit `SIGN_MINIMAP_HERO`, a flag
`SIGN_MINIMAP_FLAG`, 12 x 12 px and a unit's 5 x 5 (0x9be4d8 / 0x9be4e0,
ev_f7e5d354d7856b31d670fe55ebb7d423017f6061af9e1b9b20437ebdbece7cc1),
tinted with the nation colour (0x465ea0, default 0xff00ffff), hidden while
fogged. The camera's ground footprint (screen corners (-1, 1), (1, 1),
(1, -1), (-1, -1) picked by 0x434de0) is a 0x2affff00 quad with four edge
lines (0x766840; edge colour not traced, 0x80ffff00 [I]).

Colours: 0x465ea0 → 0x465de0 look up the entity's nation in a colorizer
that 0x5e2b60 fills from each kingdom's +0xf4 colour [O]; so the dots are
the kingdom colours, and the real frame's red rats and lair are the
monsters' 0xffff635e next to the player's blue 0xff6cabff [R]. Zone signs
(0x5e17b0 from 0x5e1db0): a zone whose name has `@` (0x43cf50; the
missions' `N@tradepost` / `N@temple` building sites) gets a grey
0xff808080 `SIGN_MINIMAP_HERO` at its centre, 12 x 12 [O]; the port hides
it under fog, as the real frame shows none in the black [R]. Pings
(MinimapCircleSignal, ctor 0x4d9040): on 0x6ad00a (an entity's health went
down, raised by 0x47ed40) for an entity of the player's (0x5e2430), one per
entity at a time (0x4d9820), a red disc at its minimap spot: radius +2 a
step up to 50 (0x882b6c stored to 0xac0750 by the initialiser at 0x85f3b5,
ev_ae659f18c258a03599fbe8545d4f39bf3fdc967e468fb79010bcd9b7c550b4b8,
ev_4f4c477bd1cdaa53a26e77b45afdc98515c2b5fc2e9bd9262693b86f11255cb8), then
-2 a step to 0 (0x4d90b0); alpha `round((1 - r/50)·160 + 32)` (0x4d9110),
colour alpha<<24 | 0xff0000, a 12-sector fan (0x4d9230) [O]. The port
steps it once a frame [I] and draws a 24-gon.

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
`extra`, and the price in green or red (0x5c1c80). Times from
`/set/ui_hint_panel.set` [O]: a control's hint shows at once and stays 0.1 s
after the cursor leaves (`pretime_interface 0`, `holdtime_interface 0.1`);
over a world entity the panel shows its name and `#<RawId>_desc` after
0.1 s and holds 0.2 s (`pretime_entity`, `holdtime_entity`; the text is the
port's reading of 0x5c4dd0 [I]). The "slide" is a height reveal (0x5c5a40:
the shown height +0x124 moves to the target +0x120 at `speed_up` px/s when
growing and `speed_down` when shrinking; 0x5c32e0 sets `height` and shows
each section as the height allows) [O]. The port sizes
the panel to its text like HintPanel 0x5c37b0 / 0x5c32e0: each section's
text height at the panel's width (header: the larger of the name and the
hot key; `defence_LIST` / `defenceEx_LIST` 0), the panel `max(50, sum +
10)` high, sections stacked header, primary, the two lists, secondary,
footer, a section hidden when it does not fit [O]. The shipped skin has
`active_resize_show` 0 (+0x150), so the height jumps to the target and the
speed reveal never runs [O]; +0x188 is `update_time` (the hint refreshes
every 1 s). `holdtime_message` (+0x14c) is used only by 0x5c5250, the
control-leave path for a message hint (texts cleared, shown after
`pretime_message`, hidden after `holdtime_message`); the port has no
message hints, so it is not used [O]. Not done: the panel's background in
the shots; the tool tip's width is the layout's.

Hint subscribers (registered at 0x5c4850: GUIInventaryHint, GUIPerkHint,
GUIStandartHint, GUIActionHint, EntityName, EntityUnit; the zone list
holds ZoneName) [O]. A control under the cursor with a `tag` (the deepest
on the hit path) is read by 0x5c4ad0 as `name{} hotkey{} about{} extra{}`
and shown when it has a name. GUIPerkHint (ctor 0x5c5e80, vftable
0x8a0d2c) takes the tag `perk{<name>}` (0x5c5ed0) that the entity card's
perk rows carry, sets the name `#<perk>_name` (GenerateEntityNameKey
0x46eae0) and the about `#<perk>_desc` (0x5c6560), and fills `defence_LIST`
(0x5c8990 -> 0x5c5300): `IMG_TTX_str/agi/int/sta` (no perk block gives
them), `IMG_TTX_speed` when the factor is not 1 (`<green>* f</green>`
above 1, else red), then `IMG_TTX_attack_melee/ranged/magic` and
`IMG_TTX_deffence_melee/ranged/magic`, each when its whole part is not 0,
as `<green>+N</green>` / `<red>N</red>` (0x63d220) [O,
`ev_fe0a0a13…`, `ev_4db68cab…`]. The port adds the perk's blocks up
(speed multiplied) [I: the dummy RPG context of 0x66c1e0 is not traced];
a filled list takes its skin height in the panel. Zone hint (0x5c4ef0,
ZoneName 0x5c6870, accept 0x5c5c80): for the building site under the
magnet cursor that the player sees, the key `place_<name after @>`, and
`place_<..>_<castle raw id>` with the player's castle (FindCastle
0x63e810) when both its `_name` and `_desc` are in the string table; name
and about as for a perk [O].

## Quest log (QuestlogWindow, `questlog.rs`)

Ctor 0x609ac0; QuestlogOpenAction 0x60a3f0 (`but_qlog`, J); fill 0x60a5e0;
QuestSelectAction 0x60a410 → 0x609b60; Enter/Escape/J close (0x60a280) [R].
Launched, visible quests of the player; main ones in `LIST_mainquest`, the
rest in `LIST_quest`; active first [R]. Rows: `quest_name`,
`quest_name_color` `GUI_QUEST_STATUS_ACTIVE/COMPLETE/FAILED`,
`quest_status_icon` `ICON_QUEST_STATUS_*`, hint `#uiQuestStatus*` [R]. The
picked quest: `quest_name`, `quest_status_text`, `quest_status_color`,
`quest_text` (description), `quest_counter_text` [R]. The counter
(0x609b60): `quest_counter_visible` while the quest has a ScriptCounter
(quest +0xf0, made from `Counter_type` by 0x6694f0,
ev_f653dfa41abaa41b398876b08604052c3d98a5309ea270e8d6bc594acc79e773,
ev_f65f90676893baa0cf01c52a273b6277d7144445dd0809eb7e9bd1d7cd185976),
`quest_counter_remain` its remaining value: TagsScriptCounter vtable
0x8be868 slot 0x1c = 0x706270, `count - current` within `[0, count]`, the
current (0x705e00) the entities with the tag, units only while alive
[O, ev_adf650cdce745d74ac9c9d1e85cc6c83a10033837099ec1fa7287e221300626d].
Other counters [O]: DaysScriptCounter (ctor 0x707570, vtables 0x8be9e4 /
0x8be9f4 / 0x8bea00, slot 0x18 = 0x707730, slot 0x1c = 0x706270,
ev_f78f36e36705fbf60a952ef141644bb857396a711448c1de4c6def5e23eae46c) adds
one on each new day (0x707460 on 0x6ad085); the port counts the days since
the quest launched. A `raw` counter counts the kingdom's living entities of
the raws (`{raw tradepost}{kingdom player_kingdom}{count 3}` in
12_tradepost) plus hire orders queued at its buildings [I for the orders].
Values are clamped to `[0, count]`. `quest_counter_icon` and
`quest_counter_hint` are set to the empty static (DAT_00a1274c) [O]. The
focus button `but_quest_focus` names QuestLogWindow_OnQuestFocusButtonClick,
a string the exe does not have
(ev_981ee63c941dd54473b27abc67b2aeb1a066b0f8e66fb1aef085c6f1de548fd3), so
the button does nothing in the game either [O].

## Loading screen (LoadingScreenWindow, `loadscr.rs`)

`LOADING_SCR` (0x4079f0, "LOADING_SCR" 0x407bd0) [O]. The picture and tips
come from a playlist in `interface/screen_list/` (format in
`playlist_readme.txt`): `@include`, `@slideshow S`, `@tipshow S`,
`@shuffle`, `@background`, `@showlogo`, `@showtips`, `@showlegal`, `@!x`
to clear, `@target W H`, then pictures from `textures/`. The port picks
`single_mission.pls` for a single mission, `campaign_01.pls` for a campaign
level, `multiplayer_mission.pls`, `loading_game.pls` for a save [I: which
list each launch uses]. Tips: `#Tip<N>`, N random below the highest tip
(0x473220, the LCG `x*0x7ff8a3ed+0x2aa01d31`); pictures change every
`@slideshow` s and tips every `@tipshow` s (0x473380), a shuffled list
picking another picture (0x4730f0) [O]. For a `.mi` (0x4083e0) the window
shows the mission's title and description (single: the mission entry;
campaign: `#<level>_name` / `#<level>_desc`) and the logo [O]. When loaded
(0x4081a0) the progress bar hides and `but_start` shows; StartGameProcess
(0x407ae0) or Enter starts the game [O]. The port draws the picture over
the screen keeping the 1280 x 720 aspect, draws the screen once before the
blocking load, then over the loaded (paused) game until Start. Shot:
`--menu LOADING_SCR --map single_01`. Compared with the real frames
`m2oracle-17112-s2` / `m2oracle-53728-b0`: the same picture set, the
description box top right, the logo, a tip and Start at the bottom [R].
A multiplayer launch shows `#uiWaiting` at 100 % without Start until the
session runs (0x4081a0 MP branch) [O]. `info_panel_vis` and
`panel_background_vis` show when the playlist's `@background` is off
(0x4083e0: playlist +0x11 background, +0x15 logo, +0x14 legal) [O,
`ev_9316b32c…`]; `CONTENT_MSG` shows `#uiContentVerificationFailed`
(0x880a04) only after a failed content check, which the port has not [O].
The caching progress (`#uiLoadCaching`) is eDefaultSceneIODetector
0x407e20 on event 0x32f1: while xIo's cache thread runs (CacheGetStatus)
the game raises its priority and moves the progress by the cached file
count, sleeping 100 ms a step [O]; the port reads its paks synchronously
and has no cache thread, so there is nothing to wait for. Not done: the legal panel's text is not localized in the shipped data
(`#UILEGALPARADOX …`).

## Menus

The in-game menu opens with its first button (`wants_focus`, in tree order)
focused and drawn highlighted (the real menu shows `Return` lit) [R]. The
main menu's `but_credits` opens `CREDITS` (0x62abe0) and its Close
(CreditsWindow_Cancel) goes back; a ScrollText's text is clipped to its
rectangle [I]. The credits scroll by themselves (CreditsWindow 0x62ae10):
the caption becomes `<block topMargin="H"/>#credits<block topMargin="H"/>`
with H the box's height, and each GUI tick (event 0x3309, 0x62aaf0) moves
the slider by 1 / (text height - H) of its range (the 1.0 stored at
0x86c4f9 into 0xacf9f0; xrefs ev_9db772c8...), back to the start at the
end [O]; `/music/credits` plays. The port moves the text one pixel a frame
from below the box until it has left at the top, then again [I: a frame
for the tick; the margin as an offset, the port's text engine has no
`topMargin`]. The profiles
window (0x60be70..0x60c970: `profiles.list` with up to four `{profile n
"name"}` and `{active n}`, Create with #uiProfileExist / #uiProfileCap,
Delete with the #uiProfDelHeader confirmation) is not wired: the main
menu's `but_profiles` is hidden in the skin, and the only references to
"PROFILES" (0x8a72e8) are the window's registration and singleton
(0x62f9e0, 0x6336c0, 0x60c140, 0x60d1a0) [O, `ev_76e4dcda…`]; the profile
list is read once (0x4adb00) with no first-run window. The game never
shows the window, and the port does not either.

Tab order: `tabOrder` is read into +0x176c (0x7815b0) and written back
(0x781c80); nothing else reads that field [O]. Tab still moves the focus,
in tree order rather than by `tabOrder` (ui.md "Keyboard focus").

`<green>`/`<red>` in captions: the game's text engine (0x7da1a0) knows
only `font` and `block`, so these tags are dropped there as in the port
[O, by reading; not checked against a frame].

## Multiplayer in the game (`chat.rs`, `waiting.rs`, `stats.rs`)

**Chat** (`panel_player_chat` in GAME_WINDOW; IngameChatPanel ctor
0x5c0b80) [O]: three modes (+8): 0 hidden, 1 the last line alone
(`panel_message`, `message_text`) for 10 s (+0x30 = 10.0f, ticked down by
0x5c12b0), 2 the history and the edit box (`chat_vis`, `edit_vis`; 0x5c0ef0
sets `visible` and the three flags). A network line (0x5c1550: event
0x6c5681 chat, 0x6c567e a player gone) is `<colour>name: text </>|`, a
`<bot>` line without the name, a leaver `<colour>name
#uiMultDisconected</>|`; it opens mode 1 if hidden and is added to a
history kept under 2000 characters (the oldest lines cut up to a `|` past
the 500th, 0x5c13f0). IngameChat_SendMessage (Enter in `new_message_text`
or `but_send_mess`, 0x5c10c0) sends the edit text with
Game::Multiplayer::ChatMessage, clears it and hides the panel;
IngameChat_Close hides it; 0x61f760 toggles mode 2 [O]. The port opens the
edit box with Enter, types into it while open, Escape closes it [I: the
key]; the frame and close button follow mode 2 [I]; `|` is drawn as a line
break [I].

**Waiting for players** (`INTERNET_WAITING`; WaitingPlayersWindow
0x5e4640/0x5e3d10/0x5e48a0) [O]: shown or hidden at most every 3 s (3.0 at
0x897ba8); a row per player waited for (name, place colour, no number, the
race panel hidden unless races are on, 0x5eadd0); the bar and countdown
only on the host. The host's bar fills by `seconds * 1e6 / 150000` (100
in 15 s; 0x8a3cf8, 0x8a3cfc), its text `(int)(15 - p * 0.15 + 0.5)` ("%i",
0.15 at 0x8a3ce0), and at 99.99 (0x8a3ce4) the text goes and
`but_kick_player` shows; KickWaitPlayer (bound in code) calls
DisconnectClient (0x5e4c40) [O; REA procedure_assembly ev_5a04a14a...,
read_bytes ev_6c002285..., ev_c346286c..., ev_35e9979c...]. The port asks
for the window after a second without a tick [I], lists on the host the
slots `Session::waiting_for` names and on a client the other players [I],
and the kick is `Session::kick`. The bar's fill is the skin's
`bar_color` FUCHSIA [I: not compared].

**Sync restore** (`syncdlg.rs`; ConfirmSyncRestoreDialog 0x7276f0 [O]):
SYSTEM_MSG titled `#sg01_GenericName`. Host: `#uiSyncContinueMessage`,
Yes reads `#uiStdYes (N)` from 15 down, No; Yes at 0. Client:
`#uiSyncWaitingMessage`, the OK button reads `#uiStdCancel (N)` from 60,
inactive in the last 15 s, leaving at 0. The game waits under it [I: the
original has unloaded the level]. Details and the network side:
docs/net.md "After a drop, a desync, or the host leaving".

**Lobby kick**: MULT_FRACTION_NEW shows the host a kick button on the
other players' rows (0x5ecbc0: MySessionClientID() == 0 and the row's
client != 0); KickPlayer is bound in code (0x5ee5d0) [O]. The port kicks
with `Session::kick`.

**End screen statistics** (AFTERMATH; GameStatistic 0x676340, records
0x6759f0, events 0x676090, dump 0x675e00) [O]: per kingdom days (from 1,
+1 a new day 0x6ad085 while it lives), money (each positive gold change
0x6ad07f of its entities, raised by the gold setters 0x656320/0x6563a0),
own heroes killed, enemy heroes killed, monsters killed (0x6ad00b), own
and enemy buildings destroyed (0x6ad00c). AftermathWindow (0x62e980) names
the `param_LIST` rows `#ui_After_time` … `#ui_After_killed_enemy_buildings`
and fills `TMP_LIST_STATISTIC1..4` (0x62d910) for the player kingdoms
(0x62d540: the player's alone in a single game): `statistic_text` the
player's name (0x62d380: the profile name, 0x4aba10, or the session
name), `player_color` the kingdom colour, `statistic_caption_pos1..7` the
numbers; the rest are hidden. The port counts from `Event::Killed`,
`Event::NewDay` and each entity's gold gained per quant [I: the original
counts every gold change], names the single player from `m2native.ini` /
the system user [I: no profiles], and keeps the counts in the world so its saves carry them, as the original
saves them in the `game_statistic` section (0x86e340, string 0x8b13a0,
`ev_75533c17…`) [O].

**Races and teams**: SelectRaceHuman/Monster exist only with the Monster
Kingdom edition (0x5eb290 tests FUN_00729b00() > 2 and hands the race
string to Game::Multiplayer::SelectRace; the rows show
`img_kingdom_human/monster`) [O]; the race changes nothing
in the loaded game: the choice goes to the lobby's client map (0x5ee170
"OnChangePlayerRace", event 0x6c5683 from Multiplayer.dll
LanSessionClientService::ProcessSelectRace), which only the lobby code
reads (0x5ebd20, 0x5ebea0, 0x5ec2e0, 0x5ec470, 0x5ec6a0, 0x5ece50 for the
row image and name and the two buttons) [O, callers `ev_03062d8b…`];
Multiplayer.dll exports `ClientRace` (0x1000b510) but no shipped module
imports it [O, by search]. So the port shows the race and does not apply
it, like the original. BUTTON_sendTEAM is team
chat; no alliance setting was found in the lobby code [O, by search].

## Edition chooser (`launcher.rs`)

The original's Launcher (Launcher/Launcher.cpp) [O]: GameStateInitEngine
(0x4d41f0) tests the folders `resource.expansion_1..3` (0x74c930); when one
exists it hides the splash and runs `M2_LauncherWindow` (0x40e4f0, built by
0x40e000): `launcher_bg<n>.bmp` (n = 1 + the expansions shown) with
`m2_closebutton` at (405, 68) 32×32, `but_m2` at (100, 100) 300×80 and
`but_mp1..3` for the installed expansions from y 190 in steps of 90, each
`localization\launcher\<name>_n.bmp` / `_h.bmp` under the mouse
(0x40e7c0). A left release (0x40dbd0) picks 0 (`but_m2`) or N
(`but_mpN`), stored as the edition (0x729b00 +0; `> 2` is the Monster
Kingdom test); close quits. The port opens its window on the same
images, centred, when no `--expansion` / `--map` is given, then mounts the
pick, reloads the interface, options and sound and opens the main menu
(the original's is a separate desktop window [I]). Shot: `--menu
LAUNCHER [--cursor X,Y]`.

## Options (`options.rs`, `optionswin.rs`)

`ToggleVsinc_CHECKBOX` is active only in full screen (fill 0x60e550 and
apply 0x60f3c0 set its active state from `screen/full_screen`) [O]; the
real game, windowed, showed it grey [R].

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

Opening the window sets `video_preset` to custom (0x610050 calls 0x60ff20
with 0) [O]. The Low/Medium/High buttons are checkbox-mode buttons, and
0x60ff20 leaves down only the chosen preset's button. Moving a slider does
not change the preset; only those buttons and opening do. The antialiasing
counter is filled when the window opens: "Off" plus each multisample type the
device supports from 2x (0x610050, the list built at start-up by 0x660550
with `MultiSampleSupported` for 2x to 16x) [O]. The port lists the wgpu
device's counts in the same way, out of 2x, 4x, 8x and 16x (see rendering.md),
and the renderer draws at the chosen count. The game stores the shown entry's index + 2 as the D3D
type (0x60f500), which is the right type only while the list has no gaps;
the port stores the entry's name. `ToggleShopAutorisation_CHECKBOX`
(`skip_shop_autorisation`) is filled like the other boxes (0x60f290) but
the layout hides it. `ToggleCheckUpdate` is shown by a flag the game sets
true at start-up (0x86c3bf), so it is always visible, as the layout has it.

The backdrop (layout `OPTIONS`, AL_CLIENT): `m2_bg1` (m2_gui tuv 13,
256×256, opaque dark blue, tiled, unfiltered) tinted `Trans50Dark`
(0x80000000). That gives the uniform half-black veil seen in the game and in
the port [R, run 57044]. A frame that showed an opaque dark gradient instead
would be that texture drawn without its tint. No code path that does this
was found, so it is left as it is [I].

`OptionsSlider` and `Counter` are drawn and stepped by `m2_ui::controls`
(track = width − 2·`slider_hspace`, dents at the `option_values`, buttons
`button_width` wide) [I: the GUI classes' own code was not traced].

### Hot keys

The game has no rebinding: KeyBinder (0x40d8e0) holds debug Alt+Shift
bindings only (0x4577a0), and the hot-key page is fixed text (`#uiHKeys…`,
0x60dd90) [R]. The page lists WASD/arrows, F5 quick save, F9 quick load,
Space pause, +/− speed, F castle and build, ~ focus the selection, J quest
log, B build, Enter/Y and Esc/N, I info, V visitors, G graveyard, 1–4 the
flags, E/Q flag reward +100/+500 [R].

The keys themselves are tested in GAME_WINDOW's key handler 0x626b30 (DIK
codes in static key objects, `0x7c48a0`; button bindings through
`0x409b00` and `0x63d970`) [O]:

| Key | Action (0x626b30) | Port |
|---|---|---|
| Esc | `but_ingamemenu`; closes an open message box (with Enter, Space) | same |
| Space | `BUT_pause_big` | pause (not in multiplayer) |
| I | `BUT_hero_info` | info card |
| G | graveyard window: close if open, else open at the player's first graveyard (0x621000) | same |
| L | Hall of Lords list: close if open, else open at the player's first hall that can offer a lord, selecting it (0x6233f0, check 0x5c0050) | same |
| numpad + / − | COUNTER_game_speed up / down (0x7b3f50 / 0x7b4270) | + (or =) / − |
| F | SelectMyCastleAction (0x6241d0), then the camera event 0x6ad0f0 (0x435460) | select and focus the castle |
| B | SelectMyCastleAction only, no camera move | select the castle, build group shown [I] |
| J | `but_qlog` | quest log |
| 1–4 | `but_create_flag`, `_protect`, `_explore`, `_fear` | flag placing |
| E / Q | flag reward +100 / +500 (0x620000, if the gold suffices) | same |
| F5 / F9 | quick save 0x4ac480 / quick load 0x4abfb0 | same (not in multiplayer) |
| T | multiplayer only: the chat (0x61f760) | chat |
| Alt, right Alt | ReplaceHealthBarMode (0x63da90): every health bar while held | same (0x628570) |
| Delete | 0x624300, only in the debug mode (+200 == 1) | – |
| F1–F12 | 0x4589e0(1..12), only when +0xc4 == 3 (debug) | – |

No key object or `0x409b00` binding tests V (DIK 0x2f), ~ (0x29) or R
(0x13, `but_replay` only) in the exe [O]: V and ~ are in the help text
only, so the port keeps them as defaults [I]; R (recruit at the selected
guild) is the port's own and unbound unless the file binds it. The port
keeps these as defaults in `options::KeyMap` and reads
`{key_bindings {quest_log "J"} …}` from `m2_options.set`, so they can be
changed in the file; the hot-key page shows the game's text and then the
bound keys. There is no in-window rebinding.

Key scroll (M2CameraControl 0x4cb950) [O]: the arrows (DIK 0xc8/0xd0/
0xcb/0xcd) scroll when `cam_enableArrows` is set, WASD (0x11/0x1f/0x1e/
0x20) when `cam_enableWASD` is set and GAME_WINDOW is the top window
(0x61f7f0); forward wins over back and left over right (if / else if).
Each frame moves the target by `speed × dt` along the view's ground axes;
the speed starts at 0, waits `cam_keybScrollDelay`, then grows by
`cam_keybScrollAcceleration × dt` up to `cam_keybScrollMaxSpeed`, and
drops to 0 when no key is held (camera.con: 0.5, 0.04, 1.0). The port
does the same (m2-render `GameCamera::scroll_keys`); [I] "top window" is
no overlay open and the chat not being typed in. WASDCameraControl
(0x4340d0, constant speed +0x5c = 8.0, `m2SetCameraSpeed`) is the other
camera type and is not used by `cam_type "m2"`.
