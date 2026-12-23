# Movies (m2-video)

`m2-video` replaces the two movie DLLs of Majesty 2: `rk_theora.dll`, which the
game uses, and `video.dll`, which it does not. The crate has its own Ogg
demuxer and a pure-Rust Theora decoder. Vorbis goes through `lewton`. On top
sit a player that copies rk_theora's timing and a model of the game's
playlists. It does not depend on `m2-audio`: it gives the mixer 16-bit PCM.

Addresses are virtual addresses in the Steam build. For `rk_theora.dll` that is
image base 0x10000000 with PE time stamp 0x4b700f04. For `Majesty2.exe` it is
image base 0x400000. `video.dll` also uses image base 0x10000000; the text
says which DLL is meant.

REA evidence notes use these short names for REA decompile-all outputs
(function files are named by address):

| short name | file | manifest evidence id |
|---|---|---|
| `exe-decomp` | Majesty2.exe | ev_9aafb6b411f7bd09c1e4f4b31e51c855a5c83c6e4214b91b5f92cf9f66ac2f97 |
| `rk_theora-decomp` | rk_theora.dll | ev_e64229343a7eb31f53fd2c094af66ace8e672d6c598cb644549f3b8bb4f7f353 |
| `video-decomp` | video.dll | ev_30eab760441207285dcd9c0466427aa7fe21a403b2fb9f2a8096d7833f5d26cb |

Facts about the shipped files (formats, sizes, playlists) are read from the
data and are not REA claims.

## What ships

Every movie is Ogg with a Skeleton stream first, then Theora 3.2.1 (4:2:0,
25 fps, keyframe granule shift 6), and in most files a Vorbis stream. The
encoder was ffmpeg2theora 0.24 on libtheora 1.0 (vendor "Xiph.Org libTheora I
20081020 3 2 1"). The coded frame is the picture size rounded up to 16. All
shipped files put the picture at the top-left of the image. Theora counts pic_y from the
bottom, so there pic_y = frame height - picture height.

There are 37 distinct files:

| where | movies |
|---|---|
| `resource/video` | logos: Paradox 640x334 (32 kHz sound), 1C eng/rus 800x440 (frame 800x448), Ino-Co 1024x560, GameSpy 1024x576 (silent), M2_Logo and M2_Logo_Intro 1024x512; M2_MainMenu_Background, M2_WinMission, M2_LoseMission 1024x576 (silent); M2_Campaign_Map_Background 1024x568 (silent); `__error_video.ogg` (picture 356x266 in a 368x272 frame, 221 frames, silent) |
| `localization/texts/video` | 1C_logo, M2_Campaign01_INTRO / OUTRO |
| `localization.expansion_N/texts/video` | ExpNN_Intro / ExpNN_Outro |
| `resource/video/window_video` | 16 tutorial clips (two of them silent) |

The largest file is the main menu background: 206 MB, 2861 frames.

Every edition ships the same six playlists, in `video/*.playlist`:

| playlist | entries |
|---|---|
| startup | Paradox, 1C eng, Ino-Co, GameSpy, `M2_Logo_Intro_1024x512_theora.ogg once`, M2_Logo |
| mainMenu | M2_MainMenu_Background |
| mainMenuIdle | M2_Logo_Intro |
| winMission | M2_WinMission |
| loseMission | M2_LoseMission |
| aftercredits | empty file |

Campaigns name more movies in `map/campaign_*/campaign.xml`:
- `<s_video>` is the campaign map background.
- `<s_videoINTRO>` is the intro.
- `<s_movie>` entries are outros.

Campaign::Load reads these tags (string "videoINTRO" at 0x8c9a78, used from
0x761b70; "movie" at 0x8c9e38, used from 0x765200). `m2tool videos` resolves
every one of them as `/video/<name>`.

REA evidence: read_bytes ev_24d7be8bcca0e93603d77dc9b05dee135b1d78c75ae643671065ffedd347098e
("videoINTRO" at 0x8c9a78), ev_dcceb6798127b97481f61964ce7c416aa37794cfd70d60c00ea3a11cdc55b008
("movie" at 0x8c9e38); MCP xrefs ev_061cfa872f13d8849d58cff865f9c9d2bba6f6cb099bc21d5481dcea6fabe1b9
(0x8c9a78 used at 0x761c89, 0x761ca0, 0x762d8e, 0x762dab); exe-decomp 0x765200.c. That 0x761b70 is
Campaign::Load is not shown by REA names [unconfirmed].

## video.dll

video.dll is an AVI/XviD player:
- create at 0x10001e00
- ".avi" check at 0x10002050
- RIFF parser at 0x100024c0
- xvidcore glue at 0x10001c90

No .avi file ships and the game never plays one, so m2-video has no AVI
support.

REA evidence: video-decomp 0x10001e00.c (`xVideo::ePlayer::Create`),
0x10002050.c (".avi"), 0x100024c0.c (RIFF, AVI and LIST tags), 0x10001c90.c
("xvidcore.dll", `xvid_global`, `xvid_decore`). exe-decomp has no `xVideo::`
reference.

## rk_theora.dll

rk_theora.dll is libtheora 1.0 and libvorbis 1.2 with a Direct3D 9 renderer
and a DirectSound mixer around them.

- **Interface.** `getTheoraInterface` (0x100011f0) returns an object with
  vtable 0x100471ec (`TheoraInterfaceImpl`):
  - Init 0x10001480 (slot 2)
  - createTrack 0x10001530 (slot 3)
  - open 0x100014e0 (slot 4)
  - destroy 0x10001590 (slot 5)
  - device lost/reset 0x100016d0 / 0x100016e0 (slots 14 / 15)
  - a gamma setter the game never calls [unconfirmed]

  Game::Ui::Video calls slots 1, 2, 3, 5, 6, 10, 11 and 13; slots 6 to 13
  forward to the track's own vtable.
- **Track.** A track has vtable 0x10048a6c:
  - play 0x100118e0, stop 0x10011a70, resume 0x10011a90
  - state 0x10011c10, size 0x10011ac0, duration 0x10012460, time 0x10011b40
  - draw 0x10012230, present 0x10012320
  - seek 0x10012a00, frame-due test 0x10012190
  - destructor 0x10010920

  The state at +0x24 is 1 playing, 2 stopped, 3 finished, 4 error.
  `PlayState` uses the same numbers.
- **Create** (0x10010ae0):
  - Rejects anything but 4:2:0 ("Unsupported pixel format").
  - Flag 2 mutes the sound and flag 1 skips the picture.
  - Decodes frame 0 and fills the sound buffer.
  - Leaves the track stopped, with a "never played" flag (+0x501).
- **Stepping** (0x10011f10). This reads the file in 4 KiB chunks and pushes
  one Theora packet per call. Header packets count as steps too. Each step
  records the packet's end time, from `theora_granule_time` (0x10021c90),
  which gives the end of the frame, (k+1)/fps. When no packet is left at
  end of file, the track becomes finished.
  The end time is the packet's granule time minus the end time of the
  previous pass (+0x518, 0 on the first pass), so it starts again from 0
  after a rewind. The (k+1)/fps value comes from libtheora's granule-time
  function behind a dispatch table and was not traced [unconfirmed].
- **Post-processing** is never switched on. `th_decode_ctl` (0x1002e1d0) is
  only reachable through 0x10021e60. The only reference to 0x10021e60 is
  slot 1 (0x10041190) of the legacy dispatch table at 0x1004118c, and no
  decompiled code calls through that slot. The output is therefore plain
  libtheora reconstruction plus the loop filter.

REA evidence: rk_theora-decomp 0x100011f0.c, 0x10001260.c, 0x10010ae0.c,
0x100118e0.c, 0x10011a70.c, 0x10011a90.c, 0x10011c10.c, 0x10011f10.c,
0x10012190.c, 0x10012230.c, 0x10012320.c, 0x10012a00.c (state 4 on missing
callbacks), 0x10021f80.c; CLI read_bytes
ev_5d7bbfed0f569d51982de3c53f71c24e0d374bb2d7a1a034ce76a8448c4bb10f
(interface vtable 0x100471ec),
ev_b43357fb3a84f70430c276ae68e37b53aed943a706b221d50bb85d2038cc09e3 (track
vtable 0x10048a6c and the vtables in "Picture" and "Sound"); CLI xrefs
ev_4972e36bd281c3138930bbbdfed2594080bf60f1809bbd2a7f02fc5853116193
(0x1002e1d0 used only at 0x10021e70),
ev_9a9f8f9dc287499f834d1ac25adbe05dea49a6659aaef15bdf342807ba56b33c
(0x10021e60 used only at 0x10041190); exe-decomp 0x639800.c, 0x639980.c,
0x6398f0.c, 0x639c90.c, 0x639ed0.c (interface slots used).

### Decoding details that matter for bit-exactness

These are libtheora 1.0 behaviours. m2-video copies them, and they are easy
to get wrong from the specification alone.

- **DC-only blocks.** When fewer than two coefficients are decoded, the block
  takes the shortcut in `oc_state_frag_recon` (0x1002fd60): every pixel gets
  `(dc * q + 15) >> 5`. Otherwise the full 16-bit iDCT runs (0x10037700;
  10-coefficient variant 0x10037780; 1-D pass 0x100372c0). Its intermediate
  arithmetic wraps like int16.
- **Motion vectors with half-pel parts** (0x1002fc90). These read two
  predictors: the floor position, and the floor plus one in the fractional
  direction(s). They are averaged with a truncating `(a+b)>>1`
  [unconfirmed: the averaging runs through a function pointer that REA did
  not resolve].
  - For 4:2:0, the chroma vector of a 4MV macroblock is the rounded average
    of the four luma vectors (helper table 0x10041878, function 0x1002aa80).
- **Loop filter** (horizontal 0x100300a0, vertical 0x10030290, limits built
  at 0x100304c0). Each coded block, in raster order from the bottom row
  upwards, filters four edges [unconfirmed: both filters are only reached
  through function pointers; the order is libtheora 1.0's]:
  - its left edge
  - its bottom edge
  - its right edge, if the right neighbour is not coded
  - its top edge, if the upper neighbour is not coded

  After filtering, the planes are edge-replicated into a 16-pixel border.
  Motion vectors may point into that border.
- **Tables:**
  - zig-zag 0x10041338
  - reference frame per mode 0x10041638
  - mode alphabets 0x10041888
  - token extra-bit counts 0x10041738
  - token skip handlers 0x100417f8: 32 entries, one per token, indexed by
    0x1002aa60; entries 0 to 6 handle EOB runs. EOB run bases 0x100417b8
    (1, 2, 3, 4, 8, 16, 0), read at 0x1002a9e4.
- **Empty data packets** repeat the previous frame. ffmpeg drops them.
- **API addresses:**
  - `th_decode_headerin` 0x1002eeb0
  - `th_decode_alloc` 0x1002e150
  - `th_decode_packetin` 0x1002e330
  - `th_decode_ycbcr_out` 0x1002e820
  - legacy `theora_decode_header` 0x10022020

  `tools/video-oracle` calls the first four of these directly.

REA evidence: rk_theora-decomp 0x1002fd60.c (`dc * q + 15 >> 5` when fewer
than 2 coefficients; 10-coefficient iDCT 0x10037780 below 10, else
0x10037700; zig-zag 0x10041338 and frame-for-mode 0x10041638 read here),
0x10037700.c, 0x1002fc90.c, 0x1002b9c0.c (chroma MV table 0x10041878 indexed
by pixel format), 0x1002aa60.c, 0x1002e150.c, 0x1002e330.c, 0x1002e820.c,
0x1002eeb0.c, 0x10022020.c; CLI read_bytes
ev_bafa77d87dc55c730c690caa1b025ac1a64ce5a22002072b933235c27049304c
(tables 0x10041338 to 0x100418b8: zig-zag, frame per mode 1 2 1 1 1 0 0 1,
token extra bits, EOB bases, skip handlers, chroma MV entry 0 = 0x1002aa80,
first mode alphabet 3 4 2 0 1 5 6 7); CLI xrefs
ev_7f661931ba9cbb628f5710a1d4100bceadad8642cb50f244e48306e28e283a67
(0x100417b8 read at 0x1002a9e4). The `th_*` names are matched to libtheora
1.0 by shape, not by symbols.

### Picture

The upload (0x1000fae0, in VideoBufferDx, vtable 0x100488d4) copies the
**whole coded frame**, not the picture region. It writes Y into an L8 texture
and interleaves Cb and Cr into an A8L8 texture (L = Cb, A = Cr), with 8
pixels of edge replication. For example, the 1C logo is drawn as 800x448
with its 8 padding rows visible.

ffmpeg instead crops to the picture region. It outputs the top-left
pic_w x pic_h of the top-down image. That is why `Movie::ffmpeg_rect` and
`Movie::picture_rect` exist.

The pixel shader (ps_2_0) is at 0x1005e0f8 (RVA 0x5e0f8). A gamma variant
at 0x1005e288 is used only when the buffer's gamma flag (+0x20) is set,
which the game does not do [unconfirmed]. Both are created in 0x1000f560.
The shader does BT.601 studio-range conversion:

```
R = 1.164 Y + 1.596 Cr - 0.8741647
G = 1.164 Y - 0.8129 Cr - 0.3917 Cb + 0.53162664
B = 1.164 Y + 2.017 Cb - 1.0854902
```

All values are normalised to 0..1. Chroma is fetched with bilinear
filtering and clamped addressing. At 1:1 scale, each output pixel samples
chroma at `(x + 0.5) / 2 - 0.5` texels, which gives 3:1 weights between
neighbouring chroma samples. `YuvFrame::to_rgba` computes exactly this.

**Fullscreen movies.** These are letterboxed into the render target
(0x1000ffc0, which takes the target size from 0x1000ff50). The fit uses
integer math: for example, 800x448 in 2560x1080 lands at x = 316 with width
1928. The quad is pre-transformed (0x10010080: +0.5 pixel offset, z 0.5,
rhw 0.5). `frame::letterbox` gives the same rectangle.

**GUI movies.** RenderGui (0x63a3e0, which asserts `!Fullscreen()`) draws
the movie into a control's rectangle moved up and left by one pixel.

REA evidence: rk_theora-decomp 0x1000fae0.c (Y copy, 8-pixel edge
replication, Cb/Cr byte interleave), 0x1000f990.c (textures of format 0x32
L8 and 0x33 A8L8), 0x1000f560.c (CreatePixelShader on 0x1005e0f8 and
0x1005e288), 0x1000ffc0.c, 0x1000ff50.c, 0x10010080.c (+0.5 offset, z and
rhw 0x3f000000, linear filtering and clamp addressing on stages 0 and 1,
shader choice by +0x20); slot 0 of VideoBufferDx vtable 0x100488d4 is
0x1000fae0 (read_bytes ev_b43357fb3a84f70430c276ae68e37b53aed943a706b221d50bb85d2038cc09e3);
CLI read_bytes ev_74475f027c93ae8c29072bfee99d077586bc273420baea50a09c5229743d9fb9
(shader version 0xffff0200 and constants 1.164, 1.596, -0.8129, -0.3917,
2.017, -0.8741647, 0.53162664, -1.0854902); exe-decomp 0x63a3e0.c.

### Sound

The fill routine (0x10011c50) takes floats from `vorbis_synthesis_pcmout`
(0x10021b40), at most 5000 samples per chunk. Each sample becomes
`(float)(x * 32767.0)` and is stored with `fistp`, which rounds half to
even. It is then clamped to the int16 range. `sample_to_i16` does the same.

The DirectSound buffer is sized to 0.3 s of samples (SoundBuffer8, vtable
0x1004881c; play position 0x1000ec10). Silent movies get SoundBufferEmpty
(vtable 0x10048aa8), whose clock is `timeGetTime` at rate 1000 (0x100107f0).

Granule handling follows libvorbis 1.2 [unconfirmed: libvorbis internals
were not traced with REA]:
- On the first page with a granule, samples beyond that granule are cut
  from the front (unless the page is also the last).
- The last packet is cut to the end granule.

REA evidence: rk_theora-decomp 0x10011c50.c (at most 5000 samples per
chunk, `x * 32767.0` rounded then clamped to -0x8000..0x7fff), 0x10021b40.c,
0x10010ae0.c (buffer of `ROUND(rate * 0.3)` samples, or SoundBufferEmpty),
0x1000ec10.c, 0x100107b0.c (`timeGetTime` position), 0x100107f0.c (returns
1000); vtable slots from read_bytes
ev_b43357fb3a84f70430c276ae68e37b53aed943a706b221d50bb85d2038cc09e3
(0x1004881c slot 4 = 0x1000ec10; 0x10048aa8 slot 4 = 0x100107b0, slot 6 =
0x100107f0). The fistp round-half-to-even is the x87 default and was not
checked against the control word [unconfirmed].

### Timing

rk_theora does not schedule frames by time. Each draw decodes **at most one
packet**, and only when `frame_duration + clock >= end_time_of_last_packet`.

- Frame 0 is decoded at create, so the first draw already moves on to
  frame 1. Frame 0 is never shown, and frame j is on screen while the
  clock is in [(j-1)/fps, j/fps).
- A slow machine falls behind, one frame per draw, instead of dropping
  frames.
- `play` (0x100118e0) on a track that has played before rewinds it:
  - seek callback to 0
  - sound reset
  - `ogg_stream_reset`
  - `vorbis_synthesis_restart` (0x10021090)
  - packet end time reset to 0

  The Theora decoder is **not** reset. The three header packets therefore
  cost three draws, during which the last frame stays on screen. Then
  frame 0 shows for one draw, and the movie catches up to the clock.
- The clock is the sound buffer's play position, or `timeGetTime` for
  silent movies.

`Pacing::Game` copies all of this, including the loop behaviour. With
100 draws per second, a loop shows `[n-1, n-1, n-1, 0, 1, 2, 2, 3, ...]`.
`Pacing::Exact` instead shows frame floor(clock * fps), for tools.

REA evidence: rk_theora-decomp 0x10012190.c (due when
`fps_den / fps_num + position / rate >= +0x510`), 0x10012230.c,
0x10012320.c (one step per call), 0x100118e0.c (rewind: seek callback 0,
sound reset, both stream resets, 0x10021090, +0x518 = +0x520, +0x510 = 0),
0x10011f10.c, 0x1002e330.c (the frame counter only advances on a decoded or
empty packet; an empty packet repeats the frame). That header packets fail
there without advancing it is libtheora 1.0 behaviour [unconfirmed].

## How the game uses movies

### Game::Ui::Video (Majesty2.exe)

- **Loading.** 0x639800 loads rk_theora.dll and calls Init.
- **The object.** Game::Ui::Video is a singleton (constructor 0x639310,
  accessor 0x639560).

**Play (0x639980):**
1. It appends ".ogg" (0x41e310) unless 0x74e540 says the name already has
   an extension. That test compares the text after the last dot,
   case-insensitively. A name with no dot, or ending in a dot, counts as
   having no extension.
2. It checks the file with `xRepository::Exist`.
3. It opens it with `GetStream(name, 1, 0x8000)`.
4. It sets the volume from "m2_audio/master" (0x6398f0).
5. A file that cannot be found raises "Cannot find '...'". The wrapper
   (0x639c90) then plays `/video/__error_video.ogg` instead. It does so
   whenever the track is not playing after Play (track state not 1), so a
   file that exists but fails to open also gets the error movie.

**Entry points:**

| entry | args | fullscreen | focus | loop | used by |
|---|---|---|---|---|---|
| 0x639f40 | name, loop (+0xd9), focus (+0xdb), fullscreen (+0xdc) | arg | arg | arg | the entries below |
| 0x639ff0 | name, focus, loop | yes | arg | arg | playlists (0x477677, 0x477707), the debug command `m2ShowTestVideo` (0x559ec0, default "/video/test") |
| 0x639fb0 | name, control, loop | no, drawn in the control | yes | arg | the tutorial window (0x5df660, call at 0x5dfdb1, loop = 1, control "PANEL_video"): "/video/window_video/<name>" [unconfirmed: the prefix string at 0x8bbd90 is only referenced from data at 0x872720] |
| 0x63a570 | name, -, control name, loop | no, drawn in the control | yes | arg | nothing calls it directly; error "NULL control passed as video viewport" [unconfirmed: REA finds no procedure at 0x63a570 and no reference to it or to that string at 0x8ac170] |

**Input.** A movie that takes focus captures mouse and keyboard (0x639c90).
The handlers act only for fullscreen movies, and then they swallow all
input. Two inputs stop the movie:
- Esc (DIK 0x01) or Space (DIK 0x39) (keyboard 0x6397c0)
- a mouse event with code 0x200 (mouse 0x639790)

So a movie can be skipped exactly when it is fullscreen and takes focus
(`VideoRequest::skippable`).

**Per frame** (0x639ed0). When the track is no longer playing (state not 1,
in practice finished), the game restarts it if it loops, and otherwise
stops it. Stop (0x6396b0) fires the "video finished" event (event id
0x6ddd49) that playlists listen to. Starting fires event id 0x6ddd48.

**Drawing.** RenderFullscreen is at 0x63a260 and RenderGui at 0x63a3e0.

REA evidence: exe-decomp 0x639800.c ("rk_theora.dll", `getTheoraInterface`,
Init through slot 2), 0x639310.c (`Game::Ui::Video::vftable`), 0x639560.c,
0x639980.c, 0x74e540.c, 0x6398f0.c, 0x639c90.c, 0x639f40.c (+0xd9, +0xdb,
+0xdc), 0x639ff0.c, 0x639fb0.c, 0x6397c0.c (DIK 1 and 0x39), 0x639790.c
(code 0x200), 0x639ed0.c, 0x6396b0.c, 0x63a260.c, 0x63a3e0.c, 0x477600.c,
0x559ec0.c ("/video/test"), 0x55a3f0.c (`eAtom_m2ShowTestVideo`), 0x5df660.c;
MCP resolve_containing_procedure ev_f19fea4280b776b6089f330dec23f33d2420866fda2fe2e8b2a08e9839bd9326
and xrefs ev_24de00080435145f403949dfd1c7a06e67853099303013f9267e3ce74880977c
(0x63a570), search_strings ev_a7a23390bdbbd9ce0ad87b5c249bafd1b6420d25c575536e3a4654bd4d3802e7
and xrefs ev_c7d10f9b4b0652e178fe1d77231bd00da80322580f84465c9cc4c93a6b5c8869
(0x8ac170), search_strings ev_4e25bb7eeb3a2f109fa32b6f39088736a8f1ff46dca774b800225c6fa1a59eb3
and xrefs ev_fd209854bf65fb71f32ad39f9cb5ea922cd2690cd5203c147d5082fb35c59668,
ev_fb3e4ca9140a27584dccc2f31cbf5d406769b8890cea4543916714e6ee5311a8
(0x8bbd90, 0x872720).

### Tutorial clips in message boxes

A script `Message box` may name a `{Video "11_hire_hero_05"}` (five uses,
all in `11_tutorial.mi`). SC_MessageBox (0x6ea810) then passes the video
name in the picture's place, with a flag set when it is a video (the
picture otherwise comes from `picture` through 0x401c10 / 0x453e30), to
the GAME_MSG queue 0x5de410 [O]. 0x5df660, filling the window, gives the
name the `ogg` extension (0x74dc50) and drops the video (flag and name
cleared) when `xRepository::Exist` says the file is missing; otherwise it
finds `PANEL_video` and plays the clip there through 0x639fb0 with loop 1
[O]. Before that it calls 0x4daa60(0) once when a byte of the window
object is set [unconfirmed: what it does].

Port: the script puts `video:<name>` in the box's picture slot
(`world::VIDEO_PICTURE`, so a saved box keeps it without a layout change);
`msgbox::MsgBoxes` opens `video/window_video/<name>.ogg` looped with its
sound (round 3, `moviesound.rs`), advances it every frame and draws its picture over
`PANEL_video` under the key `msgbox_video`. Test:
`install_tutorial_box_plays_its_clip`. The real game's box was not
grabbed with a clip playing.

REA evidence: exe-decomp 0x6ea810.c (`param_4` the video: empty → picture
lookup; `local_9c` = video empty), 0x5df660.c (`"ogg"`, `Exist`,
`"PANEL_video"`, `FUN_00639fb0(.., 1)`).

### VideoPlayList

The playlist class has these parts:
- constructor 0x4772e0
- loader 0x477890
- line parser 0x4773c0
- play-next 0x477600
- finished handler 0x477780
- stop 0x4777d0 / 0x477830
- busy test 0x4772a0 (the list is not empty and a movie is playing)

**File format** (`playlist::parse`):
- Lines are split at `\n` (io.dll GetLine, 0x100162b0) and a `\r` is
  dropped.
- Reading stops at the first empty line.
- A line is a name, optionally followed by whitespace (C `isspace`) and an
  option. Only spaces are trimmed from the option (0x751eb0).
- The only option is `once`. Such an entry is kept only when no player
  profile is selected yet. The test is the profile index at singleton
  0x4010d0 → +0x1c → +0x74 being -1. In practice, the M2 logo intro plays
  only on a fresh start without a profile.
- A name gets `/video/` in front (0x477560), and `.ogg` if it has no
  extension (added later by Play, 0x639980).

**Modes** (`PlayMode`): QUEUE = 1, SEQUENTIAL = 2, NO_FOCUS = 4.
- **QUEUE.** The list is reversed on load (0x477ad0). Each step plays the
  last entry without looping and removes it when it finishes. Skipping a
  movie with Esc or Space finishes it, so the next one starts.
- **SEQUENTIAL.** Entries play in order. A list with a single entry loops.
- **NO_FOCUS.** The movie does not take focus: the GUI stays usable and the
  movie cannot be skipped.
- Playlist movies are always fullscreen.

**Who loads which playlist:**

| playlist | mode | loaded by | behaviour |
|---|---|---|---|
| startup | QUEUE | 0x4d3b60, if playStartupVideo (0xac0600) | each logo once, skippable |
| mainMenu | SEQUENTIAL, NO_FOCUS | 0x4d3ac0 (unless 0xac0660 is set) | background loop behind the menu |
| mainMenuIdle | QUEUE | 0x4d39b0 | see below |
| winMission, loseMission | SEQUENTIAL, NO_FOCUS | 0x62e0c0 (from the aftermath window's 0x62e900) | loops behind the result screen; ported |
| aftercredits | QUEUE | 0x62e020 | empty in every edition, so nothing plays |

**Idle timer** (0x4d39b0). While a playlist is busy, the deadline keeps
moving to now + mainMenuIdleVideoPeriod (0xac0630) × 0.5 s. Once the
deadline passes, the game:
1. calls 0x49cfe0(0x1f)
2. resets the timer (0x4d3970)
3. stops both playlists
4. loads mainMenuIdle in QUEUE mode, which plays the logo intro once,
   skippably

REA evidence: exe-decomp 0x4772e0.c, 0x477890.c (stops at the first empty
line; mode at +0xc; profile test `+0x1c → +0x74 == -1`; 0x477ad0 when mode
bit 1), 0x4773c0.c, 0x477560.c, 0x477600.c (QUEUE plays the last entry;
SEQUENTIAL loops a single entry; focus = not NO_FOCUS), 0x477780.c (event id
0x6ddd49), 0x4777d0.c, 0x477830.c, 0x4772a0.c, 0x4d3b60.c (0xac0600, mode
1), 0x4d3ac0.c (0xac0660, mode 6), 0x4d39b0.c (0xac0630 × 0.5, 0x49cfe0(0x1f),
mode 1), 0x62e0c0.c (mode 6), 0x62e020.c (mode 1); io-decomp 0x100162b0.c
(`xIo::eStream::GetLine`, splits at `\n`, drops `\r`; manifest
ev_b55a17bc72d18e4510fb40ec11e12041629abd81c0dfd17837462c809ca92064); MCP
procedure_assembly ev_3f6f09193b7cb23f4d2269940d69ac05d1e046264ad0d47d3b7e57d7bd472b23
(0x4773c0 splits with the import at 0x87c6fc, which xrefs
ev_080d0634cd7f202ee3887d4f64754f5e5fe71f798160680bea55d36e676883ba ties to
MSVCR80 `isspace`; trims the set at 0x88082c, read_bytes
ev_67996fe8ae3e94f0f9110f64c5eb603d9e5c70685e79b34eb114cf80ecde80f8 = " ").
The setting names playStartupVideo and mainMenuIdleVideoPeriod were not tied
to 0xac0600 and 0xac0630 here [unconfirmed].

## The m2-video API

```rust
use m2_video::{Movie, Player, PlayerOptions, Pacing, PlaylistPlayer, PlayMode, VideoRequest, YuvFrame};
```

**`Movie`** gives random access to a movie held in memory:
- `Movie::open(bytes)`
- `info()`, `frame_count()`, `frame_rate()`, `duration()`, `picture_rect()`
- `next_frame()`, `seek_frame(i)` (decodes from the previous keyframe),
  `rewind()`
- `frame()`, which returns a `YuvFrame`
- sound: `audio_info()`, `read_audio(&mut Vec<f32>)`, `seek_audio(sample)`,
  `decode_all_audio()`

**`Player`** plays a movie like an rk_theora track:
- `Player::open(bytes, PlayerOptions { looping, pacing: Pacing::Game, mute })`
- `play()` (also restarts), `stop()`, `resume()`
- `update(dt) -> Update { new_picture, finished, restarted }`, called once
  per drawn frame
- `picture()`, the whole coded frame, top-down
- `read_audio(&mut [i16])`, interleaved, with game rounding
- `set_clock(t)` lets the caller slave the movie to the mixer's play
  position, as rk_theora slaves it to DirectSound

**`PlaylistPlayer`** produces `VideoRequest { path, looping, takes_focus,
fullscreen }` the way VideoPlayList does:
- `new(bytes, mode, profile_selected)`, `start()`
- `finished()`, called when the current movie ends or is skipped
- `stop()`
- `playlist::GAME_PLAYLISTS` lists the game's playlists with their modes
  and loaders

**`YuvFrame`** holds 8-bit planes:
- `to_rgba()` / `to_rgba_region(rect)` (shader-equivalent),
  `region_planes(rect)`
- `frame::letterbox(fw, fh, tw, th)` gives the fullscreen rectangle

**Example: the main menu background as a texture.**

```rust
let bytes = vfs.read("/video/mainMenu.playlist")?; // GAME_PLAYLISTS[1]
let mut list = PlaylistPlayer::new(&bytes, PlayMode::SEQUENTIAL | PlayMode::NO_FOCUS, profile_selected);
if let Some(req) = list.start() {
    let data = vfs.read(&req.path)?; // "/video/M2_MainMenu_Background_1024x576_theora.ogg"
    let mut player = Player::open(data, PlayerOptions { looping: req.looping, ..Default::default() })?;
    player.play();
    // every rendered frame:
    let up = player.update(dt);
    if up.new_picture {
        let f = player.picture().unwrap();
        texture.upload(f.width, f.height, &f.to_rgba()); // or upload Y/Cb/Cr and convert in a shader
    }
    if up.finished { /* list.finished() gives the next request, if any */ }
    // draw the texture fullscreen into frame::letterbox(f.width, f.height, screen_w, screen_h)
    // mixer thread: player.read_audio(&mut buf) while player.audio_info() is Some
}
```

If the requested file is missing or does not open, play
`playlist::ERROR_VIDEO`, as the game does. When `req.skippable()` is true, Esc, Space and a mouse click should
call `list.finished()`.

## m2tool

`m2tool videos [check]` is the default.
- It mounts the base game and expansions 1 to 3, removes duplicate movies by
  content, and decodes every frame and all sound of each unique movie.
- Per movie it checks the granule positions against the frame index, the
  sound length against the last granule, Ogg holes and bad pages.
- It resolves every playlist entry and campaign reference, and checks that
  the error movie exists.
- It prints a summary and exits non-zero on any failure.

Other subcommands:
- `list`
- `info NAME`
- `frame NAME N OUT.png [--picture]` (the whole frame through the game's
  shader, or only the picture region)
- `wav NAME OUT.wav` (game rounding)
- `playlists`
- `timing NAME [FPS]` (what the game shows at each draw)
- `compare [--all] [--no-audio] [NAME...]`. This compares against ffmpeg,
  found through `M2_FFMPEG` or on PATH.
  - Video is compared as raw yuv420p with `-fps_mode passthrough` over
    ffmpeg's crop.
  - Sound is compared as f32le.
  - ffmpeg runs single-threaded (see below).

`tools/video-oracle` is a separate 32-bit program and not a workspace member.
It loads the player's own `rk_theora.dll` and checks its PE time stamp. It
then calls only the four `th_decode_*` functions listed above; nothing is
drawn or played, and DllMain only sets up memory pools. It compares the
whole coded frame (Y, Cb, Cr) of every frame against m2-video:

```
cargo build --release --target i686-pc-windows-msvc --manifest-path tools/video-oracle/Cargo.toml
video-oracle "<install>\rk_theora.dll" <movie.ogg>...
```

## Validation (Steam "Majesty 2 Collection")

- **`m2tool videos`** (the check) mounts all four editions. Their 130 movie
  names come down to 36 unique movies (646 MB). It decodes 27027 frames and
  37,091,892 sound sample frames in 97 s on 4 threads, resolves 61 playlist
  and campaign references, and reports no failures.
- **Against rk_theora.dll** (video-oracle): 37 files, 27277 frames, every
  frame identical in all three planes of the coded frame.
- **Against ffmpeg 8.1.1** (`m2tool videos compare --all`, single-threaded):
  37 files, 27277 frames, every frame identical over ffmpeg's picture
  region.
  - With ffmpeg's default frame threading, 42 frames of Exp02_Intro came out
    1 too low in a few Cb samples near an uncoded block, and the errors
    carried forward.
  - Single-threaded ffmpeg and rk_theora agree with m2-video on those frames.
    The fault is on ffmpeg's side.
- **Sound** (lewton against ffmpeg's own Vorbis decoder): the same number of
  samples in all 29 movies with sound, and a largest float difference of
  6.85e-7. After the game's 16-bit rounding, 41,574 of 75,065,784 values
  (0.055%) are 1 LSB apart and none more (for example 856 of 1,446,400 for
  the Paradox logo). The differences are float rounding between the two
  decoders.
- **Speed.** Release builds decode single-threaded, measured while other
  programs kept the machine at 100% CPU:
  - main menu background: 23.7 ms per frame (72 KB of bitstream per frame)
  - Campaign01 intro: 10.8 to 14.1 ms per frame
  - Paradox logo: 3.3 ms per frame

  All of these are under the 40 ms that 25 fps allows. Decoding the
  Vorbis track of the intro (2 min 41 s) takes 1.3 s.
- **Unit tests** (`cargo test -p m2-video`) cover the bit reader, Huffman
  trees, iDCT and DC shortcut, motion-vector rounding, Ogg CRC and paging,
  colour conversion, letterboxing, PNG output, playlist parsing and modes.
  The install tests in `tests/install.rs` run when the game is at the
  default path or in `M2_GAME`, and are skipped otherwise. They check:
  - seeking against sequential decoding
  - rk_theora pacing and the loop sequence
  - that every playlist resolves

## Movie sound (round 3)

Game::Ui::Video::Play sets the movie's volume from `m2_audio/master`
(0x6398f0) and rk_theora feeds a DirectSound buffer of 0.3 s [O]. The port
(`crates/m2/src/moviesound.rs`) opens an m2-audio stream at the movie's
rate and channels with the master volume and keeps 0.3 s of decoded samples
queued (`Player::read_audio`); a new movie or format reopens it. Users: the
menu background movies, the campaign and outro movies played as the menu
screen, the message boxes' tutorial clips and the aftermath result movie
(winMission / loseMission are silent files). Test:
`install_movie_sound_is_heard` (the campaign intro reaches the mixer, peak
over 500).

## Not done

- Sound is checked against ffmpeg's decoder, not against the libvorbis
  inside rk_theora.dll. The oracle could be extended with the
  `vorbis_synthesis*` entry points.
- Game pacing follows rk_theora's code. It is not measured from the running
  game, which must not be started for this work. The DirectSound clock
  (play position, 0.3 s buffer) is left to the host through
  `Player::set_clock`.
- Between campaign levels the game is in GameStateCampaignIntermission
  (ctor 0x5a1860), which only routes `evSelectCampaignMission`,
  `evCampaign` and `evCampaignNew` to the next states [O exe-decomp]; it
  starts no movie of its own. The movies around a level are the result
  movie behind the aftermath window (winMission / loseMission, 0x62e0c0,
  now played: `Hud::aftermath_movie`, test
  `install_aftermath_plays_the_result_movie`), the campaign map background
  and the outros (play.md). The aftermath window's root `texture` is
  changed with an AutoChangeProperty (0x45f0d0) to a constant read as the
  empty name, so the movie shows through [I]. Its sound plays (below).
- How campaign intros, outros and the map background are started was not
  traced past Campaign::Load. 0x63a570, which plays a movie inside a named
  GUI control, has no direct callers and is probably reached from script.
  REA does not even find a procedure there [unconfirmed].
- AVI (video.dll) is not supported, because nothing uses it.
