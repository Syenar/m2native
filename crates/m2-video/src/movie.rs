//! A movie file: the first Theora stream and the first Vorbis stream of an
//! Ogg file, decoded sequentially with keyframe seeking.

use crate::frame::{Rect, YuvFrame};
use crate::ogg::{Demux, StreamKind};
use crate::theora::{self, Decoder, FrameKind};
use crate::vorbis::{AudioInfo, VorbisDecoder};
use crate::VideoError;

/// What one call to [`Movie::next_frame`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameStep {
    /// Zero-based frame number (data packet index).
    pub index: u64,
    pub kind: FrameKind,
}

struct VideoTrack {
    stream: usize,
    info: theora::Info,
    comment: theora::Comment,
    first_data: usize,
    decoder: Decoder,
    /// Packet index of the next frame.
    next: usize,
    frame: YuvFrame,
    has_frame: bool,
    shown: Option<u64>,
}

struct AudioTrack {
    stream: usize,
    first_data: usize,
    decoder: VorbisDecoder,
    next: usize,
    /// Sample position of the next sample `read_audio` returns, when known.
    position: u64,
    /// Samples still to drop after a seek.
    discard: u64,
}

/// A movie held in memory.
pub struct Movie {
    data: Vec<u8>,
    demux: Demux,
    video: VideoTrack,
    audio: Option<AudioTrack>,
    scratch: Vec<u8>,
}

impl std::fmt::Debug for Movie {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Movie")
            .field("info", &self.video.info)
            .field("frames", &self.frame_count())
            .field("audio", &self.audio_info())
            .finish_non_exhaustive()
    }
}

impl Movie {
    /// Parses a whole file. The video stream must be present; sound is optional
    /// and is dropped (with the error kept in [`Movie::audio_error`]) if its
    /// headers are broken, as rk_theora then plays the movie silently.
    pub fn open(data: Vec<u8>) -> Result<Movie, VideoError> {
        let demux = Demux::scan(&data);
        let vs = demux.first(StreamKind::Theora).ok_or(VideoError::NoVideo)?;
        let mut scratch = Vec::new();
        let s = &demux.streams[vs];
        if s.packets.len() < 3 {
            return Err(VideoError::MissingHeaders);
        }
        let info = theora::parse_info(s.packet(&data, 0, &mut scratch))?;
        let comment = theora::parse_comment(s.packet(&data, 1, &mut scratch))?;
        let setup = theora::parse_setup(s.packet(&data, 2, &mut scratch))?;
        let video = VideoTrack {
            stream: vs,
            comment,
            first_data: 3,
            decoder: Decoder::new(info.clone(), setup),
            info,
            next: 3,
            frame: YuvFrame::default(),
            has_frame: false,
            shown: None,
        };
        let audio = demux.first(StreamKind::Vorbis).and_then(|i| {
            let s = &demux.streams[i];
            if s.packets.len() < 3 {
                return None;
            }
            let id = s.packet(&data, 0, &mut scratch).to_vec();
            let cm = s.packet(&data, 1, &mut scratch).to_vec();
            let st = s.packet(&data, 2, &mut scratch).to_vec();
            let decoder = VorbisDecoder::new(&id, &cm, &st).ok()?;
            Some(AudioTrack { stream: i, first_data: 3, decoder, next: 3, position: 0, discard: 0 })
        });
        Ok(Movie { data, demux, video, audio, scratch })
    }

    pub fn info(&self) -> &theora::Info {
        &self.video.info
    }

    pub fn comment(&self) -> &theora::Comment {
        &self.video.comment
    }

    pub fn demux(&self) -> &Demux {
        &self.demux
    }

    pub fn audio_info(&self) -> Option<AudioInfo> {
        self.audio.as_ref().map(|a| a.decoder.info())
    }

    pub fn audio_vendor(&self) -> Option<&str> {
        self.audio.as_ref().map(|a| a.decoder.vendor())
    }

    /// Number of frames (video data packets, duplicates included).
    pub fn frame_count(&self) -> u64 {
        (self.demux.streams[self.video.stream].packets.len() - self.video.first_data) as u64
    }

    pub fn frame_rate(&self) -> f64 {
        self.video.info.fps_num as f64 / self.video.info.fps_den as f64
    }

    /// Start time of a frame in seconds.
    pub fn frame_time(&self, index: u64) -> f64 {
        index as f64 * self.video.info.frame_duration()
    }

    /// Length of the video in seconds (end of the last frame).
    pub fn duration(&self) -> f64 {
        self.frame_time(self.frame_count())
    }

    /// Length of the sound in sample frames, from the last granule position.
    pub fn audio_samples(&self) -> Option<u64> {
        let a = self.audio.as_ref()?;
        self.demux.streams[a.stream].packets.iter().rev().find(|p| p.granule >= 0).map(|p| p.granule as u64)
    }

    /// The picture region inside the coded frame, rows counted from the top.
    pub fn picture_rect(&self) -> Rect {
        let i = &self.video.info;
        Rect { x: i.pic_x, y: i.pic_top(), width: i.pic_width, height: i.pic_height }
    }

    /// The region ffmpeg's decoder outputs: the picture if it is less than 16
    /// pixels smaller than the frame and anchored at the top left of the
    /// top-down frame (true for every shipped movie), else the whole frame.
    pub fn ffmpeg_rect(&self) -> Rect {
        let i = &self.video.info;
        let full = Rect { x: 0, y: 0, width: i.frame_width, height: i.frame_height };
        if i.pic_width + 16 > i.frame_width && i.pic_height + 16 > i.frame_height && i.pic_x == 0 && i.pic_top() == 0 {
            Rect { x: 0, y: 0, width: i.pic_width, height: i.pic_height }
        } else {
            full
        }
    }

    /// True if frame `index` is a keyframe.
    pub fn is_keyframe(&self, index: u64) -> bool {
        let s = &self.demux.streams[self.video.stream];
        let Some(p) = s.packets.get(self.video.first_data + index as usize) else { return false };
        if p.len == 0 {
            return false;
        }
        let mut scratch = Vec::new();
        s.packet(&self.data, self.video.first_data + index as usize, &mut scratch)[0] & 0xc0 == 0
    }

    /// Granule position of the page frame `index` ends, if it is the last
    /// packet on its page.
    pub fn frame_granule(&self, index: u64) -> Option<i64> {
        let p = self.demux.streams[self.video.stream].packets.get(self.video.first_data + index as usize)?;
        (p.granule >= 0).then_some(p.granule)
    }

    /// Index of the next frame [`Movie::next_frame`] decodes.
    pub fn position(&self) -> u64 {
        (self.video.next - self.video.first_data) as u64
    }

    /// The last decoded picture (whole coded frame, top-down).
    pub fn frame(&self) -> Option<&YuvFrame> {
        self.video.has_frame.then_some(&self.video.frame)
    }

    /// Frame number of [`Movie::frame`].
    pub fn frame_index(&self) -> Option<u64> {
        self.video.shown
    }

    /// Decodes the next frame. `Ok(None)` at the end of the stream. A broken
    /// packet gives an error, but the position still moves on and the
    /// previous picture stays, as in the game.
    pub fn next_frame(&mut self) -> Result<Option<FrameStep>, VideoError> {
        let v = &mut self.video;
        let s = &self.demux.streams[v.stream];
        if v.next >= s.packets.len() {
            return Ok(None);
        }
        let index = (v.next - v.first_data) as u64;
        let pkt = s.packet(&self.data, v.next, &mut self.scratch);
        v.next += 1;
        let kind = v.decoder.decode(pkt)?;
        if kind != FrameKind::Duplicate || !v.has_frame {
            v.has_frame = v.decoder.frame(&mut v.frame);
        }
        v.shown = Some(index);
        Ok(Some(FrameStep { index, kind }))
    }

    /// Goes back to the first frame (and the start of the sound).
    pub fn rewind(&mut self) {
        self.rewind_video(true);
        self.rewind_audio();
    }

    /// Goes back to the first video frame. With `reset` the reference frames and
    /// the current picture are dropped; without, they stay, as when rk_theora rewinds a looping movie without resetting its
    /// decoder.
    pub fn rewind_video(&mut self, reset: bool) {
        let v = &mut self.video;
        v.next = v.first_data;
        if reset {
            v.decoder.reset();
            v.has_frame = false;
            v.shown = None;
        }
    }

    /// Decodes up to frame `index`, starting at the keyframe before it, so
    /// that [`Movie::frame`] is that frame.
    pub fn seek_frame(&mut self, index: u64) -> Result<(), VideoError> {
        let n = self.frame_count();
        if index >= n {
            return Err(VideoError::FrameOutOfRange(index, n));
        }
        // Continue forward if that is no longer than starting over.
        let key = (0..=index).rev().find(|&k| self.is_keyframe(k)).unwrap_or(0);
        let here = self.position();
        if !(self.video.has_frame && here <= index && here > key) {
            let v = &mut self.video;
            v.decoder.reset();
            v.next = v.first_data + key as usize;
        }
        while self.position() <= index {
            // Keep going over broken packets; the picture stays as it was.
            let _ = self.next_frame();
        }
        Ok(())
    }

    /// Decodes the next audio packet into `out` (interleaved f32), applying
    /// pending seek discards. Returns false at the end of the sound.
    pub fn read_audio(&mut self, out: &mut Vec<f32>) -> Result<bool, VideoError> {
        let Some(a) = self.audio.as_mut() else { return Ok(false) };
        let s = &self.demux.streams[a.stream];
        loop {
            if a.next >= s.packets.len() {
                return Ok(false);
            }
            let p = s.packets[a.next];
            let pkt = s.packet(&self.data, a.next, &mut self.scratch);
            a.next += 1;
            let start = out.len();
            let n = a.decoder.decode(pkt, p.granule, p.eos, out)? as u64;
            if a.discard > 0 {
                let drop = a.discard.min(n);
                let ch = a.decoder.info().channels as usize;
                out.drain(start..start + drop as usize * ch);
                a.discard -= drop;
                a.position += n - drop;
                if n == drop {
                    continue;
                }
            } else {
                a.position += n;
            }
            return Ok(true);
        }
    }

    /// Sample position of the next sample [`Movie::read_audio`] gives.
    pub fn audio_position(&self) -> u64 {
        self.audio.as_ref().map_or(0, |a| a.position)
    }

    /// Restarts the sound at the beginning.
    pub fn rewind_audio(&mut self) {
        if let Some(a) = self.audio.as_mut() {
            a.decoder.restart();
            a.next = a.first_data;
            a.position = 0;
            a.discard = 0;
        }
    }

    /// Moves the sound to sample frame `sample`: decoding restarts at the
    /// last page that ends before it and the samples in between are dropped.
    pub fn seek_audio(&mut self, sample: u64) {
        let Some(a) = self.audio.as_mut() else { return };
        let s = &self.demux.streams[a.stream];
        a.decoder.restart();
        let from = (a.first_data..s.packets.len()).rev().find(|&i| s.packets[i].granule >= 0 && (s.packets[i].granule as u64) <= sample);
        match from {
            Some(k) => {
                // Packet k only primes the overlap; what follows starts at its granule.
                let mut sink = Vec::new();
                let pkt = s.packet(&self.data, k, &mut self.scratch);
                let p = s.packets[k];
                let _ = a.decoder.decode(pkt, p.granule, p.eos, &mut sink);
                a.next = k + 1;
                a.discard = sample - p.granule as u64;
                a.position = sample;
            }
            None => {
                a.next = a.first_data;
                a.position = sample;
                a.discard = sample;
            }
        }
    }

    /// Decodes the whole sound track from the start (interleaved f32).
    pub fn decode_all_audio(&mut self) -> Result<Vec<f32>, VideoError> {
        self.rewind_audio();
        let mut out = Vec::new();
        while self.read_audio(&mut out)? {}
        Ok(out)
    }
}
