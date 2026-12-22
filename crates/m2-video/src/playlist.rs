//! `.playlist` files and how the game sequences them
//! (`Game::Ui::VideoPlayList`, 0x4772e0 and following in Majesty2.exe).
//!
//! A playlist is plain text, one movie per line: the movie name (resolved
//! under `/video/`, `.ogg` added when missing), optionally followed by
//! whitespace and an option. The only option the game knows is `once`: such a
//! movie plays only while no player profile is selected, which in practice is
//! the very first start. Reading stops at the first empty line.

use std::fmt;

/// The movie shown when a requested movie does not exist (0x639c90).
pub const ERROR_VIDEO: &str = "/video/__error_video.ogg";

/// One line of a playlist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Movie name as written (relative to `/video/`).
    pub name: String,
    /// Text after the name, without surrounding spaces.
    pub option: String,
}

impl Entry {
    /// True for the `once` option (exact, case-sensitive match).
    pub fn once(&self) -> bool {
        self.option == "once"
    }

    /// The resource path the game opens for this entry.
    pub fn path(&self) -> String {
        video_path(&self.name)
    }
}

/// The game's `isspace` in the C locale.
fn is_c_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// Parses a playlist the way 0x477890/0x4773c0 do: lines end at `\n`, every
/// `\r` is dropped, the first empty line ends the list, a line splits at its
/// first whitespace character and the rest is trimmed of spaces only.
pub fn parse(bytes: &[u8]) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut rest = bytes;
    while !rest.is_empty() {
        let (line, next) = match rest.iter().position(|&b| b == b'\n') {
            Some(i) => (&rest[..i], &rest[i + 1..]),
            None => (rest, &rest[rest.len()..]),
        };
        rest = next;
        let line: Vec<u8> = line.iter().copied().filter(|&b| b != b'\r').collect();
        if line.is_empty() {
            break;
        }
        let (name, option) = match line.iter().position(|&b| is_c_space(b)) {
            Some(i) => (&line[..i], &line[i + 1..]),
            None => (&line[..], &line[line.len()..]),
        };
        let start = option.iter().position(|&b| b != b' ').unwrap_or(option.len());
        let end = option.iter().rposition(|&b| b != b' ').map_or(start, |e| e + 1);
        out.push(Entry {
            name: String::from_utf8_lossy(name).into_owned(),
            option: String::from_utf8_lossy(&option[start..end.max(start)]).into_owned(),
        });
    }
    out
}

/// True if `path` ends in `.ext` (case-insensitive), as 0x74e540 checks it:
/// the text after the last dot anywhere in the string.
pub fn has_extension(path: &str, ext: &str) -> bool {
    let ext = ext.trim_start_matches('.');
    match path.rfind('.') {
        Some(i) if i + 1 < path.len() => !ext.is_empty() && path[i + 1..].eq_ignore_ascii_case(ext),
        Some(_) => false,
        None => ext.is_empty() && !path.is_empty(),
    }
}

/// The path `Game::Ui::Video::Play` (0x639980) opens for a playlist name.
pub fn video_path(name: &str) -> String {
    let mut p = format!("/video/{name}");
    if !has_extension(&p, "ogg") {
        p.push_str(".ogg");
    }
    p
}

/// Play mode bits of `VideoPlayList::Load` (0x477890).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlayMode(pub u32);

impl PlayMode {
    /// Play the list once in file order, removing each movie as it ends.
    pub const QUEUE: PlayMode = PlayMode(1);
    /// Cycle through the list forever; a single movie loops by itself.
    pub const SEQUENTIAL: PlayMode = PlayMode(2);
    /// Do not grab keyboard and mouse (so the movie cannot be skipped).
    pub const NO_FOCUS: PlayMode = PlayMode(4);

    pub fn contains(self, other: PlayMode) -> bool {
        self.0 & other.0 == other.0
    }
}

impl std::ops::BitOr for PlayMode {
    type Output = PlayMode;
    fn bitor(self, o: PlayMode) -> PlayMode {
        PlayMode(self.0 | o.0)
    }
}

impl fmt::Debug for PlayMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut names = Vec::new();
        for (bit, n) in [(1, "QUEUE"), (2, "SEQUENTIAL"), (4, "NO_FOCUS")] {
            if self.0 & bit != 0 {
                names.push(n);
            }
        }
        if self.0 & !7 != 0 || names.is_empty() {
            return write!(f, "PlayMode({})", self.0);
        }
        f.write_str(&names.join("|"))
    }
}

/// A playlist the game plays, with its mode and what triggers it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GamePlaylist {
    pub path: &'static str,
    pub mode: PlayMode,
    /// Function in Majesty2.exe that loads it.
    pub loader: u32,
    pub when: &'static str,
}

/// Every playlist Majesty2.exe loads.
pub const GAME_PLAYLISTS: [GamePlaylist; 6] = [
    GamePlaylist {
        path: "/video/startup.playlist",
        mode: PlayMode::QUEUE,
        loader: 0x4d3b60,
        when: "at start-up, if the playStartupVideo setting is on",
    },
    GamePlaylist {
        path: "/video/mainMenu.playlist",
        mode: PlayMode(PlayMode::SEQUENTIAL.0 | PlayMode::NO_FOCUS.0),
        loader: 0x4d3ac0,
        when: "main menu background",
    },
    GamePlaylist {
        path: "/video/mainMenuIdle.playlist",
        mode: PlayMode::QUEUE,
        loader: 0x4d39b0,
        when: "main menu left idle for mainMenuIdleVideoPeriod/2 seconds with no playlist movie playing",
    },
    GamePlaylist {
        path: "/video/winMission.playlist",
        mode: PlayMode(PlayMode::SEQUENTIAL.0 | PlayMode::NO_FOCUS.0),
        loader: 0x62e0c0,
        when: "mission won screen",
    },
    GamePlaylist {
        path: "/video/loseMission.playlist",
        mode: PlayMode(PlayMode::SEQUENTIAL.0 | PlayMode::NO_FOCUS.0),
        loader: 0x62e0c0,
        when: "mission lost screen",
    },
    GamePlaylist { path: "/video/aftercredits.playlist", mode: PlayMode::QUEUE, loader: 0x62e020, when: "after the credits" },
];

/// What the game asks the movie player to do for one playlist step
/// (0x639ff0 → 0x639f40).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoRequest {
    /// Resource path, `/video/NAME.ogg`. If it does not exist the game plays
    /// [`ERROR_VIDEO`] instead.
    pub path: String,
    /// Restart at the end instead of finishing.
    pub looping: bool,
    /// Grab keyboard and mouse and hide the cursor; such a movie is skipped
    /// by Esc, Space or a mouse button (0x6397c0, 0x639790).
    pub takes_focus: bool,
    /// Drawn letterboxed over the whole screen (always so for playlists).
    pub fullscreen: bool,
}

impl VideoRequest {
    pub fn skippable(&self) -> bool {
        self.fullscreen && self.takes_focus
    }
}

/// The playlist state machine of `Game::Ui::VideoPlayList`.
#[derive(Debug, Clone)]
pub struct PlaylistPlayer {
    mode: PlayMode,
    /// Remaining (queue) or all (sequential) movie names.
    names: Vec<String>,
    index: usize,
    active: bool,
}

impl PlaylistPlayer {
    /// Loads a playlist. `profile_selected` is false before the player has
    /// picked a profile, which is when `once` entries are kept.
    pub fn new(bytes: &[u8], mode: PlayMode, profile_selected: bool) -> PlaylistPlayer {
        let mut names: Vec<String> = parse(bytes).into_iter().filter(|e| !e.once() || !profile_selected).map(|e| e.name).collect();
        if mode.contains(PlayMode::QUEUE) {
            names.reverse();
        }
        PlaylistPlayer { mode, names, index: 0, active: false }
    }

    /// Movie names still to play, in playing order.
    pub fn names(&self) -> Vec<&str> {
        let mut v: Vec<&str> = self.names.iter().map(|s| s.as_str()).collect();
        if self.mode.contains(PlayMode::QUEUE) {
            v.reverse();
        }
        v
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    /// True while the playlist drives the player.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// The first movie to play (call once after loading).
    pub fn start(&mut self) -> Option<VideoRequest> {
        let r = self.next_request();
        self.active = r.is_some();
        r
    }

    /// Call when the current movie has finished or was skipped: the next
    /// movie, or `None` when the list is done.
    pub fn finished(&mut self) -> Option<VideoRequest> {
        if !self.active {
            return None;
        }
        if self.mode.contains(PlayMode::QUEUE) {
            self.names.pop();
        }
        let r = self.next_request();
        self.active = r.is_some();
        r
    }

    /// Stops the playlist (0x4777d0).
    pub fn stop(&mut self) {
        self.active = false;
    }

    /// 0x477600.
    fn next_request(&mut self) -> Option<VideoRequest> {
        let takes_focus = !self.mode.contains(PlayMode::NO_FOCUS);
        if self.mode.contains(PlayMode::QUEUE) {
            let name = self.names.last()?;
            Some(VideoRequest { path: video_path(name), looping: false, takes_focus, fullscreen: true })
        } else if self.mode.contains(PlayMode::SEQUENTIAL) {
            if self.names.is_empty() {
                return None;
            }
            if self.index >= self.names.len() {
                self.index = 0;
            }
            let looping = self.names.len() == 1;
            let path = video_path(&self.names[self.index]);
            self.index = (self.index + 1) % self.names.len();
            Some(VideoRequest { path, looping, takes_focus, fullscreen: true })
        } else {
            // "unknown video list play mode"
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_like_the_game() {
        let e = parse(b"A_1024\r\nB_1024.ogg once \r\nC\tonce\n\nD\n");
        assert_eq!(e.len(), 3);
        assert_eq!(e[0], Entry { name: "A_1024".into(), option: "".into() });
        assert!(e[1].once() && e[2].once());
        assert_eq!(e[1].path(), "/video/B_1024.ogg");
        assert_eq!(e[0].path(), "/video/A_1024.ogg");
        assert_eq!(parse(b"x  once").first().unwrap().option, "once");
        assert!(parse(b"").is_empty());
        assert!(parse(b"\r\nA").is_empty());
    }

    #[test]
    fn extension_check() {
        assert!(has_extension("/video/a.OGG", ".ogg"));
        assert!(!has_extension("/video/a.ogg.bak", "ogg"));
        assert!(!has_extension("/video/a.", "ogg"));
        assert_eq!(video_path("a.b"), "/video/a.b.ogg");
    }

    #[test]
    fn queue_plays_in_file_order_and_skips_once_with_a_profile() {
        let list = b"P\nQ once\nR\n";
        let mut p = PlaylistPlayer::new(list, PlayMode::QUEUE, true);
        assert_eq!(p.names(), ["P", "R"]);
        let r = p.start().unwrap();
        assert_eq!((r.path.as_str(), r.looping, r.skippable()), ("/video/P.ogg", false, true));
        assert_eq!(p.finished().unwrap().path, "/video/R.ogg");
        assert_eq!(p.finished(), None);
        assert!(!p.is_active());
        let p = PlaylistPlayer::new(list, PlayMode::QUEUE, false);
        assert_eq!(p.names(), ["P", "Q", "R"]);
    }

    #[test]
    fn sequential_cycles_and_single_movie_loops() {
        let mode = PlayMode::SEQUENTIAL | PlayMode::NO_FOCUS;
        let mut p = PlaylistPlayer::new(b"M\n", mode, true);
        let r = p.start().unwrap();
        assert!(r.looping && !r.takes_focus);
        let mut p = PlaylistPlayer::new(b"A\nB\n", mode, true);
        let seq: Vec<String> = std::iter::once(p.start()).chain((0..3).map(|_| p.finished())).map(|r| r.unwrap().path).collect();
        assert_eq!(seq, ["/video/A.ogg", "/video/B.ogg", "/video/A.ogg", "/video/B.ogg"]);
    }
}
