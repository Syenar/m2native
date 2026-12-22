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
  - the audibility handler (0x49d4e0).
- **scene.dll** wraps everything in `xScene::xSound`: Start, Stop, IsPlaying, UpdatePosition, SetVolume, Listener and Preload. A 2-D start passes flags 5 | loop << 1 (0x100c9280).
- **app.dll** places the listener from the camera (0x1000dc40).
- **audio.dll** holds two managers:
  - the sound manager: LoadLocal 0x1000bbc0, SetVolume 0x1000ba90, Alloc 0x1000caf0, Quant 0x1000d140;
  - the music manager: Play 0x100104e0, slot setup 0x1000f350, Stop 0x1000fab0, update 0x1000ef10, focus pause 0x1000fc90.
- **mss.dll** is a thin `eProviderMSS` over Miles. It never calls reverb, velocity/Doppler or master volume functions. It opens the driver with `AIL_open_digital_driver(frequency, 16, 0x10 …)` at the `frequency` option (44 100).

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
registered with `xIo::xRepository::RegisterFileMerger`):

- the generic merge (0x730250) appends;
- ask.xml has its own merge under `UnitsAskList` (0x730470);
- the material table and ducking.xml are not in the table. They are read with `xIo::GetStream`, so the top copy wins.

**What is shipped.**

- All WAVs are 16-bit PCM at 44.1 kHz, except three mono files at 11 025 Hz. There is no ADPCM in the game data.
- Music is MP3 at 44.1 kHz: 22 top-level tracks and 10 ambient tracks.
- Voice messages are `music/voice/#<message id>.mp3`. The exe's message player builds the name from `#id` (0x49cdc0 → 0x49c630).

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
- **Templates.** The chooser (0x496430) is linear: it takes the first template with the name. Its only caller (0x67a835) passes "random", so the choice is always the CRT `rand() % n` (`s = s * 214013 + 2531011`, `(s >> 16) & 0x7fff`).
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

## Voices (`manager.rs`)

**Pools** (0x1000e870):

- 3-D pool = min(maxBuffers, supported − 4). maxBuffers comes from the `max_buffers` option, default 32; the static is 20.
- 2-D pool = maxAmbientBuffers = 5. When it runs out: "No more 2D audio sample handles available".

**Statics:**

| setting | address | value |
|---|---|---|
| snd_updatesPerSec | 0x10016130 | 3 |
| snd_rolloff | 0x10016844 | 5.0 |
| snd_useMaxDistance | 0x10016874 | false |
| snd_cutoffPart | 0x100168b8 | 0.5 |
| snd_keepTime | 0x100168e8 | 200 ms |
| snd_antiReverbThreshold | 0x10016918 | 100 ms |
| snd_disable | 0x10016948 | – |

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

**Audibility handler** (exe 0x49d4e0). With the camera origin c:

- t = (|c − p|² − min²) / (max² − min²);
- t < 0 gives 1, else 1 − min(t, 1);
- it gives 1 when there is no scene or camera.

**Listener:**

- The game passes face = normalise(dir.x, dir.y, 0) and up = +z. A degenerate direction gives +z (0x1000b8c0).
- app.dll places the listener between two camera points A (cam+0x3c) and B (cam+0x48) by the camera pitch v:
  - k = 0.1 when v ≤ 0;
  - k = v × 0.50929576 + 0.1 below π/2;
  - k = 0.9 otherwise.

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

**Not traced**, implemented in the obvious way: Miles' inner loops (accumulate s × gain, shift right 11, clip), the linear gain ramp across a 256-frame block, and linear interpolation when resampling. Unity 2-D playback is bit-exact with the source under these choices.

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

- ducking.xml loads into a matrix of up to 5 × 5 (0x49b6b0).
- **Target** for a row (0x49a980): the minimum factor over the active columns, starting from 1.
- **Ramp** (0x49ac90): when the target changes by 1e-5 or more, the row ramps linearly to it. The ramp takes m2SoundDuck's first value (0x9b448c) going down and its second (0x9b4490) going up. Both default to 0.1.
- **Volume applied** (0x49a7c0) = clamp(base × factor, 0, 1). The `sound` row scales the four sound channels (option volume × factor). The other rows set the music channel.
- **The shipped table:**
  - a message ducks main music to 0.5, ambience to 0.6, the log to 0.1 and sounds to 0.3;
  - a log line ducks sounds to 0.3.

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

- `cargo test -p m2-audio`: 40 unit tests that need no game data. They pin:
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

## Gaps

- **Miles' inner loops** were not read: mix accumulation, ramp length and resampler. The implementation is the natural reading of the traced set-up code.
- **`M2Music`** is partly traced: the request, the advance and the track start, but not the per-frame driver. Ambience uses the same name rules and replaces the previous track with a fade. Its exact fade is not traced.
- **Pause/Preload** internals of `eBuffer` were not read. Preload decodes into the buffer cache.
- **Merge precedence** for duplicate names (the first template wins) follows the linear lookups, not a traced merge rule.
- **x87 precision.** Maths runs in f64 with f32 stores where the original stores floats. The original's x87 precision control under D3D9 (24- or 53-bit) was not checked.
