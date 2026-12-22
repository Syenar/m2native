//! m2tool subcommands for m2-video: movies and playlists.
//!
//! ```text
//! m2tool videos [check]                 decode every movie of every edition, check playlists
//! m2tool videos list                    movies and playlists of the mounted edition
//! m2tool videos info NAME               headers, streams and timing of one movie
//! m2tool videos frame NAME N OUT.png    frame N as the game shows it (--picture: picture region only)
//! m2tool videos wav NAME OUT.wav        the sound as 16-bit PCM, rounded as the game does
//! m2tool videos playlists               what each playlist plays
//! m2tool videos timing NAME [FPS]       which frame the game shows at each draw
//! m2tool videos compare [--all] [--no-audio] [NAME...]
//!                                       bit-exact check against ffmpeg (M2_FFMPEG or PATH)
//! ```
//! NAME is a resource path (`video/x.ogg`), a bare movie name, or a file.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use anyhow::{bail, Context, Result};
use m2_vfs::{normalize, Edition, Mount, Vfs};
use m2_video::playlist::{self, GAME_PLAYLISTS};
use m2_video::theora::{FrameKind, PixelFormat};
use m2_video::{encode_png, Movie, Pacing, Player, PlayerOptions};

const USAGE: &str = "usage: m2tool videos [check | list | info NAME | frame NAME N OUT.png [--picture] | wav NAME OUT.wav | \
                     playlists | timing NAME [FPS] | compare [--all] [--no-audio] [NAME...]]";

pub fn run(vfs: &Vfs, game: &Path, args: &[String]) -> Result<()> {
    let rest = args.get(1..).unwrap_or(&[]);
    match args.first().map(|s| s.as_str()) {
        None | Some("check") => check(game),
        Some("list") => list(vfs),
        Some("info") => info(vfs, rest),
        Some("frame") => frame(vfs, rest),
        Some("wav") => wav(vfs, rest),
        Some("playlists") => playlists(vfs),
        Some("timing") => timing(vfs, rest),
        Some("compare") => compare(vfs, game, rest),
        Some("help" | "-h" | "--help") => {
            println!("{USAGE}");
            Ok(())
        }
        Some(x) => bail!("unknown videos subcommand {x:?}\n{USAGE}"),
    }
}

fn is_movie(name: &str) -> bool {
    name.starts_with("video/") && name.ends_with(".ogg")
}

/// Finds a movie by resource path, bare name or file path.
fn resolve(vfs: &Vfs, name: &str) -> Result<String> {
    let n = normalize(name);
    let mut tries = vec![n.clone(), format!("video/{n}")];
    if !n.ends_with(".ogg") {
        tries.push(format!("{n}.ogg"));
        tries.push(format!("video/{n}.ogg"));
    }
    if let Some(t) = tries.iter().find(|t| vfs.exists(t)) {
        return Ok(t.clone());
    }
    let stem = n.trim_end_matches(".ogg");
    let hits: Vec<&str> = vfs.names().into_iter().filter(|m| is_movie(m) && m.contains(stem)).collect();
    match hits.as_slice() {
        [one] => Ok(one.to_string()),
        [] => bail!("no movie matches {name:?}"),
        many => bail!("{name:?} matches several movies: {}", many.join(", ")),
    }
}

/// Bytes of a movie and a label for it.
fn load(vfs: &Vfs, name: &str) -> Result<(String, Vec<u8>)> {
    let p = Path::new(name);
    if p.is_file() {
        return Ok((p.display().to_string(), std::fs::read(p).with_context(|| format!("reading {}", p.display()))?));
    }
    let n = resolve(vfs, name)?;
    let data = vfs.read(&n)?;
    Ok((n, data))
}

/// Where a mounted file lies on disk, if it comes from a folder mount.
fn disk_path(vfs: &Vfs, name: &str) -> Option<PathBuf> {
    let key = normalize(name);
    match vfs.provider(&key)? {
        Mount::Folder { root, point, files } => {
            files.iter().find(|f| format!("{point}{}", normalize(f)) == key).map(|f| root.join(f))
        }
        _ => None,
    }
}

fn open(vfs: &Vfs, name: &str) -> Result<(String, Movie)> {
    let (label, data) = load(vfs, name)?;
    let m = Movie::open(data).with_context(|| format!("opening {label}"))?;
    Ok((label, m))
}

fn content_key(data: &[u8]) -> (usize, u64) {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut h);
    (data.len(), h.finish())
}

fn edition_label(e: Edition) -> String {
    match e {
        Edition::Base => "base".into(),
        Edition::Expansion(n) => format!("expansion {n}"),
    }
}

/// Result of decoding one movie completely.
#[derive(Default)]
struct Decoded {
    frames: u64,
    keyframes: u64,
    duplicates: u64,
    frame_errors: u64,
    first_error: Option<String>,
    granule_mismatches: u64,
    audio: Option<(u16, u32)>,
    audio_samples: u64,
    audio_granule: Option<u64>,
    audio_error: Option<String>,
    seconds: f64,
    holes: u32,
    bad_pages: u32,
    junk: u64,
}

impl Decoded {
    fn ok(&self) -> bool {
        self.frame_errors == 0
            && self.granule_mismatches == 0
            && self.audio_error.is_none()
            && self.holes == 0
            && self.bad_pages == 0
            && self.audio_granule.is_none_or(|g| g == self.audio_samples)
    }
}

fn decode_all(m: &mut Movie) -> Decoded {
    let t = Instant::now();
    let mut d = Decoded::default();
    loop {
        match m.next_frame() {
            Ok(Some(step)) => {
                d.frames += 1;
                match step.kind {
                    FrameKind::Key => d.keyframes += 1,
                    FrameKind::Duplicate => d.duplicates += 1,
                    FrameKind::Inter => {}
                }
                if let Some(g) = m.frame_granule(step.index) {
                    if m.info().granule_frame(g) != Some(step.index) {
                        d.granule_mismatches += 1;
                    }
                }
            }
            Ok(None) => break,
            Err(e) => {
                d.frames += 1;
                d.frame_errors += 1;
                d.first_error.get_or_insert_with(|| format!("frame {}: {e}", m.position() - 1));
            }
        }
    }
    if let Some(a) = m.audio_info() {
        d.audio = Some((a.channels, a.sample_rate));
        d.audio_granule = m.audio_samples();
        match m.decode_all_audio() {
            Ok(pcm) => d.audio_samples = (pcm.len() / a.channels as usize) as u64,
            Err(e) => d.audio_error = Some(e.to_string()),
        }
    }
    for s in &m.demux().streams {
        d.holes += s.holes;
    }
    d.bad_pages = m.demux().bad_crc_pages;
    d.junk = m.demux().junk_bytes;
    d.seconds = t.elapsed().as_secs_f64();
    d
}

/// `<s_video>`, `<s_videoINTRO>` and `<s_movie>` values of a campaign.xml.
fn campaign_movies(text: &str) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    for tag in ["s_video", "s_videoINTRO", "s_movie"] {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let mut rest = text;
        while let Some(i) = rest.find(&open) {
            rest = &rest[i + open.len()..];
            if let Some(j) = rest.find(&close) {
                let v = rest[..j].trim();
                if !v.is_empty() {
                    out.push((tag, v.to_string()));
                }
                rest = &rest[j..];
            }
        }
    }
    out
}

/// Every movie of every edition, decoded; every playlist entry resolved.
fn check(game: &Path) -> Result<()> {
    struct Item {
        names: Vec<String>,
        size: usize,
        data: Option<Vec<u8>>,
    }
    let mut items: Vec<Item> = Vec::new();
    let mut by_content: HashMap<(usize, u64), usize> = HashMap::new();
    let mut seen_paths: HashMap<PathBuf, usize> = HashMap::new();
    let mut failures = Vec::new();
    let mut playlist_entries = 0;
    let mut editions = 0;
    for e in [Edition::Base, Edition::Expansion(1), Edition::Expansion(2), Edition::Expansion(3)] {
        let vfs = match Vfs::mount_install(game, e) {
            Ok(v) => v,
            Err(err) => {
                println!("{}: not mounted ({err})", edition_label(e));
                continue;
            }
        };
        editions += 1;
        let names: Vec<String> = vfs.names().into_iter().map(str::to_owned).collect();
        let mut nmovies = 0;
        for n in names.iter().filter(|n| is_movie(n)) {
            nmovies += 1;
            let label = format!("{}:{n}", edition_label(e));
            let path = disk_path(&vfs, n);
            if let Some(&i) = path.as_ref().and_then(|p| seen_paths.get(p)) {
                items[i].names.push(label);
                continue;
            }
            let data = vfs.read(n).with_context(|| format!("reading {label}"))?;
            let key = content_key(&data);
            let i = match by_content.get(&key) {
                Some(&i) => {
                    items[i].names.push(label);
                    i
                }
                None => {
                    items.push(Item { names: vec![label], size: data.len(), data: Some(data) });
                    by_content.insert(key, items.len() - 1);
                    items.len() - 1
                }
            };
            if let Some(p) = path {
                seen_paths.insert(p, i);
            }
        }
        // Playlists of this edition.
        let mut npl = 0;
        for n in names.iter().filter(|n| n.starts_with("video/") && n.ends_with(".playlist")) {
            npl += 1;
            let bytes = vfs.read(n)?;
            for entry in playlist::parse(&bytes) {
                playlist_entries += 1;
                if !vfs.exists(&entry.path()) {
                    failures.push(format!("{}: {n} names {:?}, which is missing ({})", edition_label(e), entry.name, entry.path()));
                }
            }
        }
        // Movies named by campaigns: map background, intro and outro.
        for n in names.iter().filter(|n| n.starts_with("map/") && n.ends_with("/campaign.xml")) {
            let text = String::from_utf8_lossy(&vfs.read(n)?).into_owned();
            for (tag, movie) in campaign_movies(&text) {
                playlist_entries += 1;
                if !vfs.exists(&playlist::video_path(&movie)) {
                    failures.push(format!("{}: {n} <{tag}> names {movie:?}, which is missing", edition_label(e)));
                }
            }
        }
        for gp in GAME_PLAYLISTS {
            if !vfs.exists(gp.path) {
                println!("{}: note: {} is missing (the game then shows nothing)", edition_label(e), gp.path);
            }
        }
        if !vfs.exists(playlist::ERROR_VIDEO) {
            failures.push(format!("{}: {} is missing", edition_label(e), playlist::ERROR_VIDEO));
        }
        println!("{}: {nmovies} movies, {npl} playlists", edition_label(e));
    }
    if editions == 0 {
        bail!("no edition could be mounted");
    }

    // Decode the unique movies on a few threads.
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4);
    let next = AtomicUsize::new(0);
    let jobs: Vec<Mutex<Option<Vec<u8>>>> = items.iter_mut().map(|it| Mutex::new(it.data.take())).collect();
    type Outcome = Result<(Decoded, String), String>;
    let results: Vec<Mutex<Option<Outcome>>> = items.iter().map(|_| Mutex::new(None)).collect();
    let t0 = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                if i >= jobs.len() {
                    break;
                }
                let data = jobs[i].lock().unwrap().take().unwrap();
                let r = match Movie::open(data) {
                    Ok(mut m) => {
                        let i = m.info();
                        let desc = format!(
                            "{}x{} pic {}x{}+{}+{} {:.3} fps",
                            i.frame_width,
                            i.frame_height,
                            i.pic_width,
                            i.pic_height,
                            i.pic_x,
                            i.pic_top(),
                            m.frame_rate()
                        );
                        Ok((decode_all(&mut m), desc))
                    }
                    Err(e) => Err(e.to_string()),
                };
                *results[i].lock().unwrap() = Some(r);
            });
        }
    });
    let (mut frames, mut samples, mut bytes) = (0u64, 0u64, 0u64);
    for (it, r) in items.iter().zip(&results) {
        let r = r.lock().unwrap().take().unwrap();
        let name = &it.names[0];
        let also = if it.names.len() > 1 { format!(" (+{} copies)", it.names.len() - 1) } else { String::new() };
        bytes += it.size as u64;
        match r {
            Ok((d, desc)) => {
                frames += d.frames;
                samples += d.audio_samples;
                let audio = match d.audio {
                    Some((ch, rate)) => format!("{ch} ch {rate} Hz {} samples", d.audio_samples),
                    None => "no sound".into(),
                };
                println!(
                    "{} {name}{also}: {desc}, {} frames ({} key, {} empty), {audio}, {:.1} ms/frame",
                    if d.ok() { "ok  " } else { "FAIL" },
                    d.frames,
                    d.keyframes,
                    d.duplicates,
                    d.seconds * 1000.0 / d.frames.max(1) as f64
                );
                if !d.ok() {
                    failures.push(format!(
                        "{name}: {} frame errors{}, {} granule mismatches, {} holes, {} bad pages, sound {:?} vs granule {:?} {}",
                        d.frame_errors,
                        d.first_error.map(|e| format!(" (first: {e})")).unwrap_or_default(),
                        d.granule_mismatches,
                        d.holes,
                        d.bad_pages,
                        d.audio_samples,
                        d.audio_granule,
                        d.audio_error.unwrap_or_default()
                    ));
                }
                if d.junk > 0 {
                    println!("     note: {} bytes outside Ogg pages", d.junk);
                }
            }
            Err(e) => {
                println!("FAIL {name}{also}: {e}");
                failures.push(format!("{name}: {e}"));
            }
        }
    }
    println!(
        "{} unique movies ({} MB) from {} names, {frames} frames and {samples} sound samples decoded in {:.1} s on {threads} threads; \
         {playlist_entries} playlist and campaign movie references checked",
        items.len(),
        bytes / 1_000_000,
        items.iter().map(|i| i.names.len()).sum::<usize>(),
        t0.elapsed().as_secs_f64()
    );
    if failures.is_empty() {
        println!("all good");
        Ok(())
    } else {
        for f in &failures {
            println!("failure: {f}");
        }
        bail!("{} failures", failures.len())
    }
}

fn list(vfs: &Vfs) -> Result<()> {
    for n in vfs.names() {
        if !n.starts_with("video/") {
            continue;
        }
        let from = vfs.provider(n).map(|m| m.label()).unwrap_or_default();
        if is_movie(n) {
            let data = vfs.read(n)?;
            let size = data.len();
            match Movie::open(data) {
                Ok(m) => {
                    let i = m.info();
                    let audio = m.audio_info().map_or("silent".to_string(), |a| format!("{} ch {} Hz", a.channels, a.sample_rate));
                    println!(
                        "{n}  {size} bytes  {}x{} ({}x{} shown)  {} frames  {:.2} s  {audio}  [{from}]",
                        i.frame_width,
                        i.frame_height,
                        i.pic_width,
                        i.pic_height,
                        m.frame_count(),
                        m.duration()
                    );
                }
                Err(e) => println!("{n}  {size} bytes  ERROR {e}  [{from}]"),
            }
        } else {
            println!("{n}  [{from}]");
        }
    }
    Ok(())
}

fn info(vfs: &Vfs, args: &[String]) -> Result<()> {
    let [name] = args else { bail!("usage: m2tool videos info NAME") };
    let (label, m) = open(vfs, name)?;
    let i = m.info();
    println!("{label}");
    println!(
        "  theora {}.{}.{}, coded frame {}x{}, picture {}x{} at ({}, {}) from the top ({} from the bottom)",
        i.version.0, i.version.1, i.version.2, i.frame_width, i.frame_height, i.pic_width, i.pic_height, i.pic_x, i.pic_top(), i.pic_y
    );
    println!(
        "  {}/{} fps, aspect {}:{}, colorspace {}, {:?}, keyframe shift {}, quality {}, bitrate {}",
        i.fps_num, i.fps_den, i.aspect_num, i.aspect_den, i.colorspace, i.pixel_format, i.keyframe_granule_shift, i.quality, i.nominal_bitrate
    );
    println!("  vendor {:?}", m.comment().vendor);
    for c in &m.comment().comments {
        println!("  comment {c:?}");
    }
    let keys = (0..m.frame_count()).filter(|&k| m.is_keyframe(k)).count();
    println!("  {} frames ({keys} keyframes), {:.3} s", m.frame_count(), m.duration());
    if let Some(a) = m.audio_info() {
        println!(
            "  vorbis {} ch {} Hz, {} samples by granule ({:.3} s), vendor {:?}",
            a.channels,
            a.sample_rate,
            m.audio_samples().unwrap_or(0),
            m.audio_samples().unwrap_or(0) as f64 / a.sample_rate as f64,
            m.audio_vendor().unwrap_or("")
        );
    } else {
        println!("  no sound");
    }
    let d = m.demux();
    for s in &d.streams {
        println!(
            "  stream {:08x} {:?} (link {}): {} packets on {} pages{}{}",
            s.serial,
            s.kind,
            s.chain,
            s.packets.len(),
            s.pages,
            if s.eos { ", ends" } else { ", no end page" },
            if s.holes > 0 { format!(", {} packets lost", s.holes) } else { String::new() }
        );
    }
    println!("  {} links, {} bad pages, {} stray bytes", d.chains, d.bad_crc_pages, d.junk_bytes);
    let r = m.ffmpeg_rect();
    println!("  ffmpeg shows {}x{} at ({}, {}); the game shows the whole coded frame", r.width, r.height, r.x, r.y);
    for (w, h) in [(1024, 768), (1280, 720), (1920, 1080)] {
        let lb = m2_video::letterbox(i.frame_width, i.frame_height, w, h);
        println!("  fullscreen on {w}x{h}: {}x{} at ({}, {})", lb.width, lb.height, lb.x, lb.y);
    }
    Ok(())
}

fn frame(vfs: &Vfs, args: &[String]) -> Result<()> {
    let picture = args.iter().any(|a| a == "--picture");
    let args: Vec<&String> = args.iter().filter(|a| *a != "--picture").collect();
    let [name, n, out] = args.as_slice() else { bail!("usage: m2tool videos frame NAME N OUT.png [--picture]") };
    let n: u64 = n.parse().context("frame number")?;
    let (label, mut m) = open(vfs, name)?;
    m.seek_frame(n)?;
    let f = m.frame().context("no picture")?;
    let (w, h, rgba) = if picture {
        let r = m.picture_rect();
        (r.width, r.height, f.to_rgba_region(r))
    } else {
        (f.width, f.height, f.to_rgba())
    };
    std::fs::write(out, encode_png(w, h, &rgba)).with_context(|| format!("writing {out}"))?;
    println!("{label} frame {n} of {}: {w}x{h} written to {out}", m.frame_count());
    Ok(())
}

fn wav(vfs: &Vfs, args: &[String]) -> Result<()> {
    let [name, out] = args else { bail!("usage: m2tool videos wav NAME OUT.wav") };
    let (label, mut m) = open(vfs, name)?;
    let a = m.audio_info().context("the movie has no sound")?;
    let pcm = m.decode_all_audio()?;
    let mut data = Vec::with_capacity(44 + pcm.len() * 2);
    let bytes = (pcm.len() * 2) as u32;
    data.extend_from_slice(b"RIFF");
    data.extend_from_slice(&(36 + bytes).to_le_bytes());
    data.extend_from_slice(b"WAVEfmt ");
    data.extend_from_slice(&16u32.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes());
    data.extend_from_slice(&a.channels.to_le_bytes());
    data.extend_from_slice(&a.sample_rate.to_le_bytes());
    data.extend_from_slice(&(a.sample_rate * a.channels as u32 * 2).to_le_bytes());
    data.extend_from_slice(&(a.channels * 2).to_le_bytes());
    data.extend_from_slice(&16u16.to_le_bytes());
    data.extend_from_slice(b"data");
    data.extend_from_slice(&bytes.to_le_bytes());
    for &v in &pcm {
        data.extend_from_slice(&m2_video::sample_to_i16(v).to_le_bytes());
    }
    std::fs::write(out, data).with_context(|| format!("writing {out}"))?;
    println!("{label}: {} samples, {} ch {} Hz written to {out}", pcm.len() / a.channels as usize, a.channels, a.sample_rate);
    Ok(())
}

fn playlists(vfs: &Vfs) -> Result<()> {
    let mut shown = HashSet::new();
    for gp in GAME_PLAYLISTS {
        shown.insert(normalize(gp.path));
        print!("{} ({:?}, loaded at 0x{:x}, {}):", gp.path, gp.mode, gp.loader, gp.when);
        match vfs.read(gp.path) {
            Ok(bytes) => {
                let entries = playlist::parse(&bytes);
                println!("{}", if entries.is_empty() { " empty" } else { "" });
                for e in entries {
                    let path = e.path();
                    let ok = if vfs.exists(&path) { "" } else { "  MISSING (the game shows the error movie)" };
                    let once = if e.once() { "  [only before a profile is chosen]" } else { "" };
                    println!("    {path}{once}{ok}");
                }
            }
            Err(_) => println!(" missing"),
        }
    }
    for n in vfs.names() {
        if n.starts_with("video/") && n.ends_with(".playlist") && !shown.contains(n) {
            println!("/{n}: not loaded by the game");
        }
    }
    Ok(())
}

/// Simulates rk_theora's pacing at a fixed draw rate.
fn timing(vfs: &Vfs, args: &[String]) -> Result<()> {
    let (name, fps) = match args {
        [n] => (n, 60.0),
        [n, f] => (n, f.parse::<f64>().context("draw rate")?),
        _ => bail!("usage: m2tool videos timing NAME [DRAWS_PER_SECOND]"),
    };
    let (label, m) = open(vfs, name)?;
    let frames = m.frame_count();
    let max_draws = (m.duration() * fps * 2.5) as u64 + 16;
    let mut p = Player::new(m, PlayerOptions { looping: true, pacing: Pacing::Game, mute: true });
    p.play();
    println!("{label}: {frames} frames, drawn {fps} times a second; runs of draws showing one frame (frame x draws @ clock):");
    let mut runs: Vec<(Option<u64>, u32, f64)> = Vec::new();
    let mut passes = 0;
    for draw in 0..max_draws {
        let u = p.update(if draw == 0 { 0.0 } else { 1.0 / fps });
        if u.restarted {
            passes += 1;
            if passes == 2 {
                break;
            }
        }
        let f = p.shown_frame();
        match runs.last_mut() {
            Some((g, n, _)) if *g == f => *n += 1,
            _ => runs.push((f, 1, p.clock())),
        }
    }
    let show = |r: &(Option<u64>, u32, f64)| format!("{}x{} @{:.3}", r.0.map_or("-".into(), |f| f.to_string()), r.1, r.2);
    let head: Vec<String> = runs.iter().take(8).map(show).collect();
    println!("  start: {}", head.join(", "));
    if let Some(i) = runs.iter().position(|r| r.0 == Some(frames - 1)) {
        let lo = i.saturating_sub(2);
        let tail: Vec<String> = runs[lo..(i + 7).min(runs.len())].iter().map(show).collect();
        println!("  end and loop: {}", tail.join(", "));
    }
    Ok(())
}

fn ffmpeg() -> String {
    std::env::var("M2_FFMPEG").unwrap_or_else(|_| "ffmpeg".into())
}

fn spawn_ffmpeg(input: &Path, args: &[&str]) -> Result<std::process::Child> {
    let mut cmd = Command::new(ffmpeg());
    // One decoding thread: with frame threads ffmpeg 8.1 got the chroma of a few
    // frames of Exp02_Intro wrong (42 frames, off by one); single-threaded it
    // agrees with libtheora and with rk_theora.dll.
    cmd.args(["-v", "error", "-nostdin", "-threads", "1", "-i"]).arg(input).args(args).arg("-");
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped()).stdin(Stdio::null());
    cmd.spawn().with_context(|| format!("starting {} (set M2_FFMPEG)", ffmpeg()))
}

fn drain_stderr(child: &mut std::process::Child) -> std::thread::JoinHandle<String> {
    let mut err = child.stderr.take().unwrap();
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    })
}

#[derive(Default)]
struct VideoCmp {
    frames: u64,
    ffmpeg_frames: u64,
    mismatched: u64,
    first: Option<u64>,
    max_diff: u8,
    bad_samples: u64,
}

fn compare_video(path: &Path, m: &mut Movie) -> Result<VideoCmp> {
    let r = m.ffmpeg_rect();
    let (w, h) = (r.width as usize, r.height as usize);
    let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
    let size = w * h + 2 * cw * ch;
    let mut child = spawn_ffmpeg(path, &["-map", "0:v:0", "-fps_mode", "passthrough", "-f", "rawvideo", "-pix_fmt", "yuv420p"])?;
    let errs = drain_stderr(&mut child);
    let mut out = child.stdout.take().unwrap();
    let mut buf = vec![0u8; size];
    let mut c = VideoCmp::default();
    m.rewind();
    loop {
        let got = read_full(&mut out, &mut buf)?;
        if got == 0 {
            break;
        }
        if got < size {
            bail!("ffmpeg gave a partial frame");
        }
        c.ffmpeg_frames += 1;
        // ffmpeg drops empty packets; keep in step by skipping our repeats.
        let step = loop {
            match m.next_frame() {
                Ok(Some(s)) if s.kind == FrameKind::Duplicate => continue,
                Ok(Some(s)) => break Some(s),
                Ok(None) => break None,
                Err(_) => continue,
            }
        };
        let Some(step) = step else { continue };
        c.frames += 1;
        let ours = m.frame().unwrap().region_planes(r);
        let theirs = [&buf[..w * h], &buf[w * h..w * h + cw * ch], &buf[w * h + cw * ch..]];
        let mut bad = 0u64;
        for (a, b) in ours.iter().zip(theirs) {
            for (&x, &y) in a.iter().zip(b) {
                if x != y {
                    bad += 1;
                    c.max_diff = c.max_diff.max(x.abs_diff(y));
                }
            }
        }
        if bad > 0 {
            c.mismatched += 1;
            c.bad_samples += bad;
            c.first.get_or_insert(step.index);
        }
    }
    // Frames of ours that ffmpeg did not give.
    while let Ok(Some(s)) = m.next_frame() {
        if s.kind != FrameKind::Duplicate {
            c.frames += 1;
        }
    }
    let status = child.wait()?;
    let e = errs.join().unwrap_or_default();
    if !status.success() {
        bail!("ffmpeg failed: {}", e.trim());
    }
    Ok(c)
}

fn read_full(r: &mut impl Read, buf: &mut [u8]) -> Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        let k = r.read(&mut buf[n..])?;
        if k == 0 {
            break;
        }
        n += k;
    }
    Ok(n)
}

struct AudioCmp {
    ours: usize,
    theirs: usize,
    max_diff: f32,
    i16_mismatch: u64,
    i16_max: u16,
}

fn compare_audio(path: &Path, m: &mut Movie) -> Result<AudioCmp> {
    let pcm = m.decode_all_audio()?;
    let mut child = spawn_ffmpeg(path, &["-map", "0:a:0", "-f", "f32le"])?;
    let errs = drain_stderr(&mut child);
    let mut raw = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut raw)?;
    let status = child.wait()?;
    let e = errs.join().unwrap_or_default();
    if !status.success() {
        bail!("ffmpeg failed: {}", e.trim());
    }
    let theirs: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect();
    let mut c = AudioCmp { ours: pcm.len(), theirs: theirs.len(), max_diff: 0.0, i16_mismatch: 0, i16_max: 0 };
    for (&a, &b) in pcm.iter().zip(&theirs) {
        c.max_diff = c.max_diff.max((a - b).abs());
        let (x, y) = (m2_video::sample_to_i16(a), m2_video::sample_to_i16(b));
        if x != y {
            c.i16_mismatch += 1;
            c.i16_max = c.i16_max.max(x.abs_diff(y));
        }
    }
    Ok(c)
}

/// Bit-exactness against ffmpeg: every frame's Y, Cb and Cr over the region
/// ffmpeg outputs, and the sound's float samples.
fn compare(vfs: &Vfs, game: &Path, args: &[String]) -> Result<()> {
    let all = args.iter().any(|a| a == "--all");
    let audio = !args.iter().any(|a| a == "--no-audio");
    let names: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    // (label, disk path) of each distinct movie file.
    let mut todo: Vec<(String, PathBuf)> = Vec::new();
    let mut seen = HashSet::new();
    if names.is_empty() {
        let mounted: Vec<Vfs> = if all {
            [Edition::Base, Edition::Expansion(1), Edition::Expansion(2), Edition::Expansion(3)]
                .into_iter()
                .filter_map(|e| Vfs::mount_install(game, e).ok())
                .collect()
        } else {
            Vec::new()
        };
        let vfss: Vec<&Vfs> = if all { mounted.iter().collect() } else { vec![vfs] };
        for v in vfss {
            for n in v.names().into_iter().filter(|n| is_movie(n)) {
                match disk_path(v, n) {
                    Some(p) => {
                        if seen.insert(p.clone()) {
                            todo.push((n.to_string(), p));
                        }
                    }
                    None => println!("skip {n}: not a plain file"),
                }
            }
        }
    } else {
        for n in names {
            let p = Path::new(n.as_str());
            if p.is_file() {
                todo.push((n.to_string(), p.to_owned()));
            } else {
                let r = resolve(vfs, n)?;
                let p = disk_path(vfs, &r).with_context(|| format!("{r} is not a plain file"))?;
                todo.push((r, p));
            }
        }
    }
    let mut failures = 0;
    let (mut total_frames, mut total_bad) = (0u64, 0u64);
    let t0 = Instant::now();
    for (label, path) in &todo {
        let data = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let mut m = Movie::open(data).with_context(|| format!("opening {label}"))?;
        if m.info().pixel_format != PixelFormat::Yuv420 {
            println!("skip {label}: not 4:2:0");
            continue;
        }
        let t = Instant::now();
        let v = compare_video(path, &mut m)?;
        total_frames += v.frames;
        total_bad += v.mismatched;
        let mut ok = v.mismatched == 0 && v.frames == v.ffmpeg_frames;
        let mut line = format!(
            "{label}: {} frames, ffmpeg {}, {} differ{}",
            v.frames,
            v.ffmpeg_frames,
            v.mismatched,
            match v.first {
                Some(f) => format!(" (first at {f}, {} samples, max diff {})", v.bad_samples, v.max_diff),
                None => String::new(),
            }
        );
        if audio && m.audio_info().is_some() {
            let a = compare_audio(path, &mut m)?;
            line += &format!(
                "; sound {} vs ffmpeg {} values, max float diff {:.2e}, {} 16-bit values differ (max {})",
                a.ours, a.theirs, a.max_diff, a.i16_mismatch, a.i16_max
            );
            ok &= a.ours == a.theirs;
        }
        println!("{} {line} [{:.1} s]", if ok { "ok  " } else { "DIFF" }, t.elapsed().as_secs_f64());
        if !ok {
            failures += 1;
        }
    }
    println!("{} movies, {total_frames} frames compared, {total_bad} frames differ, {:.1} s", todo.len(), t0.elapsed().as_secs_f64());
    if failures > 0 {
        bail!("{failures} movies differ from ffmpeg");
    }
    Ok(())
}
