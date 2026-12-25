//! The multiplayer windows, from the game's own layouts:
//!
//! * MPLAYER_LOBBY_NEW (MultiplayerLobbyWindow): the room. Its server list
//!   (`LIST_server`, rows TMP_LIST_SERVER) shows the games hosted in the
//!   room, its mission list (`LIST_mp_mission`, TMP_LIST_MP_MISSION) the
//!   multiplayer missions to host, `LIST_players` (TMP_LIST_ROOM) everyone
//!   in the room, with the room chat. LobbySelectModeAction /
//!   LobbyCreateModeAction switch the two panels; JoinSessionAction joins the
//!   selected game, CreateSessionAction opens SERVER_NAME_POPUP (name and
//!   password, Server_CreateSessionAction hosts).
//! * MULT_FRACTION_NEW (MultiplayerFractionWindow 0x5ee5d0): one game's
//!   lobby: the places of the mission (rows TMP_LIST_FRACTION1-4, markers
//!   TMP_FRACTION_PLACE1-4 on the minimap, FractionItemClickAction picks
//!   one), Ready for clients, Start for the host (asking first when places
//!   stay empty, `#uiBotMissionStart`, 0x5f0540), the game's chat.
//!
//! The network is [`crate::mpnet::MpNet`]; this file only shows it.

use m2_ui::edit::EditLine;
use std::time::Instant;

use m2_net::{GameInfo, PeerId};
use m2_ui::{DrawList, Gui, Input, ListItem, Rect, UiEvent, Value, Window};
use m2_vfs::Vfs;

use crate::missions::MpMission;
use crate::mpnet::{MpNet, NetOpts, Note, Phase, Setup};

/// What the multiplayer windows ask the program to do.
#[derive(Debug, Clone, PartialEq)]
pub enum MpAct {
    None,
    /// Back to MENU_MULTIPLAYER (the network closed).
    Back,
    /// Load the game: every machine loads the setup's mission with `seed`;
    /// `slot` is ours.
    Launch { setup: Setup, seed: u64, slot: Option<u8> },
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Which {
    Lobby,
    Fraction,
}

#[derive(Debug, Clone, PartialEq)]
enum Popup {
    /// SERVER_NAME_POPUP for a new game of mission `usize`.
    Create(usize),
    /// SERVER_NAME_POPUP asking the password of a private game.
    Password(PeerId),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Field {
    Chat,
    Name,
    Password,
}

enum Ask {
    /// Start with empty places?
    Bots,
    /// Just a message.
    Info,
}

pub struct MpMenu {
    win: Window,
    which: Which,
    size: (i32, i32),
    pub net: Option<MpNet>,
    missions: Vec<MpMission>,
    /// LobbyCreateModeAction's panel is shown.
    create: bool,
    msel: Option<usize>,
    gsel: Option<usize>,
    games: Vec<(PeerId, GameInfo, Option<u32>)>,
    popup: Option<(Window, Popup)>,
    msg: Option<(Window, Ask)>,
    field: Field,
    chat_edit: EditLine,
    name_edit: EditLine,
    pwd_edit: EditLine,
    /// The create-server popup's `but_random` box: the randomizer mode of
    /// the game hosted (0x5f3410 hands it to CreateSession 0x5e6010) [O].
    /// The menu keeps it in the profile.
    pub random: bool,
    /// Markers of the places on the minimap (0..1), by place.
    markers: Vec<Option<(f32, f32)>>,
    marked_map: String,
    shown: u64,
    last_click: Option<(usize, Instant)>,
    /// Chat lines shown so far: a new one puts `chat_text` at its end
    /// (0x46a6a0 → 0x795ae0).
    chat_lines: usize,
}

fn set(win: &mut Window, name: &str, prop: &str, v: Value) {
    if let Some(c) = win.root.find_mut(name) {
        c.props.set(prop, v);
    }
}

fn caption(win: &mut Window, name: &str, text: &str) {
    set(win, name, "caption", Value::Str(text.to_owned()));
}

/// `0xAARRGGBB` as the skin's colour strings.
fn color_str(c: u32) -> String {
    format!("0x{c:08X}")
}

/// Chat lines as the game writes them (0x5c1550: `<%1%>%2%: %3% </>|`).
fn chat_text(lines: &[(String, String)]) -> String {
    let from = lines.len().saturating_sub(12);
    lines[from..].iter().map(|(n, t)| format!("<font color=\"0xFFE0C070\">{}</font>: {}", escape(n), escape(t))).collect::<Vec<_>>().join("<br>")
}

fn escape(s: &str) -> String {
    s.replace('<', "(").replace('>', ")")
}

/// The castle of each place in the mission file, as a fraction of the
/// minimap (its square centred on the terrain, as the HUD's minimap)
/// [I: the game reads the places' positions at +0x20 of its descriptors,
/// left = x * (width - 50) + 10, 0x5edb90].
pub fn place_markers(vfs: &Vfs, dir: &str, places: &[(String, u32)]) -> Vec<Option<(f32, f32)>> {
    let mi = crate::world::mission_file(vfs, dir);
    let Ok(doc) = vfs.read(&mi).map_err(|_| ()).and_then(|d| m2_sdl::parse(&d).map_err(|_| ())) else { return vec![None; places.len()] };
    let Some(hm) = vfs.read(&format!("{dir}/.heightmap")).ok().and_then(|d| m2_terrain::parse_heightmap(&d).ok()) else { return vec![None; places.len()] };
    let cell = hm.cell_size_cm as f32 / 100.0;
    let (x0, y0) = (-hm.params[0], -hm.params[1]);
    let (w, h) = (hm.width as f32 * cell, hm.height as f32 * cell);
    let side = w.max(h);
    let (cx, cy) = (x0 + w * 0.5, y0 + h * 0.5);
    let (mx, my) = (cx - side * 0.5, cy - side * 0.5);
    let mut castles: Vec<(String, f32, f32)> = Vec::new();
    for n in doc.nodes().filter(|n| n.name.eq_ignore_ascii_case("entity")) {
        if !n.value(0).and_then(|v| v.as_str()).is_some_and(|s| s.eq_ignore_ascii_case("castle")) {
            continue;
        }
        let Some(p) = n.child("position") else { continue };
        let (Some(x), Some(y)) = (p.value(0).and_then(|v| v.as_f64()), p.value(1).and_then(|v| v.as_f64())) else { continue };
        let owner = n.child("entitynationality").and_then(|e| e.child("fatherland")).and_then(|f| f.child("kingdomdescriptor")).and_then(|k| k.value(0)).and_then(|v| v.as_str()).unwrap_or("");
        castles.push((owner.to_owned(), x as f32, y as f32));
    }
    places
        .iter()
        .map(|(name, _)| castles.iter().find(|c| c.0.eq_ignore_ascii_case(name)).map(|c| (((c.1 - mx) / side).clamp(0.0, 1.0), ((c.2 - my) / side).clamp(0.0, 1.0))))
        .collect()
}

impl MpMenu {
    /// StartLANAction / StartGameSpyAction: into the room.
    pub fn open(gui: &mut Gui, vfs: &Vfs, size: (i32, i32), opts: NetOpts) -> anyhow::Result<MpMenu> {
        let net = MpNet::connect(opts)?;
        Self::with_net(gui, vfs, size, net)
    }

    /// The room window over a network already joined (back from a game).
    pub fn with_net(gui: &mut Gui, vfs: &Vfs, size: (i32, i32), net: MpNet) -> anyhow::Result<MpMenu> {
        let mut win = gui.window(vfs, "MPLAYER_LOBBY_NEW")?;
        win.layout(size.0, size.1);
        let missions = crate::missions::mp_missions(vfs, &gui.loc);
        let name_edit = EditLine::new(format!("{} game", net.ep.name()));
        let mut m = MpMenu {
            win,
            which: Which::Lobby,
            size,
            net: Some(net),
            msel: (!missions.is_empty()).then_some(0),
            missions,
            create: false,
            gsel: None,
            games: Vec::new(),
            popup: None,
            msg: None,
            field: Field::Chat,
            chat_edit: EditLine::default(),
            name_edit,
            pwd_edit: EditLine::default(),
            random: false,
            markers: Vec::new(),
            marked_map: String::new(),
            shown: 0,
            last_click: None,
            chat_lines: 0,
        };
        m.refresh(gui, vfs);
        Ok(m)
    }

    /// Host a game of mission `name` (`mp_01`) at once.
    pub fn host_now(&mut self, gui: &mut Gui, vfs: &Vfs, name: &str) {
        let Some(i) = self.missions.iter().position(|m| m.name.eq_ignore_ascii_case(name)) else { return };
        self.create = true;
        self.msel = Some(i);
        self.open_popup(gui, vfs, Popup::Create(i));
        self.popup_ok(gui, vfs);
    }

    pub fn take_net(&mut self) -> Option<MpNet> {
        self.net.take()
    }

    pub fn resize(&mut self, w: i32, h: i32) {
        self.size = (w, h);
        self.win.layout(w, h);
        for win in [self.popup.as_mut().map(|p| &mut p.0), self.msg.as_mut().map(|m| &mut m.0)].into_iter().flatten() {
            win.layout(w, h);
        }
    }

    fn open_window(&mut self, gui: &mut Gui, vfs: &Vfs, which: Which) {
        let name = match which {
            Which::Lobby => "MPLAYER_LOBBY_NEW",
            Which::Fraction => "MULT_FRACTION_NEW",
        };
        match gui.window(vfs, name) {
            Ok(w) => {
                self.win = w;
                self.which = which;
                self.chat_edit.clear();
                self.field = Field::Chat;
                self.refresh(gui, vfs);
            }
            Err(e) => eprintln!("{name}: {e:#}"),
        }
    }

    /// A message in SYSTEM_MSG over the window (Yes/No for `Ask::Bots`).
    fn tell(&mut self, gui: &Gui, vfs: &Vfs, title: &str, text: &str, ask: Ask) {
        let Ok(mut m) = gui.window(vfs, "SYSTEM_MSG") else {
            eprintln!("{}", gui.loc.resolve(text));
            return;
        };
        caption(&mut m, "win_title_text", gui.loc.resolve(title));
        caption(&mut m, "win_text", gui.loc.resolve(text));
        set(&mut m, "win_text", "word_wrap", Value::Bool(true));
        let yes_no = matches!(ask, Ask::Bots);
        m.set_var("but_yes_visible", Value::Bool(yes_no));
        m.set_var("but_not_visible", Value::Bool(yes_no));
        m.set_var("but_ok_visible", Value::Bool(!yes_no));
        for (n, v) in [("but_yes", yes_no), ("but_no", yes_no), ("but_not", yes_no), ("but_ok", !yes_no)] {
            set(&mut m, n, "visible", Value::Bool(v));
        }
        m.layout(self.size.0, self.size.1);
        self.msg = Some((m, ask));
    }

    fn open_popup(&mut self, gui: &Gui, vfs: &Vfs, p: Popup) {
        let Ok(mut w) = gui.window(vfs, "SERVER_NAME_POPUP") else { return };
        let title = if matches!(p, Popup::Create(_)) { "#uiCreateServer" } else { "#uiServerPassword" };
        caption(&mut w, "win_title_text5", gui.loc.resolve(title));
        // The original's GameSpy options (competitive, registered) have no
        // counterpart here.
        for n in ["BUT_COMETITIVE", "LABEL_COMPETITIVE", "BUT_REGISTER", "LABEL_REGISTER", "creat_server_system_msg"] {
            set(&mut w, n, "visible", Value::Bool(false));
        }
        self.field = if matches!(p, Popup::Create(_)) { Field::Name } else { Field::Password };
        if let Popup::Password(host) = &p {
            self.name_edit = EditLine::new(self.games.iter().find(|g| g.0 == *host).map(|g| g.1.name.clone()).unwrap_or_default());
            set(&mut w, "server_name_text", "active", Value::Bool(false));
            set(&mut w, "but_random", "visible", Value::Bool(false));
        } else {
            // 0x5f3100: shown, ticked from the profile (+0xaacce) [O].
            set(&mut w, "but_random", "visible", Value::Bool(true));
            set(&mut w, "but_random", "checked", Value::Bool(self.random));
        }
        self.pwd_edit.clear();
        w.layout(self.size.0, self.size.1);
        self.popup = Some((w, p));
        self.fill_popup(gui);
    }

    fn fill_popup(&mut self, gui: &Gui) {
        let Some((w, _)) = &mut self.popup else { return };
        if let Some(c) = w.root.find_mut("server_name_text") {
            gui.fit_edit(c, &mut self.name_edit);
            self.name_edit.show(c, self.field == Field::Name);
        }
        if let Some(c) = w.root.find_mut("server_pwd_text2") {
            gui.fit_edit(c, &mut self.pwd_edit);
            self.pwd_edit.show(c, self.field == Field::Password);
        }
    }

    /// Show the network's state.
    pub fn refresh(&mut self, gui: &mut Gui, vfs: &Vfs) {
        let Some(net) = &self.net else { return };
        let loc = &gui.loc;
        match self.which {
            Which::Lobby => {
                let w = &mut self.win;
                w.set_var("panel_server_select_visible", Value::Bool(!self.create));
                w.set_var("panel_server_create_visible", Value::Bool(self.create));
                // One mode's buttons at a time [I: the buttons share places].
                for (n, on) in [("but_panel_server_select", self.create), ("but_panel_server_create", !self.create), ("but_server_connect", !self.create), ("but_server_create", self.create), ("but_server_refresh", !self.create), ("BUTTON_filter", !self.create)] {
                    set(w, n, "visible", Value::Bool(on));
                }
                w.set_var("CONTENT_MSG_vis", Value::Bool(false));
                self.games = net.games();
                let rows: Vec<ListItem> = self
                    .games
                    .iter()
                    .map(|(_, g, ping)| {
                        let m = self.missions.iter().find(|m| m.name.eq_ignore_ascii_case(&g.map));
                        ListItem::vars(vec![
                            ("server_name".into(), Value::Str(g.name.clone())),
                            ("mission_name".into(), Value::Str(m.map_or(g.map.clone(), |m| loc.resolve(&m.title).to_owned()))),
                            ("mission_type".into(), Value::Str(m.map_or(String::new(), |m| m.players.clone()))),
                            ("mission_ping".into(), Value::Str(ping.map_or("-".into(), |p| p.to_string()))),
                            ("player_count".into(), Value::Str(format!("{}/{}", g.players, g.max_players))),
                            ("game_version".into(), Value::Str(String::new())),
                            ("TMP_LIST_PRIVATE_vis".into(), Value::Bool(g.password)),
                            ("TMP_LIST_STARTED_vis".into(), Value::Bool(false)),
                            ("ICON_WRONGVERSION_vis".into(), Value::Bool(false)),
                        ])
                    })
                    .collect();
                if self.gsel.is_some_and(|i| i >= rows.len()) {
                    self.gsel = None;
                }
                w.fill_list(gui, vfs, "LIST_server", &rows, self.gsel, None);
                caption(w, "LABEL_servercount", &rows.len().to_string());
                let ms: Vec<ListItem> = self
                    .missions
                    .iter()
                    .map(|m| ListItem::vars(vec![("mission_name".into(), Value::Str(loc.resolve(&m.title).to_owned())), ("mission_type".into(), Value::Str(m.players.clone())), ("player_count".into(), Value::Str(m.places.len().to_string()))]))
                    .collect();
                w.fill_list(gui, vfs, "LIST_mp_mission", &ms, self.msel, None);
                let ps: Vec<ListItem> = net.room_players().into_iter().map(|p| ListItem::vars(vec![("player_name".into(), Value::Str(p)), ("panel_player_visible".into(), Value::Bool(true))])).collect();
                w.fill_list(gui, vfs, "LIST_players", &ps, None, None);
                set(w, "but_server_connect", "active", Value::Bool(self.gsel.is_some() && net.phase == Phase::Room));
                set(w, "but_server_create", "active", Value::Bool(self.msel.is_some()));
                set(w, "but_statistics", "active", Value::Bool(false));
                w.set_var("chat_text", Value::Str(chat_text(&net.chat)));
                caption(w, "chat_text", &chat_text(&net.chat));
                set(w, "chat_text", "word_wrap", Value::Bool(true));
                w.set_var("new_message_text", Value::Str(self.chat_edit.text.clone()));
                if let Some(c) = w.root.find_mut("new_message_text") {
                    gui.fit_edit(c, &mut self.chat_edit);
                    self.chat_edit.show(c, self.field == Field::Chat && self.popup.is_none());
                }
            }
            Which::Fraction => {
                let setup = net.setup.clone();
                let host = net.is_host();
                let me = net.my_slot();
                let mission = self.missions.iter().find(|m| m.dir.eq_ignore_ascii_case(&setup.map)).cloned();
                let places = mission.as_ref().map(|m| m.places.clone()).unwrap_or_default();
                if self.marked_map != setup.map {
                    self.markers = place_markers(vfs, &setup.map, &places);
                    self.marked_map = setup.map.clone();
                }
                let w = &mut self.win;
                let ready_key = |s: &crate::mpnet::Seat| if s.ready || s.slot == 0 { "#uiMultReady" } else { "#uiMultJoined" };
                for i in 0..4usize {
                    let n = i + 1;
                    let place = places.get(i);
                    let seat = setup.taken(i as u8);
                    w.set_var(&format!("fraction{n}_visible"), Value::Bool(place.is_some()));
                    w.set_var(&format!("playerfraction{n}_visible"), Value::Bool(place.is_some()));
                    let Some((_, color)) = place else { continue };
                    w.set_var(&format!("fraction{n}_color"), Value::Str(color_str(*color)));
                    if let Some(Some((u, v))) = self.markers.get(i) {
                        // 0x5edb90: pos * (panel - 50) + 10.
                        let (pw, ph) = w.rect_of("panel_mission_map").map_or((200, 200), |r| (r.w, r.h));
                        w.set_var(&format!("fraction{n}_left"), Value::Int((u * (pw - 50) as f32) as i32 + 10));
                        w.set_var(&format!("fraction{n}_top"), Value::Int((v * (ph - 50) as f32) as i32 + 10));
                    }
                    let free = seat.is_none() && setup.launch.is_none();
                    if let Some(c) = w.root.find_mut(&format!("TMP_FRACTION_PLACE{n}")) {
                        c.set_var("fraction_active", Value::Bool(free));
                        c.set_var("fraction_color", Value::Str(color_str(*color)));
                        c.set_var("fraction_label", Value::Str(n.to_string()));
                    }
                    if let Some(c) = w.root.find_mut(&format!("TMP_LIST_FRACTION{n}")) {
                        c.set_var("fraction_color", Value::Str(color_str(*color)));
                        c.set_var("fraction_number_text", Value::Str(n.to_string()));
                        c.set_var("player_name", Value::Str(seat.map_or_else(|| loc.resolve(if free { "#uiFractionPlc" } else { "#uiFractionFree" }).to_owned(), |s| s.name.clone())));
                        c.set_var("team_name", Value::Str(mission.as_ref().map(|m| m.players.clone()).unwrap_or_default()));
                        // 0x5ecbc0: the host's kick on the other players'
                        // rows (KickPlayer, bound in code 0x5ee5d0).
                        c.set_var("but_kick_player_visible", Value::Bool(host && seat.is_some_and(|s| s.slot != 0) && setup.launch.is_none()));
                        c.set_var("progress_vis", Value::Bool(seat.is_some()));
                        c.set_var("progress_value", Value::Float(if seat.is_some_and(|s| s.loaded) { 1.0 } else { 0.0 }));
                        c.set_var("progress_text", Value::Str(seat.map_or(String::new(), |s| loc.resolve(ready_key(s)).to_owned())));
                        c.set_var("FRACTION_PLACE_vis", Value::Bool(true));
                        c.set_var("PANEL_player_selection_vis", Value::Bool(seat.is_some_and(|s| Some(s.slot) == me)));
                        c.set_var("panel_kingdom_vis", Value::Bool(false));
                        c.set_var("fraction_active", Value::Bool(free));
                        c.set_var("fraction_label", Value::Str(n.to_string()));
                    }
                }
                let desc = mission.as_ref().map(|m| format!("{}<br><br>{}", loc.resolve(&m.title), loc.resolve(&m.briefing))).unwrap_or_default();
                w.set_var("mission_description", Value::Str(desc.clone()));
                caption(w, "mission_descriptionNEW", &desc);
                set(w, "mission_descriptionNEW", "word_wrap", Value::Bool(true));
                w.set_var("but_start_visible", Value::Bool(host));
                w.set_var("but_ready_visible", Value::Bool(!host));
                w.set_var("but_start_active", Value::Bool(host && setup.all_ready() && setup.launch.is_none()));
                let ready = me.and_then(|s| setup.seat(s)).is_some_and(|s| s.ready);
                set(w, "but_ready", "text", Value::Str(if ready { "#uiNotReadyGame" } else { "#uiReadyGame" }.into()));
                w.set_var("panel_flag_count_vis", Value::Bool(true));
                // LABEL_flag_count keeps its layout caption (#uiMPFlagHide): the
                // exe never names it [O]; the number is the counter's own text.
                set(w, "COUNTER_flag_count", "value", Value::Str(setup.flag_limit.to_string()));
                set(w, "BUT_zero_flags", "checked", Value::Bool(setup.zero_flags));
                for n in ["BUT_zero_flags", "COUNTER_flag_count"] {
                    set(w, n, "active", Value::Bool(host));
                }
                w.set_var("panel_kingdom_vis", Value::Bool(false));
                w.set_var("icon_rnd_vis", Value::Bool(false));
                w.set_var("chat_text", Value::Str(chat_text(&net.chat)));
                set(w, "chat_text", "word_wrap", Value::Bool(true));
                w.set_var("new_message_text", Value::Str(self.chat_edit.text.clone()));
                if let Some(c) = w.root.find_mut("new_message_text") {
                    gui.fit_edit(c, &mut self.chat_edit);
                    self.chat_edit.show(c, true);
                }
            }
        }
        self.win.layout(self.size.0, self.size.1);
        let lines = self.net.as_ref().map_or(0, |n| n.chat.len());
        if lines != self.chat_lines {
            self.chat_lines = lines;
            gui.scroll_text_to_end(vfs, &mut self.win, "chat_text");
        }
    }

    /// Every frame: the network, and what it changed.
    pub fn poll(&mut self, gui: &mut Gui, vfs: &Vfs) -> MpAct {
        let Some(net) = &mut self.net else { return MpAct::None };
        net.poll(Instant::now());
        let notes = std::mem::take(&mut net.notes);
        let phase = net.phase.clone();
        let mut changed = !notes.is_empty();
        for n in notes {
            match n {
                Note::Rejected(why) => {
                    let key = if why.contains("password") { "#uiInternetJoinBadPassword" } else { "#uiServerDisconnect" };
                    let text = format!("{}<br>{why}", gui.loc.resolve(key));
                    self.tell(gui, vfs, "#uiNetworkError", &text, Ask::Info);
                }
                Note::Ended(why) if self.which == Which::Fraction => {
                    self.open_window(gui, vfs, Which::Lobby);
                    let text = format!("{}<br>{why}", gui.loc.resolve("#uiServerDisconnect"));
                    self.tell(gui, vfs, "#uiNetworkError", &text, Ask::Info);
                }
                Note::Left(name) => {
                    if let Some(net) = &mut self.net {
                        net.chat.push((name, gui.loc.resolve("#uiMultDisconected").to_owned()));
                    }
                }
                Note::Joined(name) => {
                    if let Some(net) = &mut self.net {
                        net.chat.push((name, gui.loc.resolve("#uiMultJoined").to_owned()));
                    }
                }
                _ => {}
            }
        }
        match phase {
            Phase::Lobby if self.which == Which::Lobby => {
                self.open_window(gui, vfs, Which::Fraction);
            }
            Phase::Room if self.which == Which::Fraction => self.open_window(gui, vfs, Which::Lobby),
            Phase::Load(seed) => {
                let net = self.net.as_ref().unwrap();
                return MpAct::Launch { setup: net.setup.clone(), seed, slot: net.my_slot() };
            }
            _ => {}
        }
        // Redraw when something shown changed (twice a second at least).
        let stamp = self.net.as_ref().map_or(0, |n| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            use std::hash::{Hash, Hasher};
            n.setup.encode().hash(&mut h);
            n.chat.len().hash(&mut h);
            for (p, g, _) in n.games() {
                (p, g.name, g.players, g.max_players).hash(&mut h);
            }
            n.room_players().hash(&mut h);
            h.finish()
        });
        if changed || stamp != self.shown {
            self.shown = stamp;
            changed = true;
        }
        if changed {
            self.refresh(gui, vfs);
        }
        MpAct::None
    }

    pub fn draw(&self, gui: &mut Gui, vfs: &Vfs) -> DrawList {
        let full = gui.draw(vfs, &self.win, self.size);
        let mut list = full.clone();
        // The mission's minimap under the place markers.
        if self.which == Which::Fraction {
            if let Some(dir) = self.net.as_ref().map(|n| n.setup.map.clone()).filter(|m| !m.is_empty()) {
                let path = format!("{dir}/minimap.dds");
                if let Some(r) = self.win.rect_of("mission_map7") {
                    let mut tmp = DrawList::default();
                    let clip = Rect { x: 0, y: 0, w: self.size.0, h: self.size.1 };
                    gui.draw_image_file(vfs, &path, [r.x as f32, r.y as f32, (r.x + r.w) as f32, (r.y + r.h) as f32], 0xFFFF_FFFF, clip, &mut tmp);
                    let mut hidden = self.win.clone();
                    for i in 1..=4 {
                        set(&mut hidden, &format!("TMP_FRACTION_PLACE{i}"), "visible", Value::Bool(false));
                    }
                    let without = gui.draw(vfs, &hidden, self.size);
                    let at = full.cmds.iter().zip(without.cmds.iter()).position(|(a, b)| a != b).unwrap_or(without.cmds.len());
                    for (k, c) in tmp.cmds.into_iter().enumerate() {
                        list.cmds.insert(at + k, c);
                    }
                }
            }
        }
        for w in [self.popup.as_ref().map(|p| &p.0), self.msg.as_ref().map(|m| &m.0)].into_iter().flatten() {
            list.cmds.extend(gui.draw(vfs, w, self.size).cmds);
        }
        list
    }

    /// Typed text: the chat line, or the popup's fields. Enter sends or
    /// confirms; Tab moves between the popup's fields.
    pub fn text(&mut self, gui: &mut Gui, vfs: &Vfs, t: &str) -> MpAct {
        if self.msg.is_some() {
            if t.contains('\r') || t.contains('\n') {
                return self.answer(gui, vfs, true);
            }
            return MpAct::None;
        }
        // Each box's `max_text_length` (0x7cf0f0): 140 for the chat, 16 for
        // the game's name and password [O].
        if let Some(p) = t.strip_prefix(m2_ui::edit::KEY_PASTE) {
            let (box_win, box_name, edit) = match self.field {
                Field::Chat => (&self.win, "new_message_text", &mut self.chat_edit),
                Field::Name => (self.popup.as_ref().map_or(&self.win, |p| &p.0), "server_name_text", &mut self.name_edit),
                Field::Password => (self.popup.as_ref().map_or(&self.win, |p| &p.0), "server_pwd_text2", &mut self.pwd_edit),
            };
            let max = box_win.root.find(box_name).map_or(32000, m2_ui::edit::max_text_length);
            edit.paste(p, max);
            self.fill_popup(gui);
            self.refresh(gui, vfs);
            return MpAct::None;
        }
        for ch in t.chars() {
            let (box_win, box_name) = match self.field {
                Field::Chat => (&self.win, "new_message_text"),
                Field::Name => (self.popup.as_ref().map_or(&self.win, |p| &p.0), "server_name_text"),
                Field::Password => (self.popup.as_ref().map_or(&self.win, |p| &p.0), "server_pwd_text2"),
            };
            let max = box_win.root.find(box_name).map_or(32000, m2_ui::edit::max_text_length);
            let edit = match self.field {
                Field::Chat => &mut self.chat_edit,
                Field::Name => &mut self.name_edit,
                Field::Password => &mut self.pwd_edit,
            };
            match ch {
                '\t' if self.popup.is_some() => {
                    // Tab: the next focusable box (0x793e10), which
                    // selects its text (0x7cdcc0).
                    edit.blur();
                    self.field = if self.field == Field::Name { Field::Password } else if matches!(self.popup, Some((_, Popup::Create(_)))) { Field::Name } else { Field::Password };
                    match self.field {
                        Field::Name => self.name_edit.focus(),
                        Field::Password => self.pwd_edit.focus(),
                        Field::Chat => self.chat_edit.focus(),
                    }
                }
                '\r' | '\n' => {
                    if self.popup.is_some() {
                        return self.popup_ok(gui, vfs);
                    }
                    self.send_chat();
                }
                c => {
                    edit.key(m2_ui::edit::EditKey::from_char(c), max);
                }
            }
        }
        self.fill_popup(gui);
        self.refresh(gui, vfs);
        MpAct::None
    }

    fn send_chat(&mut self) {
        let text = std::mem::take(&mut self.chat_edit).text;
        if let Some(net) = &mut self.net {
            net.say(&text, false);
        }
    }

    /// The wheel over a list with a scroll bar, or a ScrollText, moves it.
    pub fn wheel(&mut self, gui: &mut Gui, vfs: &Vfs, notches: i32) {
        if self.msg.is_none() && self.popup.is_none() {
            gui.wheel_scroll_hovered(vfs, &mut self.win, notches);
        }
    }

    /// Escape: close what is on top, else leave the game or the room.
    pub fn back(&mut self, gui: &mut Gui, vfs: &Vfs) -> MpAct {
        if self.msg.take().is_some() || self.popup.take().is_some() {
            self.refresh(gui, vfs);
            return MpAct::None;
        }
        match self.which {
            Which::Fraction => {
                if let Some(n) = &mut self.net {
                    n.leave();
                }
                self.open_window(gui, vfs, Which::Lobby);
                MpAct::None
            }
            Which::Lobby => {
                if let Some(mut n) = self.net.take() {
                    n.close();
                }
                MpAct::Back
            }
        }
    }

    fn answer(&mut self, gui: &mut Gui, vfs: &Vfs, yes: bool) -> MpAct {
        let Some((_, ask)) = self.msg.take() else { return MpAct::None };
        if let (Ask::Bots, true) = (ask, yes) {
            self.launch();
        }
        self.refresh(gui, vfs);
        MpAct::None
    }

    fn launch(&mut self) {
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64 & 0x7fff_ffff);
        if let Some(n) = &mut self.net {
            n.launch(seed.max(1));
        }
    }

    fn popup_ok(&mut self, gui: &mut Gui, vfs: &Vfs) -> MpAct {
        let Some((_, p)) = self.popup.take() else { return MpAct::None };
        let Some(net) = &mut self.net else { return MpAct::None };
        match p {
            Popup::Create(i) => {
                let Some(m) = self.missions.get(i) else { return MpAct::None };
                let title = if self.name_edit.text.trim().is_empty() { format!("{} game", net.ep.name()) } else { self.name_edit.text.trim().to_owned() };
                net.host(&m.dir, m.places.len() as u8, &title, &self.pwd_edit.text);
                net.setup.random = self.random;
            }
            Popup::Password(host) => net.join(host, &self.pwd_edit.text),
        }
        self.field = Field::Chat;
        self.refresh(gui, vfs);
        MpAct::None
    }

    /// The index in a component name such as `TMP_FRACTION_PLACE3` (1-based).
    fn place_of(&self, component: &str) -> Option<u8> {
        for i in 1..=4u8 {
            for t in ["TMP_FRACTION_PLACE", "TMP_LIST_FRACTION"] {
                let n = format!("{t}{i}");
                if component.eq_ignore_ascii_case(&n) || self.win.root.find(&n).is_some_and(|c| c.find(component).is_some()) {
                    return Some(i - 1);
                }
            }
        }
        None
    }

    pub fn input(&mut self, gui: &mut Gui, vfs: &Vfs, input: Input) -> (Vec<UiEvent>, MpAct) {
        // A list's scroll bar under the mouse takes the event.
        if self.msg.is_none() && self.popup.is_none() && gui.scroll_bar_input(vfs, &mut self.win, input) {
            return (Vec::new(), MpAct::None);
        }
        if let Some((m, _)) = &mut self.msg {
            let evs = m.handle(input);
            for e in &evs {
                if let UiEvent::Message { action: Some(a), message, .. } = e {
                    if message.eq_ignore_ascii_case("MT_MOUSELCLICK") {
                        let yes = matches!(a.as_str(), "_SysMsg_Yes" | "_SysMsg_OK");
                        if yes || a.as_str() == "_SysMsg_No" || a.as_str() == "CloseWindow" {
                            let act = self.answer(gui, vfs, yes);
                            return (evs, act);
                        }
                    }
                }
            }
            return (evs, MpAct::None);
        }
        if let Some((w, _)) = &mut self.popup {
            let evs = w.handle(input);
            let field = if let Input::Down { x, y, .. } = input {
                if w.rect_of("server_name_text").is_some_and(|r| r.contains(x, y)) && matches!(self.popup, Some((_, Popup::Create(_)))) {
                    Some(Field::Name)
                } else if self.popup.as_ref().and_then(|p| p.0.rect_of("server_pwd_text2")).is_some_and(|r| r.contains(x, y)) {
                    Some(Field::Password)
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(f) = field {
                self.field = f;
                self.fill_popup(gui);
            }
            for e in &evs {
                let UiEvent::Message { action: Some(a), message, .. } = e else { continue };
                if !message.eq_ignore_ascii_case("MT_MOUSELCLICK") {
                    continue;
                }
                match a.as_str() {
                    "Server_CreateSessionAction" => return (evs.clone(), self.popup_ok(gui, vfs)),
                    "Server_CancelSessionAction" | "CloseWindow" => {
                        self.popup = None;
                        self.field = Field::Chat;
                        self.refresh(gui, vfs);
                    }
                    _ => {}
                }
            }
            if let (Input::Up { .. }, Some((w, Popup::Create(_)))) = (input, &self.popup) {
                self.random = w.root.find("but_random").is_some_and(|c| c.props.bool("checked"));
            }
            return (evs, MpAct::None);
        }
        let evs = self.win.handle(input);
        // List rows: the server list and the mission list select; a double
        // click joins or creates.
        if let (Input::Down { x, y, .. }, Which::Lobby) = (input, self.which) {
            let list = if self.create { "LIST_mp_mission" } else { "LIST_server" };
            if let Some(i) = self.win.list_item_at(list, x, y) {
                let now = Instant::now();
                let double = self.last_click.is_some_and(|(j, t)| j == i && now.duration_since(t).as_millis() < 400);
                self.last_click = Some((i, now));
                if self.create {
                    self.msel = Some(i);
                } else {
                    self.gsel = Some(i);
                }
                self.refresh(gui, vfs);
                if double {
                    let a = if self.create { "CreateSessionAction" } else { "JoinSessionAction" };
                    let act = self.action(gui, vfs, a, "");
                    return (evs, act);
                }
                return (evs, MpAct::None);
            }
            if self.win.rect_of("new_message_text").is_some_and(|r| r.contains(x, y)) {
                self.field = Field::Chat;
            }
        }
        // KickPlayer (0x5ee5d0 binds it to the rows' `but_kick_player`):
        // the host sends the player away.
        if let (Input::Down { x, y, .. }, Which::Fraction) = (input, self.which) {
            let hit = (1..=4u8).find(|n| {
                self.win
                    .root
                    .find(&format!("TMP_LIST_FRACTION{n}"))
                    .and_then(|t| t.find("but_kick_player"))
                    .is_some_and(|b| b.visible() && b.client.contains(x, y))
            });
            if let (Some(n), Some(net)) = (hit, &mut self.net) {
                let slot = net.setup.taken(n - 1).map(|s| s.slot);
                if let (Some(slot), true) = (slot, net.is_host()) {
                    if let Some(sess) = &mut net.session {
                        sess.kick(slot, "kicked");
                    }
                }
                self.refresh(gui, vfs);
                return (evs, MpAct::None);
            }
        }
        // COUNTER_flag_count (15..30 in mult_fraction_new.xml, active for
        // the host only): the game's value handler 0x5eaf70 parses the
        // counter's text into the flag limit 0x9b40e0 (0x750f50) when
        // this machine hosts [O]; here it goes into the shared setup.
        if self.which == Which::Fraction {
            if self.win.control_input(input).is_some_and(|n| n.eq_ignore_ascii_case("COUNTER_flag_count")) {
                let v = self.win.root.find("COUNTER_flag_count").map(|c| c.props.str("value"));
                if let (Some(n), Some(Ok(l))) = (&mut self.net, v.map(|s| s.trim().parse::<u32>())) {
                    let z = n.setup.zero_flags;
                    n.set_options(l, z);
                }
                self.refresh(gui, vfs);
                return (evs, MpAct::None);
            }
        }
        let mut act = MpAct::None;
        for e in &evs {
            let UiEvent::Message { action: Some(a), message, component } = e else { continue };
            if !message.eq_ignore_ascii_case("MT_MOUSELCLICK") {
                continue;
            }
            if self.win.root.find(component).is_some_and(|c| !c.active()) {
                continue;
            }
            let a = self.action(gui, vfs, a, component);
            if a != MpAct::None {
                act = a;
            }
        }
        (evs, act)
    }

    fn action(&mut self, gui: &mut Gui, vfs: &Vfs, a: &str, component: &str) -> MpAct {
        match a {
            "LobbySelectModeAction" => self.create = false,
            "LobbyCreateModeAction" => self.create = true,
            "UpdateServerListAction" => {}
            "CreateSessionAction" => {
                if let Some(i) = self.msel {
                    self.open_popup(gui, vfs, Popup::Create(i));
                }
            }
            "JoinSessionAction" => {
                let Some((host, g, _)) = self.gsel.and_then(|i| self.games.get(i)).cloned() else { return MpAct::None };
                if g.password {
                    self.open_popup(gui, vfs, Popup::Password(host));
                } else if let Some(n) = &mut self.net {
                    n.join(host, "");
                }
            }
            "LeaveLobbyAction" => return self.back(gui, vfs),
            "SendChatMessageAction" => self.send_chat(),
            "FractionItemClickAction" => {
                if let (Some(p), Some(n)) = (self.place_of(component), &mut self.net) {
                    n.pick(p);
                }
            }
            "ReadyMultiplayerGameAction" => {
                if let Some(n) = &mut self.net {
                    let ready = n.my_seat().is_some_and(|s| s.ready);
                    n.set_ready(!ready);
                }
            }
            "StartMultiplayerGameAction" => {
                let Some(n) = &self.net else { return MpAct::None };
                // 0x5f0540: fewer players than places asks first.
                if n.setup.seats.len() < n.setup.places as usize {
                    self.tell(gui, vfs, "#uiStart", "#uiBotMissionStart", Ask::Bots);
                } else {
                    self.launch();
                }
            }
            "CancelMultiplayerGameAction" => {
                if let Some(n) = &mut self.net {
                    n.leave();
                }
                self.open_window(gui, vfs, Which::Lobby);
                return MpAct::None;
            }
            "SelectRaceHuman" | "SelectRaceMonster" => {
                if let Some(n) = &mut self.net {
                    n.set_race(u8::from(a == "SelectRaceMonster"));
                }
            }
            _ if component.eq_ignore_ascii_case("BUT_zero_flags") => {
                if let Some(n) = &mut self.net {
                    let (l, z) = (n.setup.flag_limit, n.setup.zero_flags);
                    n.set_options(l, !z);
                }
            }
            _ => return MpAct::None,
        }
        self.refresh(gui, vfs);
        MpAct::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use m2_net::lockstep::Simulation;
    use m2_ui::MouseButton;

    /// Click the centre of `name` in the window on top.
    fn click(m: &mut MpMenu, gui: &mut Gui, vfs: &Vfs, name: &str) -> MpAct {
        let w = m.msg.as_ref().map(|x| &x.0).or(m.popup.as_ref().map(|p| &p.0)).unwrap_or(&m.win);
        let r = w.rect_of(name).unwrap_or_else(|| panic!("no {name}"));
        assert!(w.root.find(name).is_some_and(|c| c.visible()), "{name} hidden");
        let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
        let mut act = MpAct::None;
        for i in [Input::Move { x, y }, Input::Down { x, y, button: MouseButton::Left }, Input::Up { x, y, button: MouseButton::Left }] {
            let (_, a) = m.input(gui, vfs, i);
            if a != MpAct::None {
                act = a;
            }
        }
        act
    }

    /// Click row `i` of list `name`.
    fn click_row(m: &mut MpMenu, gui: &mut Gui, vfs: &Vfs, list: &str, i: usize) {
        let r = m.win.rect_of(list).unwrap();
        let (x, y) = (r.x + 20, (r.y..r.y + r.h).find(|y| m.win.list_item_at(list, r.x + 20, *y) == Some(i)).unwrap_or_else(|| panic!("no row {i} in {list}")));
        for inp in [Input::Down { x, y, button: MouseButton::Left }, Input::Up { x, y, button: MouseButton::Left }] {
            m.input(gui, vfs, inp);
        }
    }

    fn until(ms: &mut [&mut MpMenu], gui: &mut Gui, vfs: &Vfs, what: &str, mut f: impl FnMut(&mut [&mut MpMenu]) -> bool) -> Vec<MpAct> {
        let t = Instant::now();
        let mut acts = Vec::new();
        loop {
            for m in ms.iter_mut() {
                let a = m.poll(gui, vfs);
                if a != MpAct::None {
                    acts.push(a);
                }
            }
            if f(ms) {
                return acts;
            }
            assert!(t.elapsed().as_secs() < 30, "waiting for {what}");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Two players through the game's own multiplayer windows over a local
    /// broker: host a game of mp_01 from the mission list and the name
    /// popup, join it from the server list, chat, pick places, Ready, Start;
    /// then both load the mission and play 300 lockstep ticks with the same
    /// state.
    #[test]
    fn install_two_players_through_the_windows() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let vfs = std::sync::Arc::new(vfs);
        let mut gui = Gui::load(&vfs).unwrap();
        let broker = m2_net::mqtt::Broker::start("127.0.0.1:0").unwrap();
        let stun = m2_net::stun::StunServer::start("127.0.0.1:0").unwrap();
        let opts = |name: &str| NetOpts {
            room: "UITEST".into(),
            name: name.into(),
            brokers: vec![broker.addr().to_string()],
            stun: vec![stun.addr().to_string()],
            relay: None,
            listed: None,
            bind: "127.0.0.1:0".into(),
            fast: true,
            tick: std::time::Duration::from_millis(5),
            input_delay: 2,
            stall: std::time::Duration::from_secs(10),
        };
        let size = (1280, 720);
        let mut a = MpMenu::open(&mut gui, &vfs, size, opts("Alice")).unwrap();
        let mut b = MpMenu::open(&mut gui, &vfs, size, opts("Bob")).unwrap();
        // Alice: New server, the first mission, Create, a name, OK.
        click(&mut a, &mut gui, &vfs, "but_panel_server_create");
        assert!(a.create);
        click_row(&mut a, &mut gui, &vfs, "LIST_mp_mission", 0);
        click(&mut a, &mut gui, &vfs, "but_server_create");
        assert!(a.popup.is_some());
        a.text(&mut gui, &vfs, "\u{8}\u{8}\u{8}\u{8}\u{8}");
        click(&mut a, &mut gui, &vfs, "BUTTON_ok");
        assert_eq!(a.which, Which::Lobby);
        until(&mut [&mut a], &mut gui, &vfs, "the host's lobby", |m| m[0].which == Which::Fraction);
        // Bob sees the game, selects it and joins.
        until(&mut [&mut a, &mut b], &mut gui, &vfs, "the game listed", |m| !m[1].games.is_empty());
        assert_eq!(b.games[0].1.name, "Alice");
        click_row(&mut b, &mut gui, &vfs, "LIST_server", 0);
        click(&mut b, &mut gui, &vfs, "but_server_connect");
        until(&mut [&mut a, &mut b], &mut gui, &vfs, "Bob in the lobby", |m| m[1].which == Which::Fraction && m[0].net.as_ref().unwrap().setup.seats.len() == 2);
        // Chat in the game's lobby.
        b.text(&mut gui, &vfs, "hello\r");
        until(&mut [&mut a, &mut b], &mut gui, &vfs, "the chat line", |m| m[0].net.as_ref().unwrap().chat.iter().any(|(n, t)| n == "Bob" && t == "hello"));
        // Places: Alice took 1 on creating; Bob was given the next one.
        let setup = a.net.as_ref().unwrap().setup.clone();
        assert_eq!(setup.assignment(), [(0u8, 0u8), (1, 1)].into_iter().collect());
        // The host sees a kick button on Bob's row, Bob none (0x5ecbc0).
        let kick = |m: &MpMenu, n: u32| m.win.root.find(&format!("TMP_LIST_FRACTION{n}")).and_then(|t| t.find("but_kick_player")).is_some_and(|c| c.visible());
        a.refresh(&mut gui, &vfs);
        b.refresh(&mut gui, &vfs);
        assert!(!kick(&a, 1) && kick(&a, 2));
        assert!(!kick(&b, 1) && !kick(&b, 2));
        // The host steps the flag limit (0x5eaf70) with the counter's
        // increase button (its label does nothing); Bob's counter is
        // inactive and his setup follows the host's.
        let r = a.win.rect_of("COUNTER_flag_count").unwrap();
        let (x, y) = (r.x + r.w - r.h / 2, r.y + r.h / 2);
        assert_eq!(a.win.root.find("COUNTER_flag_count").map(|c| c.props.str("value")).as_deref(), Some("20"));
        a.input(&mut gui, &vfs, Input::Down { x: r.x + r.w / 2, y, button: MouseButton::Left });
        a.input(&mut gui, &vfs, Input::Up { x: r.x + r.w / 2, y, button: MouseButton::Left });
        assert_eq!(a.net.as_ref().unwrap().setup.flag_limit, 20);
        for i in [Input::Move { x, y }, Input::Down { x, y, button: MouseButton::Left }, Input::Up { x, y, button: MouseButton::Left }] {
            a.input(&mut gui, &vfs, i);
        }
        assert_eq!(a.net.as_ref().unwrap().setup.flag_limit, 21);
        until(&mut [&mut a, &mut b], &mut gui, &vfs, "Bob's flag limit", |m| m[1].net.as_ref().unwrap().setup.flag_limit == 21);
        b.refresh(&mut gui, &vfs);
        assert!(b.win.root.find("COUNTER_flag_count").is_some_and(|c| !c.active() && c.props.str("value") == "21"));
        // Start waits for Bob's Ready.
        assert!(a.win.root.find("but_start").is_some_and(|c| !c.active()));
        click(&mut b, &mut gui, &vfs, "but_ready");
        until(&mut [&mut a, &mut b], &mut gui, &vfs, "Bob ready", |m| m[0].net.as_ref().unwrap().setup.all_ready());
        assert!(a.win.root.find("but_start").is_some_and(|c| c.active()));
        click(&mut a, &mut gui, &vfs, "but_start");
        let acts = until(&mut [&mut a, &mut b], &mut gui, &vfs, "the launch", |m| m.iter().all(|m| matches!(m.net.as_ref().unwrap().phase, Phase::Load(_))));
        let _ = acts;
        let la = a.poll(&mut gui, &vfs);
        let lb = b.poll(&mut gui, &vfs);
        let (MpAct::Launch { setup: sa, seed, slot: s0 }, MpAct::Launch { setup: sb, seed: seed_b, slot: s1 }) = (la, lb) else { panic!("no launch") };
        assert_eq!((sa.map.as_str(), seed, s0, s1), (sb.map.as_str(), seed_b, Some(0), Some(1)));
        // Both load the mission and play.
        let mut na = a.take_net().unwrap();
        let mut nb = b.take_net().unwrap();
        let water = crate::mprun::water(&vfs, &sa.map).unwrap();
        // The network is polled while the missions load (on a busy machine a
        // load outlasts the peers' timeouts).
        let (mut wa, mut wb) = MpNet::polling_while(&mut [&mut na, &mut nb], || {
            (crate::mprun::load_world(vfs.clone(), &sa, seed, s0, water).unwrap(), crate::mprun::load_world(vfs.clone(), &sb, seed, s1, water).unwrap())
        });
        assert_ne!(wa.player, wb.player);
        na.loaded();
        nb.loaded();
        let (mut la, mut lb) = (None, None);
        let t = Instant::now();
        let mut sent = false;
        while la.is_none_or(|t| t < 300) || lb.is_none_or(|t| t < 300) {
            na.poll(Instant::now());
            nb.poll(Instant::now());
            if !sent && na.phase == Phase::Running {
                // Bob recruits nothing but places a flag; Alice upgrades.
                let mut bot = crate::mprun::Bot::new();
                for _ in 0..3 {
                    if let Some(c) = bot.think(&mut wb) {
                        nb.submit(c.encode());
                    }
                }
                sent = true;
            }
            crate::mprun::step(&mut na, &mut wa, &mut la, Some(300));
            crate::mprun::step(&mut nb, &mut wb, &mut lb, Some(300));
            assert!(t.elapsed().as_secs() < 120, "ticks {la:?} {lb:?} {:?} {:?} {:?} {:?}", na.phase, nb.phase, na.notes, nb.notes);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(wa.state_hash(), wb.state_hash());
        assert!(na.desyncs.is_empty() && nb.desyncs.is_empty());
        na.close();
        nb.close();
    }
}
