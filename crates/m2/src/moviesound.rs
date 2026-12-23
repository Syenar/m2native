//! A movie's sound track into the mixer. rk_theora.dll plays the Vorbis
//! track through a DirectSound buffer of 0.3 s (SoundBuffer8, 0x1000ec10)
//! at the `m2_audio/master` volume (Game::Ui::Video::Play, exe 0x6398f0).
//! Here the decoded samples are pushed into an m2-audio stream voice,
//! keeping about 0.3 s queued; the picture keeps its own clock [I: the
//! original slaves the picture to the sound position].

use m2_audio::engine::StreamId;
use m2_audio::stream::StreamWriter;
use m2_video::Player;

use crate::audio::Audio;

/// Seconds of sound kept queued ahead (the DirectSound buffer's length).
const AHEAD_S: f64 = 0.3;

/// The stream of one playing movie.
#[derive(Default)]
pub struct MovieSound {
    stream: Option<Stream>,
}

struct Stream {
    id: StreamId,
    writer: StreamWriter,
    rate: u32,
    channels: u16,
    /// The player it belongs to and the pass's samples read when last fed
    /// (a smaller count is a restart or another player).
    player: usize,
    read: u64,
}

impl MovieSound {
    /// Feed the sound of `player` (None: nothing plays; the stream ends).
    pub fn feed(&mut self, player: Option<&mut Player>, audio: Option<&Audio>) {
        let Some(audio) = audio else { return };
        let Some(p) = player else {
            self.close(audio);
            return;
        };
        let Some(info) = p.audio_info() else {
            self.close(audio);
            return;
        };
        let key = p as *const Player as usize;
        let same = self.stream.as_ref().is_some_and(|s| s.player == key && s.rate == info.sample_rate && s.channels == info.channels && p.audio_samples_read() >= s.read);
        if !same {
            self.close(audio);
            let mut opened = None;
            audio.engine(|e| {
                let v = e.master;
                opened = Some(e.open_stream(info.sample_rate, info.channels, v));
            });
            let Some((id, writer)) = opened else { return };
            self.stream = Some(Stream { id, writer, rate: info.sample_rate, channels: info.channels, player: key, read: p.audio_samples_read() });
        }
        let s = self.stream.as_mut().expect("opened");
        pump(p, &s.writer, (AHEAD_S * s.rate as f64) as usize);
        s.read = p.audio_samples_read();
    }

    /// End the stream (the movie closed or changed).
    pub fn close(&mut self, audio: &Audio) {
        if let Some(s) = self.stream.take() {
            s.writer.close();
            audio.engine(|e| e.close_stream(s.id));
        }
    }
}

/// Decode the player's sound into `w` until `want` frames are queued.
fn pump(p: &mut Player, w: &StreamWriter, want: usize) {
    let channels = p.audio_info().map_or(1, |a| a.channels.max(1)) as usize;
    let mut buf = vec![0i16; 2048 * channels];
    while w.queued_frames() < want {
        let n = p.read_audio(&mut buf);
        if n == 0 {
            break;
        }
        w.push(&buf[..n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use m2_audio::engine::Engine;
    use m2_audio::manager::SoundConfig;
    use m2_video::{Pacing, PlayerOptions};

    /// The campaign intro's sound track reaches the mixer.
    #[test]
    fn install_movie_sound_is_heard() {
        let Some(vfs) = m2_game::install::vfs() else { return };
        let data = vfs.read("video/m2_campaign01_intro_1024_theora.ogg").unwrap();
        let mut p = Player::open(data, PlayerOptions { looping: false, pacing: Pacing::Game, mute: false }).unwrap();
        p.play();
        let info = p.audio_info().expect("the intro has sound");
        let mut e = Engine::from_vfs(std::sync::Arc::new(vfs), SoundConfig::default());
        let (_id, w) = e.open_stream(info.sample_rate, info.channels, 1.0);
        let mut loud = 0;
        for _ in 0..100 {
            p.update(0.04);
            pump(&mut p, &w, (AHEAD_S * info.sample_rate as f64) as usize);
            let pcm = e.render_offline(1764);
            loud = loud.max(pcm.iter().map(|&v| (v as i32).abs()).max().unwrap_or(0));
        }
        assert!(loud > 500, "peak {loud}");
    }
}
