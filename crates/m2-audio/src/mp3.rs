//! MP3 decoding (music, ambience and voice messages under `/music`).
//!
//! Decoding is done by Symphonia's pure-Rust MPEG audio decoder. The game
//! plays these files through Miles' `mssmp3.asi`, which does not trim the
//! LAME encoder delay, so neither do we: the output holds every decoded
//! frame (the Xing/Info header frame, which is not audio, is skipped).

use crate::sound::Sound;
use crate::AudioError;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::DecoderOptions;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Stream properties found while decoding.
#[derive(Debug, Clone, PartialEq)]
pub struct Mp3Info {
    pub rate: u32,
    pub channels: u16,
    /// Frames with a decode error that were skipped.
    pub bad_packets: usize,
    /// Number of MPEG packets decoded.
    pub packets: usize,
}

/// Decode a whole MP3 file to float samples.
pub fn decode(data: &[u8]) -> Result<(Mp3Info, Sound), AudioError> {
    let err = |e: SymError| AudioError::Format(format!("mp3: {e}"));
    let cursor = std::io::Cursor::new(data.to_vec());
    let mss = MediaSourceStream::new(Box::new(cursor), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("mp3");
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions { enable_gapless: false, ..Default::default() }, &MetadataOptions::default())
        .map_err(err)?;
    let mut format = probed.format;
    let track = format.default_track().ok_or_else(|| AudioError::Format("mp3: no audio track".into()))?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(err)?;
    let mut out: Vec<f32> = Vec::new();
    let mut info = Mp3Info { rate: 0, channels: 0, bad_packets: 0, packets: 0 };
    let mut buf: Option<SampleBuffer<f32>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(SymError::ResetRequired) => break,
            Err(e) => return Err(err(e)),
        };
        if packet.track_id() != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                let spec = *decoded.spec();
                let ch = spec.channels.count() as u16;
                if info.packets == 0 {
                    info.rate = spec.rate;
                    info.channels = ch;
                } else if spec.rate != info.rate || ch != info.channels {
                    return Err(AudioError::Unsupported(format!(
                        "mp3: format changes mid-stream ({} Hz {} ch -> {} Hz {} ch)",
                        info.rate, info.channels, spec.rate, ch
                    )));
                }
                info.packets += 1;
                let need = decoded.capacity() as u64;
                if buf.as_ref().map_or(true, |b| b.capacity() < need as usize) {
                    buf = Some(SampleBuffer::<f32>::new(need, spec));
                }
                let b = buf.as_mut().unwrap();
                b.copy_interleaved_ref(decoded);
                out.extend_from_slice(b.samples());
            }
            Err(SymError::DecodeError(_)) => info.bad_packets += 1,
            Err(e) => return Err(err(e)),
        }
    }
    if info.packets == 0 {
        return Err(AudioError::Format("mp3: no decodable frames".into()));
    }
    Ok((info.clone(), Sound::new_f32(info.rate, info.channels, out)))
}
