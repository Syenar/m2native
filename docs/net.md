# Networking: `m2-net`

How m2native players find each other, reach each other and play in lockstep,
without servers of the project's own. The design is
[m2online](https://github.com/Syenar/m2online)'s, ported into the engine: no
Winsock hook, and instead of carrying the original game's LAN packets, the
links carry m2native's own messages.

```
 room code ──► MQTT topic + note key + packet tag     (room.rs)
     │
     ├─ notes on public MQTT brokers: who is in the room, at which addresses
     │                                                (board.rs, announce.rs, mqtt.rs)
     ├─ STUN: our public address                      (stun.rs)
     ├─ hole punching, or the optional UDP relay      (endpoint.rs, relay.rs)
     │
     └─ per player: an encrypted, authenticated link  (secure.rs, frame.rs)
        with a reliable ordered stream                (reliable.rs)
            └─ channel 0: endpoint control (hosted game info)
            └─ channel 1: lockstep session            (lockstep.rs)
            └─ channels 2-255: the application
```

The crate is sans-IO where it matters: `Relay`, `Reliable` and `Session` are
state machines fed with packets and the time; `Endpoint` owns one non-blocking
UDP socket and is polled from the game loop; MQTT runs on one thread per broker.
All integers on the wire are big-endian.

## Rooms

A room is a code the players share (`PUBLIC` when none is set). Codes are
case-insensitive: they are trimmed and upper-cased, as m2online's ini reader
does. Everything else follows from the code, with a prefix that is `m2online`
for m2online's boards and `m2native` for m2native's own (`Namespace`):

| Value | Derivation |
|---|---|
| MQTT topic | `<prefix>/v1/` + hex of the first 16 bytes of `sha256("<prefix>-topic:" + CODE)` |
| Note key | `sha256("<prefix>-key:" + CODE)`, for ChaCha20-Poly1305 |
| Packet tag ("secret") | first 4 bytes, big-endian, of `sha256("<prefix>-secret:" + CODE)` |
| Link key (pre-shared key of link handshakes) | `sha256("<prefix>-link:" + CODE)` |
| Relay room name | `CODE` (m2online) or `M2N-CODE` (m2native) |

The brokers see only the hashed topic and sealed notes. The packet tag marks
PUNCH and DIRECT packets so that strays from other rooms are dropped; what
DIRECT and relayed packets carry is encrypted per link (see "Security").

## Signalling: notes on public MQTT brokers

Each player connects to every broker (`broker.hivemq.com`, `broker.emqx.io`,
`test.mosquitto.org`, port 1883, plain TCP), with MQTT 3.1.1, a clean session,
keep-alive 60 s, client id `m2n-<random hex>`, and subscribes to the room topic
at QoS 0. Every 3 s it posts its **announce** there, sealed with the room key:

```
sealed   = nonce[12] || ChaCha20-Poly1305(key, nonce, announce)
announce = "M2A1" id:u64 vip:u8 public_ip[4] public_port:u16 lan_ip[4] lan_port:u16
           name_len:u8 name[name_len <= 32]
```

`id` is the player's 64-bit id, new each start (the hash of its signing key,
see "Security"). In m2native's own rooms the announce is followed by
`"SIG1" seq:u64 key[32] sig[64]`: the Ed25519 signature, by the key whose hash
is `id`, of `"m2native-announce:" || topic || announce || seq`. Notes without a
valid signature, or with a `seq` lower than the last one seen from that id, are
ignored, so a player in the room cannot move another player's address, and old
notes cannot be posted again (m2online's notes are unsigned and read as before). `vip` is the player's slot
address in the room, 1 to 250 (shown as `10.77.0.<vip>`): `id % 250 + 1` at
first; when two players claim the same one, the one with the higher id picks
another. A note that does not open with the room key is ignored. A broker
session that fails is retried after 3 s, doubling up to 60 s (reset after a
minute of good connection); one that received nothing for 90 s is reconnected.
Packets larger than 1 MiB end the session.

Players are forgotten 15 s after their last note or packet.

## Public addresses and paths

**STUN.** Binding requests (RFC 5389, XOR-MAPPED-ADDRESS, falling back to
MAPPED-ADDRESS) go to `stun.l.google.com:19302`, `stun1.l.google.com:19302` and
`stun.cloudflare.com:3478`, every 2 s until an answer comes, then every 25 s. If
two servers report different ports, the router maps ports per destination
(symmetric NAT) and direct paths may fail: the endpoint says so (`SymmetricNat`).

**Hole punching.** Every second each player sends a PUNCH to every other
player, at its known direct path, else at its public and LAN addresses. A
PUNCH is answered with a PUNCH_ACK; a PUNCH_ACK or any DIRECT packet from a
player proves a direct path, which counts for 6 s after its last packet.

**Relay.** With `relay = host:port` set, the relay assigns the slot addresses,
lists the room's players, and forwards packets for players without a direct
path (direct paths are still tried unless `p2p` is off). The client sends a
JOIN until it is welcomed, then a KEEPALIVE every second, and joins again if the
relay has been silent for 15 s. The relay (`m2relay`, or m2online's
`relay/relay.ts`) keeps at most 8 players per room, forgets a player after 20 s
without a packet (checked every 5 s), and answers STUN requests on its port.

| Packet | Bytes |
|---|---|
| JOIN c→r | `01 "M2O1" room:str8 name:str8 lan_ip[4] lan_port:u16` |
| WELCOME r→c | `02 vip:u8 token:u32 secret:u32 peers` |
| PEERS r→c | `03 peers` |
| KEEPALIVE c↔r | `04 token:u32` (the relay answers with a bare `04`) |
| ERROR r→c | `05 text` ("room full", "rejoin") |
| DATA_OUT c→r | `10 token:u32 dst_vip:u8 src_port:u16 dst_port:u16 payload` (dst 255: everyone) |
| DATA_IN r→c | `11 src_vip:u8 src_port:u16 dst_port:u16 payload` |
| PUNCH, PUNCH_ACK p→p | `20` / `21` then `secret:u32 src_vip:u8 dst_vip:u8` |
| DIRECT p→p | `30 secret:u32 src_vip:u8 src_port:u16 dst_port:u16 payload` |

`str8` is a length byte and at most 32 bytes of UTF-8; `peers` is a count byte
and per player `vip:u8 public_ip[4] public_port:u16 lan_ip[4] lan_port:u16
name:str8`. m2online fills the ports with the game's own UDP ports; m2native
uses `0x4D4E` for both and drops anything else.

## Links between players

Inside a DIRECT or relayed payload travels one **packet**:

```
"MN" kind:u8 src_id:u64 dst_id:u64 ...
  0x10 HELLO1  noise[48]                 (handshake; dst_id 0: "whoever is at this address")
  0x11 HELLO2  noise[48]                 (handshake answer)
  0x20 SEALED  counter:u64 ciphertext    (one body, ChaCha20-Poly1305, 16-byte tag)
```

and inside every SEALED packet one **body**:

```
kind:u8 ...
  1 DATA  ack:u32 sack:u32 seq:u32 frag:u16 nfrag:u16 bytes     (a chunk of the stream)
  2 ACK   ack:u32 n:u16 bitmap[n <= 512]
  3 PING  time_ms:u32 proto:u16 name:str8 key[32] sig[64]
  4 PONG  time_ms:u32 proto:u16 name:str8 key[32] sig[64]    (time_ms echoed)
  5 BYE                                                       (quitting: drop the link now)
```

Both ends are named by their player ids, so a packet meant for an earlier
holder of an address (a restarted game, a brief address clash) is never taken
for someone else's. Every tick each player sends to every room member it has a
path to: a PING if it has a link, else a HELLO1 (a new one each tick until a
HELLO2 answers). When two players start at once, the handshake started by the
lower id goes on. A link is **up** once a PING or PONG proving the other's id
arrived on it (then both ends know each other's id, name and protocol version
`proto`, currently 2; another version does not link). Links drop after 10 s
without a packet, or at once on BYE. How the keys and proofs work is under
"Security".

Each link carries one **reliable, ordered stream** of messages (up to 4 MiB).
Messages are cut into chunks of 1,100 bytes (a full frame stays under 1,200
bytes on the wire). The receiver acknowledges cumulatively (`ack` = the next
chunk it waits for) plus a bitmap of the chunks after it that arrived: 32 bits
in every DATA frame, the whole receive window (4,096 chunks) in an ACK frame.
The sender retransmits when a chunk was not acknowledged within the
retransmission timeout (RFC 6298: smoothed RTT plus four deviations, at least
100 ms, at most 3 s, doubling per retry up to 5 s), or as soon as a chunk sent
later has been acknowledged (RACK, RFC 8985). How many chunks are in flight
follows a congestion window (16 at the start, doubling per round trip, halved
on loss, 4 after a timeout, at most 512).

The first byte of every message is its **channel**: 0 is the endpoint's own
(today: the game a player hosts, `GameInfo`, which linked players see in
`Endpoint::games()` and the server browser as "hosting"), 1 the lockstep
session, 2 and up are free (`m2net room` chats on 2).

## The server browser

Every 10 s each player also posts a plain JSON **lobby note** on
`<prefix>/v1/lobby`, as m2online does:

```json
{"v":1,"id":"<16 hex>","name":"Sam","room":"PUBLIC","players":2,"ver":"0.1.0",
 "host":{"name":"Duel","map":"mp_01","players":1,"max":2,"pw":false},"t":1766400000}
```

In m2native's own lobby the note ends with `,"key":"<64 hex>","sig":"<128 hex>"}`:
the player's Ed25519 key and its signature of `"m2native-lobby:"` followed by
the note without those two fields. The lobby stays readable by anyone (it is a
public list, so it is signed, not encrypted), but `ServerBrowser` on the
m2native lobby (`Browser::signed`) takes only notes signed by the key of their
`id`, whose `t` is within 10 minutes of its clock and not older than the last
note of that player; a note seen before is not checked again. The browser keeps
at most 4,096 players. m2online's lobby is read unsigned, as its page does.

A room is listed (`room` set, `name` shown) only if the player chose so
(`listed`; by default only `PUBLIC` is), and only codes of 1 to 16 characters
`A-Z 0-9 _ -` are shown; otherwise `name` is empty and `room` null, and the
player only counts as "in a private room". `ServerBrowser` reads the lobby
topic like m2online's web page: notes older than 30 s drop out, rooms are sorted
by player count, then code. Join links are `m2native://join/ROOM` (handled by
`m2launch open-link`, see [distribution.md](distribution.md)).

## Lockstep sessions

Every player runs the same deterministic simulation (`m2-sim`'s fixed-step
tick) and only commands travel. The host (the player who created the game, as
in the original's LAN mode) orders them:

1. Players join in the **lobby** with HELLO (protocol version, name, password,
   build string). The host checks them and answers WELCOME (slot, tick length,
   input delay, player limit) or REJECT ("wrong password", "different game
   version", "the game is full", "the game has already started"), and sends the
   ROSTER to everyone. CUSTOM messages carry lobby chat and settings.
2. START sends the seed, the settings bytes (map, options) and the roster.
3. When a player takes sealed tick `T` to run, it sends its commands given
   since the last tick as its INPUT for tick `T + delay` (empty inputs too).
   The first `delay` ticks have no inputs.
4. The host **seals** tick `T` when its time has come (`start + T × tick`) and
   it has every active player's input for `T`, and sends the FRAME to everyone:
   per slot, the commands in the order given; and the players who are gone
   from this tick on (left, connection lost, or no input for `stall_timeout`,
   20 s by default). Every machine removes them at the same tick. After a stall
   the clock restarts instead of racing to catch up.
5. Players report a hash of their state after every `hash_every` ticks (HASH).
   The host compares each with its own, sends its own to all, and reports any
   mismatch to everyone (DESYNC), so every player learns which slots are out
   of step.

| Message | Sent | Body |
|---|---|---|
| HELLO `01` | to host | `"M2LS" version:u16 name password build` (strings: length byte + UTF-8) |
| WELCOME `02` | to player | `slot:u8 tick_ms:u16 delay:u16 max_players:u8` |
| REJECT `03` | to player | `reason` |
| ROSTER `04` | to all | `n:u8 (slot:u8 peer:u64 name)*` |
| START `05` | to all | `seed:u64 tick_ms:u16 delay:u16 settings_len:u32 settings roster` |
| INPUT `06` | to host | `tick:u32 n:u16 (len:u16 command)*` |
| FRAME `07` | to all | `tick:u32 n:u8 (slot:u8 m:u16 (len:u16 command)*)* left:u8 (slot:u8 reason)*` |
| HASH `08` | both ways | `tick:u32 hash:u64` |
| DESYNC `09` | to all | `tick:u32 n:u8 slot*` |
| LEAVE `0a` | both ways | `reason` (from the host: you were removed, or the game ended) |
| CUSTOM `0b` | both ways | `from_slot:u8 len:u32 data` (relayed by the host) |
| SYNCWAIT `0c` | to all | `tick:u32` (the host holds the game for a sync restore) |
| RESTORE `0d` | to all | `tick:u32 total:u32 offset:u32 len:u32 data` (the host's state, 256 KB parts) |
| RESTORED `0e` | to host | `tick:u32` (the restored state is loaded) |

6. **Sync restore** (after the original's GameStateConfirmSyncRestore, below).
   On a desync the host may hold the game (`hold_for_restore`): it seals no
   more ticks and sends SYNCWAIT with the last sealed tick `S`. It runs to
   `S`, sends its state (`send_restore`: RESTORE parts; hashes forgotten); each
   player drops its frames after `S`, loads the state and answers RESTORED
   (`restored`); when every active player has, the host seals `S+1` on at the
   normal pace, inputs for `S+1..=S+delay` that never came counting as empty
   (SessionEvent::Resumed). `m2` sends the world save (`World::state`,
   zlib-compressed, ~1.8 MB raw on mp_01) and every machine, the host too,
   loads those same bytes.

The defaults are a 50 ms tick and an input delay of 4 ticks (200 ms, which
covers the round trip to the host); the host's choice reaches every player.

**Plugging in the simulation.** Implement `m2_net::Simulation` for the world:
`run_tick(&Frame)` removes the players in `frame.left`, applies
`frame.inputs` in slot order, then steps one fixed tick; `state_hash()` hashes
the state with `StateHasher` (FNV-1a over little-endian values, floats by their
bit patterns, so equal states hash equal on every platform). Each frame of the
game loop: `session.pump(&mut endpoint, now)`, `session.submit(command)` for the
player's orders, and `lockstep::run_ready(&mut session, &mut world, hash_every)`.
`m2_net::mem::MemNet` runs sessions without sockets for simulation tests.

## Playing from the game

`m2` drives all of this from the game's own multiplayer windows
(crates/m2/src/mpnet.rs, mpmenu.rs, mprun.rs, world/mp.rs). Evidence: REA
batch decompiles `ev_d7dc666b7472a6d4716b8932452beee062b8444ac939be673628c66488d7d168`
(0x5f0540, 0x61eb70, 0x627f40, 0x726c70, 0x5cb380, 0x623090, 0x5ee300,
0x62e980) and `ev_9ff098b07f5a9bc750c7f00f472c2f64a4e8159df6f21788250ba6c49317f567`
(0x5edb90, 0x6568b0, 0x5c1550, 0x5ee5d0, 0x5e8620); `read_bytes` 0x9b40e0
`ev_29cb95e8275b3f9b369ce0b4b1f707197731bfc9c9d46bf7ed2b45c2fb74909b`.

**The windows** (layouts as the install ships them; a `menu_multiplayer.xml`
that m2online generated into `resource.mod` is skipped for the pak's own):

* MENU_MAIN `OpenMultiplayerMenuAction` → MENU_MULTIPLAYER. Its LAN and
  Internet buttons (`StartLANAction`, `StartGameSpyAction`) both join the room
  of `m2native.ini` [I: LAN broadcast and GameSpy have no counterpart].
* MPLAYER_LOBBY_NEW [O, layout]: the server list (`LIST_server`, rows
  TMP_LIST_SERVER: name, mission, ping, players, private icon) is the room's
  hosted games; `LobbyCreateModeAction` shows `LIST_mp_mission` (the 12
  `map/multiplayer_missions`, title `#mp_XX_name`, type `#mp_XX_players`,
  places); `LIST_players` everyone in the room; the chat is the room chat
  (channel 2, as `m2net room`). `JoinSessionAction` joins (a private game asks
  its password in SERVER_NAME_POPUP); `CreateSessionAction` opens
  SERVER_NAME_POPUP and `Server_CreateSessionAction` hosts.
* MULT_FRACTION_NEW [O, 0x5edb90 / 0x5ee5d0]: up to four places, the
  mission's human kingdoms in file order, each with its colour; markers
  TMP_FRACTION_PLACE1-4 on the minimap at `pos × (panel − 50) + 10`
  (`pos` [I]: the place's castle on the minimap); `FractionItemClickAction`
  takes a free place; clients press Ready, the host's Start needs every client
  ready (`#uiStartMissionMP_inactivehint`); with places left empty the host is
  asked `#uiBotMissionStart` first (0x5f0540) — empty places stay idle
  kingdoms. Chat lines, the flag limit (COUNTER_flag_count, 20 =
  0x9b40e0 [O]) and "hide zero-reward flags" are shown.

**The lobby protocol** rides on session CUSTOM data: tag `0x4c` then a
postcard `Msg` — `Setup` (host → all: map, title, places, flag limit, seats
`{slot, name, place, ready, race, loaded}`, launch seed), `Pick(place)`,
`Ready(bool)`, `Race`, `Chat{team,text}`, `Loaded`. The host owns the setup
and resends it after every change; its GameInfo (name, map, players/places,
password) is withdrawn once the game is launched. Start sets the launch
seed; every machine loads the mission ("Waiting for rival Kings",
`#uiLoadWait4Players`) and sends `Loaded`; when all have, the host starts the
session (START carries the setup). A thread keeps polling the network while
the mission loads and its scene is uploaded to the GPU (`MpNet::polling_while`): a load lasts many seconds on a
busy machine, and unpolled, each side's silence outlasted the member and link
timeouts, so the players dropped each other before the start. The build string is `m2native <version>
state <STATE_VERSION>`.

**The game.** `World::start_mp` maps slots to places; World.player is the
local kingdom (view, HUD, victory: each machine shows its own aftermath),
while script `player` references stay the mission's first place. Each
frame's commands run as the slot's kingdom (`command_as`): commands on
another kingdom's guilds, buildings, flags or spells are dropped, as are
Pause, Speed and CloseMessage (no pause in MP: 0x5cb380, BUT_pause_big hidden
0x627f40). A kingdom holds at most `flag_limit` flags (0x6560e0; the HUD's
`LABEL_flags_counter` shows the count, 0x623090). Every kingdom starts with
10000 gold (0x9b40e4 via Kingdom::Load 0x6568b0). A player who leaves or
stalls is in `frame.left`: their kingdom stays and idles. Hashes go every 20
ticks; a DESYNC shows `#uiOutOfSync` (0x726c70) once. MENU_INGAME in MP: Save
and Load off, Restart hidden, "back to server select" shown (0x61eb70);
the aftermath has no Replay (0x62e980). Leaving goes back to the room.

**After a drop, a desync, or the host leaving: what the original does.**
[O, REA static on Majesty2.exe and Multiplayer.dll]
* The network state tree (built in 0x40afe0, the only caller of the
  ConfirmSyncRestore state ctor 0x726c30, ev_090bc323…) is SyncRandom_Net →
  LoadLevel_Net → WaitClients_Net → Level_Net; Level_Net and WaitClients
  go to UnloadLevel on `evRestoreSync` (0x6ad068), UnloadLevel to
  ConfirmSyncRestore, and that back to SyncRandom_Net on
  `evStartMultiplayerGame`. No state lets a player join a running game: **no
  hot-join and no reconnect** — a player who drops is gone (chat line
  `#uiMultDisconected`, 0x46ab90/0x5c1550) and the game goes on.
* **Desync.** Clients send message 0x16 with their tick and a state CRC every
  30 ticks (Multiplayer.dll 0x10007bb0); the server compares (0x10009730) and
  on a mismatch (0x10009220) raises the restore everywhere, itself included
  (client case 0x16 in 0x10008840 → event 0x6c56b6 with isHost = client id 0;
  exe 0x403160 maps it to `evRestoreSync`). UnloadLevel calls
  Game::Multiplayer::ResetBeforeRestoreSync. The dialog 0x7276f0 (called only
  from the state's handler 0x727600, ev_f3c167d7…; texts ev_f6fc0e4e…) is
  SYSTEM_MSG titled `#sg01_GenericName`: the host reads
  `#uiSyncContinueMessage` with Yes/No and Yes counting down `#uiStdYes (N)`
  from 15 s, chosen at 0 ("Autoselection: Yes"); a client reads
  `#uiSyncWaitingMessage` with `#uiStdCancel (N)` from 60 s, usable while more
  than 15 s remain, and leaves at 0 (ConfirmSyncRestoreClientCancel, 0x726e20).
  The answer goes to the server (ReplyToServer 0x26, 1/0: 0x726710/0x726720);
  its MT_SYNCREQUIRED (0x1000ee80 → 0x6c568f, 0x727460) restarts the game from
  the host's data (StartMultiplayerGame, SyncRestoreSceneLoad) or, on No,
  sends clients to the main menu with `#uiServerDisconnect` and the host back.
* **The host leaving: no migration.** The waiting window 0x5f3f10 gives up
  after 30 s of silence from the server (event 0x6c569b,
  `#uiServerDisconnect`, main menu); the lobby (0x5e8a60 on 0x6c56bb) says the
  same.

`m2` matches this: no hot-join, reconnect or host migration; the host gets the
sync-restore question on the first desync (src/syncdlg.rs, same window, texts,
countdowns and autoselection) while the game waits; Yes restores every machine
in place from the host's state (the scene stays loaded, the world is replaced
[I: the original reloads the level]); No ends the game (clients get
`#uiServerDisconnect` and the main menu, the host goes back to the room); a
client whose wait runs out leaves. When the host leaves, clients see
`#uiServerDisconnect` and go to the main menu once it is closed.

**Saves.** The original has no multiplayer save (0x61eb70 disables both
buttons) and neither has `m2`'s menu; the world state does carry the MP
state (STATE_VERSION 13), and a saved MP world loaded again runs on with the
same hashes (tests).

**Headless players.** `m2 --headless --mp host|join [--map mp_02]
[--players N] [--seconds S] [--leave-at T | --crash-at T] [--save-at T]
[--desync-at T] [--sync-restore yes|no] [--room R --name N --brokers A,B --stun A,B --relay H:P
--bind ADDR --net-fast --tick-ms MS --stall-secs S]` goes through the same
lobby and plays with a small bot (recruit, buy buildings around the castle,
upgrade, explore flags), printing `tick N hash H` every 200 ticks.
`m2 --shot out.png --mp host --menu MPLAYER_LOBBY_NEW|MULT_FRACTION_NEW
[--map mp_04]` draws the windows.

## Security

**Identity.** Each start, every endpoint makes an Ed25519 key (`ed25519-dalek`);
its player id is the first 8 bytes, big-endian, of
`sha256("m2native-id:" || public key)`. Ids are thus self-certifying: whoever
proves the key behind an id is that player. The same key signs announces and
lobby notes.

**Handshake.** A link starts with `Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s`
(the `snow` crate; prologue `m2native link v2`, pre-shared key the room's link
key): HELLO1 carries the initiator's fresh X25519 key, HELLO2 the responder's.
Only someone who knows the room code completes one, and each link gets keys of
its own from the two fresh keys (forward secrecy: recording the traffic and
learning the room code later does not open it). A copy of a HELLO1 (UDP may
deliver one twice) gets the same HELLO2 again, not a new session.

**Proof of identity.** Over the new keys, PING and PONG carry the sender's key
and its signature of `"m2native-auth/2:" || handshake hash || sender id ||
receiver id`. The receiver checks that the key hashes to the sender id and the
signature holds; only then is the link up, and only then is data taken. The
handshake hash ties the proof to this one link and the two ids keep it from
being reflected or used toward someone else. A player who knows the room code
can therefore talk to everyone in the room as itself, but cannot pose as
another player: a handshake under someone else's id never comes up, and an
established link is replaced by a newer handshake with the same id only once
the newcomer proves that id (a player who restarted its side of the link).

**Packets.** Every body is ChaCha20-Poly1305 under the link's key for its
direction, with the 64-bit counter of the SEALED header as nonce (Noise's
stateless transport). The receiver keeps a sliding window of 1,024 counters:
packets may come out of order, but each is taken at most once, and older ones
not at all. A packet that does not decrypt is dropped silently; one that
decrypts but does not parse drops the link (only the other player could have
sent it). A sealed DATA chunk still fits 1,200 bytes on the wire. The relay
forwards ciphertext only. Lockstep is untouched: the same messages arrive in
the same order, only their transport changed.

**Limits** (`limit.rs`, `Config::limits`; the relay has `RelayLimits`):

| What | Limit |
|---|---|
| Datagram size | over 1,472 bytes: dropped before parsing (endpoint and relay) |
| Packets per source (an address, or a slot behind the relay) | 8,000/s, bursts of 16,000; over it: dropped before decryption, so a fast sender's packets are simply resent later and the stream, and lockstep, are unchanged |
| Flooding | a source dropping more than its per-second budget within one second has its links dropped ("flooding") and is not linked again for 30 s |
| Handshake messages | 20/s per source (bursts of 40), 200/s in all (each costs a Diffie-Hellman) |
| STUN answers | only from the STUN servers asked |
| Relay | 8,000 packets/s and 5 JOINs/s per address; at most 4,096 players in all ("relay full") |
| Lockstep host | commands over 64 KiB for one tick: the player is removed (at a sealed tick, on every machine alike); lobby CUSTOM messages over 256 KiB/s (bursts of 4 MiB, each counting at least 256 bytes): removed; HASH only for sealed, remembered ticks |
| Already there | MQTT packets over 1 MiB end the broker session; 4,096 unread notes per board; reliable messages up to 4 MiB, 4,096-chunk receive window; 1,024 commands per tick, 1 MiB per CUSTOM |

**What it does not do.** With no server there is no authority to vouch for a
key: anyone who knows a room code (everyone, for PUBLIC) can join that room,
read the room's notes and talk to its players under an id of its own, and the
first message of a handshake is only as secret as the room code. The traffic
to the MQTT brokers is plain TCP (as m2online's): the brokers and the network
see who posts when, the sealed notes and the signed lobby notes. IPv4 only.

## Compatibility with m2online

| Part | Same as m2online? | Notes |
|---|---|---|
| MQTT packets (CONNECT, SUBSCRIBE, PUBLISH, framing) | byte for byte | |
| Room topic, note key, packet tag | with `Namespace::M2Online`, bit for bit | m2native's own boards use the prefix `m2native` by default |
| Announce notes and their sealing | byte for byte | names cut at 32 bytes on a character boundary (m2online cuts mid-character; both decode either) |
| Lobby notes and the browser's rules | same JSON and validation | `ServerBrowser` reads either namespace |
| STUN | same requests and parsing | |
| Relay protocol | byte for byte | `m2relay` can replace `relay.ts`; one relay serves m2online and m2native players, whose rooms never meet (`M2N-` names) |
| PUNCH, PUNCH_ACK, DIRECT | byte for byte | |
| What the links carry | **no** | m2online carries the original game's LAN packets in the clear; m2native its own encrypted packets (ports `0x4D4E`), so the two games never play each other, and separate namespaces keep them from meeting |
| Signed announces and lobby notes | m2native's namespace only | the signature follows the m2online layout (after the name; extra JSON fields), so m2online's readers still parse them |
| Timings (3 s notes, 10 s lobby, 1 s punch, 6 s direct, 15 s forget, STUN 2 s/25 s, relay 1 s/15 s) | same | `Timing` can change them (tests run faster) |

This was checked against m2online's own code: unmodified copies of its
`hook/src/signal.rs` and `hook/src/proto.rs`, built next to `m2-net` in a
scratch harness, agreed on 62 checks (topics, secrets, notes sealed by either
side opened by the other, announces, lobby notes, MQTT, STUN, relay packets).
Vectors from that run are in `room.rs`'s tests; the byte layouts of MQTT,
relay and STUN packets are in the tests of `mqtt.rs`, `relay.rs` and `stun.rs`.
With `m2net room CODE --m2online`, the players of an m2online room are listed.

## Programs

```
m2net stun [HOST:PORT...]          public address, and whether the router keeps ports
m2net browse [--watch] [--m2online] the server browser
m2net room CODE [--name N] [--relay HOST:PORT] [--no-p2p]   join a room and chat
m2net relay [--port N]             a relay
m2net broker [--port N]            a small MQTT broker, for a LAN without internet
m2relay [--port 27777] [--bind ADDR]   the relay (port also from M2RELAY_PORT or M2ONLINE_PORT)
```

## Tests

Nothing leaves 127.0.0.1: the tests start a local MQTT broker
(`mqtt::Broker`), STUN server (`stun::StunServer`) and relay
(`relay::RelayServer`).

* Unit tests: packet layouts, m2online vectors, the relay state machine and
  its limits, the reliable stream over a simulated channel with loss,
  duplicates and reordering, the session frame codec; handshakes only between
  equal room keys, forged, replayed, reflected and out-of-order packets, the
  replay window, identity proofs; signed announces (every flipped byte
  refused) and lobby notes (tampered, foreign id, stale, replayed); the token
  buckets.
* `tests/endpoint_local.rs`: three players find each other through two brokers
  and STUN and exchange 210 messages up to 20 KB in order, while players in
  another room and another namespace see nobody; an address clash is settled;
  players talk through the relay with p2p off and punch through with it on; a
  full relay room; a relay that drops 25 % of what it forwards; hosted games in
  the room and the server browser; BYE; a lockstep game of three players over
  real links, with one leaving; a desync mended by a sync restore over the
  encrypted links. A meddling relay that records every packet it forwards,
  delivers each twice and a damaged copy: every message arrives once and in
  order, and no recorded packet holds the messages or the names. A
  hand-driven room member ("Eve") completes a handshake under another
  player's id and cannot take over its link, links as herself, then floods
  and has her link dropped while the others go on.
* `tests/lockstep_mem.rs`: four players run 300 ticks of random commands to the
  same state; a desync is reported to everyone; leaves and stalls are applied
  at the same tick everywhere; admission rules; lobby chat, kick and
  disconnects; the host leaving; no catch-up burst after a slow start; a
  desync mended by a sync restore, everyone in step 100+ ticks later; a lobby
  chat flood and an oversized input remove the sender (the latter at the same
  tick on every machine).
* `tests/cli.rs`: `m2relay`, `m2net stun` and two `m2net room` chatting.
* `crates/m2/tests/mp_local.rs` (install): three `m2 --headless --mp`
  processes on mp_02 over a local broker and STUN for three game minutes
  (3600 ticks); one drops out without a word at tick 1200, the other two go on
  with identical hashes at every 200 ticks; one saves and loads the world at
  tick 1600 and the loaded copy runs to the same final hash. A second test
  changes one machine's state and sees DESYNC on both; two more do the same
  with `--sync-restore yes` (the host holds, both reload the host's state,
  then run to tick 800 with identical hashes) and `no` (the game ends for the
  client).
* `mpmenu` test (install): two players click through MPLAYER_LOBBY_NEW,
  SERVER_NAME_POPUP and MULT_FRACTION_NEW (create, join from the list, chat,
  Ready, Start), load mp_01 and play 300 ticks to the same hash.
  `world::tests::install_mp_commands_and_limits`: ownership, no pause, the
  flag limit, a leaver, MP save/load.

## Not done yet

* **Hot-join, reconnect, host migration**: not in the original either (above);
  the sync restore could carry a joining player's state if ever wanted.
* **No authority for keys** (see "Security"): room codes are the only shared
  secret, ids are per start, and broker traffic is plain TCP (TLS to the
  brokers on port 8883 would hide it from the network, at the cost of a TLS
  library in the game).
* IPv4 only (as m2online).
* From the game: races (SelectRaceMonster, Monster Kingdom edition only) are
  carried in the lobby but not applied; BUTTON_sendTEAM is team chat, and no
  alliance setting was found. The host steps the flag-limit counter
  (COUNTER_flag_count, 15..30; 0x5eaf70 parses its text into 0x9b40e0 on
  the host [O]); LABEL_flag_count keeps its layout caption. The
  in-game chat panel, the waiting window with the host's kick, the lobby
  kick and the end-screen statistics are in (docs/hud.md "Multiplayer in
  the game").
