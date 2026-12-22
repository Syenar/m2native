# Movies (m2-video)

`m2-video` replaces the two movie DLLs of Majesty 2: `rk_theora.dll`, which the
game uses, and `video.dll`, which it does not. The crate has its own Ogg
demuxer and a pure-Rust Theora decoder. Vorbis goes through `lewton`. On top
sit a player that copies rk_theora's timing and a model of the game's
playlists. It does not depend on `m2-audio`: it gives the mixer 16-bit PCM.

Addresses are virtual addresses in the Steam build. For `rk_theora.dll` that is
image base 0x10000000 with PE time stamp 0x4b700f04. For `Majesty2.exe` it is
image base 0x400000.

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

## video.dll

video.dll is an AVI/XviD player:
- create at 0x10001e00
- ".avi" check at 0x10002050
- RIFF parser at 0x100024c0
- xvidcore glue at 0x10001c90

No .avi file ships and the game never plays one, so m2-video has no AVI
support.

## rk_theora.dll

rk_theora.dll is libtheora 1.0 and libvorbis 1.2 with a Direct3D 9 renderer
and a DirectSound mixer around them.

- **Interface.** `getTheoraInterface` (0x100011f0) returns an object with
  vtable 0x100471ec:
  - Init 0x10001480
  - open 0x100014e0
  - createTrack 0x10001530
  - destroy 0x10001590
  - device lost/reset 0x100016d0 / 0x100016e0
  - a gamma setter the game never calls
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
- **Post-processing** is never switched on. `th_decode_ctl` (0x1002e1d0) is
  only reachable through 0x10021e60, which nothing calls. The output is
  therefore plain libtheora reconstruction plus the loop filter.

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
  direction(s). They are averaged with a truncating `(a+b)>>1`.
  - For 4:2:0, the chroma vector of a 4MV macroblock is the rounded average
    of the four luma vectors (helper table 0x10041878, function 0x1002aa80).
- **Loop filter** (horizontal 0x100300a0, vertical 0x10030290, limits built
  at 0x100304c0). Each coded block, in raster order from the bottom row
  upwards, filters four edges:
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
  - EOB run handlers 0x100417f8 (bases 0x100417b8)
- **Empty data packets** repeat the previous frame. ffmpeg drops them.
- **API addresses:**
  - `th_decode_headerin` 0x1002eeb0
  - `th_decode_alloc` 0x1002e150
  - `th_decode_packetin` 0x1002e330
  - `th_decode_ycbcr_out` 0x1002e820
  - legacy `theora_decode_header` 0x10022020

  `tools/video-oracle` calls the first four of these directly.

### Picture

The upload (0x1000fae0, in VideoBufferDx, vtable 0x100488d4) copies the
**whole coded frame**, not the picture region. It writes Y into an L8 texture
and interleaves Cb and Cr into an A8L8 texture (L = Cb, A = Cr), with 8
pixels of edge replication. For example, the 1C logo is drawn as 800x448
with its 8 padding rows visible.

ffmpeg instead crops to the picture region. It outputs the top-left
pic_w x pic_h of the top-down image. That is why `Movie::ffmpeg_rect` and
`Movie::picture_rect` exist.

The pixel shader is at file offset 0x5e0f8 (a gamma variant at 0x5e288 is
unused). It does BT.601 studio-range conversion:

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

### Sound

The fill routine (0x10011c50) takes floats from `vorbis_synthesis_pcmout`
(0x10021b40), at most 5000 samples per chunk. Each sample becomes
`(float)(x * 32767.0)` and is stored with `fistp`, which rounds half to
even. It is then clamped to the int16 range. `sample_to_i16` does the same.

The DirectSound buffer is sized to 0.3 s of samples (SoundBuffer8, vtable
0x1004881c; play position 0x1000ec10). Silent movies get SoundBufferEmpty
(vtable 0x10048aa8), whose clock is `timeGetTime` at rate 1000 (0x100107f0).

Granule handling follows libvorbis 1.2:
- On the first page with a granule, samples beyond that granule are cut
  from the front (unless the page is also the last).
- The last packet is cut to the end granule.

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
   (0x639c90) then plays `/video/__error_video.ogg` instead.

**Entry points:**

| entry | args | fullscreen | focus | loop | used by |
|---|---|---|---|---|---|
| 0x639f40 | name, loop (+0xd9), focus (+0xdb), fullscreen (+0xdc) | arg | arg | arg | the entries below |
| 0x639ff0 | name, focus, loop | yes | arg | arg | playlists (0x477677, 0x477707), the debug command `m2ShowTestVideo` (0x559ec0, default "/video/test") |
| 0x639fb0 | name, control, loop | no, drawn in the control | yes | arg | the tutorial window (0x5df660, call at 0x5dfdb1, loop = 1): "/video/window_video/<name>" |
| 0x63a570 | name, -, control name, loop | no, drawn in the control | yes | arg | nothing calls it directly; error "NULL control passed as video viewport" |

**Input.** A movie that takes focus captures mouse and keyboard (0x639c90).
The handlers act only for fullscreen movies, and then they swallow all
input. Two inputs stop the movie:
- Esc (DIK 0x01) or Space (DIK 0x39) (keyboard 0x6397c0)
- a mouse event with code 0x200 (mouse 0x639790)

So a movie can be skipped exactly when it is fullscreen and takes focus
(`VideoRequest::skippable`).

**Per frame** (0x639ed0). When the track has finished, the game restarts it
if it loops, and otherwise stops it. Stop (0x6396b0) fires the "video
finished" event (0x6ddd49) that playlists listen to. Starting fires
0x6ddd48.

**Drawing.** RenderFullscreen is at 0x63a260 and RenderGui at 0x63a3e0.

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
- A name gets `/video/` in front, and `.ogg` if it has no extension.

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
| winMission, loseMission | SEQUENTIAL, NO_FOCUS | 0x62e0c0 | loops behind the result screen |
| aftercredits | QUEUE | 0x62e020 | empty in every edition, so nothing plays |

**Idle timer** (0x4d39b0). While a playlist is busy, the deadline keeps
moving to now + mainMenuIdleVideoPeriod (0xac0630) × 0.5 s. Once the
deadline passes, the game:
1. calls 0x49cfe0(0x1f)
2. resets the timer (0x4d3970)
3. stops both playlists
4. loads mainMenuIdle in QUEUE mode, which plays the logo intro once,
   skippably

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

If the requested file is missing, play `playlist::ERROR_VIDEO`, as the game
does. When `req.skippable()` is true, Esc, Space and a mouse click should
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

## Not done

- Sound is checked against ffmpeg's decoder, not against the libvorbis
  inside rk_theora.dll. The oracle could be extended with the
  `vorbis_synthesis*` entry points.
- Game pacing follows rk_theora's code. It is not measured from the running
  game, which must not be started for this work. The DirectSound clock
  (play position, 0.3 s buffer) is left to the host through
  `Player::set_clock`.
- How campaign intros, outros and the map background are started was not
  traced past Campaign::Load. 0x63a570, which plays a movie inside a named
  GUI control, has no direct callers and is probably reached from script.
- AVI (video.dll) is not supported, because nothing uses it.
