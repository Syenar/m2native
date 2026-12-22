//! Vorbis sound of a movie, decoded with lewton and trimmed to the granule
//! positions the way libvorbis 1.2 (linked into rk_theora.dll) does it.

use lewton::audio::{read_audio_packet_generic, PreviousWindowRight};
use lewton::header::{read_header_comment, read_header_ident, read_header_setup, IdentHeader, SetupHeader};
use lewton::samples::InterleavedSamples;

use crate::VideoError;

/// Channel count and rate of a sound track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioInfo {
    pub channels: u16,
    pub sample_rate: u32,
}

/// Vorbis packet decoder with libvorbis' start and end trimming.
pub struct VorbisDecoder {
    ident: IdentHeader,
    setup: SetupHeader,
    pwr: PreviousWindowRight,
    vendor: String,
    /// Samples produced since the (re)start, before trimming; -1 before the first packet.
    sample_count: i64,
    /// Granule position of the last decoded sample, once a page told us; -1 before.
    granulepos: i64,
}

impl std::fmt::Debug for VorbisDecoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VorbisDecoder").field("info", &self.info()).finish_non_exhaustive()
    }
}

fn verr(what: &str, e: impl std::fmt::Debug) -> VideoError {
    VideoError::Vorbis(format!("{what}: {e:?}"))
}

impl VorbisDecoder {
    /// Builds a decoder from the three header packets.
    pub fn new(ident: &[u8], comment: &[u8], setup: &[u8]) -> Result<VorbisDecoder, VideoError> {
        let id = read_header_ident(ident).map_err(|e| verr("identification header", e))?;
        let vendor = read_header_comment(comment).map(|c| c.vendor).unwrap_or_default();
        let st = read_header_setup(setup, id.audio_channels, (id.blocksize_0, id.blocksize_1)).map_err(|e| verr("setup header", e))?;
        Ok(VorbisDecoder { ident: id, setup: st, pwr: PreviousWindowRight::new(), vendor, sample_count: -1, granulepos: -1 })
    }

    pub fn info(&self) -> AudioInfo {
        AudioInfo { channels: self.ident.audio_channels as u16, sample_rate: self.ident.audio_sample_rate }
    }

    pub fn vendor(&self) -> &str {
        &self.vendor
    }

    /// Forgets the overlap and the position, as `vorbis_synthesis_restart`
    /// (0x10021090) after a seek or rewind: the next packet gives no samples.
    pub fn restart(&mut self) {
        self.pwr = PreviousWindowRight::new();
        self.sample_count = -1;
        self.granulepos = -1;
    }

    /// Decodes one packet and appends its interleaved samples to `out`.
    /// `granule` and `eos` are the packet's Ogg facts (-1 when the packet does
    /// not end a page). Returns the number of sample frames appended.
    pub fn decode(&mut self, packet: &[u8], granule: i64, eos: bool, out: &mut Vec<f32>) -> Result<usize, VideoError> {
        if packet.first().is_some_and(|b| b & 1 != 0) {
            // A header packet (vorbis_synthesis says OV_ENOTAUDIO); rk_theora skips it.
            return Ok(0);
        }
        let dec: InterleavedSamples<f32> = match read_audio_packet_generic(&self.ident, &self.setup, packet, &mut self.pwr) {
            Ok(d) => d,
            // An empty or cut packet decodes to nothing, as in libvorbis.
            Err(lewton::audio::AudioReadError::EndOfPacket) => return Ok(0),
            Err(e) => return Err(verr("audio packet", e)),
        };
        let ch = self.ident.audio_channels as usize;
        let n = dec.samples.len() / ch;
        // vorbis_synthesis_blockin's bookkeeping.
        let first = self.sample_count < 0;
        self.sample_count = if first { 0 } else { self.sample_count + n as i64 };
        let (mut skip, mut keep) = (0usize, n);
        if self.granulepos < 0 {
            if granule >= 0 {
                self.granulepos = granule;
                if self.sample_count > granule {
                    let extra = (self.sample_count - granule) as usize;
                    if eos {
                        keep = n.saturating_sub(extra);
                    } else {
                        skip = extra.min(n);
                    }
                }
            }
        } else {
            self.granulepos += n as i64;
            if granule >= 0 && self.granulepos != granule {
                if self.granulepos > granule && eos {
                    keep = n.saturating_sub((self.granulepos - granule) as usize);
                }
                self.granulepos = granule;
            }
        }
        if skip >= keep {
            return Ok(0);
        }
        out.extend_from_slice(&dec.samples[skip * ch..keep * ch]);
        Ok(keep - skip)
    }
}

/// The game's float to 16-bit conversion (0x10011c50): scale by 32767, store
/// as float, round to nearest-even with `fistp`, clamp.
pub fn sample_to_i16(v: f32) -> i16 {
    let x = (v as f64 * 32767.0) as f32;
    if x.is_nan() {
        return i16::MIN;
    }
    x.round_ties_even().clamp(-32768.0, 32767.0) as i16
}

/// Converts interleaved float samples with [`sample_to_i16`].
pub fn samples_to_i16(src: &[f32], dst: &mut Vec<i16>) {
    dst.extend(src.iter().map(|&v| sample_to_i16(v)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_conversion_rounds_half_to_even_and_clamps() {
        assert_eq!(sample_to_i16(0.0), 0);
        assert_eq!(sample_to_i16(1.0), 32767);
        assert_eq!(sample_to_i16(-1.0), -32767);
        assert_eq!(sample_to_i16(2.0), 32767);
        assert_eq!(sample_to_i16(-2.0), -32768);
        // 0.5 / 32767 and 1.5 / 32767 sit on ties: 0 and 2.
        assert_eq!(sample_to_i16(0.5 / 32767.0), 0);
        assert_eq!(sample_to_i16(1.5 / 32767.0), 2);
        assert_eq!(sample_to_i16(-2.5 / 32767.0), -2);
    }
}
