# Audio

`crates/m2-audio` replaces the game's sound stack: `audio.dll` (sound and
music managers), `mss.dll` (the provider that drives Miles) and Miles Sound
System 7.2g (`mss32.dll`, `mssmp3.asi`). It decodes the game's WAV and MP3
files, loads the sound definitions, manages voices the way `audio.dll` does,
does Miles' 3-D panning and distance maths, and mixes in software to 16-bit
stereo. Output goes to a buffer, a WAV file, or (feature `output`, off by
default) the default audio device through cpal.

Everything here comes from reading the shipped binaries and data. Addresses
are virtual addresses: `audio.dll`/`mss.dll` at 0x10000000, `mss32.dll` at
0x21100000, `Majesty2.exe` at 0x400000.

All addresses were checked with REA. `REA evidence` lines cite the
decompile-all output by short name (`<module>-decomp`, file `<addr>.c`) and
MCP or CLI results by their full evidence id:

| short name | file | manifest evidence id |
|---|---|---|
| exe-decomp | Majesty2.exe | ev_9aafb6b411f7bd09c1e4f4b31e51c855a5c83c6e4214b91b5f92cf9f66ac2f97 |
| audio-decomp | audio.dll | ev_f5a0523692483e2e20ab841a60a595d6f52e3f52d04396ec241e88cae9b7f9db |
| mss-decomp | mss.dll | ev_9ad52ad3f70b2097e148f00357bc15caa0f7636f3b3209defbdd49f5b093dac3 |
| mss32-decomp | mss32.dll | ev_fb3668a8b7c16cdf39e3c695d00aba8bbcddaf96be91cf48c30ded59cfdacf88 |
| scene-decomp | scene.dll | ev_8570f4d5734f65091e4a56311f34f23fad6d754f0884abd8d885754bd2ef4196 |

`app.dll` has no decompile-all output; its one address was decompiled with
the REA CLI.

## Module map

| module | replaces | contents |
|---|---|---|
| `wav`, `mp3`, `sound` | Miles' WAV/ADPCM code, `mssmp3.asi` | decoders, `Sound` (rate, channels, samples), WAV writer |
| `stream` | `AIL_open_stream`, the buffer-queue sample | incremental MP3 stream, push stream for PCM made elsewhere |
| `defs`, `excel` | loaders in `audio.dll` and the exe | sound.set, folder.set, playlists, effects, materials, asks, ducking, options, console |
| `miles` | mss32 3-D code | falloff, speaker layout, per-channel levels, gain steps |
| `mixer` | mss32 digital driver | sample handles in 3-D/2-D pools, resampling, mixing |
| `manager` | `xAudio::xSound::eManager` | channels, folders, shuffle bags, instances, `Quant` |
| `music` | `xAudio::xMusic::eManager`, exe `M2Music`, exe ducking | streamed channels, fades, track sequencer, ducking |
| `engine` | the glue in scene.dll/app.dll/exe | one facade for UI, video and game |
| `rng`, `msvc_sort` | std.dll generator, CRT `rand`, VC8 `std::sort` | needed to reproduce choices and voice order |
| `validate` | – | whole-install checks used by `m2tool sounds` and the install tests |
| `output` | – | cpal output (feature `output`) |

## The original stack

- **Majesty2.exe**:
  - the options screen (0x60f940) and the option-to-volume mapping (0x65f4a0);
  - playlist templates (chooser 0x496430, SDL desc loader 0x67a630, desc player 0x67a800);
  - unit asks (0x67d6c0);
  - the mission music sequencer `Game::Sound::M2Music` (0x494b80..0x495c00);
  - ducking (0x49a7c0..0x49b6b0);
  - the audibility handler (0x49d4e0, registered by 0x49d590 with
    `xAudio::xSound::SetAudibilityHandler`).
- **scene.dll** wraps everything in `xScene::xSound`: Start, Stop, IsPlaying, UpdatePosition, SetVolume, Listener and Preload. A 2-D start passes flags 5 | loop << 1 (0x100c9280).
- **app.dll** places the listener from the camera
  (`xSceneControl::eCameraControl::UpdateListener`, 0x1000dba0), at most
  every 0.05 s.
- **audio.dll** holds two managers:
  - the sound manager: LoadLocal 0x1000bbc0, SetVolume 0x1000ba90, Alloc 0x1000caf0, Quant 0x1000d140;
  - the music manager: Play 0x100104e0, slot setup 0x1000f350, Stop 0x1000fab0, update 0x1000ef10, focus pause 0x1000fc90.
- **mss.dll** is a thin `eProviderMSS` over Miles. It never calls reverb, velocity/Doppler or master volume functions. It opens the driver with `AIL_open_digital_driver(frequency, bits, channels, 0)` (0x1000295e). Channels is 0x10 unless a speaker name is given (then its enum value, or -1 if unknown); if that fails it retries with 2. The frequency (44 100) and 16 bits come from the caller [unconfirmed].

REA evidence: exe-decomp 0x60f940.c, 0x65f4a0.c, 0x496430.c, 0x67a630.c,
0x67a800.c, 0x67d6c0.c, 0x494b80.c, 0x495c00.c, 0x49a7c0.c, 0x49b6b0.c,
0x49d590.c; scene-decomp 0x100c9280.c (`xScene::xSound::Start`,
`-(loop != 0) & 2 | 5`); audio-decomp 0x1000bbc0.c (`LoadLocal`),
0x1000ba90.c (`SetVolume`), 0x1000caf0.c (`Alloc`), 0x1000d140.c
(`Quant`), 0x100104e0.c, 0x1000f350.c, 0x1000fab0.c, 0x1000ef10.c,
0x1000fc90.c; mss-decomp (imported `AIL_*` list); app.dll CLI decompile
ev_a7d521e18463ae3b42627789bc3b118b84513c7d9217118df782e4c385fca11c; mss.dll
CLI instructions
ev_ec184216f60fff6bcefc1804ed0a4513708fb32ce07e62e94f9026d9b5cf63b4 and
ev_75839210cb7c64a93e2c96fe66017b03a523f066c2c566432bf39af4889fb408
(0x10002940, 0x1000295e). The earlier "app.dll 0x1000dc40" was an address inside
UpdateListener, not its start.

## Data

| file | used for | merging |
|---|---|---|
| `sound/sound.set` | channels `{percent tag P cap}` and loudness presets `{loudness tag min max [priority]}` | top copy |
| `sound/**/folder.set` | per-folder `{tag channel}` `{loudness preset}` | per folder |
| `sound/snd_playlists.xml` | `template_type[type]/template[name]/desc[name, posi, looped]` | every copy appended |
| `sound/snd_effect.xml` | effect → playlist pairs | every copy appended |
| `sound/snd_material_playlists.xml` | Excel sheet `attack_hit`: weapon × armour → playlist | top copy |
| `gamedata/units/ask.xml` | `UnitsAskList/unit/event`: prob, val0..val3, pauses | appended under UnitsAskList |
| `gamedata/music/ducking.xml` | Excel sheet `ducking`: row = ducked channel, column = active channel | top copy |
| `music/music.set` | music channels: main_music, ambience, message, log | top copy |
| `interface/cs/initialize.con` | `snd_updatesPerSec 3` | – |
| `map/**/*.mi` | `Play music` (Music list, Pause_min/max, Fade_in/out, Tag) and `Play ambient` | – |

Merging follows the exe's `XMLFileMerger` (table at 0x8c1b58, 16 entries,
registered with `xIo::xRepository::RegisterFileMerger` in 0x7304f0):

- `snd_playlists.xml` and `snd_effect.xml` use the generic merge (0x730330),
  which appends [unconfirmed: REA has no function at 0x730330, so its body
  was not read];
- ask.xml has its own merge (0x730470), under `UnitsAskList` [unconfirmed,
  same reason];
- the material table and ducking.xml are not in the table. ducking.xml is
  read through one `Utility::GEMFileStreamIn` (0x743250, from 0x49b6b0), so
  the top copy wins [top-copy rule unconfirmed].

REA evidence: exe-decomp 0x7309c0.c (`NeedFileMerge`), 0x7304f0.c,
0x49b6b0.c, 0x743250.c; MCP read_bytes
ev_4b7679507f15b1058c0ab4bb7264e911c4669adda92e0924e0f8fb82272851ca (table:
{name, function} pairs) and
ev_9a6a76c1df75ee5cf270a4c8788971b84449feb696831e061376660c1e0eff3b (names).
The earlier "generic merge 0x730250" was wrong: 0x730250 is a loop that
registers repository entries; the table's generic entry is 0x730330.

**What is shipped.**

- All WAVs are 16-bit PCM at 44.1 kHz, except three mono files at 11 025 Hz. There is no ADPCM in the game data.
- Music is MP3 at 44.1 kHz: 22 top-level tracks and 10 ambient tracks.
- Voice messages are `music/voice/#<message id>.mp3`. The exe's message player builds the name from `#id` (0x49cdc0 → 0x49c630). 0x49cdc0 calls 0x49c630 when the name starts with `#`; 0x49c630 puts the strings at 0xa13410 and 0xa1342c around it [their text unconfirmed].

REA evidence: exe-decomp 0x49cdc0.c, 0x49c630.c.

## Sound definitions

- **Channels.**
  - Share = percent × 0.01. Cap defaults to 1000.
  - The initial volume is 0.5 until the options are applied (LoadLocal).
  - Defining a tag again updates it in place; a loudness priority changes only if one is given (default -1).
- **Folders.** A folder inherits from the root down. Each level may set the channel tag and the loudness preset, and the preset is resolved again at each level. An unknown channel falls back to channel 0, with a warning.
- **File choice** (0x1000deb0):
  - a name picks that file;
  - a folder with one file plays it;
  - otherwise a shuffle bag: a counter starts at the file count; r = (std >> 8) % counter; the counter goes down by one; file[r] swaps with file[counter]; file[counter] plays.
  - The std.dll generator is `s = s * 0x7ff8a3ed + 0x2aa01d31`. Its float form is `(s >> 8) * 2^-24`.
- **Templates.** The chooser (0x496430) is linear: it takes the first template with the name that has at least one desc (a same-named template with no descs is passed over). Its only caller (0x67a800, call at 0x67a835) passes random = 1, so the choice is always the CRT `rand() % n` (`s = s * 214013 + 2531011`, `(s >> 16) & 0x7fff`).
  - A positional desc starts as 3-D at the owner; any other desc is 2-D (0x67a800).
  - Effects and material hits map to templates.
- **Asks** (0x67d6c0): n counts the filled val slots from the last one down; then `std.below(n)`.
- **Options** (0x65f4a0), with m = master. All values are clamped to [0, 1].

  | target | volume |
  |---|---|
  | music/ambience, sound/environment | environment × m |
  | music/log | voice × m − 0.2 |
  | music/message | voice × m − 0.05 |
  | sound/voice | voice × m |
  | sound/interface | interface × m |
  | sound/sfx | sfx × m |
  | music/main_music | music × m |

  The option sliders store slider × 0.1 (0x60f940).

  The log and message values subtract from the already clamped voice × m.

REA evidence: exe-decomp 0x65f4a0.c, 0x60f940.c, 0x496430.c (0x2c-byte
templates, 0x28-byte descs, `rand() % n` only when the flag is set),
0x67a800.c (posi byte +0x25 picks the 3-D start), 0x67d6c0.c (n from val3,
val2, val1; `(s >> 8) % n` with `0x7ff8a3ed`, `0x2aa01d31`); audio-decomp
0x1000bbc0.c (`* 0.01`, cap 1000), 0x1000deb0.c; MCP procedure_callers
ev_7fce7511ec4faacd65353b2d1908c440b81adebea72b13b2328dcff6c06190cc (0x496430:
only 0x67a800); audio.dll CLI instructions
ev_71fb0acff47e6bdcbf3535b3dd6f520d4c9a538fbce90abb7c2bc651a60f028c
(0x1000deb0: `SHR EAX,0x8`, `DIV` by the counter, then the counter − 1).
The earlier "first template with the name" missed the empty-template skip;
`Playlists::choose` now matches.

## Voices (`manager.rs`)

**Pools** (0x1000e870):

- 3-D pool = min(maxBuffers, supported − 4). maxBuffers comes from the `max_buffers` option, default 32; the static is 20.
- 2-D pool = maxAmbientBuffers = 5. When it runs out: "No more 2D audio sample handles available".

**Statics:**

| setting | address | value |
|---|---|---|
| snd_updatesPerSec (`g_soundUpdateFreq`; the name is not in audio.dll) | 0x10016130 | 3 |
| snd_rolloff | 0x10016844 | 5.0 |
| snd_useMaxDistance | 0x10016874 | false |
| snd_cutoffPart | 0x100168b8 | 0.5 |
| snd_keepTime | 0x100168e8 | 200 ms |
| snd_antiReverbThreshold | 0x10016918 | 100 ms |
| snd_disable | 0x10016948 | false |

**Init** (0x1000c970) sets two Miles factors through the provider:

- the distance factor is 1.0 (vtable +0x18 → `AIL_set_3D_distance_factor`, mss.dll 0x10001090);
- the rolloff factor is snd_rolloff, 5.0 (vtable +0x1c → `AIL_set_3D_rolloff_factor`, 0x100010b0).

**Alloc** (0x1000caf0). Flags: 1 play, 2 loop, 4 ambient (2-D).

1. Sound off → invalid handle.
2. A 3-D sound beyond its folder's max distance from the listener (squared distances compared) → invalid.
3. Choose the file. The buffer cache creates and keeps the decoded sound.
4. The handle is slot | serial << 16.
5. Base volume = channel volume × file volume.
6. Distances:
   - min is the folder's min;
   - max is the folder's max only with snd_useMaxDistance, else none;
   - `SetDistances` (0x1000e460) turns max ≤ 0 into 1e38 and min ≤ 0 into 1.
7. Playing a 2-D sound starts it at once. A 3-D sound is marked pending and waits for Quant.

**Volume**:

- `eBuffer::Volume` (0x1000e3e0) clamps to [0, 1] and sets left = right.
- Pan and frequency are no-ops.
- A channel volume change (0x1000ba90) gives every instance base × audibility. 2-D instances skip the audibility factor.

**Quant** (0x1000d140), once per frame:

1. **Volume refresh.** Every 1000 / snd_updatesPerSec ms, playing 3-D instances get base × audibility.
2. **Retire and collect.** Walk the slots from the end.
   - Clear "playing" when Miles reports the sample done.
   - Free the slot unless (play and playing), pending/held, or (play and loop).
   - Collect a candidate for each 3-D instance to be played:
     - **dist**: √(squared distance), as an f32;
     - **atten**: 1 if dist < min, else 1 / 2^(dist / min) (constant 2.0 at 0x10011a98);
     - **progress**: sample position / length;
     - **priority**: the folder priority.
   - Non-looping candidates are adjusted:
     - progress < 1e-5 → 5e37 (0x10011ab0);
     - progress > snd_cutoffPart → priority 0;
     - position > snd_keepTime → progress 1e38 (0x100114c8).
3. **Sort.** VC8 `std::sort` (introsort, insertion sort under 32, ported exactly) with this order:
   1. atten, higher first, unless within 1e-5;
   2. priority, higher first;
   3. when neither loops, progress, lower first;
   4. serial, lower first.

   Equal candidates keep the order of the walk, so the later slot wins.
4. **Quotas.** Per channel: trunc(min(cap, max(pool × share, 1)) + 0.5). With 32 voices that is sfx 20, environment 6, voice 3, interface 3.
5. **Grant.** Walk the sorted list. A candidate is refused if:
   - its channel's quota is used up;
   - its file already has 2 voices;
   - an instance of the same file granted earlier this frame is within snd_antiReverbThreshold of its position (the position is ms, Miles seconds × 1000.0 at 0x10011464).

   A granted candidate starts if needed (PrepareMixing, position, loop, start). A refused one is stopped. A looping one stays pending and tries again next frame.

**Audibility handler** (exe 0x49d4e0). With the camera origin c
[unconfirmed: REA has no function at 0x49d4e0, so the formula below was not
re-read]:

- t = (|c − p|² − min²) / (max² − min²);
- t < 0 gives 1, else 1 − min(t, 1);
- it gives 1 when there is no scene or camera.

**Listener:**

- The game passes face = normalise(dir.x, dir.y, 0) and up = +z. A degenerate direction gives +z (0x1000b8c0).
- app.dll places the listener between two camera points A (cam+0x3c) and B (cam+0x48) by the camera pitch v:
  - k = 0.1 when v ≤ 0;
  - k = v × 0.50929576 + 0.1 below π/2;
  - k = 0.9 otherwise.

REA evidence: audio-decomp 0x1000c970.c (`Init`: provider +0x18 with
0x3f800000, +0x1c with the rolloff value), 0x1000e870.c (`maxBuffers`
against supported − 4; `maxAmbientBuffers`), 0x1000eb60.c (2-D message),
0x1000caf0.c, 0x1000e460.c (`SetDistances`: 1e38 and 1.0), 0x1000e3e0.c
(`eBuffer::Volume`), 0x1000ba90.c, 0x1000d140.c (`Quant`), 0x10007150.c
(insertion under 0x20), 0x1000b8c0.c (`OnListenerChanged`), 0x1000ffa0.c;
exe-decomp 0x49d590.c. audio.dll CLI: read-bytes
ev_2197bf142f21464a7d61ededc31d84c0c3b2bec435dd2bdbfab2dc67416d005d
(0x10016130 = 3, 0x10016134 `maxBuffers` = 20, 0x10016138
`maxAmbientBuffers` = 5) and
ev_fb21bc12e05173869f1a6903a1b0b5cfda8a5bd0b31a9de6049aa32a43ece7ae
(0x10011464 = 1000.0, 0x100114c8 = 1e38, 0x10011a98 = 2.0 as a double,
0x10011ab0 = 5e37, 0x10011ab8 = 5.0, 0x10011abc = 200.0, 0x10011508
`.mp3 .wav .ogg`), read-bytes
ev_b812a8b4de14b9967c3f68b21bd659d50584fd7d3d5185d13fea741af5aa19bb
(0x10011454 = 0.5); xrefs
ev_763049be9a04ff07728b1cf8f478bd455cb77195b52b07881677e67d1c5612ae
(0x10016130 read by `Quant`); string search
ev_dc9104905fe21e88869ad5944040fe830337ddb0cdc8b6447af86f6db873cd23 and
xrefs ev_2c69e484514a2beff1522a3492b872b57fabb8531ea3b38f4222a9bbf3c29a4f,
ev_2d03f85b11286feb928b58793f84b2da0eb36aea6c38ef046ddc2cdbb9543b23,
ev_6de4544efe0de20c5c057562f7884d2e36283d99b5db27ce6365fbb7f444ba5e,
ev_b7b1feb324731979d3c3087f3236e8c85cabd6667eb10036a525ad00924e1988,
ev_69722583731c08daac321b2f3f4c2448b5c404f23bd7329bd882f46c7cf5ef09,
ev_1fe7ba00e8577489f30f6ec5df216c1fc21fedf4f586e9b7f9f8e6f52ee6f1ba (the
static initialisers of the six `snd_*` settings, objects at 0x10016818,
0x10016848, 0x1001688c, 0x100168bc, 0x100168ec, 0x1001691c with the value
at +0x2c); inspect-native-instruction
ev_9a7dbe4a40e51bca4403ff368352c7c1fb136f6fad4a519bbcc474f9e89006f0 and
ev_9f9c80c2c9daab7eb33ceea18ee71047c87a523f0a61201f767ebcbc0cae36ad
(`FLD [0x10011ab8]` / `FSTP [0x10016844]`),
ev_6fca3e469ca873f7242c7fbb6e01fad973245eef57771e4b811f561adb5f5b57
(useMaxDistance 0),
ev_c1c33a32a8b56b2ec054d2e154c4ad235587321be3306999d070b4be46e61f74
(cutoffPart from 0x10011454),
ev_c14ffce8e65850fccab7fb7ef0a1161b46e41ae67695c81d15d2e65cc55a7a8a
(keepTime from 0x10011abc),
ev_adaa67cb3ec9f389fb6c96c962bacfc3add411820febae055f7450fd350c0fc2
(antiReverbThreshold 0x64),
ev_d1ac11df45bdff633246f49b4db1877a45d6a8d6752535ed4aa3d24405615d91
(disable 0); instructions
ev_1dcae16cbee30ffd5ad953c4d4d905e19e68e8842fd1a3c64c9c33c0a2fb6826
(`Quant`: `pow(2.0, dist / min)`; quota `min(cap, max(maxBuffers × share,
1)) + 0.5` through `_ftol`; `FMUL [0x10011464]`). mss.dll CLI: xrefs
ev_570b44ddf44951522ebe7f8c928321bbed8b21923636e9b0ee19130a60397d50 and
read-bytes ev_988dfd9376761ff1d99e9f5cd343c66d6d84e4b05c91cbe284bad9808e7267dd
(`eProviderMSS` vtable 0x100033bc: +0x18 = 0x10001090, +0x1c =
0x100010b0), inspect-native-instruction
ev_4bd7f8eadb55325a3a9ed1b3b3896d780034a8e9470e8df6495ec64656cdd0d6
(constructor stores 0x100033bc); mss-decomp 0x10001090.c, 0x100010b0.c.
app.dll CLI decompile
ev_a7d521e18463ae3b42627789bc3b118b84513c7d9217118df782e4c385fca11c
(0x1000dba0: 0.1, 0.50929576, 0.9, π/2, +0x3c, +0x48).

## Miles 3-D maths (`miles.rs`, `mixer.rs`)

**Driver init** (0x21133be0):

- mute-at-max is on;
- rolloff, distance and Doppler factors start at 1;
- listener face (0, 0, 1), up (0, 1, 0), right (1, 0, 0);
- stereo speakers sit at L (−0.7071, 0, 0.7071) and R (0.7071, 0, 0.7071);
- falloff power 3 (`AIL_set_speaker_configuration`).

Miles' right vector is up × face. With the game's face along +x and z up, right is +y.

**Distance** (0x2112a430, default callback 0x2112a410):

- beyond max: muted (mute-at-max), or clamped to max;
- min is raised to at least 1e-4;
- for dist > min + 1e-4, attenuation = min / ((dist − min) × rolloff + min);
- the cone is unused.

**Speaker levels** (0x2112a0d0 builds the layout, 0x2112a640 computes the levels):

- Each speaker gets a = π − acos(cos angle to the source), with the ends snapped: above 0.9999 gives π, below −0.9999 gives 0.
- w = √(a^P / Σa) with P = 3.
- A virtual rear speaker at −mean is added when no real speaker faces backwards. Its share is spread as v / (2G) over the real channels.
- Level = clamp(w / √P, 0, 1) × attenuation. A source at the listener gets √(1/n) × attenuation.
- Stereo results: ahead ≈ 0.9617 per side; hard right L 0.2724 / R 1.0; behind ≈ 0.4319 per side. Tests pin these values.

**Mixer** (0x21130720):

- Each output channel's gain is round(level × volume × 2048 + 0.5). Values over 0x7ff become 2048.
- A 3-D sample uses its speaker level. A 2-D sample uses its channel matrix (0x21128f60): mono feeds both sides; stereo keeps its sides.
- Dry level, driver and speaker levels are all 1.0 here.
- Previous gains are kept for ramping, and positions are 16.16 fixed point.
- `AIL_set_sample_volume_levels` (0x2112cec0) stores L/R raw and the mixer uses them raw. The pan/volume pair it derives is unused.

0x2112a640 also derives a Doppler pitch from the velocities (constant
0.355; result 0.25 or 4 at the limits). The game never sets a velocity.

REA evidence: mss32-decomp 0x21133be0.c (±0x3f3504f3, 3.0), 0x2112a430.c
(mute or clamp at max, min ≥ 1e-4, callback only past min + 1e-4),
0x2112a0d0.c, 0x2112a640.c (π − acos with ±0.9999 snaps, √(1/n) at the
listener, `1 / √P`, clamp to [0, 1]), 0x21130720.c (2048, 0x7ff, 65536),
0x21128f60.c, 0x2112cec0.c. mss32.dll CLI inspect-native-instruction walk of
the default callback 0x2112a410 (not a function in REA's analysis):
ev_2dafc7211bb1d82a2925f3a71f75899e041a9e3ff0591665aab4f1d9a6bf6569,
ev_2a21d5bee576533510469e7ed86879f88eac1268352f17846abab7ac09552e2f,
ev_870c2542237c669346ae26e417df3c0301fef1bc984b4abf0b8a6e8027a9cd38,
ev_b0a45a1c91774b69fa9698e3768a31f45a812b0ecfa71d80c8577e3cf468ff4d,
ev_1754694b586e48aaee4edca9f02d8ff019455d0476c3d96f153508609c6a0e85,
ev_dd09dbbbc2b81eb9215854264aff5baba747c842ed7f9df8b121dec9b5dc0daf,
ev_2d881c9ea5a3657a20ad34fbacea46e457cd200405215fc267b1b0249008671f,
ev_677aeb4643c76ccff454eecf0594ed9faae68159ff8a4662f33e710ab6cf015b
(min / ((dist − min) × rolloff + min)). The pow exponent inside 0x2112a640
is hidden by the decompiler; "a^P" is [unconfirmed].

**Not traced**, implemented in the obvious way: nothing in the mix loop since Round E. Unity 2-D playback is bit-exact with the source under these choices. The gain ramp and the format-0x23 accumulate were since read (Round E below): 32 frames in 16.16 steps, then `acc += s × gain`.

## Music (`music.rs`)

**xMusic** (audio.dll):

- **Play.** If the slot is not active, it is rewound and its level set to 0. A fade of 0 sets level 1 at once; otherwise the level rate is 1 / fade. The output is level × channel volume.
- **Stop.** The stream is deactivated and its loop cleared. Without a fade it is paused in place at level 0; with one the rate is −1 / fade.
- **Update** (0x1000ef10):
  - a non-looping stream that ended is freed and reports event 0x2723;
  - otherwise level += dt × rate, held at 1 on the way up;
  - a stream that fades out to 0 is freed.
- **Channel volume** = slot level × channel volume (provider +0x8c).
- **Focus.** Losing focus pauses every stream (events 0x12/0x13).
- **Files.** The music sample (0x1000f080) needs the file to exist (`xIo::xRepository::Exist`) and its extension to be .mp3, .wav or .ogg (audio.dll 0x10011508..18).

**Sequencer** (`M2Music`):

- A request is a track list (up to 15), a pause range and a tag. A request equal to the current one does nothing: same tracks, pauses within 1e-5 (0x4948e0).
- A new request while a track plays stops that track with a 0.1 s fade. A timer then runs for the fade (0x494b80).
- After a track the next one follows, wrapping to the first. The pause before it is `std.range(pause_min, pause_max)`, using 0x494aa0: lo + (s >> 8) × (hi − lo) × 2^-24. A pause under 1e-4 becomes 1e-4 (constant 0x88b430).
- The timer is a linear ramp of a 0/1 phase (+0x58..+0x64).
- **Track names.** The action drops the extension (`xIo::GetItem(name, 3)`, 0x6e8120). The track start appends ".mp3" from the global at 0x9b43a4 (0x495200) and plays with fade 0.1 unless it is the first track. So missions 42 and 43, which name `.ogg` ambience, play the MP3 files.
- **Exe names** without an extension: `/music/main_menu_music`, `loose_music`, `won_music`, `credits`.

**Ducking:**

- ducking.xml loads into a matrix of up to 5 × 5 (0x49b6b0; at most 0x19 cells).
- **Target** for a row (0x49a980): the minimum factor over the active columns, starting from 1.
- **Ramp** (0x49ac90): when the target changes by 1e-5 or more, the row ramps linearly to it. The ramp takes m2SoundDuck's first value (0x9b448c) going down and its second (0x9b4490) going up. Both default to 0.1; the console atom `m2SoundDuck` (0x49bc90) calls 0x49ab60, which clamps each to [0.1, 7] (MCP procedure_assembly ev_387476577d94e430885e0d854db59d47c47ba87cdc53622f92b7d788cffee69d). `SoundConsole::apply_con` now clamps the same way. A ramp time ≤ 0 jumps at once.
- **Volume applied** = clamp(base × factor, 0, 1), computed in 0x49ac90 and passed to 0x49a7c0. The `sound` row scales the four sound channels (option volume × factor). The other rows set the music channel.
- **The shipped table:**
  - a message ducks main music to 0.5, ambience to 0.6, the log to 0.1 and sounds to 0.3;
  - a log line ducks sounds to 0.3.

REA evidence: audio-decomp 0x1000ef10.c (event 0x2723), 0x100104e0.c,
0x1000fab0.c (−1 / fade, provider +0x8c), 0x1000f350.c, 0x1000fc90.c,
0x1000ffa0.c (events 0x12/0x13), 0x1000f080.c
(`xIo::xRepository::Exist`, `xIo::GetItem`); exe-decomp 0x4948e0.c,
0x494aa0.c (`* 5.9604645e-08`), 0x494b80.c, 0x494c90.c (wrap to index 1;
first track and pauses under 1e-4 use 0x88b430), 0x495200.c (0x3dcccccd
fade unless index 0), 0x6e8120.c, 0x49a980.c, 0x49ab60.c, 0x49ac90.c,
0x49a7c0.c, 0x49b6b0.c; MCP read_bytes
ev_6b952b91801337ddf964e7ce2523d868d17c35973d320bdbf41e2923738558f8
(0x88b430 = 1e-4), ev_eab6e03c81d616e78172ede791f531400b048e7d71fe05b8756ba65a191dbef3
(0x9b448c, 0x9b4490 = 0.1); xrefs
ev_5f4c4a762832fd12de7c0280985bace564b8a0f0b378087009bf393279f73221
(0x9b43a4 used only at 0x495240, inside 0x495200). The text of the
0x9b43a4 string (".mp3") is [unconfirmed]: it is set at run time and REA
found no `.mp3` literal in the exe (search_strings
ev_f57960fcbe00605a3b7118e0773a99215f0b85d2da9a16745eb11cb5307252ec).

## Decoders

- **WAV.**
  - PCM 8/16/24/32-bit, IEEE float, IMA ADPCM (0x11) and MS ADPCM (0x2).
  - `WAVE_FORMAT_EXTENSIBLE` is resolved to its sub-format.
  - Odd chunk padding is handled. A data chunk that claims more than the file holds is read to the end of the file, and a trailing partial frame is dropped.
- **MP3.**
  - Symphonia's pure-Rust decoder, **licensed MPL-2.0** (file-level copyleft; used unmodified as a dependency).
  - Gapless trimming is off, because Miles' `mssmp3.asi` does not trim the LAME delay or padding. Every frame after the Xing/Info frame is decoded.
  - Output is clamped to full scale, like 16-bit Miles output.
  - Streams convert to 16-bit as they decode.

## Validation

`m2tool sounds` (check) mounts all four editions and checks references in each. It decodes every distinct copy of every `.wav`/`.mp3` (2 627 copies) and exits non-zero on any failure. It takes about 6 s.

| edition | wav | mp3 (voice) | templates / entries | effects | asks | extender names | mission music refs |
|---|---|---|---|---|---|---|---|
| base | 1129 | 297 (269) | 672 / 1529 | 455 | 510 | 831 | 188 |
| expansion 1 | 1145 | 405 (377) | 673 / 1530 | 456 | 526 | 839 | 225 |
| expansion 2 | 1201 | 535 (507) | 708 / 1588 | 481 | 526 | 913 | 250 |
| expansion 3 | 1462 | 728 (697) | 763 / 1750 | 537 | 710 | 1163 | 275 |

**Further checks in every edition:**

- 70 material cells;
- 8 executable names (4 music, 4 option samples);
- 46 folder.set channel/loudness references;
- 9 music/ducking channel references.

All resolve except four references that name nothing in any edition. The original cannot play them either, so they are listed as known (`validate::KNOWN_DANGLING`):

- `asks/##Attack_Ice_MageSound_ask`: an ask.xml typo for `asks/#attack_ice_magesound_ask`.
- `units/attack/ratman_paladin_attack_{1,2,3}`: the test template `ratman_paladin_attack_TEST_snd` in base and expansion 1.

**Decoded content:**

| content | files | duration |
|---|---|---|
| mono WAV, 44.1 kHz | 1514 | 3647 s |
| stereo WAV, 44.1 kHz | 35 | 97 s |
| mono WAV, 11 025 Hz | 3 | 14 s |
| mono MP3 | 815 | 20 386 s |
| stereo MP3 | 260 | 9 703 s |

No MP3 frame failed to decode.

**Comparison with ffmpeg 8.1.1** (`m2tool sounds compare`). Files go through pipes, so no temporary files are written. MP3 is decoded with `-flags2 +skip_manual`.

| class | files | result |
|---|---|---|
| WAV pcm16 | 1552 | all bit-exact, frame counts equal (165 240 023 frames) |
| MP3 music | 22 | same lengths; max abs error 3.1e-6, RMS 9.8e-8 |
| MP3 ambient | 10 | same lengths; max 9.4e-7, RMS 1.0e-8 |
| MP3 voice | 1043 | same lengths; max 6.2e-6, RMS 1.1e-7 |

- MP3 errors are measured within full scale. ffmpeg's float decoder does not clip, and some voice lines peak at 1.29.
- The largest error, 6.2e-6, is 0.2 of a 16-bit step.
- **ADPCM** (`m2tool sounds adpcm`): ffmpeg encodes a synthetic chirp with IMA and MS ADPCM; ffmpeg and m2-audio then decode it. The 12 cases (mono and stereo; blocks of 256 to 2048 bytes; uneven lengths) are all bit-exact.

**Tests:**

- `cargo test -p m2-audio`: 42 unit tests that need no game data. They pin:
  - the falloff formula and the pan law;
  - the gain steps;
  - the virtual rear speaker;
  - the game orientation;
  - quotas, the shuffle bag and anti-reverb;
  - ducking ramps, the RNG sequences and the MSVC sort.
- Two install tests skip when there is no install (env `M2_GAME`, else the default Steam path).

## Public API

```rust
use m2_audio::engine::Engine;
use m2_audio::manager::SoundConfig;

let mut audio = Engine::from_vfs(vfs_arc, SoundConfig::default());
audio.apply_options(&options);                       // m2_audio option volumes
audio.set_listener(pos, dir, [0.0, 0.0, 1.0]);       // each frame (z up)
audio.set_camera(Some(camera_origin));               // audibility handler

// UI: 2-D sounds by name (folder or folder/file under sound/)
let h = audio.play_2d("interface/samples/sample_interface/sample_interface", false);

// game: 3-D sounds, templates, effects, hits, asks
let h = audio.play_3d("buildings/crash/stone", pos, false);
let h = audio.play_template("fireball_hit_snd", pos);
let h = audio.play_effect(effect, pos);
let h = audio.play_hit(weapon, armour, pos);
let h = audio.play_ask(unit, event, pos);
audio.update_position(h, new_pos);
audio.stop(h);

// music
audio.play_music(MusicRequest { tracks, pause_min, pause_max, fade_in, fade_out });
audio.play_ambient("/music/ambient/amb_green_ev1.mp3", 1.0)?;
audio.play_message("music/voice/#<id>.mp3")?;        // ducks the rest
audio.music_play("main_music", "/music/main_menu_music", true, 0.0)?;

// video: push the movie's decoded Vorbis PCM
let (id, writer) = audio.open_stream(rate, channels, 1.0);
writer.push_f32(&interleaved);   // from the decoder thread; close() at the end

audio.update(dt_seconds);        // once per game frame
audio.render(&mut out_i16);      // from the output callback, or offline:
let pcm = audio.render_offline(frames);
```

- For playback, share the engine as `Arc<Mutex<Engine>>` and pass it to `m2_audio::output::Output::open` (feature `output`).
- `engine::to_wav` writes rendered output as a WAV file.

## m2tool

- `m2tool sounds` / `sounds check`: the validation above.
- `sounds render NAME OUT.wav [--at X Y Z] [--listener X Y Z] [--dir X Y Z] [--secs S] [--full]`:
  - NAME can be a sound, folder, template, effect or music file;
  - it is 3-D with `--at`;
  - `--full` sets every option volume to 1.
- `sounds info NAME`, `sounds playlists [FILTER]`, `sounds decode FILE OUT.wav`.
- `sounds compare [--ffmpeg PATH] [--only wav|mp3] [--limit N]` and `sounds adpcm [--ffmpeg PATH]`. The ffmpeg path can also come from env `M2_FFMPEG`.

## World sound (`crates/m2/src/sound.rs`)

The game's world sound, ported from Majesty2.exe with REA. `WorldSound`
reads the world and its events once per drawn frame and drives the
`Engine`. It borrows the world read-only and draws only the audio engine's
generators (`crt`, `sound.rng`), so the lockstep simulation and its state
hash do not see it. The world only adds events: `Event::Hit`,
`Event::Ask`, `Event::CastAt`. Labels: [O] read in the code, [R] confirmed
by running (port tests), [I] inferred.

All world sounds go through two callers of `xScene::xSound::Start`: the desc
player 0x67a800 and the ask queue 0x67d810 [O]. REA callers of 0x67a800 (evidence
`ev_aefc6ada592946ab4fb9fa0c29424f35dfad71c9e2ad00c9057189f85cb6426f`):
0x490c70, 0x490cb0, 0x4910a0, 0x491370, 0x491cb0, 0x4921e0, 0x4e1f60,
0x4e21f0, 0x67bcd0.

* **Desc player** (0x67a800) [O]: a desc is a file (`{param {name}
  {looped} {posi}}`) or a playlist template. A template picks one desc
  with `rand() % n` (0x496430). Positional descs play in 3-D at the owner
  (+0x54), the others in 2-D. Instant descs are fire-and-forget. The port
  matches template names case-insensitively [I].
* **Event codes** (table at 0x492a20) [O]: 0 generic, 1–3 motive, 4/5 one
  past ill / to full, 6 destroied, 7 is_building, 8 material_hit, 9/10
  building / ready is_selected, 0xb anim_reach_frame, 0xc people_ambient,
  0xd chest_opening, 0xe/0xf/0x10 75/50/25 live, 0x11/0x12 caravan
  exited / arrived (strings at 0x88b278.., evidence
  `ev_fb24b55b30843004d10bfbfe5dbe4677c9e4b399dbc92d48b8d9c033df54cbfa`).
* **Hits** [O]: ApplyHit 0x4d2d80 raises event 8 through 0x679830 (call at
  0x4d2fa7, evidence
  `ev_f3a3858f6e8a68b59d5749664233cd81d2e99491102b12a7d1e35247cc547d11`,
  `ev_9b2b2e4eef3efb4aee61d40fab00e4a28a99eb9a995966b1b55c64f621b7954b`)
  once |damage| >= 1e-5. 0x4e21f0 plays the attacker's `attackprop` × the
  target's `hitprop` material playlist (0x496520,
  snd_material_playlists.xml) at the target, then the target's
  `cryhitprop` template. Properties come from the def's `snd_props`.
  Equipping a weapon or armour sets them from unit_decour.xml
  `s_soundtype` (0x58da30) [I]. The port reads the equipped item's type
  first.
* **Frame sounds** [O]: the FSM's `{AnimName "clip" {frame n "TAG"}}`
  sends notify 0x38 when the clip reaches frame n (0x4c85f0; frame −1 is
  the clip's end, notify 0x37). The sound extender (0x679c90) plays the
  template named by a tag ending in `_snd` at the owner (0x4e1f60). It does
  this only when the entity is visible to the player (0x574690) [I]. The
  port takes the clip and frame from the drawn model (`Models::unit_clip`).
  It fires the frames passed since the last drawn frame. No sounds play
  without a loaded model.
* **Buildings** [O]: the health change 0x542af0 (assembly evidence
  `ev_43f9d1b9c7652a5ee9ce64442a88750abb5abc6501d71c6728a16bc53b21b492`).
  When built and the ceilings differ by at least 1, crossing 25, else 50,
  else 75 raises 0x10/0xf/0xe (0x4e2090, both ways). Full health stops
  `building_is_building`. Rising health under construction plays it
  (looped). Zero health raises `building_destroied`, instant. The group
  (DestroyableBGroup 0x4921e0) stops all states on destruction. It doesn't
  restart a playing state, and a fire state stops the other two.
  `building_people_ambient` starts when the first unit enters (0x4e2000 ←
  0x56c2f0) and stops when the last leaves [I].
* **Selection** [O]: 0x4e2180 (from the UI 0x622fb0/0x623b10) raises 9
  under construction, else 10, as instant 2-D descs. Heroes have an empty
  `sound` group, so selecting a unit is silent.
* **Generic groups** [O] (0x490ea0 reads `timer {range} {rand}`): next =
  now − round((range + (rand() % 100000) · rand · 1e-5) · −1000) ms
  (0x490e30). The CRT `rand()` is 15-bit, so the spread is only
  0–0.328 · rand s. A hen with range 45 and rand 5 plays every 45–46.6 s
  [R]. 0x4910a0 stops the sound, plays it and reschedules. Without a
  timer, the sound plays when the owner appears (0x490cb0). A looped desc
  (flag +0x34 [I]) starts again on any quant it is not playing. The
  recording shows the out-of-range river emitters retried every quant [R].
* **Map emitters** [O][R]: map entities can carry their own `"sound"` node,
  which replaces the def's groups. They are mostly `dummy_snd` (612 in
  the maps: rivers, lakes, swamps, birds), plus some hens and reeds.
  `WorldSound::load_map` reads them from `{map}/map`.
* **Asks** [O] (Ask 0x680820, callers evidence
  `ev_a06bf0d06de2e772a1301a5b9d9fb174c176cff4132bdbeb43a3213b933dc1b7`;
  0x680390, assembly
  `ev_90721cad4287b90fb6df861faa51c3355baaf47c2113f23ceaff8cbd953d0459`):
  * Gates: the player's own units only, outside buildings (flag +0xb4).
    The camera must be within `rangeMax` = 100 (squared, 0x6807d0).
  * Lookup: the row is the first class in the 36-entry type list
    (0x67ddc0). The column is one of 19 events. The loader 0x67f6d0 lets
    the last copy win.
  * Draws: `std >> 8` · 2^−24 < prob. Then the variant (0x67d6c0). Then the
    unit's skip counter (≤ 100 remembered units): a new count is
    min + std % range, or the old count − 1 while it is ≥ 1.
  * Queue: at most 16 entries, one per (type, event). With
    `use_skip_counter` set, it skips while the counter is running. The
    delay is std · (max−min) · 2^−24 + min seconds.
  * Playback (0x67d810): 3-D at the unit when due. The sound follows the
    unit (`UpdatePosition`) and ends with it.
  * Callers per event: hero/help from Behaviour (0x4b63f0, 0x4b6980),
    level_up (0x56af00), and task starts. Task starts are explore 0x504ab0,
    attack/protect 0x5066d0/0x5031c0, search 0x51dbd0, purchase 0x518e60
    (`ev_a502dbd1655a5e7275bb71976696c45143c569d520e4d505bb59730b44ec8198`),
    treatment 0x5215a0
    (`ev_b16267247c2da902f509ef35f21539472d5624250c248ab635061751ac0be28e`),
    repair 0x51ba60, and safety 0x511910/0x5129f0.
  * The original draws from the global `xRnd::std`. The port uses
    `Engine.sound.rng` [I]. Theft, loot, fight, pay and collect duty voice
    as their task starts [I]. The original voices them at a later step of
    the task.
* **Advisor** [O]: a script message whose key starts with `#` has a voice
  line `music/voice/#key.mp3` (0x49cdc0 → 0x49c630). It plays on the
  `message` music channel, which ducks the rest.
* **Player spells** [I]: the spell's `player_spell_gfx` effect is looked up
  in snd_effect.xml and played at the cast point. The fx system's own
  lookup was not traced.

* **Doors** [O][R]: a unit entering a home (Home 0x56c2f0) sets the
  owner's VisualStateManager state ENTERING_HERO (0x535270; flag name
  registered at 0x8631c0 from the string at 0x89675c, MCP search_strings
  `ev_4f079949e4be4218fd282e41132113e8a996ad2c5e911c75233850ec32a43ae5`,
  xrefs `ev_c3968c8376d50d68e3b19a0ee05e5ed4cd9de7337534258c901c814bcf0fa456`,
  read_bytes `ev_eec8c7be9803fa6b12cdc64cbc9aaa8ab694050a8835b81b336dd71472046f50`);
  leaving (0x56ba80) sets EXITING_HERO (0x5352d0). Callers:
  `ev_9c2e0da331a1cf34707cbee922ec3da945a8da8e6fff3bd942be1cab95e88073`,
  `ev_2006d5f02c23357c8bda5de395194e3fa58ca2858397002e9feb7da8dd3f2723`.
  The state's desc in the def's `"visialstatemanager"`
  (`{enable "ENTERING_HERO"} {ref BONE} {name FX} {effect}`) is applied by
  0x535a30 mode 1: eBone::Find from the entity's root, then an eSpawn of
  the effect at the bone. The effects `oneEnteringSnd` / `oneExitingSnd`
  (`entity/fx/fx_buildings`) are `{fx {sound "misc/door_open"}}` and
  `"misc/door_close"`. Every unit counts, not only heroes. The bone may be
  in a piece the `structure` links (the castle's `object31_l0_` is in
  `object31_l0_dust_castle` on `dummy61`). `oracle_door_sounds` replays
  the recording: 40 of its 42 door sounds sit on a map home's door bone
  (x, y to 1 mm, z within 6 cm: the port's castle stands 5 cm high, see
  visual-compare.md), the other 2 at a building raised during that run.
  In the recording only the castle played `door_close` in 300 s; the
  houses' peasants stayed in [I].
* **Chest** [O]: LootPickup::Open (0x725f70) raises event 0xd through
  0x679e30, which plays the template `chest_open` (tag 0xad0990, set from
  registered from the string `"chest_open"` by the static initializer before 0x86e7a0; `caravan_exited` is the one at 0x86e7a0) at the chest through 0x4e1f60
  (instant; skipped while the global at 0x9c5fb4 is set [I: sound off]).
  Callers of 0x679e30:
  `ev_e11eb5ab62cb10a23ce12ba16877ebdce281e5b277ed065c60a4964d43c3d136`.
* **Caravans** [O]: events 0x11/0x12 play `caravan_exited` /
  `caravan_arrived` (0xad0994 / 0xad0998) only for a caravan of the local
  player (0x679e30 compares its kingdom with 0x6549f0). CaravanBehaviour
  (0x4e8d70, slot 21) raises 0x11 as the caravan leaves its trading post;
  the PayDuty task's finish (0x428ff0, vtable 0x883af0 slot 3: xrefs
  `ev_d1bdba5525711081f9bfd5db5a9ff83667caf115a0ff56ff3f83f96ceb75798d`,
  read_bytes `ev_230078ae5cd1c3d8c07de80d3c2b4d3405252c61b289d0b168588eed187fa775`)
  raises 0x12 when its owner has the class `caravan` (0x5720c0), then
  removes it. The port raises `Event::Caravan` from `caravan_income`
  (exited) and from the Pay purpose of a caravan (arrived); sound.rs plays
  the template when the kingdom is the player's. Test
  `install_caravan_pays_its_distance_money` checks the two events in order.
* **Briefing voice** [O]: the loading screen (0x4083e0) calls the voice
  player 0x49cdc0 with `Localization::GenerateBriefingKey` (0x409cc0):
  `#<mission folder>_briefing`, for a new mission of a `.mi` map. The port
  plays `music/voice/#<name>_briefing.mp3` when a map starts
  (`sound::briefing_voice`, test `install_briefing_voices`: the tutorial
  has one, single_01 none). The callers of 0x49cdc0 are 0x4083e0,
  0x49cfe0 and 0x5de5f0 (the GAME_MSG box), callers
  `ev_ffcec3ecf83279b0532f314b7b235a216d19d5b80b950d909fb0a23b1701c535`:
  the event log (0x5ccca0) is not voiced, so nothing is missing there.
* **Effect sounds** [I]: GlobalSoundDesc::InitLoad (0x496d20) reads the
  effect → playlist pairs of snd_effect.xml into the descriptor at app+0x28
  (+0x20); the code that reads that map back was not found (0x496520, the
  only other lookup there, is the attack × hit table; its one caller is
  0x4e21f0, `ev_06f5f3c7640ddb40a0dc0c74864992e8e03a9b4903dc6f1e7484fec3cda046ac`).
  The port plays an effect's playlist at the point where any effect it
  spawns starts (`Visuals::started` → `WorldSound::effect_sounds`): 180 of
  the 537 pairs name action effects (test `install_action_effects_have_sounds`).

Recording [R]: tools/oracle/record_sound.js hooks audio.dll's
`eManager::Alloc` and logs each name, flags, position and Majesty2.exe
return addresses. A hidden single_01 run of 304 s logged 44,440 tries:
* map emitters through 0x491105 (quant) and 0x666b1d (attach);
* peasant and tax collector asks through the queue 0x67d8d6;
* `effects/indicators/loot_coins_chimes` through the generic attach
  0x490cef;
* `misc/door_open` / `misc/door_close` from the building door effects
  (return 0x535d98, outside the desc player; flags 1: positional,
  one-shot).

`oracle_sound_emitters` (`M2_ORACLE_SOUND=<jsonl>`) replays two checks from
the recording. The emitters tried on the first quant must equal the map's
untimed groups, name and position. Every timed emitter's gaps must fit the
0x490e30 formula. Both pass on the recording.

Tests: `sound::tests` covers the thresholds and health events and parses
the install's data. It also runs single_01 with three warriors against a
rogue house [R]. The run plays metal-on-wood hits, the three fire states in
order, the crash and two warrior voices (attack, new level). Every name
resolves and starts. Nothing is checked against a recording of the
original yet.

## Gaps

- **Miles' inner loops** were not read: mix accumulation, ramp length and resampler. The implementation is the natural reading of the traced set-up code. Round 5 [O]: the mixer 0x21130720 (and 0x2112fe00, 0x211301d0) does not hold the loop; it calls it through a function pointer at sample +0x72c with (source cursor, 16.16 fraction at +0xcc, source end, destination cursor, destination end, the resampler history slots at +0xd0/+0xd4 (read as gain slots before Round E), step, flags | 0x40, ...). No write of +0x72c is in REA's decompile of mss32.dll, so the pointer comes from a mixer provider set up at run time; reading it needs a live session. Round E [R, record_mixer.js on single_01]: the pointer is mss32.dll 0x2114ec63 in all 12,025 mixer calls seen. 0x2114ec63 [O, REA decompile-all of mss32.dll] saves its globals, splits the 16.16 step (`step >> 16` whole samples, doubled for a stereo source (flags 8) and for 16-bit (flags 2)), loads the fraction and the two gains, and jumps through a table of 96 per-format kernels at 0x2114ea2b indexed by the flags (REA read_bytes ev_f63bbb19…); then writes the cursors, fraction and gains back. The flags seen were 0x23, kernel 0x2114c358; the step was 0x10000 (no resampling) in the first calls logged. The kernels are hand-written code that REA's analysis does not treat as functions; they were not read in that round. Round E, second part [O, REA CLI `instructions` with the 72 kernels given as seeds (REA_GHIDRA_SEED_FILE), ev_135ba674…; REA decompile-all of 0x211301d0 and 0x2112fe90]: kernel 0x2114c358 (flags 0x23: 16-bit mono source, unity step) adds `s * gain_left` and `s * gain_right` to the two 32-bit accumulators of each frame, with no fraction and no ramp. The ramp is not in a kernel: when a sample's gains change, the bus mix 0x211301d0 runs 0x2112fe90 first, which steps each gain in 16.16 from the current value (+0x130) towards the target (+0x108) over at most DAT_21169b38 = 0x20 frames (set by 0x21101100), step `((target − current) << 16) / n` truncated, each frame using the gain before its step; the frames left are kept per sample (+0x158), and the rest of the block goes to the kernel at the target gain. The port does the same (`Ramp` in mixer.rs, test `gain_ramps_like_0x2112fe90`) instead of the former 256-frame ramp. Round E, third part [O, same method; MCP read_bytes/search_bytes of the provider table at 0x2115c040, which names 0x2114ec63 `MIXER_merge` and 0x2114edff `MIXER_copy`]:
  - **Final pass**: MIXER_copy 0x2114edff turns the 32-bit accumulators into 16-bit output as `acc >> 11` (arithmetic) saturated to [−32768, 32767] (MMX `packssdw` 4 at a time, the same clamp for the rest). The port already did this.
  - **Two passes per sample**: 0x21130720 first runs a format pass (flags | 0x40, gains 0, kernels 0x40–0x5f) that converts and resamples the source into a 16-bit buffer (0x2114d892, flags 0x43: each mono frame written to both sides); the bus mix 0x211301d0 then ramps and accumulates that buffer at unity step (flags | 0x20). So sample +0xd0/+0xd4 are not gains but the resampler's per-side history.
  - **Step**: `ROUND(rate × pitch × 65536 / output rate)`; within DAT_21169a78 = 0x83 of 0x10000 it is 0x10000 (no resampling). Otherwise flags | 0x10, and | 4 (filtered) when preference DAT_21169af4 is set, which 0x21101100 does (1) and nothing in the game changes (no AIL_set_preference call outside mss32).
  - **Filtered resampling** (0x2114df8d, flags 0x57, 16-bit mono): upsampling, `h + ((s − h) × (frac >> 1) >> 15)` from the history `h` (the frame before the current one; 0 when the sample starts) to the current frame, so the source comes one frame late; downsampling, the box average of the source under each step, the first (the history, part used) and last frames weighted by the parts covered (`× weight >> 16`), the sum times `0x8000000 / step − 1`, `>> 11`. Unfiltered resampling (0x2114db1d, flags 0x53) would hold the nearest earlier frame; the game does not use it.
  - The port does all of this (`Voice::next_frame`, `step_for` in mixer.rs; tests `steps_round_and_snap_to_unity`, `downsampling_averages_like_0x2114df8d`, `upsampling_steps`). The stereo-source kernels (0x5c–0x5f) were not read; the port treats each side like a mono source [I]. The set-up shown there: 8-bit samples enter as (b − 0x80) · 0x100, the fraction restarts at 0 when it reaches 0x20000000, and a sample with gain 0x10000 and no offset skips the mix.
- **`M2Music`** [O]: the main music slot (0xa13388, ctor 0x494980) holds up to 15 tags; slot 0 is the `action` track, slots 1.. the `fallback` playlist. `Play music` of type `action` (9 map actions, one track with `Fade_in` / `Fade_out`) runs 0x6e8120 → 0x495a70 → 0x494d50 (eAtom_sc_play_action_music: ctor 0x6e8930 stores vtable 0x8bb81c, `ev_556473ad43d732370d3b6aa666c3b6beb72b5a39dbf553e51eb231cc741cebcd`; its slot 6 is 0x6e9990, read_bytes `ev_5109aa261f00df6f00928f1d607c9b05314715d7e10653fc076624a1ae416baf`, which calls 0x6e8120; the fallback atom, ctor 0x6e8990 with vtable 0x8bb854, `ev_e558df6adb33c86c1a2a4d71522cbb1e1b3c572753710d5e5614d0d433cdb4a9`, goes through 0x6ea340 to 0x6e8490): unless the same track and fades are set, it stops the playing track (0x494b80: over the action's fade out when the action plays, else 0.1 s), stores the track and fades in slot 0 and makes it current. Type `fallback` (41, a list with `Pause_min` / `Pause_max`) runs 0x6e8490 → 0x495a00 → 0x494ed0: unless the same list and pauses are set (0x4948e0), it stores the list in slots 1..; a playing action goes on, a playlist track stops after 0.1 s and the list starts again at its first track. On a track's end 0x494c90 goes from the action to slot 1 after 0.0001 s, and round the list with a random pause. 0x495200 starts a track: the action fades in over its `Fade_in`, a list track over 0.1 s. The per-frame caller of the timer was not read; the port runs it every audio update. A missing file stops the original's sequencer for good; the port moves to the next track [I]. Test `action_music_interrupts_the_fallback_playlist` (m2-audio install). Ambience uses the same name rules and replaces the previous track with a fade. Its exact fade is not traced.
- **Pause/Preload** internals of `eBuffer` were not read. Preload decodes into the buffer cache.
- **Merge precedence** for duplicate names (the first template wins) follows the linear lookups, not a traced merge rule.
- **x87 precision.** Maths runs in f64 with f32 stores where the original stores floats. The original's x87 precision control under D3D9 (24- or 53-bit) was not checked.
- **World sound** is checked against the original only for map emitters and timers (see "World sound"); hits, buildings, frame sounds and asks were not in the recorded run's view. Not ported:
  * motive and one-past-ill / one-to-full events (no data uses them [I]).
  * Effect sounds follow snd_effect.xml at every effect start [I]: the original's reader of the table was not found.
