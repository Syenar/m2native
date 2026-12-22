//! Whole-install validation: every sound and music file decodes, and every
//! sound, playlist and music reference in the data resolves, for each
//! edition (base game and the three expansions).

use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::Mutex;

use m2_vfs::{Edition, Vfs};

use crate::defs::{extender_refs, mission_music_refs, SoundDefs};
use crate::music::{music_path, track_path};
use crate::AudioError;

/// Names the executable uses directly.
pub const EXE_MUSIC: [&str; 4] = ["/music/main_menu_music", "/music/loose_music", "/music/won_music", "/music/credits"];
/// The option screen's sample sounds (`interface/samples/sample_voice/...`).
pub const EXE_SOUNDS: [&str; 4] = [
    "interface/samples/sample_voice/sample_voice",
    "interface/samples/sample_environment/sample_environment",
    "interface/samples/sample_interface/sample_interface",
    "interface/samples/sample_sfx/sample_sfx",
];
/// Music channels the game addresses by name.
pub const MUSIC_CHANNELS: [&str; 4] = ["main_music", "ambience", "message", "log"];

/// References in the shipped data that name nothing in any edition, so the
/// original cannot play them either: (reference, why).
pub const KNOWN_DANGLING: [(&str, &str); 4] = [
    ("asks/##Attack_Ice_MageSound_ask", "ask.xml typo: the file is asks/#attack_ice_magesound_ask"),
    ("units/attack/ratman_paladin_attack_1", "test template ratman_paladin_attack_TEST_snd (base, expansion 1): no such files"),
    ("units/attack/ratman_paladin_attack_2", "test template ratman_paladin_attack_TEST_snd (base, expansion 1): no such files"),
    ("units/attack/ratman_paladin_attack_3", "test template ratman_paladin_attack_TEST_snd (base, expansion 1): no such files"),
];

/// One kind of reference: how many were checked and which did not resolve.
#[derive(Debug, Clone, Default)]
pub struct Check {
    pub kind: &'static str,
    pub checked: usize,
    /// `where: what`.
    pub missing: Vec<String>,
    /// Unresolved but listed in [`KNOWN_DANGLING`].
    pub known: Vec<String>,
}

impl Check {
    fn new(kind: &'static str) -> Self {
        Check { kind, ..Default::default() }
    }

    fn miss(&mut self, place: String, value: &str) {
        let s = format!("{place}: '{value}'");
        if KNOWN_DANGLING.iter().any(|(k, _)| k.eq_ignore_ascii_case(value)) {
            self.known.push(s);
        } else {
            self.missing.push(s);
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct EditionReport {
    pub edition: String,
    pub wav: usize,
    pub mp3: usize,
    pub voice_lines: usize,
    pub templates: usize,
    pub descs: usize,
    pub checks: Vec<Check>,
    pub warnings: Vec<String>,
}

impl EditionReport {
    pub fn failures(&self) -> usize {
        self.checks.iter().map(|c| c.missing.len()).sum()
    }
}

/// A decoded copy of a file (copies shared by several editions once).
#[derive(Debug, Clone)]
pub struct Decoded {
    pub name: String,
    pub source: String,
    pub format: String,
    pub rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub bad_packets: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub editions: Vec<EditionReport>,
    pub decoded: Vec<Decoded>,
    pub decode_failures: Vec<(String, String)>,
}

impl Report {
    pub fn failures(&self) -> usize {
        self.editions.iter().map(|e| e.failures()).sum::<usize>() + self.decode_failures.len()
    }
}

pub fn edition_name(e: Edition) -> String {
    match e {
        Edition::Base => "base".into(),
        Edition::Expansion(n) => format!("expansion {n}"),
    }
}

pub const ALL_EDITIONS: [Edition; 4] = [Edition::Base, Edition::Expansion(1), Edition::Expansion(2), Edition::Expansion(3)];

/// Audio files of a mount: `.wav` under `sound/` and `.mp3` under `music/`
/// (and any other `.wav`/`.mp3`).
pub fn audio_names(vfs: &Vfs) -> Vec<String> {
    vfs.names().into_iter().filter(|n| n.ends_with(".wav") || n.ends_with(".mp3")).map(str::to_owned).collect()
}

fn contains_ci(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w.eq_ignore_ascii_case(needle))
}

/// Reference checks for one mounted edition.
pub fn check_refs(vfs: &Vfs, edition: &str) -> EditionReport {
    let defs = SoundDefs::load(vfs);
    let mut r = EditionReport { edition: edition.to_owned(), warnings: defs.warnings.clone(), ..Default::default() };
    let names = vfs.names();
    r.wav = names.iter().filter(|n| n.ends_with(".wav")).count();
    r.mp3 = names.iter().filter(|n| n.ends_with(".mp3")).count();
    r.voice_lines = names.iter().filter(|n| n.starts_with("music/voice/") && n.ends_with(".mp3")).count();
    r.templates = defs.playlists.templates.len();
    let sound = |n: &str| defs.catalog.resolves(n);
    let template = |n: &str| defs.playlists.get(n).is_some();

    let mut c = Check::new("playlist desc -> sound");
    for t in &defs.playlists.templates {
        for d in &t.descs {
            c.checked += 1;
            if !sound(&d.name) {
                c.miss(format!("template {}", t.name), &d.name);
            }
        }
    }
    r.descs = c.checked;
    r.checks.push(c);

    let mut c = Check::new("effect -> playlist");
    for (e, p) in &defs.effects.pairs {
        c.checked += 1;
        if !template(p) {
            c.miss(format!("effect {e}"), p);
        }
    }
    r.checks.push(c);

    let mut c = Check::new("material hit -> playlist");
    if let Some(m) = &defs.materials {
        for (ai, row) in m.cells.iter().enumerate() {
            for (wi, p) in row.iter().enumerate() {
                if p.is_empty() {
                    continue;
                }
                c.checked += 1;
                if !template(p) {
                    c.miss(format!("{} x {}", m.weapons.get(wi).map_or("?", |s| s), m.armours.get(ai).map_or("?", |s| s)), p);
                }
            }
        }
    } else {
        c.missing.push("sound/snd_material_playlists.xml: missing or unreadable".into());
    }
    r.checks.push(c);

    let mut c = Check::new("unit ask -> sound");
    for (unit, events) in &defs.asks.units {
        for e in events {
            for v in e.vals.iter().filter(|v| !v.is_empty()) {
                c.checked += 1;
                if !sound(v) {
                    c.miss(format!("{unit}/{}", e.event), v);
                }
            }
        }
    }
    r.checks.push(c);

    let mut cn = Check::new("extender sound name -> sound");
    let mut ct = Check::new("extender template -> playlist");
    let mut cm = Check::new("mission music -> file");
    for n in &names {
        let def = n.ends_with(".def") || n.ends_with(".inc");
        let mi = n.ends_with(".mi");
        if !def && !mi {
            continue;
        }
        let Ok(data) = vfs.read(n) else {
            r.warnings.push(format!("{n}: unreadable"));
            continue;
        };
        if def && contains_ci(&data, b"\"sound\"") {
            for (kind, v, line) in extender_refs(&data) {
                if kind == "name" {
                    cn.checked += 1;
                    if !sound(&v) {
                        cn.miss(format!("{n}:{line}"), &v);
                    }
                } else {
                    ct.checked += 1;
                    if !template(&v) {
                        ct.miss(format!("{n}:{line}"), &v);
                    }
                }
            }
        }
        if mi && (contains_ci(&data, b"play music") || contains_ci(&data, b"play ambient")) {
            for (action, p, line) in mission_music_refs(&data) {
                cm.checked += 1;
                if !vfs.exists(&track_path(&p)) {
                    cm.miss(format!("{n}:{line}: {action}"), &p);
                }
            }
        }
    }
    r.checks.push(cn);
    r.checks.push(ct);
    r.checks.push(cm);

    let mut c = Check::new("executable -> music/sound");
    for m in EXE_MUSIC {
        c.checked += 1;
        if !vfs.exists(&music_path(m)) {
            c.missing.push(format!("music '{m}'"));
        }
    }
    for s in EXE_SOUNDS {
        c.checked += 1;
        if !sound(s) {
            c.missing.push(format!("sound '{s}'"));
        }
    }
    r.checks.push(c);

    let mut c = Check::new("folder.set -> channel/loudness");
    for (folder, f) in &defs.folder_sets {
        if let Some(t) = &f.tag {
            c.checked += 1;
            if defs.sound_set.channel_index(t).is_none() {
                c.missing.push(format!("sound/{folder}: channel '{t}'"));
            }
        }
        if let Some(l) = &f.loudness {
            c.checked += 1;
            if defs.sound_set.loudness_exact(l).is_none() {
                c.missing.push(format!("sound/{folder}: loudness '{l}'"));
            }
        }
    }
    r.checks.push(c);

    let mut c = Check::new("music/ducking channels");
    for ch in MUSIC_CHANNELS {
        c.checked += 1;
        if !defs.music_channels.iter().any(|m| m.eq_ignore_ascii_case(ch)) {
            c.missing.push(format!("music.set: no channel '{ch}'"));
        }
    }
    match &defs.ducking {
        Some(d) => {
            for ch in &d.channels {
                c.checked += 1;
                if ch != "sound" && !defs.music_channels.iter().any(|m| m.eq_ignore_ascii_case(ch)) {
                    c.missing.push(format!("ducking.xml: channel '{ch}'"));
                }
            }
        }
        None => c.missing.push("gamedata/music/ducking.xml: missing or unreadable".into()),
    }
    r.checks.push(c);
    r
}

/// Decode one file; returns the description or an error.
pub fn decode_file(name: &str, data: &[u8]) -> Result<Decoded, AudioError> {
    if name.ends_with(".mp3") {
        let (info, s) = crate::mp3::decode(data)?;
        Ok(Decoded {
            name: name.to_owned(),
            source: String::new(),
            format: format!("mp3 {} Hz {} ch", info.rate, info.channels),
            rate: info.rate,
            channels: info.channels,
            frames: s.frames() as u64,
            bad_packets: info.bad_packets,
        })
    } else {
        let (info, s) = crate::wav::decode(data)?;
        let kind = match info.format {
            1 => format!("pcm{}", info.bits),
            2 => "ms-adpcm".into(),
            3 => format!("float{}", info.bits),
            0x11 => "ima-adpcm".into(),
            f => format!("0x{f:x}"),
        };
        if s.frames() == 0 {
            return Err(AudioError::Format("no samples".into()));
        }
        Ok(Decoded {
            name: name.to_owned(),
            source: String::new(),
            format: format!("wav {kind} {} Hz {} ch", info.rate, info.channels),
            rate: info.rate,
            channels: info.channels,
            frames: s.frames() as u64,
            bad_packets: 0,
        })
    }
}

/// The distinct copies of every audio file over `editions`: (edition
/// index, name, source label).
pub fn distinct_copies(vfss: &[Vfs]) -> Vec<(usize, String, String)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (i, v) in vfss.iter().enumerate() {
        for n in audio_names(v) {
            let src = v.provider(&n).map(|m| m.label()).unwrap_or_default();
            if seen.insert((src.clone(), n.clone())) {
                out.push((i, n, src));
            }
        }
    }
    out
}

/// Run `f` over `items` on a few threads.
pub fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8);
    let next = Mutex::new(0usize);
    let out: Mutex<Vec<Option<R>>> = Mutex::new((0..items.len()).map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = {
                    let mut g = next.lock().unwrap();
                    let i = *g;
                    *g += 1;
                    i
                };
                if i >= items.len() {
                    break;
                }
                let r = f(&items[i]);
                out.lock().unwrap()[i] = Some(r);
            });
        }
    });
    out.into_inner().unwrap().into_iter().map(|r| r.unwrap()).collect()
}

/// Mount every edition of the install at `game`.
pub fn mount_all(game: &Path) -> Result<Vec<(String, Vfs)>, AudioError> {
    ALL_EDITIONS.iter().map(|&e| Ok((edition_name(e), Vfs::mount_install(game, e)?))).collect()
}

/// Validate the install: decode every distinct audio file, check every
/// reference in every edition.
pub fn validate(game: &Path, log: &mut dyn FnMut(&str)) -> Result<Report, AudioError> {
    let mounts = mount_all(game)?;
    let mut report = Report::default();
    for (name, vfs) in &mounts {
        log(&format!("checking references: {name}"));
        report.editions.push(check_refs(vfs, name));
    }
    let vfss: Vec<Vfs> = mounts.into_iter().map(|(_, v)| v).collect();
    let copies = distinct_copies(&vfss);
    log(&format!("decoding {} distinct audio files", copies.len()));
    let results = par_map(&copies, |(i, n, src)| {
        let r = vfss[*i].read(n).map_err(AudioError::from).and_then(|d| decode_file(n, &d));
        r.map(|mut d| {
            d.source = src.clone();
            d
        })
    });
    for ((_, n, src), r) in copies.iter().zip(results) {
        match r {
            Ok(d) => report.decoded.push(d),
            Err(e) => report.decode_failures.push((format!("{n} ({src})"), e.to_string())),
        }
    }
    Ok(report)
}

/// Totals by format for a summary.
pub fn format_counts(decoded: &[Decoded]) -> BTreeMap<String, (usize, f64)> {
    let mut m: BTreeMap<String, (usize, f64)> = BTreeMap::new();
    for d in decoded {
        let e = m.entry(d.format.clone()).or_default();
        e.0 += 1;
        e.1 += d.frames as f64 / d.rate.max(1) as f64;
    }
    m
}
