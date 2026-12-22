//! Majesty 2 movies, replacing video.dll and rk_theora.dll.
//!
//! The game plays Ogg Theora movies (with Vorbis sound for some) through
//! rk_theora.dll, a wrapper around libtheora 1.0 and libvorbis that draws with
//! Direct3D 9 and plays sound with DirectSound. This crate decodes the same
//! files to YCbCr frames (bit-exact with libtheora), RGBA as the game's shader
//! shows them, and 16-bit PCM as the game converts it; it also reads the
//! `.playlist` files and models how the game sequences them.
//! See docs/video.md for the reverse-engineering notes.

mod bits;
pub mod frame;
pub mod movie;
pub mod ogg;
pub mod player;
pub mod playlist;
pub mod theora;
pub mod vorbis;

pub use frame::{encode_png, letterbox, Rect, YuvFrame};
pub use movie::{FrameStep, Movie};
pub use player::{Pacing, PlayState, Player, PlayerOptions, Update};
pub use playlist::{PlayMode, PlaylistPlayer, VideoRequest};
pub use vorbis::{sample_to_i16, AudioInfo};

/// Errors of this crate.
#[derive(Debug, thiserror::Error)]
pub enum VideoError {
    #[error("no Theora video stream in the file")]
    NoVideo,
    #[error("the Theora stream ends before its three headers")]
    MissingHeaders,
    #[error(transparent)]
    Theora(#[from] theora::TheoraError),
    #[error("Vorbis: {0}")]
    Vorbis(String),
    #[error("frame {0} is past the end of the movie ({1} frames)")]
    FrameOutOfRange(u64, u64),
}
