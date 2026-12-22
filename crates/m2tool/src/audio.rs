//! m2tool subcommands for m2-audio:
//!
//! - `sounds [check]`: decode every sound and music file of every edition
//!   and resolve every reference; non-zero exit on any failure.
//! - `sounds render NAME OUT.wav [--at X Y Z] [--listener X Y Z]
//!   [--dir X Y Z] [--secs S] [--full]`: render a sound, folder, playlist
//!   template, effect or music file offline to a WAV file.
//! - `sounds info NAME`, `sounds playlists [FILTER]`.
//! - `sounds compare [--ffmpeg PATH] [--only wav|mp3] [--limit N]`: compare
//!   every decoded file with ffmpeg's decoder.
//! - `sounds adpcm [--ffmpeg PATH]`: compare the ADPCM decoders with ffmpeg
//!   on synthetic files ffmpeg encodes.
//! - `sounds decode FILE OUT.wav`: the decoder's output as it is (16-bit, or
//!   float for MP3).

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;

use anyhow::{anyhow, bail, Context, Result};
use m2_audio::defs::SoundDefs;
use m2_audio::engine::{to_wav, Engine};
use m2_audio::manager::{Loader, SoundConfig, INVALID};
use m2_audio::music::music_path;
use m2_audio::validate;
use m2_audio::{Samples, Sound};
use m2_vfs::Vfs;

pub fn run(vfs: &Vfs, game: &Path, args: &[String]) -> Result<()> {
    match args.first().map(String::as_str).unwrap_or("check") {
        "check" => check(game),
        "render" => render(vfs, &args[1..]),
        "info" => info(vfs, args.get(1).context("sounds info NAME")?),
        "playlists" => playlists(vfs, args.get(1).map(String::as_str)),
        "compare" => compare(game, &args[1..]),
        "adpcm" => adpcm(&args[1..]),
        "decode" => decode(vfs, args.get(1).context("sounds decode FILE OUT.wav")?, args.get(2).context("sounds decode FILE OUT.wav")?),
        other => bail!("unknown sounds command '{other}' (check, render, info, playlists, compare, adpcm, decode)"),
    }
}

fn check(game: &Path) -> Result<()> {
    let t = std::time::Instant::now();
    let report = validate::validate(game, &mut |s| eprintln!("{s}"))?;
    for e in &report.editions {
        println!(
            "{}: {} wav, {} mp3 ({} voice lines), {} templates with {} entries",
            e.edition, e.wav, e.mp3, e.voice_lines, e.templates, e.descs
        );
        for c in &e.checks {
            let known = if c.known.is_empty() { String::new() } else { format!(" (+{} known dangling in the data)", c.known.len()) };
            println!("  {:<34} {:>6} checked, {} unresolved{known}", c.kind, c.checked, c.missing.len());
            for m in c.missing.iter().take(20) {
                println!("      {m}");
            }
            for m in &c.known {
                println!("      known: {m}");
            }
            if c.missing.len() > 20 {
                println!("      ... {} more", c.missing.len() - 20);
            }
        }
        for w in e.warnings.iter().take(10) {
            println!("  warning: {w}");
        }
    }
    println!("known dangling references (no such file in any edition; the original cannot play them either):");
    for (r, why) in validate::KNOWN_DANGLING {
        println!("  {r}: {why}");
    }
    println!("decoded {} distinct files:", report.decoded.len());
    for (f, (n, secs)) in validate::format_counts(&report.decoded) {
        println!("  {n:>5}  {f:<28} {:>9.1} s", secs);
    }
    let bad: usize = report.decoded.iter().map(|d| d.bad_packets).sum();
    if bad > 0 {
        println!("  {bad} MP3 frames skipped as undecodable");
    }
    for (n, e) in &report.decode_failures {
        println!("  FAILED {n}: {e}");
    }
    let f = report.failures();
    println!("{} failures ({:.1} s)", f, t.elapsed().as_secs_f64());
    if f > 0 {
        bail!("{f} sound validation failures");
    }
    Ok(())
}

fn vec3(args: &[String], flag: &str) -> Result<Option<[f32; 3]>> {
    let Some(i) = args.iter().position(|a| a == flag) else { return Ok(None) };
    let v: Vec<f32> = args.iter().skip(i + 1).take(3).map(|s| s.parse::<f32>()).collect::<Result<_, _>>().with_context(|| format!("{flag} X Y Z"))?;
    if v.len() != 3 {
        bail!("{flag} X Y Z");
    }
    Ok(Some([v[0], v[1], v[2]]))
}

fn flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).map(String::as_str)
}

/// Files a render needs, read up front so the engine owns its data.
fn preload(vfs: &Vfs, defs: &SoundDefs, sounds: &[String], music: &[String]) -> Loader {
    let mut map: HashMap<String, Vec<u8>> = HashMap::new();
    for s in sounds {
        let (folder, file) = defs.catalog.split(s);
        for f in defs.catalog.files(&folder) {
            if file.is_empty() || *f == file {
                let p = if folder.is_empty() { format!("sound/{f}.wav") } else { format!("sound/{folder}/{f}.wav") };
                if let Ok(d) = vfs.read(&p) {
                    map.insert(p, d);
                }
            }
        }
    }
    for m in music {
        let p = music_path(m);
        if let Ok(d) = vfs.read(&p) {
            map.insert(p, d);
        }
    }
    let map = Arc::new(map);
    Arc::new(move |name: &str| map.get(name).cloned().ok_or_else(|| m2_audio::AudioError::Format(format!("{name}: not loaded"))))
}

fn render(vfs: &Vfs, args: &[String]) -> Result<()> {
    let name = args.first().context("sounds render NAME OUT.wav [--at X Y Z] [--listener X Y Z]")?;
    let out = args.get(1).context("sounds render NAME OUT.wav")?;
    let at = vec3(args, "--at")?;
    let listener = vec3(args, "--listener")?.unwrap_or([0.0; 3]);
    let dir = vec3(args, "--dir")?.unwrap_or([1.0, 0.0, 0.0]);
    let secs: Option<f32> = flag_value(args, "--secs").map(str::parse).transpose().context("--secs S")?;
    let mut defs = SoundDefs::load(vfs);
    if args.iter().any(|a| a == "--full") {
        let o = &mut defs.options;
        (o.master, o.environment, o.voice, o.interface, o.sfx, o.music) = (1.0, 1.0, 1.0, 1.0, 1.0, 1.0);
    }
    let is_music = name.ends_with(".mp3") || name.trim_start_matches('/').starts_with("music/");
    let template = defs.playlists.get(name).map(|t| t.name.clone()).or_else(|| defs.effects.playlist(name).map(str::to_owned));
    let sounds: Vec<String> = match (&template, is_music) {
        (_, true) => Vec::new(),
        (Some(t), _) => defs.playlists.get(t).map(|t| t.descs.iter().map(|d| d.name.clone()).collect()).unwrap_or_default(),
        (None, _) => vec![name.clone()],
    };
    if !is_music && template.is_none() && !defs.catalog.resolves(name) {
        bail!("'{name}' is not a sound, folder, playlist template, effect or music file");
    }
    let music: Vec<String> = if is_music { vec![name.clone()] } else { Vec::new() };
    let loader = preload(vfs, &defs, &sounds, &music);
    let mut e = Engine::new(Arc::new(defs), loader, SoundConfig::default());
    e.set_listener(listener, dir, [0.0, 0.0, 1.0]);
    let pos = at.unwrap_or(listener);
    let rate = e.driver.rate;
    let limit = (secs.unwrap_or(if is_music { 30.0 } else { 120.0 }) * rate as f32) as usize;
    let mut pcm: Vec<i16> = Vec::new();
    if is_music {
        e.music_play("main_music", name, false, 0.0).map_err(|x| anyhow!("{x}"))?;
        while pcm.len() / 2 < limit {
            let chunk = e.render_offline(rate as usize / 10);
            pcm.extend_from_slice(&chunk);
            if e.music.playing(&e.driver, "main_music").is_empty() {
                break;
            }
        }
    } else {
        let h = match (&template, at) {
            (Some(t), _) => e.play_template(t, pos),
            (None, Some(p)) => e.play_3d(name, p, false),
            (None, None) => e.play_2d(name, false),
        };
        if h == INVALID {
            bail!("'{name}' did not start (out of range, or no file): {:?}", e.sound.warnings);
        }
        while pcm.len() / 2 < limit {
            let chunk = e.render_offline(m2_audio::engine::OFFLINE_FRAME);
            pcm.extend_from_slice(&chunk);
            if !e.is_playing(h) {
                break;
            }
        }
    }
    let peak = pcm.iter().map(|&s| (s as i32).abs()).max().unwrap_or(0);
    std::fs::write(out, to_wav(rate, &pcm)).with_context(|| format!("writing {out}"))?;
    println!("{out}: {:.3} s stereo {rate} Hz, peak {peak}", pcm.len() as f64 / 2.0 / rate as f64);
    for w in &e.sound.warnings {
        println!("warning: {w}");
    }
    Ok(())
}

fn decode(vfs: &Vfs, file: &str, out: &str) -> Result<()> {
    let name = m2_vfs::normalize(file);
    let data = vfs.read(&name).with_context(|| format!("reading {name}"))?;
    let s = m2_audio::decode(&name, &data).map_err(|e| anyhow!("{name}: {e}"))?;
    let bytes = match &s.samples {
        Samples::I16(d) => m2_audio::wav::write_i16(s.rate, s.channels, d),
        Samples::F32(d) => m2_audio::wav::write_f32(s.rate, s.channels, d),
    };
    std::fs::write(out, bytes).with_context(|| format!("writing {out}"))?;
    println!("{out}: {} Hz, {} ch, {} frames", s.rate, s.channels, s.frames());
    Ok(())
}

fn describe(vfs: &Vfs, path: &str) -> String {
    match vfs.read(path).map_err(|e| e.to_string()).and_then(|d| validate::decode_file(path, &d).map_err(|e| e.to_string())) {
        Ok(d) => format!("{}, {} frames, {:.3} s", d.format, d.frames, d.frames as f64 / d.rate.max(1) as f64),
        Err(e) => format!("ERROR {e}"),
    }
}

fn info(vfs: &Vfs, name: &str) -> Result<()> {
    let defs = SoundDefs::load(vfs);
    let mut found = false;
    if let Some(p) = defs.effects.playlist(name) {
        println!("effect {name} -> playlist {p}");
        found = true;
    }
    for t in defs.playlists.templates.iter().filter(|t| t.name == name) {
        println!("template {} ({}), {} entries:", t.name, t.kind, t.descs.len());
        for d in &t.descs {
            println!("  {}{}{}", d.name, if d.posi { " posi" } else { "" }, if d.looped { " looped" } else { "" });
        }
        found = true;
    }
    if name.ends_with(".mp3") || name.trim_start_matches('/').starts_with("music/") {
        let p = music_path(name);
        println!("{p}: {}", describe(vfs, &p));
        found = true;
    } else if defs.catalog.resolves(name) {
        let (folder, file) = defs.catalog.split(name);
        let fi = defs.folder_info(&folder);
        println!(
            "sound {name}: folder 'sound/{folder}', channel '{}', loudness '{}' (min {}, max {}, priority {})",
            fi.tag, fi.loudness, fi.min, fi.max, fi.priority
        );
        for f in defs.catalog.files(&folder).iter().filter(|f| file.is_empty() || **f == file) {
            let p = if folder.is_empty() { format!("sound/{f}.wav") } else { format!("sound/{folder}/{f}.wav") };
            println!("  {p}: {}", describe(vfs, &p));
        }
        found = true;
    }
    if !found {
        bail!("'{name}' is not a sound, folder, playlist template, effect or music file");
    }
    Ok(())
}

fn playlists(vfs: &Vfs, filter: Option<&str>) -> Result<()> {
    let defs = SoundDefs::load(vfs);
    let mut n = 0;
    for t in &defs.playlists.templates {
        if filter.is_some_and(|f| !t.name.contains(f)) {
            continue;
        }
        let names: Vec<&str> = t.descs.iter().map(|d| d.name.as_str()).collect();
        println!("{:<10} {:<40} {:>2}  {}", t.kind, t.name, t.descs.len(), names.join(", "));
        n += 1;
    }
    println!("{n} templates, {} effects", defs.effects.pairs.len());
    Ok(())
}

fn ffmpeg_path(args: &[String]) -> String {
    flag_value(args, "--ffmpeg").map(str::to_owned).or_else(|| std::env::var("M2_FFMPEG").ok()).unwrap_or_else(|| "ffmpeg".into())
}

/// Decode `data` with ffmpeg to raw samples (`fmt` = s16le or f32le).
fn ffmpeg_decode(ffmpeg: &str, data: &[u8], fmt: &str, extra_in: &[&str]) -> Result<Vec<u8>> {
    let codec = if fmt == "s16le" { "pcm_s16le" } else { "pcm_f32le" };
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-v", "error", "-nostdin"]).args(extra_in).args(["-i", "pipe:0", "-f", fmt, "-acodec", codec, "pipe:1"]);
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().with_context(|| format!("running {ffmpeg}"))?;
    let mut stdin = child.stdin.take().unwrap();
    let owned = data.to_vec();
    let w = std::thread::spawn(move || {
        let _ = stdin.write_all(&owned);
    });
    let mut stderr = child.stderr.take().unwrap();
    let e = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        s
    });
    let mut out = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut out)?;
    let _ = w.join();
    let err = e.join().unwrap_or_default();
    let st = child.wait()?;
    if !st.success() {
        bail!("ffmpeg failed: {}", err.trim());
    }
    Ok(out)
}

#[derive(Default)]
struct ClassStats {
    files: usize,
    exact: usize,
    frames: u64,
    frame_diff: Vec<String>,
    max_err: f64,
    sum_sq: f64,
    n: u64,
    worst_rms: f64,
    worst: String,
    failures: Vec<String>,
}

/// (class, bit-exact, our frames - ffmpeg frames, max |err|, mean square
/// error, frames).
fn compare_one(ffmpeg: &str, name: &str, data: &[u8]) -> Result<(String, bool, i64, f64, f64, u64)> {
    if name.ends_with(".wav") {
        let (info, ours) = m2_audio::wav::decode(data).map_err(|e| anyhow!("{e}"))?;
        let ch = ours.channels as usize;
        let theirs = ffmpeg_decode(ffmpeg, data, "s16le", &[])?;
        let t: Vec<i16> = theirs.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        let o = ours.to_i16();
        let exact = o == t;
        let diff = (o.len() / ch) as i64 - (t.len() / ch) as i64;
        let max = o.iter().zip(&t).map(|(a, b)| (*a as i32 - *b as i32).unsigned_abs()).max().unwrap_or(0) as f64 / 32768.0;
        let class = match info.format {
            1 => format!("wav pcm{}", info.bits),
            2 => "wav ms-adpcm".into(),
            0x11 => "wav ima-adpcm".into(),
            f => format!("wav 0x{f:x}"),
        };
        Ok((class, exact, diff, max, 0.0, (o.len() / ch) as u64))
    } else {
        let (_, ours) = m2_audio::mp3::decode(data).map_err(|e| anyhow!("{e}"))?;
        let ch = ours.channels as usize;
        let theirs = ffmpeg_decode(ffmpeg, data, "f32le", &["-flags2", "+skip_manual"])?;
        // ffmpeg's float decoder does not clip; Symphonia's (and Miles'
        // 16-bit output) does, so compare within full scale
        let t: Vec<f32> = theirs.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]).clamp(-1.0, 1.0)).collect();
        let Samples::F32(o) = &ours.samples else { bail!("mp3 decoder gave non-float samples") };
        let n = o.len().min(t.len());
        let mut max = 0f64;
        let mut sq = 0f64;
        for i in 0..n {
            let d = (o[i] as f64 - t[i] as f64).abs();
            max = max.max(d);
            sq += d * d;
        }
        let class = if name.starts_with("music/voice/") {
            "mp3 voice"
        } else if name.starts_with("music/ambient/") {
            "mp3 ambient"
        } else {
            "mp3 music"
        };
        let diff = (o.len() / ch) as i64 - (t.len() / ch) as i64;
        Ok((class.into(), max == 0.0 && diff == 0, diff, max, sq / n.max(1) as f64, (o.len() / ch) as u64))
    }
}

fn compare(game: &Path, args: &[String]) -> Result<()> {
    let ffmpeg = ffmpeg_path(args);
    let only = flag_value(args, "--only");
    let limit: usize = flag_value(args, "--limit").map(str::parse).transpose()?.unwrap_or(usize::MAX);
    let mounts = validate::mount_all(game)?;
    let vfss: Vec<Vfs> = mounts.into_iter().map(|(_, v)| v).collect();
    let mut copies = validate::distinct_copies(&vfss);
    copies.retain(|(_, n, _)| only.is_none_or(|o| n.ends_with(&format!(".{o}"))));
    copies.truncate(limit);
    eprintln!("comparing {} files with {ffmpeg}", copies.len());
    let t = std::time::Instant::now();
    let results = validate::par_map(&copies, |(i, n, _)| {
        let d = vfss[*i].read(n).map_err(|e| anyhow!("{e}"))?;
        compare_one(&ffmpeg, n, &d)
    });
    let mut classes: BTreeMap<String, ClassStats> = BTreeMap::new();
    for ((_, n, src), r) in copies.iter().zip(results) {
        match r {
            Ok((class, exact, diff, max, msq, frames)) => {
                let c = classes.entry(class).or_default();
                c.files += 1;
                c.exact += exact as usize;
                c.frames += frames;
                if diff != 0 {
                    c.frame_diff.push(format!("{n}: {diff:+} frames"));
                }
                c.max_err = c.max_err.max(max);
                c.sum_sq += msq * frames as f64;
                c.n += frames;
                if msq.sqrt() > c.worst_rms {
                    c.worst_rms = msq.sqrt();
                    c.worst = n.clone();
                }
                if n.ends_with(".wav") && !exact {
                    c.failures.push(format!("{n} ({src}): differs, max {max:.6}, {diff:+} frames"));
                }
            }
            Err(e) => classes.entry("errors".into()).or_default().failures.push(format!("{n} ({src}): {e}")),
        }
    }
    let mut failures = 0;
    for (k, c) in &classes {
        let rms = (c.sum_sq / c.n.max(1) as f64).sqrt();
        println!(
            "{k:<14} {:>5} files, {:>5} bit-exact, {:>11} frames, {} with a different length, max |err| {:.3e}, rms {:.3e} (worst file rms {:.3e} {})",
            c.files,
            c.exact,
            c.frames,
            c.frame_diff.len(),
            c.max_err,
            rms,
            c.worst_rms,
            c.worst
        );
        for d in c.frame_diff.iter().take(10) {
            println!("    {d}");
        }
        for f in c.failures.iter().take(20) {
            println!("    FAILED {f}");
        }
        failures += c.failures.len() + if k.starts_with("wav") { c.frame_diff.len() } else { 0 };
    }
    println!("{failures} failures ({:.1} s)", t.elapsed().as_secs_f64());
    if failures > 0 {
        bail!("{failures} comparison failures");
    }
    Ok(())
}

/// A test signal: a chirp with noise, `frames` long.
fn test_signal(frames: usize, ch: usize) -> Vec<i16> {
    let mut seed = 12345u32;
    let mut out = Vec::with_capacity(frames * ch);
    for i in 0..frames {
        let t = i as f64 / 44_100.0;
        for c in 0..ch {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let noise = ((seed >> 16) as f64 / 65_536.0 - 0.5) * 0.1;
            let s = (2.0 * std::f64::consts::PI * (200.0 + 4000.0 * t) * t + c as f64).sin() * 0.8 + noise;
            out.push((s * 32767.0).clamp(-32768.0, 32767.0) as i16);
        }
    }
    out
}

fn adpcm(args: &[String]) -> Result<()> {
    let ffmpeg = ffmpeg_path(args);
    let mut failures = 0;
    for (codec, label) in [("adpcm_ima_wav", "IMA ADPCM"), ("adpcm_ms", "MS ADPCM")] {
        for ch in [1usize, 2] {
            for (frames, block) in [(44_100usize, None), (10_007, Some("512")), (3_001, Some("2048"))] {
                let src = m2_audio::wav::write_i16(44_100, ch as u16, &test_signal(frames, ch));
                let mut cmd = Command::new(&ffmpeg);
                cmd.args(["-v", "error", "-nostdin", "-f", "wav", "-i", "pipe:0", "-acodec", codec]);
                if let Some(b) = block {
                    cmd.args(["-block_size", b]);
                }
                cmd.args(["-f", "wav", "pipe:1"]);
                let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
                let mut stdin = child.stdin.take().unwrap();
                let w = std::thread::spawn(move || {
                    let _ = stdin.write_all(&src);
                });
                let mut enc = Vec::new();
                child.stdout.take().unwrap().read_to_end(&mut enc)?;
                let _ = w.join();
                child.wait()?;
                // a WAV written to a pipe has no sizes; fill them in
                fix_wav_sizes(&mut enc);
                let theirs = ffmpeg_decode(&ffmpeg, &enc, "s16le", &[])?;
                let t: Vec<i16> = theirs.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
                let (info, ours): (_, Sound) = m2_audio::wav::decode(&enc).map_err(|e| anyhow!("{label}: {e}"))?;
                let o = ours.to_i16();
                let same = o == t;
                println!(
                    "{label:<10} {ch} ch, block {:>4}: {:>6} frames ours, {:>6} ffmpeg, {}",
                    info.block_align,
                    o.len() / ch,
                    t.len() / ch,
                    if same { "bit-exact".to_owned() } else { format!("DIFFERENT ({} samples differ)", o.iter().zip(&t).filter(|(a, b)| a != b).count()) }
                );
                failures += !same as usize;
            }
        }
    }
    if failures > 0 {
        bail!("{failures} ADPCM comparisons differ");
    }
    Ok(())
}

fn fix_wav_sizes(d: &mut [u8]) {
    if d.len() < 12 || &d[0..4] != b"RIFF" {
        return;
    }
    let n = d.len();
    d[4..8].copy_from_slice(&((n - 8) as u32).to_le_bytes());
    let mut p = 12;
    while p + 8 <= n {
        let id = [d[p], d[p + 1], d[p + 2], d[p + 3]];
        if &id == b"data" {
            d[p + 4..p + 8].copy_from_slice(&((n - p - 8) as u32).to_le_bytes());
            return;
        }
        let len = u32::from_le_bytes([d[p + 4], d[p + 5], d[p + 6], d[p + 7]]) as usize;
        p += 8 + len + (len & 1);
    }
}
