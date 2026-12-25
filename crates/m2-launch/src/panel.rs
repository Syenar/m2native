//! The graphical launcher's state and actions, kept apart from any window so
//! they can be tested: which Majesty 2 folder and edition to play, the update
//! check and install, and starting the game program next to m2launch.
//!
//! Every choice is saved to `m2native.ini` at once, as `m2launch setup` does.

use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::links;
use crate::locate::{self, best_install, find_installs, validate, Install, InstallReport, SearchEnv, Source};
use crate::update::{Release, Selection};

/// Where the update check or install stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate(String),
    /// A newer release; `installable` when this copy is a release install
    /// the updater may change.
    Available { release: Release, installable: bool },
    Installing(String),
    Installed(String),
    Failed(String),
}

impl UpdateState {
    /// A check or install is running.
    pub fn busy(&self) -> bool {
        matches!(self, UpdateState::Checking | UpdateState::Installing(_))
    }
}

pub struct Panel {
    pub cfg: Config,
    /// The installs found on this computer.
    pub installs: Vec<Install>,
    /// The folder of m2launch (where the game program and the release
    /// manifest are).
    pub exe_dir: Option<PathBuf>,
    pub update: UpdateState,
    /// What the last action did, or why it failed.
    pub message: Option<String>,
    report: Option<InstallReport>,
}

impl Panel {
    pub fn new(cfg: Config, installs: Vec<Install>, exe_dir: Option<PathBuf>) -> Panel {
        let mut p = Panel { cfg, installs, exe_dir, update: UpdateState::Idle, message: None, report: None };
        p.report = p.game().map(|g| validate(&g));
        p
    }

    /// The settings and installs of this computer, and the running program's folder.
    pub fn load(env: &SearchEnv) -> Panel {
        let cfg = Config::load_from(env);
        let installs = find_installs(env, cfg.game().as_deref());
        let mut p = Panel::new(cfg, installs, crate::update::install_dir());
        p.message = p.cfg.load_error().map(str::to_string);
        p
    }

    /// Search the computer again.
    pub fn search(&mut self, env: &SearchEnv) {
        self.installs = find_installs(env, self.cfg.game().as_deref());
        self.report = self.game().map(|g| validate(&g));
        self.message = Some(match self.installs.len() {
            0 => "No Majesty 2 install found.".to_string(),
            1 => "1 install found.".to_string(),
            n => format!("{n} installs found."),
        });
    }

    /// The folder the game will use: the configured one if it holds
    /// Majesty2.exe, else the best one found (as `default_install`).
    pub fn game(&self) -> Option<PathBuf> {
        self.cfg.game().filter(|g| locate::find_exe(g).is_some()).or_else(|| best_install(&self.installs).map(|i| i.path.clone()))
    }

    /// Whether [`Panel::game`] is the configured folder rather than a guess.
    pub fn configured(&self) -> bool {
        self.cfg.game().is_some_and(|g| locate::find_exe(&g).is_some())
    }

    /// The check of [`Panel::game`].
    pub fn report(&self) -> Option<&InstallReport> {
        self.report.as_ref()
    }

    /// Play the Majesty 2 install in `dir`: refused, and nothing saved, when
    /// it holds no Majesty2.exe. An expansion it lacks falls back to the base game.
    pub fn choose(&mut self, dir: &Path) -> Result<(), String> {
        let r = self.try_choose(dir);
        self.message = Some(match &r {
            Ok(()) => format!("Majesty 2: {}", self.game().map(|g| g.display().to_string()).unwrap_or_default()),
            Err(e) => e.clone(),
        });
        r
    }

    fn try_choose(&mut self, dir: &Path) -> Result<(), String> {
        let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
        let report = validate(&dir);
        let Some(exe) = report.exe.clone() else { return Err(format!("No {} in {}.", locate::EXE, dir.display())) };
        let text = dir.to_str().ok_or_else(|| format!("{} is not valid UTF-8, which m2native.ini can't store.", dir.display()))?;
        self.cfg.set("game", text)?;
        let n = self.cfg.expansion();
        if n != 0 && !report.expansions.contains(&n) {
            self.cfg.set("expansion", "0")?;
        }
        self.save()?;
        if !self.installs.iter().any(|i| i.path == dir) {
            self.installs.push(Install { path: dir, exe, sources: vec![Source::Configured] });
        }
        self.report = Some(report);
        Ok(())
    }

    /// The editions that can be played: 0 (the base game) and the installed expansions.
    pub fn editions(&self) -> Vec<u8> {
        let mut e = vec![0];
        if let Some(r) = &self.report {
            e.extend(r.expansions.iter().copied());
        }
        e
    }

    /// Play edition `n` (0 the base game); it must be installed.
    pub fn set_expansion(&mut self, n: u8) -> Result<(), String> {
        let r = if self.editions().contains(&n) {
            self.cfg.set("expansion", &n.to_string()).and_then(|_| self.save())
        } else {
            Err(format!("Expansion {n} is not installed."))
        };
        self.message = r.as_ref().err().cloned();
        r
    }

    fn save(&self) -> Result<(), String> {
        self.cfg.save().map_err(|e| format!("Cannot save {}: {e}", self.cfg.path().map(|p| p.display().to_string()).unwrap_or_default()))
    }

    /// The game program to start, or why the game can't start.
    pub fn play(&self) -> Result<PathBuf, String> {
        if self.update.busy() {
            return Err("Wait for the update to finish.".into());
        }
        if self.game().is_none() {
            return Err("Choose the Majesty 2 folder first.".into());
        }
        self.exe_dir.as_deref().and_then(links::game_binary).ok_or_else(|| {
            let here = self.exe_dir.as_ref().map(|d| d.display().to_string()).unwrap_or_else(|| "?".into());
            format!("No m2 program next to m2launch in {here}.")
        })
    }

    /// The update check finished (`current`: the running version).
    pub fn checked(&mut self, r: anyhow::Result<Selection>, current: &str, release_install: bool) {
        self.update = match r {
            Ok(Selection { release: Some(release), .. }) => UpdateState::Available { release, installable: release_install },
            Ok(_) => UpdateState::UpToDate(format!("m2native {current} is up to date.")),
            Err(e) => UpdateState::Failed(format!("{e:#}")),
        };
    }

    /// The update install finished.
    pub fn applied(&mut self, r: anyhow::Result<String>) {
        self.update = match r {
            Ok(v) => UpdateState::Installed(format!("m2native {v} is installed; start m2launch again to use it.")),
            Err(e) => UpdateState::Failed(format!("{e:#}")),
        };
    }
}
