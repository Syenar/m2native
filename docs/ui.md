# Interface (m2-ui)

`m2-ui` rebuilds the game's interface from the player's own data: window
layouts, the skin's texture registries, bitmap fonts and the compiled string
table. It lays windows out, routes mouse input to events, and turns a window
into a flat list of textured quads. A small CPU rasterizer turns that list
into an image, so screens can be checked off-screen (`m2tool ui shot`). A
renderer can implement the `Painter` trait to draw the same list on the GPU.
The crate does not depend on `m2-render`.

Addresses are virtual addresses in the Steam build of `Majesty2.exe`
(image base 0x400000).

All addresses were checked with REA. `REA evidence` lines cite the
decompile-all output by short name (`<module>-decomp`, file `<addr>.c`) and
MCP results by their full evidence id:

| short name | file | manifest evidence id |
|---|---|---|
| exe-decomp | Majesty2.exe | ev_9aafb6b411f7bd09c1e4f4b31e51c855a5c83c6e4214b91b5f92cf9f66ac2f97 |
| ui-decomp | ui.dll | ev_91d084dc864750a9615d37dd35693517765a2c3b60505a57a11eb0297e9371cb |

## Where the interface lives

The game's GUI library ("enGUIne", C++ namespace `GUI::`) is linked
statically into `Majesty2.exe`. `ui.dll` is something else: the `xUi`
toolkit used by the developer tools (the editor and the console skins under
`interface/skin`). The game does not use it for its menus or the HUD
[unconfirmed]. (The exe itself also links `xUi` classes, such as
`xUi::eDialog` and `xUi::eDDAEditor`, for its editor dialogs.)

Folders come from `/folders.xml` (windows-1251), platform `Platform_PC`,
section `GUI`. `GUI::Platform::Init` (0x7c38f0, `GuiPlatforms.cpp`) runs
0x7c3a20 for each platform; it reads `rootPath`, `locPath`,
`editorRootPath`, `editorLocPath`, `texturesPath`, `fontsPath` and
`commonPath` from section `GUI`:

| key | value |
|---|---|
| `s_rootPath` | `/interface/enguine/` |
| `s_locPath` | `/enguine/` (the localized overlay, mounted from the localization paks) |
| `s_texturesPath`, `s_fontsPath`, `s_commonPath` | textures, fonts, colours |

A resource path is looked up in the localized folder first, then under the
root. `settings.xml` names the current skin (`GENERAL`); `skins.xml` gives
the skin's folder, its `TEMPLATES\` and `WINDOWS\` folders and the window
registry `WINDOWS.XML` (`<s_NAME>file.xml</s_NAME>`).

REA evidence: exe-decomp 0x7c38f0.c, 0x7c3a20.c, 0x7c3880.c; ui-decomp
(`xUi::` classes throughout); MCP search_strings
ev_9c0fed23f9a36b61b2f967afd39297cfd5c4e3fc63cf66024dad34ea7b553b0e
(`Platform_PC` at 0x8ce8a4); read_bytes
ev_ecefaa195efdbe389be12170af58e2eeb9abe77bd6704640d3d808971c9d9546
(section name `GUI` at 0x8807e4). The earlier "loader around 0x800057" was
wrong: 0x800057 is inside 0x7fff90, an activation dialog.

## Data files

All interface files are XML. Windows and templates are UTF-8; registries are
windows-1251; `/folders.xml` declares its encoding. The parser in
`xml.rs` handles all three, plus binary TXML (`txml binv2.0`): the
expansion 2 pak ships `textures.xml` in that form.

| file | content |
|---|---|
| `textures.xml` | named texture files: `tex_file` (DDS) and `tuv_file` |
| `texture_units.xml` | a named rectangle of a texture: file, tuv index, mirror bits, stretch, filtering |
| `texture_sets.xml` | a named 9-slice style grid: row and column tracks (fixed or auto with a coefficient) and per-cell tuv index and fill mode |
| `fonts.xml` | font name, page texture, glyph table and baseline |
| `common/colors.xml` | `<COLOR name value="0xAARRGGBB"/>` |
| `skins/general/defaultpropertyvalues.xml` | default properties per component type |
| `skins/general/templates/templates.xml` | named component templates |
| `skins/general/windows/*.xml` | window layouts |
| `/localization/locdata.md` | compiled string table (below) |

`textures.xml` and `texture_units.xml` exist in several paks. They are in
`FileSystem::XMLFileMerger`'s table at 0x8c1b58 with the generic merge
(0x730330), which appends the children of every copy in mount order
[unconfirmed: REA has no function at 0x730330, so its body was not read]. With a
last-copy-wins reading, 239 texture names used by the base game's windows are
undefined; after merging, 20 remain (below).

A `.tuv` file is text: `TUVTXT`, `TUVCOUNT n`, `TUVBASE w h`, then `n` lines
`x0 y0 x1 y1` in pixels of a `w`×`h` page.

REA evidence: exe-decomp 0x7309c0.c (`XMLFileMerger::NeedFileMerge`, 16
entries of {name, function}); read_bytes
ev_4b7679507f15b1058c0ab4bb7264e911c4669adda92e0924e0f8fb82272851ca (table)
and ev_9a6a76c1df75ee5cf270a4c8788971b84449feb696831e061376660c1e0eff3b
(names: `/textures.xml` and `/texture_units.xml` both map to 0x730330);
inspect_native_instruction
ev_8b820af57cdce2d4d64d3dd054ffd4bf3e2d20a5f01d0c0891ddab6fdc38d72c (0x730330
is code, reached only through the table).

## Components

The component loader (0x7815b0) reads `s_name`, `s_alias`, `tabOrder`,
`template_name` and `is_template_instance`. A template instance is first
cloned from the template (0x789ad0); then `difference_list` (0x786320)
overrides properties, and `events`, `components` and `link_table` follow.
Defaults come from `DefaultPropertyValues.xml` (loaded unconditionally,
0x78d5b0). The `DefaultPropertyList` path (0x7bc1b0, 0x78d8b0) runs only if
a skin flag at +0x41 is set. The constructor (0x78d6b0) clears that flag
and its setter (0x78a820) has no callers, so `m2-ui` does not apply that
list. The binary skin path (0x78d470, which asks for `DataCompiler.exe`) is
also unused: no binary skin ships.

Property names carry a type prefix (`i_`, `b_`, `s_`, `f_`). They are
registered at 0x7ba6d0 (geometry, align, borders, proportions, clip, drag),
around 0x7b6030 (panel `texture`, `adjust_bounds`, `color`) and at 0x7c5110
(text: `font`, `font_color`, `caption`, `word_wrap`, `kerning`, `spacing`,
`text_dx`, `text_dy`, `text_align`, `start_string`, `crop_text`,
`formatted_mode`, `colorized`, `max_text_length`, `underline`, `crossout`).

Events are `<s_MT_MOUSELCLICK>ActionName</…>`. A link table maps an alias to
a child property (`s_child_name`, `s_child_property_name`); setting the
alias sets the child's property. `<regions>` (`RectRegion`) hold rectangles
cached by the editor; the game does not need them, and `m2-ui` uses them only
to check its layout (below).

REA evidence: exe-decomp 0x7815b0.c, 0x789ad0.c, 0x786320.c, 0x78d5b0.c,
0x78d8b0.c (calls 0x78d5b0 first, then reads `DefaultPropertyList.xml` only
if +0x41), 0x7bc1b0.c, 0x78d6b0.c (+0x41 = 0), 0x78a820.c, 0x78dad0.c (binary
skin 0x78d470 only when the flag at +0x155de is set), 0x78d470.c,
0x7ba6d0.c, 0x7b6030.c, 0x7c5110.c; MCP xrefs
ev_90693dc911beca1eac9c6fb35e87bdf9950e62e48e2355d46dfd81aa1a9e026d (no
references to 0x78a820).

## Layout

**Alignment names** (0x7ba570): `AL_NONE` 0, `AL_CLIENT` 0x1, `AL_CENTER`
0x10, `AL_TOP` 0x100, `AL_BOTTOM` 0x1000, `AL_LEFT` 0x10000, `AL_RIGHT`
0x100000, `AL_VCENTER` 0x1000000, `AL_HCENTER` 0x10000000, `AL_VCLIENT`
0xa, `AL_HCLIENT` 0xa0. The parser (0x7bbe50) does not split on spaces: it
ORs the flags of case-sensitive markers found anywhere in the string
(0x7bb910): `_NO`/`_DE` (none), `_CL`, `_CE`, `_TO`, `_BO`, `_LE`, `_RI`,
`_VCE`, `_HCE`, `_VCL`, `_HCL`. So the shipped typos work the way the game
reads them: `AL_RIGHTAL_BOTTOM` is right|bottom, `AL_CLINET` and
`CL_CLIENT` are client, and `AL_HLEFT`/`AL_HRIGHT` are nothing.

**ApplyAlign** (0x7be280) rewrites left/top/width/height from the parent's
size (or the screen size, 0x797780, for a root). The original values are
saved first; `AL_NONE` restores them. `widget.rs` ports the function branch
for branch: client (with left/right/top/bottom variants), vertical client,
horizontal client, centre, vcenter/hcenter alone, and then left, top, right,
bottom with their centring modifiers. Right and bottom use the component's
`right`/`bottom` values as margins.

**UpdateRect** (0x7bd220), run after alignment:

1. With `parent_proportions`, width and height are `of_parent_width` and
   `of_parent_height` percent of the parent's size.
2. If `can_be_outside` is false, left is clamped to `parent width - width`,
   then to at least 0, and top the same way (a root measures against 0×0).
3. The absolute position is the sum of the ancestors' left/top. The client
   rectangle is (left + x, top + y, width, height). The outer rectangle
   subtracts `left_border`/`top_border`. In `m2-ui` the right and bottom
   borders grow it (inferred from the property names) [unconfirmed].

**Check against the editor.** `m2tool ui regions` lays out every window at
the size its root was saved at and compares each component with the
rectangle the editor stored for it. 2,122 of 2,147 regions in 79 windows
match exactly. The 25 that differ:

- 19 are in `GAME_WINDOW`, under `ENTITY_INDEX` (`AL_RIGHT`, `right` = -5,
  `can_be_outside` false). The clamp in step 2 moves it 5 pixels left. The
  editor saved its regions without that step.
- 6 are in `TMP_LIST_CAMPAIGN` and `TMP_CAMPAIGN_SELECT`. Their children
  were saved while the template sat inside another window (a constant
  offset).

REA evidence: exe-decomp 0x7ba570.c (names and values), 0x7bbe50.c (ORs 12
calls of 0x7bb910), 0x7bb910.c (markers, `std::string::find`), 0x7be280.c
(calls 0x797780), 0x797780.c, 0x7bd220.c (percent of parent with integer
`/ 100`; clamp to parent size minus own size, then to 0, when the
`can_be_outside` value is false).

## Drawing

- **Texture lookup.** A component's `s_texture` names a texture set, then a
  texture unit, then a texture file. Names are case-insensitive.
- **Units.** `TextureUnit::Draw` (0x7982d0) draws one rectangle. Mirror bit 1
  flips it horizontally, bit 2 vertically. The filtering byte (+0x65) goes to
  the driver's DrawRect (vtable +0x20).
- **Sets.** The set builder (0x799520) splits the component into rows and
  columns. Fixed tracks keep their size; auto tracks share the rest by
  coefficient. Each cell has a fill mode:
  - 0: one stretched quad;
  - 1: tiles at native size, the last one cropped;
  - 2: tiles with alternate tiles mirrored.

  A cell with tuv index -1 is built but flagged (+0x40), and the submit loop
  (0x799ea0) skips it. `BG_GRAD_FR` uses this for an empty centre.
- **Loaders.** Set XML: 0x79a470. Unit XML: 0x798ad0 (reads `mirror`,
  `stretch`, `filtering`).
- **Buttons** pick their state texture (normal, highlight, down, disabled)
  and the matching label font and colour.
- **Children** are clipped to the parent when `b_clip` is set.

**Fonts.** `FontsManager::LoadFonts` (0x7d5ae0) upper-cases the names and
reads `baseline`. A font page has 224 glyphs, for code page 1252 bytes
32–255. Glyph lookup and width (0x7e19f0):

- The index is the byte minus 32. Control bytes use glyph 0 (the space).
  Bytes 0x80–0xff (negative as `char`) take byte − 32 the same way.
- The width is the rectangle's width in texture coordinates times the page
  width, truncated (the x87 control word is set to round toward zero).
- An index past the glyph table uses a default rectangle (0xa0d7f8: u 0 to
  1), so its width is the page width. With 224-glyph fonts only byte 0 gets
  there.
- Widths are cached per glyph at +0x34.

A string's width (0x7e1ae0) is the sum of glyph width plus `kerning`. In
password mode it is n × (width of `*` + kerning).

**Text alignment.** The names are at 0x7c5010: `TAL_LEFT` 0, `TAL_RIGHT` 1,
`TAL_CENTER` 2, `TAL_WIDTH` 3, `TAL_TOP` 4, `TAL_BOTTOM` 5, `TAL_VCENTER` 6,
`TAL_VHCENTER` 7. The line start is computed at 0x7c5e70:

- right: box − text;
- centre: (box − text) / 2, integer division;
- width (justify): the space width becomes
  (box + spaces × space width − line width) / spaces.

`m2-ui` justifies only lines that wrapped. The flag that disables
justification (the function's second argument) is taken to mean "last line
of a paragraph"; that is inferred [unconfirmed].

REA evidence: exe-decomp 0x7982d0.c (mirror bits 1 and 2 of +0x60; byte
+0x65 passed to the driver's +0x20 call), 0x799520.c, 0x799ea0.c (0x44-byte
cells, skipped when +0x40 is set), 0x79a470.c, 0x798ad0.c, 0x7d5ae0.c
(`toupper`, `baseline`), 0x7e1ae0.c, 0x7c5010.c, 0x7c5e70.c (right: box −
text; centre: `/ 2`; justify only when the second argument is 0); MCP
procedure_assembly
ev_58422326c147bc31bb750abcf4da951dbf752a8fe78cb52fecd20acb86d2b733
(0x7e19f0: `SUB EAX,0x20`, `OR EAX,0xc00` before `FISTP`); read_bytes
ev_8ac50859522d3fa3c765232521cc66e4365303ef22c191ac8c6f1fe3d755a41e
(0xa0d7f8). The earlier "unit XML near 0x7988f0" was wrong: 0x7988f0 is a
small helper, the unit loader is 0x798ad0.

**Tags.** Localized strings use only two tags: `<font face color>` and
`<block align indent bottommargin>`. `text.rs` parses both and wraps words
when `word_wrap` is set.

## Strings: locdata.md

`/localization/locdata.md` is a memory image written by the game's own
string table. The loader is at 0x774e10:

- Magic `mdmp`, version 0x000ffa07, then a 0x2d3810-byte image copied into
  the table object at +4.
- Pointer fix-ups: 0x774950 (rows) and 0x777a60 (string buckets).

Offsets from the image start (file offset 8):

| offset | content |
|---|---|
| +0 | code page (1252 in the English data) |
| +4 | row count (7,265) |
| +8 | rows of 16 bytes: key string id, table pointer, value string id, table pointer |
| +0x3c008 | string table: bucket count (19,200), then 0x58-byte buckets |

A bucket holds a count and up to seven items. Each item is: offset (from
the string table start), length, row or -1. The string with id `i` is item
`i / buckets` of bucket `i % buckets`.

Keys are stored upper-case with their `#`. All 7,265 rows resolve, and each
key's row index matches its own row. `Localization::resolve` maps `#KEY`
text to its value and leaves other text as it is.

`localization/*.loctable.xml` are SpreadsheetML tables, the source form of
the same strings. `loccolumns.xml` gives the key column (1), the value
column (5) and the code page. `m2-ui` loads them after `locdata.md`, so mod
tables (`m2_mod.loctable.xml`) add keys.

REA evidence: exe-decomp 0x774e10.c (signature 0x706d646d `mdmp`, version
0xffa07, read of 0x2d3810 bytes to +4, then 0x774950 with +0x3c00c),
0x774950.c (16-byte rows from +0xc; count at +8; fields +4 and +0xc
relocated), 0x777a60.c (0x16-dword buckets, 3-dword items). The table
offsets, counts and code page come from the shipped file.

## Input

`Window::handle` takes mouse moves and button presses. It hit-tests children
front to back (last child first). It skips hidden components and those
marked `transparent` or `mouse_transparent`. An inactive component is still
hit; it shows its disabled texture. It produces:

- `MT_MOUSEENTER`, `MT_MOUSEEXIT`, `MT_MOUSEMOVE`, `MT_MOUSELDOWN`,
  `MT_MOUSELUP` and `MT_MOUSELCLICK` (and the right-button forms), each with
  the action named in the layout's events;
- `mouse_enter_sound` and `mouse_down_sound` as sound events. `PUSH_BUTTON`
  and `SELECT_BUTTON` are `sound/interface/gui_button/*.wav`;
- focus for `wants_focus` components and the `checked` toggle for
  `checkbox_mode` buttons.

The main menu's Campaign button yields `OpenCampaignMenuAction`.

**Keyboard focus** [O exe decompile-all]. The GUI manager keeps a focus
list (+0x1c) and the focused index (+0x28, −1 for none). The list is every
`wants_focus` component in tree order (0x7c0dd0: the component, then its
children). A left press on a `wants_focus` component focuses it
(0x7942d0 → 0x793cc0); a press elsewhere leaves the focus. Tab
(DirectInput 0x0f, unless the manager's flag +0x84 is set; also on key
repeat, 0x7947a0) moves it to the
next component in the list that is itself `visible` and `active`, wrapping
after the last (0x793e10); `tabOrder` plays no part. Changing the focus
calls the old component's vt+0x44 and sends it 0x35, then the new one's
vt+0x40 and 0x34 (0x793a40, 0x7ba440, 0x7ba420); an Edit gives the focus
up on Enter or Escape. The only writer of +0x84 found is the shop login window (0x5fdc00, with
`wait_text` / `progress_wait`), which sets it while a request of the
singleton 0x471be0 is pending (its +0x28 or +0x2c non-zero), so Tab does
nothing while the shop waits [O; that *(window+4) is the GUI manager is
inferred]. The port has no shop window. Port: `Window::focus_next`, used for Tab in the
in-game windows; the multiplayer popup's Tab between the name and password
boxes is the same rule.

## Lists

`ControlsList` rows are built from templates (`list.rs`):
`Window::fill_list` instances `s_template_name` once per item as children
`item0`, `item1` … stacked at the template height plus `i_item_border`,
in the game's columns (below), and puts `s_template_selected` under (or
over, per `s_template_place`) the selected row. A template is
looked up in `templates.xml`, then as a window layout of that name (the
mission rows `TMP_LIST_MISSION` and `TMP_SELECT_MISSION` ship as layouts).
`ListItem` sets captions of named children of a row (`mission_name`).
`Window::list_item_at` maps a click to a row. The m2 program fills
`LIST_mission`, `list_save`, `list_load` and `list_campaign` this way
(docs/saves.md).

**GUI::ControlsList** (0x7ab950, properties 0x79dbe0) [O exe
decompile-all; vftables via REA read_bytes]. `panel_orientation` picks an
orientation strategy: `VERTICAL` (0x8cd6b0), `HORIZONTAL` (0x8cd684) or
`SYSTEM_SCROLL` (0x8cd6dc), anything else `VERTICAL` (0x7aad30).
- *Scroll buttons.* VERTICAL and HORIZONTAL lists make the Buttons
  `scroll_button_prev` / `scroll_button_next` (`button_prev_texture`,
  `_down_`, `_disabled_`, `_highlight_`; actions ActionScrollToPrevItem /
  ActionScrollToNextItem, the wheel ActionMouseScrollItems; 0x79f0d0),
  centred across the list's ends (0x7a3fb0). 0x7a25a0 shows them when
  `show_scroll_buttons` is set and the lines are more than `size_rows`
  (`size_columns` for HORIZONTAL), else hides them, and has the iterator
  switch them: back on while the view is past the first line, on while
  lines are left after it (0x79ec50); a cyclic list's are both on
  (0x79efd0). 0x7a3fb0 / 0x7a5150 centre them across the list (sized to
  its shown items by 0x7a27a0), `prev` `buttons_border` before its start
  and `next` `buttons_border` past its end. Only `LIST_magic` has
  textures for them (`buttons_border` −5: 5 pixels out on each side).
  The wheel's ActionMouseScrollItems has no action class (the string is
  used only in 0x79f0d0; only Prev/Next register, 0x7a9b80 / 0x7a9be0), so
  the wheel on them does nothing [O; I an unknown action is ignored].
  Port: `Gui::list_buttons`, drawn after the rows (normal, down, disabled,
  highlight; an empty one keeps the normal texture) and clicked through
  `Gui::scroll_bar_input` (`Window::list_step`). [I] a Button is its
  texture's size (`adjust_bounds`), else the BUTTON default 48 × 48, so
  lists without textures get invisible buttons, as in the game.
- *Scroll bar.* A SYSTEM_SCROLL list makes a ScrollBar `scroll_bar`
  (0x7a70c0) from its `sb_button_inc/dec_texture`, their
  `_highlight_texture`s, `sb_scroll_line_texture` and `sb_slider_texture`.
  0x7a4e20 puts it beside the list: top 0, left = `width` +
  `buttons_border`, the list's height. 0x7a45c0 gives it `size` = items −
  `size_columns` × `size_rows`, `step_size` and `wheel_size` =
  `scroll_speed`, and `page_size` = `size_rows`. It shows under the same
  rule as the buttons. When its position changes, 0x7a9320 steps the rows
  from the top that many lines (0x7a8c60); a step stops once the lines
  left fit. Port: `Gui::list_bar`, drawn after the rows and driven by
  `Gui::scroll_bar_input` like a ScrollText's bar (press, click, track,
  slider drag); such a list keeps all its rows, the ones out of view
  hidden (`Window::place_list`), and `fill_list(…, None)` keeps the
  position. The HUD, the dialogs (save, load, missions, options) and the
  multiplayer menu route the mouse to it. A step is a line: a row of
  `size_columns` items (the bar's size counts items, its steps lines).
  The wheel over such a list (`Gui::wheel_scroll_hovered`, as over a
  ScrollText) moves the bar one step of max(`scroll_speed`, size ×
  `scroll_speed` / 100) per notch in the HUD, the dialogs, the options
  and the multiplayer menu [I that the wheel over the rows reaches the
  bar]; elsewhere in the dialogs the wheel keeps its row per notch.
- *Rows and selection.* An unnamed row is `item` + a counter (0x7a9c40).
  Each row gets its own selection template, made after it or, with
  `template_place` `BOTTOM`, moved under it (0x77b900), and shown while
  the row is selected (0x7a82d0); the port makes one for the selected row.
  0x7a82d0 also ANDs every row's `color` and `font_color`, and those of
  everything in it, with `color_selected` (when selected) or
  `color_not_selected` (0x7a31c0, 0x7a62a0, which keeps the first
  colours). Nine lists (the graveyard, flag heroes, lord choice,
  resolutions, quests and the multiplayer lists) have `GUI_ITEM_NO_SELECT`
  (0xFFC0C0C0), so their other rows are dimmed; the rest are white.
  `selection_strategy` (NO_SELECTION, CHECKBOX, RADIOGROUP, RADIO_OFF)
  picks how a click selects; the port's callers keep the selection.
- *Columns.* Items live in a vector of columns (+0x1958). AddItem
  (0x7ac7a0) appends to the last column and calls for a new deal
  (vt+0x88 = 0x7ac320): every item, in the order of the number after
  `item` (0x7ab3d0 with SortItemsByName 0x640280), is dealt round
  `size_columns` columns for VERTICAL and SYSTEM_SCROLL (item k in
  column k mod columns, so the list reads in rows and scrolls by rows),
  or into columns of `size_rows` for HORIZONTAL (scrolled by columns).
  The placement (vt+0x84 = 0x7a27a0) shows the columns from +0x1a30 and
  the rows from +0x1a34, `size_columns` × `size_rows` of them, at the
  template's size plus `item_border`, and sizes the list to them; so a
  layout rectangle too small for its rows does not cut them (three
  inventory lists show two rows in 100 pixels). The size is (item +
  `item_border`) × min(lines, size) − `item_border` each way, set only
  when `size_rows` and `size_columns` are at least 1 and the list holds
  items (an emptied list keeps its last size) [O]. A VERTICAL list's
  column vector is resized to `size_columns` before the deal (0x7b1cb0),
  so its width stays that of all its columns [O; R run 12]. Port: `ListGeometry`,
  `shrink_to_rows` in m2-ui list.rs; [R run 11] greveyard_LIST 4 rows
  235, FLAG_LIST_heroes 1 row 55 (355 while empty), LIST_quest 2 rows
  115.
- *Steps.* ActionScrollToNextItem / PrevItem (0x7a93e0 → 0x7a8c60,
  0x7a93b0 → 0x7a8980) take a line on or back, swapped when `inversed`.
  The iterator (0x7a2440) is CYCLIC only for a list of fewer than two
  columns (vftable 0x8cd7dc: 0x7a6e50 moves the first item to the end,
  0x7a6f80 the last to the front), else normal (0x8cd7c8: 0x79eea0,
  0x79ef50, stopping at the ends). `inversed` puts row r at `size_rows`
  − 1 − r − first row (0x7a27a0); no shipped list sets it. Port:
  `Window::list_step`.
- *autoscroll.* When the program selects a new row that is hidden
  (0x7aa210), 0x7a9710 scrolls a list of one row or one column from the
  top by selected + 1 − lines / 2 steps. Port: `fill_list(…, None)` with
  a new selection [I that the port's callers select as the program].
- *autosize* (0x7ad190): the list takes its parent's height (width for
  HORIZONTAL) and (parent + border) / (item + border) − 1 rows (columns),
  at least one [I: +0x58 is the parent]; the shipped lists come out at
  their layout counts.
- *program_selection_only*: a click does not set a row's selected flags
  (0x7a9220 sets them for kind 3, the program, or when the property is
  off; 0x7a2350). Only LIST_event_log and LIST_chat_log set it, and the
  port selects nothing on them.

## Dynamic menus: the action panel

The buttons in the bottom-right of the game window are not in any layout.
`GUI::Dynamic::ControlGroupManager` builds them at run time into the
`place_but_action` panel of `GAME_WINDOW` (inside `PANEL_but_action`,
204x152 at 1024x768) from control groups. `m2_ui::dynamic` reads them:

- 0x6281c0 loads `interface/dynamic/propertyBlocks/propertyBlocks.xml` and
  then every `interface/dynamic/menu/*.xml` through the scene extender
  `ui_control_group_mgr_helper` (load 0x5a9900, "can not load XGML file").
- 0x5a93e0 parses `<controlGroup id=...>`: `controlsLayout/rectangularLayout`
  (ctor 0x45e4b0: `columns`, default 10; `offset`, default 0), then each
  `Row` gives four controls from the name table at 0x9bcb28 (`Button_1` ..
  `Button_4`). A missing name is a `DUMMY` that keeps its cell; a present one
  is a `BUTTONWITHTEXT` (0x45b930). A second group with the same id is
  warned about and skipped.
- 0x45b2e0 creates the group in the panel, naming each control
  `<group>_<index>_<action>_dynamic` (DUMMY entries make no control;
  gameWindow.cpp line 699 warns when the panel is missing).
- RectangularLayout (vtable 0x8882b8, place 0x45e880): controls left to
  right, `width + offset` apart; after `columns` controls the next line,
  `offset` plus the tallest control lower. The shipped groups use 4 columns
  and offset 3 with 48-pixel buttons, so cell (row, column) is at
  (51 column, 51 row).
- `appearance` (0x45c4a0): `propertyBlock` names the block whose properties
  the control gets (`action_but`: 48x48, no borders, `text_dx -7`,
  `text_dy 30`, `TAL_RIGHT`, `minion_small_c` labels in the
  `m2_action_but_*` colours, the `select_button`/`push_button` sounds).
  `autoTexture` is `TEX_SINGLE` 0, `TEX_AUTONAMES` 1 or `TEX_MASK` 2; with
  `TEX_MASK` the appearance texture becomes the `icon_texture` and the four
  state textures are `m2_butaction_state_default`, `_hilited`, `_pressed`
  and `_disabled`. `userdata` is kept for the actions.
- Buttons draw (0x7cc580) the state texture of their state (slots at +0x18b4:
  normal, disabled, highlight, down; `disabled_texture` is property
  0xa0d780, `icon_texture` 0xa0d788, read by 0x7cbc60), then the icon over
  the client rectangle unchanged: a greyed button is the disabled frame and
  the disabled label colour, not a greyed icon.
- The group of a selected entity is its raw id plus `_main` (0x622a10,
  string 0x8a94fc; also 0x464380); menu creation is 0x61f820 (manager
  singleton 0x5a8ba0, find 0x5a8590). `transition` switches group,
  `stateAction` decides each control's look every update.

The state actions share 0x620200 (visible = state != 0, active = state ==
2) and 0x61fd90 (the button `text` becomes `trunc(cost)` when the cost is
not negative; it starts at -1.0). Its callers are the executes of the
Check*Action classes: 0x621f20 (CheckBuildAvailableAction, vtable
0x8a9998: an empty userdata hides the button, else 0x603330 -> 0x6031f0
looks the entity up in the seller's building list: absent or invisible
(commodity vt[0x38]) hides, else 1 + can-buy 0x6018d0), 0x622090 (0x602f70,
the same lookup with a fog test; [U] which action), 0x6222b0 (CheckBuildUpgradebleAction, 0x6026c0),
0x622300 (the same; then, at upgrade 2 (+0x208, 0x602670) with none of
plate_4 .. swords_4 allowed by the store filter 0x484ae0(n, 1), the cost
becomes 0 and the state stays), 0x6224e0
([I] CheckRecruitAction: 0x602860 finds and prices a commodity of the
selected seller) and 0x6225a0.

REA evidence: Majesty2.exe decompile-all
`ev_9aafb6b411f7bd09c1e4f4b31e51c855a5c83c6e4214b91b5f92cf9f66ac2f97` (every
address above); MCP sessions on Majesty2.exe (sha256 76655838...):
0x61f820 `ev_2d47fbe199e7a63471f445528442f0227675ea9bdc18f338cf55c7c234f20f87`,
0x622a10 `ev_26700a32d2aaf5baf98920e98e20f6f41ebc8ca69fe5afb9daef9f16ee124ba6`,
string 0x8a94fc `ev_328f6c28cdea85e93ef2257750717e725817d14cf29724a16909204561a16fbc`,
name table 0x9bcb28 `ev_bd7e2c70ab71444328dd80c6bcc3394607e99f6f5d3fb3c1fbcd6c8b7f456967`,
callers of 0x5a93e0 `ev_caa16d85de215d2134fa0ff0991f94670d9ebf47278acd94a24e0b1fff387e26`,
RectangularLayout vtable 0x8882b8 `ev_8a41a65286380776fc9bdefa54899518e8156969b760d7ca79560160600c2efa`
and its bytes `ev_d26813193206917185100b8bb0dd673ae0aa3f6b713fa33e05d02fac3e6b801f`,
CheckBuildAvailableAction vtable 0x8a9998 `ev_85e373ed918f20f2f501c570f0313fc6471d6ae2770ad12aeb6352a38c5d53eb`
and bytes `ev_a665e27edab59d7c9729d0f790352012b8410e8d7b8f6a0c570d0fbecfdb6ce2`,
callers of 0x620200 `ev_d09e51dbf6e90fee4b6fe778fe0e3e6a233175844c277ace2e1f9cd73681d096`.

What the playable game does with the groups is in [play.md](play.md)
("Building, hiring and flags"). The install test
`dynamic_menus_load_with_their_textures` loads every group and checks that
every icon and frame is a skin texture.

## Validation

`m2tool ui check` runs over all four editions. In each, it parses all 103
layout files (2,779 components) and builds every template. It loads every
defined texture file, unit, set and font, and checks:

- tuv index ranges and font glyph counts (≥ 224);
- colours;
- strings against the string table;
- the GUI sounds against `sound/interface`.

There are no failures. The data gaps it lists are references that nothing
in any edition defines:

- 20 texture names, among them `BG_GRAD_GLOW1` and the `BUT_CROWN_*`,
  `BUT_MANTLE_*`, `BUT_ORB_*` and `BUT_SCEPTRE_*` artefact buttons of the
  HUD. Every texture `MENU_MAIN` uses resolves once the registries are
  merged.
- 4 colours: `HUM_BUT_*` and `HUM_TEXT_DEFAULT`.
- 3 strings: two composite keys and `#UISTARTCAMPAIGN_HINT`.

The game draws nothing for a missing texture, and `m2-ui` does the same.

`m2tool ui shot MENU_MAIN out.png` renders the main menu at 1024×768 over
frame 250 of the menu movie (decoded by `m2-video`). `GAME_WINDOW` renders
the HUD with its placeholder texts.

Other subcommands:

- `ui tree NAME` prints the laid-out component tree.
- `ui click NAME X,Y` prints the events of a click.
- `ui text KEY` prints a localized string.

The install tests in `crates/m2-ui/tests/install.rs` load every edition and
build every window. They also check the region match and the main menu's
layout, drawing and click routing.

## Link aliases, progress bars, sliders and hints

A window's `link` table names a child's property by an alias; the exe
fills panels by alias (strings 0x45f710, bools 0x40a210, ints 0x40a030,
list items 0x45f290). `Window::set_var` / `Component::set_var` set one, and
`ListItem::vars` sets them on each row from the row template's own table
(a name with no link, such as `tag` or `hint`, becomes the row's own
property). Lists lay rows in a grid of `i_size_columns` × `i_size_rows`
(`VERTICAL` fills columns), as many as the rectangle holds counting the
gap after each row but the last. `ProgressBar` draws `texture_bar` tinted
by `bar_color` over `value`% of the client less `bar_hspace`/`bar_vspace`,
then `texture_frame` (0x7e90a0, 0x7ea150). `OptionsSlider` and `Counter`
are drawn and stepped by `controls.rs`. Both act on a click, a press and a
release on the same part. The Counter (0x7b4390) builds a value `label`
and the Buttons `but_dec` / `but_inc`, whose textures are
`cn_button_*_texture` and highlight textures `cn_button_*_texture_highlight`;
a CounterSubscriber (vftable 0x8ce234) on each calls 0x7b4270 / 0x7b3f50,
one value down or up, wrapping at an end when `cycled` and else staying
there; a click on the label does nothing. The slider (0x7e6b00) has
MouseClickSubscribers on its buttons and track (0x7e6540 → 0x7e5600: the
option nearest the click's x, halfway going to the upper) and a
DragSubscriber on its truck (0x7e88f0 → 0x7e51a0, 0x7e4e20); its buttons
take `sb_button_*_highlight_texture` under the mouse (0x7e3cc0) [O]. [I]
the subscriber slot that is the click; [gap] the truck is not drawn
following a drag (the release snaps as a track click), and the
`sb_button_*_disabled_texture` are not shown. `hint.rs` finds the tool tip under
the cursor and places it as HintWindow 0x7edbe0 does. See docs/hud.md.

**Edit boxes.** `Edit` (GUI::Edit, vftable 0x8cfe44; properties
0x7ccb90, keys 0x7cf0f0, shown text 0x7ce270) [O exe decompile-all;
vftable MCP read_bytes ev_e100938f…]. Keys are DirectInput codes: Enter
and Escape give up the focus (0x793a40(-1)), Tab does nothing, Home / End
/ Left / Right move the cursor (+0x178), Backspace and Delete erase before
and at it, Ctrl+V and Shift+Insert paste the clipboard. A typed character
(or the pasted text) goes in at the cursor only when the text's length plus
its own is at most `max_text_length` (default 32000), so nothing is cut to
fit; the text goes to the `text` property after each key. `UPPER_CASE`
and `lower_case` change only the shown text, and a `password_mode` box
skips them and shows a `*` for every character: the box's draw (0x7cd2f0)
hands the flag to the text draw 0x7e2210, which then takes glyph `*`
whatever the character, and the widths (0x7e1ae0) count n × (width of `*`
+ kerning) [O]; the multiplayer password `server_pwd_text2` sets it. The shipped boxes: the chat `new_message_text` 140, the save
name `new_save_name` 64, `new_load_name` 32, the multiplayer game's name
`server_name_text` and password `server_pwd_text2` 16. Port:
`m2_ui::edit` (`EditLine`, `type_at_end`, `max_text_length`, `shown`);
the chat, save and multiplayer boxes take their limits from the layout.
Focus (vt+0x40 = 0x7cdcc0) selects all of a non-empty text (+0x190c);
then Left acts as Home and Right as End and drop the selection, while
Backspace, Delete or a typed character first empties the box; losing the
focus (0x7ccad0) drops it. Drawing (0x7cd2f0): the text from the client's
left, standing on its bottom; with all selected a `selection_color` fill
at alpha 0x80 over the text, the font's tallest glyph high (Font+0x28);
otherwise, while focused, a caret a quarter as wide as the font's widest
capital `A`..`Y` (0x7e1aa0) after the text up to the cursor (+0x18ec),
blinking every `inputCursorBlinkTime` = 0.6 s (settings.xml `Mouse`,
read by 0x78dd50); a key shows it at once (+0x190d). Port:
`EditLine` (cursor, select-all, `focus`, `blur`, `show`) in the chat
(focused on open, as 0x5c1320 does through 0x793d00), the save name and
the multiplayer boxes (Tab between the popup's two selects the next);
Left, Right, Home, End and Delete reach them; `Gui` draws the selection
and caret of an `Edit` from the port's `caret` / `select_all` props.
[I] the caret's colour (`font_color`); the blink runs on the interface
clock and is steady in shots, and a key does not restart it.
Clipboard: only pasting (CF_TEXT through OpenClipboard / GetClipboardData
on Ctrl+V or Shift+Insert); no copy or cut. A typed or pasted text loses
its characters below 0x20 and `#` (remove_if with the predicate at
0x7ccb00: `al < 0x20 || al == 0x23`) and goes in whole or not at all.
Sideways scroll: the box shows the text from a first character (+0x18e4)
as far as it fits (+0x18c8, 0x7cded0), or all of it from 0 when its width
is less than the box's (0x7cdda0). Home shows from 0, End the longest
tail that fits (0x7ce0a0); Left, Backspace and Delete bring the first
character back to a cursor before it, Backspace one more when the cursor
reaches it; Right and an insertion move it to cursor − shown length once
the cursor reaches the shown part's end (0x7ccae0, one further when it is
already there); a text set from outside starts again at 0 (0x7ce680) [O].
Port: `EditLine::paste` / `fit` / `visible`, `Gui::fit_edit` before each
`show` (the box's font, its client width; the caret counts from the shown
part), the clipboard through arboard (`KEY_PASTE`). [I] the width is the
client's and the fit runs once per refresh, not after every key of a
string typed in one frame; the save name's paste also drops the file-name
characters. The save window's box is typed into without a click (no 0x793d00 call names
it).

**ScrollText** [O exe decompile-all; assembly of 0x7df3f0 and 0x7e0120
via REA]. GUI::ScrollText (constructor 0x795680, properties 0x7949e0) is
a Label with a ScrollBar child (+0x18b4, aligned `AL_RIGHT AL_CLIENT` by
0x794ba0, which also links the ScrollText's `wheel_size` to the bar's).
ScrollBar properties (0x7def90): `size`, `step_size`, `page_size`,
`wheel_size`, `orientation`, `buttons_size`, `slider_stretch`; the class
defaults (`SCROLLBAR` in dpv.xml) give width 20, step_size 5, wheel_size 5
and the M2_SCROLL_V_* textures. Its children (0x7e0430): `back_panel`,
`slider`, `inc_button` (AL_BOTTOM) and `dec_button` (AL_TOP), the buttons
at their textures' sizes. The ScrollText layout (0x795d10) narrows the
label by the bar's width when `scroll_bar_visible` is set, measures the
text there, shows the bar (+0x18bc) when the text is taller than the box
and sets the bar's `size` to the text's height less the box's; the
label's vertical offset (+0x1860, `current_slider_pos`) is the bar's
position (+0x1878) in pixels (0x795750 → 0x7c6000). The bar's layout
(vt+0x3c, 0x7e0120 then 0x7df3f0) puts the back panel between the
buttons (top = button height, height = H − 2 × that) and the slider,
centred across, at ftol(pos × (track − slider) / size), or track − slider
from `size` on. A wheel notch (0x7e0330, through the bar's secondary
vftable) aims the target (+0x1888) 5 × `wheel_size` past the position,
down for a backward notch; 0x7e0120 then moves the position one step of
max(step_size, size × step_size / 100) toward the target and 0x7dfb20,
which clamps it to 0..size, sets the target to it as well, so a notch is
one step. The bar's four ScrollSubscribers (vftable 0x8d1054, made by
0x7e0430 for inc 0, dec 1, back 2, slider 3) take the press (slot 3,
0x7e15f0 → 0x7dfd80), the release (slot 4, 0x7e1610: target = position)
and the click (slot 5, 0x7e1630 → 0x7dff10). A press on `inc_button` /
`dec_button` aims the target at `size` / 0, which the next layout turns
into one step; the click then moves the position by size × step_size /
100. Holding a button does not repeat: the step sets the target back to
the position, and neither SCROLLBAR nor Button has a repeat property.
The buttons are GUI Buttons whose `highlight_texture` is the bar's
`*_button_highlight_texture` (M2_SCROLL_V_BUTTON_*_P). A press on the back panel aims the target at the point
(0x7dfd80 kind 2, one step); the slider drag sets it at once (0x7e00b0).
0x795ae0 puts a text taller than the box at its end; the chats call it
after adding a line (0x46a6a0, 0x5c13f0), and the card's tab change puts
`SCROLLTEXT_about` back at the top (0x5d96f0 → 0x7959b0(0)).
Port: `Gui::scroll_text_bar` gives the narrowed width and the bar's
parts, the draw lays the text in that width and draws the back, buttons
and slider; `wheel_scroll_text` / `wheel_scroll_hovered` take the steps
above (the dialogs and the in-game HUD give the wheel to a hovered
ScrollText first); `scroll_bar_input` takes presses and clicks on the
buttons (the highlight under the mouse) and presses on the track, and drags the slider (dialogs, HUD); `scroll_text_to_end` follows
new chat lines (HUD chat, lobby and fraction chat). [I] the slider's
offset counts from the track's top, ftol truncates, each notch is its own
step, a track press steps toward the point under the slider's middle,
slot 3 is the press and slot 5 the click (the Edit's slot 3, 0x7cc230,
takes the focus), a click needs the release on the same button, and the
highlight shows whenever the mouse is over the button.

## Dragging

The GUI manager drags in its mouse handler (0x7942d0) [O]. A left press
keeps the component under the mouse (+0x38); a mouse move while it is
still under the mouse and has `can_drag` begins the drag (+0x34; 0x7bb810
keeps the mouse position at 0xb5ac04/08 and sends MT_BEGINDRAG). Each
move then walks from the dragged component up its parents to the first
with `drag_std_process` set, adds the mouse's travel to its `left` and
`top` and sends MT_DRAG (0x7c04e0); the next layout keeps a component
without `can_be_outside` inside its parent (0x7bd220). The left release
sends MT_ENDDRAG (0x7bb850); the drop hook 0x7ba540 returns 0 and no
layout has MT_DROP. While a drag runs nothing is hovered, so the release
clicks nothing. In the shipped layouts the title bars and frames of
`GRAVEYARD`, `ENTITY_CARD`, `FLAG_LIST`, `panel_party_manager` and
`Lord_selection` have `can_drag`; the windows themselves have
`drag_std_process` and `can_be_outside` false, so they move inside the
screen. The handler those layouts name, PanelDragAction (vftable
0x8a0220), has an empty execute (0x5b3890) [O,
`ev_5811b595…`, `ev_7a6047df…`]. `m2_ui::Window::handle` does the same.

**Effects.** `effect_enabled`, `effect_time` and `effect_type` (`FADE`,
`SCROLL_LEFT`, …) are read; StartEffect (0x7b9500 / 0x7bc590, vftable
slot +0x60) fades a component's alpha by elapsed / `effect_time` (0x7bc8c0,
0x7c6360) and recurses into children with the property at 0xa0cd80 set.
The list-row templates (`TMP_EVENT_LOG`, `TMP_LIST_INDEX`, the campaign
mission info, statistics rows) enable it, and so do 34 components of
`game_window.xml`, 12 of `lord_transfer.xml`, 6 of `campaign_map.xml`, the
hint, loading-screen and menu windows. The xrefs to slot +0x60 list only
vftables (`ev_7a1e3e69…`, `ev_ba146fbf…`), but the call is virtual: the
component's property refresh 0x7bd220 compares the new `visible` (+0x17b9)
with the last one (+0x1814) and, when it changed and `effect_enabled`
(property id 0xa0cd84) is set, calls `vt+0x60(effect_type upper-cased,
visible, !visible)` [O exe decompile-all 0x7bd220, 0x7ba6d0 property ids].
So effects do run whenever such a component is shown or hidden. Game code
also writes `effect_enabled` on list rows (0x5c3b10, 0x5c9280, 0x604390,
…). StartEffect 0x7bc590 stores `effect_time` × 0.001 s as the length
(+0x5ff), the hide-after flag (+0x1815), resets the elapsed time and, for
FADE, starts the children with property 0xa0cd80 set too. Port
(`Gui::effect_alpha`): a component with `effect_enabled` whose `visible`
changed since the last draw starts a FADE of `effect_time` ms (1000 by
default); its subtree is drawn with alpha elapsed / time when shown and the
reverse when hidden, and a hidden one is drawn until the fade ends. The
clock is the shown frames' time (`Gui::advance`, called by the interactive
loop); without it (tests, `--shot`) effects complete at once, so shots are
unchanged. SCROLL_* [O exe decompile-all 0x7b9500, 0x7b8e10; MCP
procedure_assembly ev_93192634…, ev_08711818…; vftable slots +0x5c/+0x60
in all ten GUI vftables, xrefs ev_5ff30882…, ev_ba146fbf…]: the start
(vt+0x60 = 0x7b9500) keeps −`width` (LEFT, RIGHT) or −`height` (TOP,
BOTTOM) at +0x18a4 / +0x18a8; on a show of RIGHT or BOTTOM it also sets
`right` / `bottom` to that value at once and lays the component out
(0x7be280). Then 0x7bc590 saves `align` (+0x1818) and clears it for every
type but FADE. Each step (vt+0x5c = 0x7b8e10, k = elapsed / length clamped
to 1) writes `left` (LEFT), `right` (RIGHT), `top` (TOP) or `bottom`
(BOTTOM) as ftol(k × D) while showing (+0x1815 = 0) and ftol((1 − k) × D)
while hiding, D the kept value; LEFT and TOP clear `align` again. At the
end (0x7bc8c0) `align` is put back from +0x1818. The draw (0x7c1130) skips
a hidden component once its effect is done. No shipped SCROLL effect ever
starts, so the port shows and hides these components at once, as the game
does. Of the 154 interface layouts (all dumped from the VFS and scanned),
the only components with a SCROLL type are `panel_window` of MENU_MAIN,
MENU_SINGLE, MENU_CAMPAIGN, MENU_MULTIPLAYER and MENU_EXTRAZ, plus
`panel_window6` of MENU_MAIN, all SCROLL_RIGHT, 1000 ms, `effect_enabled`.
The seventh is LORD_TRANSFER's `action_LIST`, whose effect is off. All of
them are always `visible`: opening or closing a menu shows or hides the
window's root (FADE, with `effect_enabled` off), not the panel. The exe
names no `panel_window` [O string search], and `SCROLL_RIGHT` is used only by
the type parser (0x7b90f3) and by 0x7b9500 itself [O xrefs]. So 0x7bd220
never sees their `visible` change. A real-game check confirms it: opening and
closing MENU_SINGLE ran neither 0x7b9500 nor 0x7b8e10, and the menu
appeared and went with no transition [R].
[I] children fade with their parent's alpha rather than starting their own
effects (0xa0cd80 not identified).
The screen fades
(`m2FadeIn` / `m2FadeOut`) are the ScreenFader in cinema.rs.

**Line step.** A plain text control (not `formatted_mode`) steps from one
line to the next by `spacing` plus Font+0x28 (0x7c6b80), the font's
tallest glyph, which the Font constructor 0x7e1c00 keeps as the largest
`round((v1 - v0) * base)` [O]. `minion_paragraph`'s cells are 17 px but its
`|` is 23, so wrapped quest titles step 23 px.

## Not done

- Component types beyond panels, buttons, labels, text, progress bars,
  sliders and counters are drawn only through their textures and captions.
  The minimap's click: hud.md "Minimap"; there is no 3-D portrait
  (hud.md); `ScrollText` and its bar: above. No layout has a separate scroll-bar control.
- Effects (`effect_type`, fade timing): not drawn; no starter found (above).
- `adjust_bounds` is read but not applied.
- Keyboard input reaches only the boxes and keys listed above.
- The exact meaning of the borders on the right and bottom, and the
  justification flag (see above), are inferred, not traced.
