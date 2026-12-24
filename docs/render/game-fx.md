# Game effects and hero looks

The effects the game starts while it runs, and how a hero's look follows its
level and items. Ported in `crates/m2/src/visuals.rs` (what to show and when)
and `crates/m2/src/models.rs` (meshes on bones, texture variants), on top of
the fx runtime of [effects.md](effects.md) (`m2_render::effects::Effects::spawn`).
The visuals only read the world after a quant: nothing here writes world
state, so the lockstep simulation and its hash are unchanged. The one world
edit is a presentation event, `Event::SpellFx`, pushed next to `SpellCast`.

Labels: [O] read in the binary or the shipped data, [I] inferred, [?] open.
Addresses are Majesty2.exe virtual addresses.

REA evidence:

| short name | what | evidence id |
|---|---|---|
| exe-decomp | REA decompile-all of Majesty2.exe (manifest) | ev_9aafb6b411f7bd09c1e4f4b31e51c855a5c83c6e4214b91b5f92cf9f66ac2f97 |
| asm-547100 | procedure_assembly 0x547100 (fire fx per bone) | ev_30716dae94545d285df4d98e5709ac8571c2085990ea50c47cd386ddb8754174 |
| bytes-8978a4 | read_bytes 0x8978a4: `damage_heavy`, `damage_medium`, `damage_light`, `damage_smoke` | ev_11643fafed3481cb4068dccc632d6f05e2e65f4e45160e70677af861df542025 |
| bytes-8bfb74 | read_bytes 0x8bfb74: `k`, then `velocity` (Missile keys) | ev_57f6653135910eddd3208179106f84942b40f8c69672a5d8ac04097e3b1fb859 |
| str-weapon | search_strings `p_weapon` (0x881e40, 0x881e4c) | ev_b6b5d5c67880068001a9e96d74d7701b5855dee3aa5aa6596c86bdffefa30600 |
| str-fx | search_strings of `hero_levelup`, `blood_splash`, `tracery_`, `nrandomizetracery`, `human_arrow`, `onSpawnMissile`, `chest_fx_point` (7 of 7 found) | ev_879beba5dd12db835526df15a005277991b0ad32fea3e16dbe8b9c266694f492 |

## Action effects

`gamedata/units/action_effects.xml` (every mounted copy; 184 actions once
merged) gives each action an `animation`, a `missile` model and four blocks
`Self`, `Weapon`, `Target`, `Arrow`, each with `event`, `effect` and `bone`
[O exe-decomp 0x4a6020: keys `animation`, `missile` with default
`human_arrow`, `Weapon`, `Target`, `Arrow`]. The event is `onStart` (1),
`onApply` (2), `onSpawnMissile` (3) or `none` (0) [O exe-decomp 0x4a5db0].

The port plays them as follows [I: the consumer of the blocks was not
traced]: `onStart` effects when a unit starts a swing (its `swings` counter
moves), `Self` and `Weapon` on the attacker's bone, `Target` on the target's;
`onApply` effects when the hit lands (the quant's `World::hits`); the
`Arrow` effect rides on the missile from when it leaves.

## Missiles

A shooter (`MissileWeapon::DistanceHit`, 0x44f3b0) finds the `p_missile`
bone of its model, spawns the missile model there and warns when the model
has no `Missile` extender [O exe-decomp 0x44f3b0, strings `p_missile`,
`MissileWeapon: passed arrow model ... has no "Missile" extender!`]. The
models are `entity/items/missile/<name>` (72 files: `human_arrow`,
`elven_arrow`, `tower_arrow`, `firestorm`, `phoenix`, `empty`...); some
carry `FXAttachment {defaults bone fx}` (a fire trail on `firestorm`,
`phoenix`, `darkpriest_trail_fx`) [O data]. The Missile extender reads
`startpt`, `targetpt`, `velocity` (default 10, +0x1740) and a ballistic `k`
(default 0, +0x30) [O exe-decomp 0x723de0, 0x723fd0; bytes-8bfb74].

Flight (Missile quant 0x7234d0, REA assembly ev_a31ad114…) [O]: each quant
the missile steps `velocity · delta` toward the aim across the ground; in
mode 1 (+0x1754, set by the constructor 0x723de0 and never changed by the
reader) its height is the arc of 0x723420 at the new ground distance `s`
from the start: `z = z0 + slope · s − k · s²` with `d2` the squared ground
distance start → aim, `k = 0.01 · d2^0.04` (+0x34) and
`slope = (k · d2 + Δz) / √d2` (+0x30). The step goes along the chord to that
arc point, normalised to `velocity · delta`, and 0x7244a0 turns the entity
onto it. The aim is the target's `chest_fx_point` (0x52b9d0), taken again
every quant. The missile is deleted in the quant where `velocity · delta`
reaches the remaining ground distance, so it ends one step short of the
chest, 0.1 to 0.8 m [R].

Recorded (tools/oracle/record_missiles.js on single_01, 23 flights:
hunters' arrows and the guard tower's): velocity 13, mode 1 in all; flights of
3 to 12 quants; the heights follow the chord-stepped arc to about 1 cm
(test `missile_arc_matches_recording`) [R].

The port draws each `World::missiles` entry as its action's model, moving
across the ground from the shooter's `p_missile` to the target's
`chest_fx_point`, timed to arrive when the world lands the hit, at the
height of the same arc and pointing along its tangent (`visuals::arc_point`)
[O][R]. Like the original it stops on its last whole step of 13 m/s ×
the quant (0.65 m with the port's 50 ms quant; `visuals::last_step`), 0 to
one step short of the chest, and holds there until the world lands the hit
[O][R]. A track shorter than one step is never seen, as the original
deletes such a missile on its first quant: the port draws neither its
model nor its fx (`Flight::hidden`); the hit still lands [O].
Round 4 and earlier drew a straight line. The model's x axis points along the flight
(the arrow mesh lies along +z of a bone whose orientation maps it to model
+x [O human_arrow.mdl]). Its `FXAttachment` fx and the action's `Arrow` fx
follow the missile (at the model origin, not on their bones [I]) and stop
when it lands.

## Hit splash

`SplashHitProperty` (registered as the entity property `splash_hit`,
0x865590 → factory 0x566ae0) holds an fx `name` and a bone `place`, by
default `blood_splash` on `chest_fx_point` [O exe-decomp 0x566530, 0x566770].
Fourteen unit defs set it as `{".splash_hit" {name ...}}` (an earlier
grep missed the leading dot) [O data grep]: the goblin spearmen
`blood_splash`, the skeletons, skeleton archers and liches
`skeleton_splash`, the ghost `""` (no splash); the rest keep the defaults.
The port reads the def's name and place (`DefData::splash`) and plays it on
that bone for each hit with damage above 0 on a unit; an empty name plays
nothing [I: when the game plays it was not traced].

## Level up

The Level extender, on notify 0x35 with its flag set (0x56af00), calls
0x56ab20, which spawns the entity tagged `hero_levelup`
(`entity/fx/common/hero_levelup.def`) on its owner (0x744b80), then raises
the `level_up` tag on the owner [O exe-decomp 0x56af00, 0x56ab20, 0x8656d0,
0x86f130]. The port plays `hero_levelup` at the unit on `Event::LevelUp` and
keeps it on the unit while it runs [I: the follow].

## Visual state effects

A building's `"visialstatemanager"` lists descs `{enable STATES} {ref BONE}
{name FX} {effect} [{single}] [{detachoff}] [{looped}]` (loader 0x42e090).
0x535a30 mode 1 spawns the effect at the bone, found from the entity's root
so the pieces' bones count (audio.md "Doors") [O]. The lasting ones:
`fx_torch_fire` on the castle's torches (IDLE, BUILDING), `tavern_light` on
the tavern, statue and hunters' guild, `light_market` on the market,
`dragon_lair_light`, chimney smoke `smoke_radial_start` while PEOPLE_INSIDE
[O data].

Port (`Visuals::building_states`, `Models::state_fx`): each seen, standing
building runs the fx of every effect desc whose states hold, at the bone in
the model or a `structure` piece, through the def scale, facing and spot;
an fx that ends starts again. States [I: the manager's switching was not
traced]: IDLE once built or BUILDING while under construction, plus
PEOPLE_INSIDE while a unit is inside, else NO_PEOPLE_INSIDE; BROKING is
never raised (each shipped desc naming it names IDLE too); the door states
stay with the sound. Not compared with real frames yet.

## Burning buildings

On a health change (old percent `a`, new `b`, exe 0x547320) the building
walks its model's bone tree (0x547100) and, for each bone whose name starts
with `fire_25_`, `fire_50_` or `fire_75_`, links one fx to the bone picked by
the character after that prefix: `h` → `damage_heavy`, `m` → `damage_medium`,
`l` → `damage_light`, `s` → `damage_smoke` [O asm-547100: the `find(prefix)
== 0` test, `operator[](8)`, the jump table on `c − 'h'`; bytes-8978a4]. Fires
of threshold t start when health falls from above t to below it and are
removed when it rises above t again; at 0.001 % or below (destroyed), and
while the building is being built or upgraded, the path at 0x5476fb runs
instead [O exe-decomp 0x547320; I: that path removes them all]. Shipped
models carry such bones, e.g. guild_warrior: `fire_25_light_01`,
`fire_25_smoke_01`, `fire_50_heavy_01`, `fire_50_medium_01/02`,
`fire_50_smoke_01`, `fire_75_heavy_02`, `fire_75_light_01`,
`fire_75_medium_01` [O data].

The port keeps the set of burning fires equal to the bones whose threshold is
above the current health (same result as the crossing rule when the health
starts at 100 %). The fx matrix is the bone's world matrix (as map models are
drawn, bone world then entity matrix) with row 1 negated, which is how
eLinker::UpdatePosition places a linked entity (scene.dll 0x1008b9f0, see
`scene.rs`).

The fires are not scaled by the building's health: 0x547320 only crosses the
25/50/75 thresholds and links fxs of fixed size [O exe-decomp 0x547320]. A
larger fire in grabs of the real game comes from more bones crossing, not
from a scale.

A breaking building piece of a rigid-body building (flag +0x3a, eRigidBody)
switches its volumes off once its velocity and angular velocity rest
(0x540100 six times) and, with 50 % (the synced randomizer's bit 8), spawns
`building_broken_parts` at the owner's position; after its +0x90 delay it
fades at delta / 6 [O exe-decomp 0x540f60]. The port has no rigid bodies: a
piece that goes from a damaged building falls from its bone height under
9.81 m/s² [I: a scripted fall], then with 50 % (a hash of owner, piece and
time) spawns `building_broken_parts` where it lands and fades over 6 s
(`Models::site_at`, `debris`; `Visuals::update` spawns the dust). The piece fades as the
BuildingPiece quant does (0x540f60): a broken piece goes from its opacity to
0 at delta / 3 (3 s, flag +0x64), a new piece fades in at delta × 0.25 (4 s,
flag +0x66) up to 0.99 − delta × 0.5 [O exe-decomp]. The port
(`Models::site_at`) fades a piece out over 3 s when it goes and in over 4 s
when it appears after the building was first seen; pieces present when the
building comes into view do not fade in [I].

## Entity opacity

xEntity::xOpacity in scene.dll's eScene::Paint (0x1009faf0) [O]: an entity
under 1e-5 is not drawn; below 1 its draws move to the `alphazwrite` layer
with alpha round(o × 255), and only alpha ≥ 0x33 casts a shadow. The port
(`models::fade_draws`, the shader's `misc.z`) multiplies the draws' output
alpha by the opacity, turns opaque and alpha-tested draws into blended ones
on that layer and drops their CAST flag under 0x33 / 255. Users:
* fog of war: EntityOpacityHelper (0x59d000) moves an entity's opacity by
  ± delta a second towards shown or hidden, a one second fade;
* corpses: UnitDeath (quant 0x553e90, phases 0x553090) after the death clip
  (notify 0x37) takes off delta / `unit_putrefaction` (1.5 s, death.inc
  long_phases) [O]; the port fades from the end of the death clip.
  Recorded (tools/oracle/record_death.js, single_01, game clock per quant)
  [R]: 6 rats went from phase 0 (dying) to phase 2 after 1175 to 1182 ms (the
  death clip), with the phase's deadline +0x40 1500 ms later; each was
  deleted in the first quant after that deadline (1546 to 1548 ms into
  phase 2), so death clip, then a 1.5 s fade, then gone, as the port does.
  A skeleton with a grave went on to phases 6, 4 and 5 (the grave);
* building pieces (above);
* the ruin: SoftDeleter (0x744ca0, 0x745080) sets the opacity to the time
  left over the total, at least 0.01; a destroyed non-structure building
  gets 6 s (0x547eb0 calls 0x745080(owner, 6.0), and soft-deletes its +0xe8
  linked entity over 6 s too) [O exe-decomp]. The port fades the ruin's
  pieces by `models::ruin_opacity` (test `ruin_fades_over_six_seconds`).

Damaged map buildings (round 3, [R] against the real castle at 40 %): below
full health a map building leaves its static mode, so its static model
(`castle_l0`, `castle_l0_nati_`) goes and its single pieces show without
the ones broken off. The port precomputes the hidden pieces per 5 % step at
load (`Scene::health_hidden`, the fall order of crate::buildings) and
switches the static draws (`game::hide_ruins`). Round 4 logged the real
damage (`tools/oracle/record_pieces.js` on 0x5485c0 and 0x53fdb0): from
100 % to 40 % in one step with no hit point the real castle broke the same
14 pieces as `pieces::fall`, top first [R]. Round 3's "more pieces lost in
the real game" was the port's frame: its castle had been repaired above
65 % by then. The pieces rise again with the health step as peasants
repair.

## Hero equipment (ItemsAttachment)

`gamedata/units/unit_decour.xml` `Units/Unit` gives a class its
`Upgrades/Item` list (`level`, `name`, `attachpoint`; loader 0x711f20) and
its `Armour/Set` grades (`texture`, `fx`, `fx_bone`, `soundtype`, ...; loader
0x64b130) [O exe-decomp]. Weapons (`Weapons/WeaponGroup/Weapon`) may carry a
glow `fx1` (e.g. `weapon_glow_dagger_dk`) [O data]. Weapon models hang on
`p_weapon`; the knife-like level 1 upgrades use `p_weapon_ext` [O str-weapon,
exe-decomp 0x647c70, data].

The port draws, on each hero, the model of every `Upgrades` item its level
has reached on its `attachpoint` (a later item on the same point replaces an
earlier one [I]) and its weapon model on `p_weapon`; the armour grade's `fx`
on its `fx_bone` and the weapon's `fx1` (on `p_weapon` [I]) run while the
hero has them. An attached model's matrix is the bone's world matrix with row
1 negated (the linker rule above), which cancels the y mirror at the root of
the item's own model.

## Texture modifiers (M2TexModManager)

Unit materials name textures with a modifier suffix: `hero_X_diffuse#armour0`
… `#armour3`, `hero_X_tracery_#0` … `#3` [O data]. M2TexModManager
(ctor 0x7257e0) goes over its eTexModder's slots and, for each slot whose
name contains `tracery_`, picks one of the slot's values with `rand() % n`,
unless the def says `nrandomizetracery` [O exe-decomp 0x7258e0, 0x725bd0].
The armour `texture` value (`armour0`..`armour3`) is the value for the armour
slot [I from the data: the Set's `texture` matches the `#armourN` names].

The port, per modded draw: a `tracery_` slot shows variant `hash(id) % n` of
the shipped `prefix#N` files (the game's `rand()` is not the synced
generator, so any stable pick is as good [I]); an `#armour` slot shows the
hero's armour grade `texture`.

## Spells

`gamedata/magic/spells.xml` spells carry `player_spell_gfx` and `target_gfx`
[O data]; the spell loader 0x480b00 keeps them at +0x68 and +0xa0 (with
`cursor_cast_gfx` at +0x84, the wand's cursor) [O].

* `player_spell_gfx`: 0x5ad350 spawns it at the wand's point (Vec3 at the
  user action +4) and pushes (entity, now + 10000) onto a deque (0x5ae9c0)
  [O], taken to be its deletion 10 s later [I]. It runs from the
  SpellCastUserAction constructor 0x5ad4a0 for the local cast and from the
  apply 0x5ad550 for a peer's cast of a spell without `local` [O]. An
  `instant` spell (+0x131) would use a point picked from the screen
  instead; no shipped spell sets `b_instant` [O data].
* `target_gfx`: the cast 0x47f400 spawns it on every target after its
  health change, linked to the target's root bone (0x744b80 → 0x7453b0:
  eBone::Find of the root's name, linking mode 4) [O].

The port (`Visuals::spell`, `Event::SpellFx`) does the same: the gfx on the
ground at the cast point, stopped after `SPELL_GFX_MS` (10 s) if still
running, and the target gfx riding each target's root [O]. Not compared
with real frames.

## Checking

`m2 --map single_01 --fxdemo --ticks N --shot out.png [--select DEF
--distance M]` sets up a level 15 death knight with the best armour and
`hero_death_knight_sword05`, a warrior, a hunter and a mage at their best
armour, five rats of an enemy kingdom, and the castle at 40 % health, then
draws the frame off-screen. Checked by eye in port frames: weapons in hand
(sword with its glow, bow, staff), the knight's level 15 straps and mask,
armour glows, arrows in flight with trails, the level-up sparks, smoke and
flames on the castle. Not compared with frames of the original yet: the
oracle tools have no frame grab (D3D9 back-buffer read-back) [?].

## Not done yet

* Frame comparison of missiles, the refraction layer and the visual state
  effects with the original game (missile flights were compared as
  recorded positions, not frames).
* The exact consumers of the action effect blocks, the splash and the spell
  gfx (when and on which bone the game starts them).
* Effects on the bones named in `FXAttachment` of missiles (played at the
  missile origin).
* Rigid-body physics of broken pieces (a scripted fall stands in), construction and upgrade effects beyond the
  piece build-up ([buildings.md](buildings.md)), `RandomizerLootPickUpStrategy`
  painters, VisualPatchesManager mesh swaps (`visual_patches.xml`: the
  alternative castle and the evil and graft packs, shop items).
* Per-bone mirrors of spawned buildings: their pieces use a conjugated bone
  (`Models::site_at`) while fires use the map-model rule.
