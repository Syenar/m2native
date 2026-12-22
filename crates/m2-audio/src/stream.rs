//! Streaming PCM sources: MP3 music decoded as it plays (what mss.dll does
//! with `AIL_open_stream`), and a push queue for PCM produced elsewhere,
//! such as the Vorbis track of a movie (video.dll feeds Miles through the
//! provider's buffer-queue sample, mss.dll 0x10002710).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{Decoder, DecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::sound::f32_to_i16;
use crate::AudioError;

/// A source of interleaved 16-bit frames that arrive over time.
pub trait PcmStream: Send {
    fn rate(&self) -> u32;
    fn channels(&self) -> u16;
    /// Append up to `frames` frames to `out`; returns how many were added.
    /// Zero with [`PcmStream::ended`] false means "nothing yet" (a starved
    /// live stream).
    fn fill(&mut self, out: &mut Vec<i16>, frames: usize) -> usize;
    /// No more data will come.
    fn ended(&self) -> bool;
    /// Start over, for looping. False when the source cannot.
    fn rewind(&mut self) -> bool;
}

/// An MP3 file decoded incrementally.
pub struct Mp3Stream {
    data: Arc<Vec<u8>>,
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    track: u32,
    rate: u32,
    channels: u16,
    pending: VecDeque<i16>,
    ended: bool,
    buf: Option<SampleBuffer<f32>>,
}

fn open(data: &Arc<Vec<u8>>) -> Result<(Box<dyn FormatReader>, Box<dyn Decoder>, u32, u32, u16), AudioError> {
    let err = |e: SymError| AudioError::Format(format!("mp3: {e}"));
    let cursor = std::io::Cursor::new(data.as_ref().clone());
    let mss = MediaSourceStream::new(Box::new(cursor), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("mp3");
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions { enable_gapless: false, ..Default::default() }, &MetadataOptions::default())
        .map_err(err)?;
    let format = probed.format;
    let track = format.default_track().ok_or_else(|| AudioError::Format("mp3: no audio track".into()))?;
    let id = track.id;
    let rate = track.codec_params.sample_rate.unwrap_or(44_100);
    let channels = track.codec_params.channels.map(|c| c.count() as u16).unwrap_or(2);
    let decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(err)?;
    Ok((format, decoder, id, rate, channels))
}

impl Mp3Stream {
    pub fn new(data: Vec<u8>) -> Result<Self, AudioError> {
        let data = Arc::new(data);
        let (format, decoder, track, rate, channels) = open(&data)?;
        Ok(Mp3Stream { data, format, decoder, track, rate, channels, pending: VecDeque::new(), ended: false, buf: None })
    }

    fn decode_packet(&mut self) {
        loop {
            let packet = match self.format.next_packet() {
                Ok(p) => p,
                Err(_) => {
                    self.ended = true;
                    return;
                }
            };
            if packet.track_id() != self.track {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(decoded) => {
                    let spec = *decoded.spec();
                    if spec.channels.count() as u16 != self.channels {
                        self.ended = true;
                        return;
                    }
                    let need = decoded.capacity();
                    if self.buf.as_ref().map_or(true, |b| b.capacity() < need) {
                        self.buf = Some(SampleBuffer::<f32>::new(need as u64, spec));
                    }
                    let b = self.buf.as_mut().unwrap();
                    b.copy_interleaved_ref(decoded);
                    self.pending.extend(b.samples().iter().map(|&s| f32_to_i16(s)));
                    return;
                }
                Err(SymError::DecodeError(_)) => continue,
                Err(_) => {
                    self.ended = true;
                    return;
                }
            }
        }
    }
}

impl PcmStream for Mp3Stream {
    fn rate(&self) -> u32 {
        self.rate
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn fill(&mut self, out: &mut Vec<i16>, frames: usize) -> usize {
        let ch = self.channels.max(1) as usize;
        while self.pending.len() < frames * ch && !self.ended {
            self.decode_packet();
        }
        let n = (self.pending.len() / ch).min(frames);
        out.extend(self.pending.drain(..n * ch));
        n
    }
    fn ended(&self) -> bool {
        self.ended && self.pending.is_empty()
    }
    fn rewind(&mut self) -> bool {
        self.pending.clear();
        let ok = self.format.seek(SeekMode::Accurate, SeekTo::TimeStamp { ts: 0, track_id: self.track }).is_ok();
        if ok {
            self.decoder.reset();
            self.ended = false;
            return true;
        }
        match open(&self.data) {
            Ok((f, d, t, _, _)) => {
                self.format = f;
                self.decoder = d;
                self.track = t;
                self.ended = false;
                true
            }
            Err(_) => false,
        }
    }
}

struct PushState {
    queue: VecDeque<i16>,
    closed: bool,
}

/// The producer side of a pushed stream; clone freely.
#[derive(Clone)]
pub struct StreamWriter {
    inner: Arc<Mutex<PushState>>,
    channels: u16,
}

impl StreamWriter {
    /// Queue interleaved 16-bit frames.
    pub fn push(&self, pcm: &[i16]) {
        self.inner.lock().unwrap().queue.extend(pcm.iter().copied());
    }
    /// Queue interleaved float frames (full scale 1.0).
    pub fn push_f32(&self, pcm: &[f32]) {
        self.inner.lock().unwrap().queue.extend(pcm.iter().map(|&s| f32_to_i16(s)));
    }
    pub fn queued_frames(&self) -> usize {
        self.inner.lock().unwrap().queue.len() / self.channels.max(1) as usize
    }
    /// No more data: the voice stops once the queue drains.
    pub fn close(&self) {
        self.inner.lock().unwrap().closed = true;
    }
}

/// The mixer side of a pushed stream.
pub struct PushStream {
    inner: Arc<Mutex<PushState>>,
    rate: u32,
    channels: u16,
}

/// A queue of PCM at `rate` Hz with `channels` channels.
pub fn push_stream(rate: u32, channels: u16) -> (StreamWriter, PushStream) {
    let inner = Arc::new(Mutex::new(PushState { queue: VecDeque::new(), closed: false }));
    (StreamWriter { inner: inner.clone(), channels }, PushStream { inner, rate, channels })
}

impl PcmStream for PushStream {
    fn rate(&self) -> u32 {
        self.rate
    }
    fn channels(&self) -> u16 {
        self.channels
    }
    fn fill(&mut self, out: &mut Vec<i16>, frames: usize) -> usize {
        let ch = self.channels.max(1) as usize;
        let mut s = self.inner.lock().unwrap();
        let n = (s.queue.len() / ch).min(frames);
        out.extend(s.queue.drain(..n * ch));
        n
    }
    fn ended(&self) -> bool {
        let s = self.inner.lock().unwrap();
        s.closed && s.queue.len() < self.channels.max(1) as usize
    }
    fn rewind(&mut self) -> bool {
        false
    }
}
