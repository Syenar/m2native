//! Majesty 2 audio, replacing audio.dll and the Miles Sound System
//! (mss.dll / mss32.dll). Work in progress.

pub mod defs;
pub mod engine;
pub mod excel;
pub mod manager;
pub mod miles;
pub mod mixer;
pub mod mp3;
pub mod music;
#[cfg(feature = "output")]
pub mod output;
pub mod msvc_sort;
pub mod rng;
pub mod sound;
pub mod stream;
pub mod validate;
pub mod wav;

pub use sound::{Samples, Sound};

#[derive(Debug, thiserror::Error)]
pub enum AudioError {
    #[error("{0}")]
    Format(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error(transparent)]
    Vfs(#[from] m2_vfs::VfsError),
    #[error("{0}: {1}")]
    Io(String, std::io::Error),
}

/// Decode a sound file by its extension (`.wav` or `.mp3`); anything else is
/// sniffed (RIFF header means WAV, otherwise MP3).
pub fn decode(name: &str, data: &[u8]) -> Result<Sound, AudioError> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".wav") || (!lower.ends_with(".mp3") && data.starts_with(b"RIFF")) {
        Ok(wav::decode(data)?.1)
    } else {
        Ok(mp3::decode(data)?.1)
    }
}
