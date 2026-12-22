//! Playback of one movie with the timing rules of rk_theora.dll.
//!
//! rk_theora's track (vtable 0x10048a6c) decodes at most one packet per draw
//! call (0x10012230), and only when `frame_duration + clock` has reached the
//! end time of the last decoded frame (0x10012190). The clock is the sound
//! position, or a millisecond timer for silent movies. Frame 0 is decoded when
//! the track is created but never shown; frame j (j >= 1) is shown from
//! `(j-1)/fps` until `j/fps`. A rewind for looping does not reset the
//! decoder: the three header packets are fed again and each costs one draw
//! (showing the last frame), then frame 0 of the new pass is shown for one draw.
//! [`Pacing::Game`] reproduces this; [`Pacing::Exact`] shows frame
//! `floor(clock * fps)` instead.

use crate::frame::YuvFrame;
use crate::movie::Movie;
use crate::vorbis::{sample_to_i16, AudioInfo};
use crate::VideoError;

/// Track state, numbered as rk_theora's (track +0x24).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayState {
    Playing = 1,
    Stopped = 2,
    Finished = 3,
    Error = 4,
}

/// How frames follow the clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Pacing {
    /// As rk_theora: one packet per draw at most, one frame ahead, frame 0
    /// skipped, header steps on a loop.
    #[default]
    Game,
    /// The frame whose time span holds the clock, decoding as many as needed.
    Exact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayerOptions {
    pub looping: bool,
    pub pacing: Pacing,
    /// Ignore the sound (rk_theora create flag 2).
    pub mute: bool,
}

/// What one [`Player::update`] call did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Update {
    /// The picture changed.
    pub new_picture: bool,
    /// The movie reached its end in this call.
    pub finished: bool,
    /// A looping movie started over (the clock went back to zero).
    pub restarted: bool,
}

/// A movie being played.
pub struct Player {
    movie: Movie,
    opts: PlayerOptions,
    state: PlayState,
    /// Not played yet since creation (+0x501).
    fresh: bool,
    clock: f64,
    /// End time of the last decoded packet relative to the current pass (+0x510).
    last_end: f64,
    /// Frames decoded in the current pass.
    pass_frames: u64,
    /// Header packets still to step over after a rewind.
    header_steps: u32,
    shown: Option<u64>,
    audio: Vec<f32>,
    audio_read: usize,
    audio_done: bool,
    audio_played: u64,
    errors: u64,
}

impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Player").field("state", &self.state).field("clock", &self.clock).field("shown", &self.shown).finish_non_exhaustive()
    }
}

impl Player {
    /// Opens a movie as rk_theora's create (0x10010ae0) does: frame 0 is
    /// decoded right away and the track waits in [`PlayState::Stopped`].
    pub fn new(movie: Movie, opts: PlayerOptions) -> Player {
        let mut p = Player {
            movie,
            opts,
            state: PlayState::Stopped,
            fresh: true,
            clock: 0.0,
            last_end: 0.0,
            pass_frames: 0,
            header_steps: 0,
            shown: None,
            audio: Vec::new(),
            audio_read: 0,
            audio_done: opts.mute,
            audio_played: 0,
            errors: 0,
        };
        if opts.mute || p.movie.audio_info().is_none() {
            p.audio_done = true;
        }
        if opts.pacing == Pacing::Game {
            p.step();
        }
        p
    }

    /// Opens a movie from its bytes.
    pub fn open(data: Vec<u8>, opts: PlayerOptions) -> Result<Player, VideoError> {
        Ok(Player::new(Movie::open(data)?, opts))
    }

    pub fn movie(&self) -> &Movie {
        &self.movie
    }

    pub fn state(&self) -> PlayState {
        self.state
    }

    pub fn options(&self) -> PlayerOptions {
        self.opts
    }

    pub fn set_looping(&mut self, looping: bool) {
        self.opts.looping = looping;
    }

    /// Media time of the current pass in seconds.
    pub fn clock(&self) -> f64 {
        self.clock
    }

    /// Replaces the clock, e.g. with the position of the sound actually heard.
    pub fn set_clock(&mut self, seconds: f64) {
        self.clock = seconds;
    }

    /// Packets that failed to decode so far.
    pub fn errors(&self) -> u64 {
        self.errors
    }

    /// Starts playing, or starts over from the beginning (0x100118e0).
    pub fn play(&mut self) {
        if !self.fresh {
            match self.opts.pacing {
                Pacing::Game => {
                    // The decoder keeps its state; headers come round again.
                    self.movie.rewind_video(false);
                    self.header_steps = 3;
                }
                Pacing::Exact => self.movie.rewind_video(true),
            }
            self.movie.rewind_audio();
            self.last_end = 0.0;
            self.pass_frames = 0;
            self.audio.clear();
            self.audio_read = 0;
            self.audio_done = self.opts.mute || self.movie.audio_info().is_none();
        }
        self.fresh = false;
        self.clock = 0.0;
        self.audio_played = 0;
        self.state = PlayState::Playing;
    }

    /// Pauses (0x10011a70); [`Player::resume`] continues.
    pub fn stop(&mut self) {
        if self.state == PlayState::Playing {
            self.state = PlayState::Stopped;
        }
    }

    pub fn resume(&mut self) {
        if self.state == PlayState::Stopped && !self.fresh {
            self.state = PlayState::Playing;
        }
    }

    /// Decodes one packet (0x10011f10). Returns false at the end of the stream.
    fn step(&mut self) -> bool {
        if self.header_steps > 0 {
            self.header_steps -= 1;
            return true;
        }
        match self.movie.next_frame() {
            Ok(Some(_)) => {}
            Ok(None) => return false,
            Err(_) => self.errors += 1,
        }
        self.pass_frames += 1;
        self.last_end = self.pass_frames as f64 * self.movie.info().frame_duration();
        true
    }

    /// One draw: advances the clock by `dt` seconds and decodes what is due.
    /// Call once per rendered frame while the movie is visible.
    pub fn update(&mut self, dt: f64) -> Update {
        let mut u = Update::default();
        if self.state == PlayState::Finished && self.opts.looping {
            // Game::Ui::Video::update (0x639ed0) restarts a looping movie.
            self.play();
            u.restarted = true;
        }
        if self.state != PlayState::Playing {
            return u;
        }
        self.clock += dt;
        let before = (self.movie.frame_index(), self.movie.position());
        match self.opts.pacing {
            Pacing::Game => {
                let fd = self.movie.info().frame_duration();
                if fd + self.clock >= self.last_end {
                    if !self.step() {
                        self.state = PlayState::Finished;
                        u.finished = true;
                    }
                    self.shown = self.movie.frame_index();
                }
            }
            Pacing::Exact => {
                let want = (self.clock * self.movie.frame_rate()).floor().max(0.0) as u64;
                let n = self.movie.frame_count();
                if want >= n {
                    self.state = PlayState::Finished;
                    u.finished = true;
                } else if self.shown != Some(want) {
                    if self.movie.seek_frame(want).is_err() {
                        self.errors += 1;
                    }
                    self.shown = Some(want);
                }
            }
        }
        u.new_picture = (self.movie.frame_index(), self.movie.position()) != before && self.shown.is_some();
        u
    }

    /// Frame number of the picture on screen, if any.
    pub fn shown_frame(&self) -> Option<u64> {
        self.shown
    }

    /// The picture to draw: the whole coded frame, top-down.
    pub fn picture(&self) -> Option<&YuvFrame> {
        self.shown?;
        self.movie.frame()
    }

    /// Sound format, unless the movie is silent or muted.
    pub fn audio_info(&self) -> Option<AudioInfo> {
        if self.opts.mute {
            None
        } else {
            self.movie.audio_info()
        }
    }

    /// Pulls interleaved 16-bit samples for a mixer (game rounding). Gives
    /// nothing unless playing; returns the number of values written, which
    /// is short only at the end of the sound.
    pub fn read_audio(&mut self, out: &mut [i16]) -> usize {
        if self.state != PlayState::Playing {
            return 0;
        }
        let mut n = 0;
        while n < out.len() {
            if self.audio_read == self.audio.len() {
                if self.audio_done {
                    break;
                }
                self.audio.clear();
                self.audio_read = 0;
                match self.movie.read_audio(&mut self.audio) {
                    Ok(true) => continue,
                    Ok(false) => self.audio_done = true,
                    Err(_) => {
                        self.errors += 1;
                        continue;
                    }
                }
                continue;
            }
            let k = (out.len() - n).min(self.audio.len() - self.audio_read);
            for (o, &v) in out[n..n + k].iter_mut().zip(&self.audio[self.audio_read..self.audio_read + k]) {
                *o = sample_to_i16(v);
            }
            n += k;
            self.audio_read += k;
        }
        if let Some(a) = self.movie.audio_info() {
            self.audio_played += (n / a.channels as usize) as u64;
        }
        n
    }

    /// Sample frames handed out by [`Player::read_audio`] in this pass.
    pub fn audio_samples_read(&self) -> u64 {
        self.audio_played
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_are_numbered_like_rk_theora() {
        assert_eq!([PlayState::Playing as i32, PlayState::Stopped as i32, PlayState::Finished as i32, PlayState::Error as i32], [1, 2, 3, 4]);
    }
}
