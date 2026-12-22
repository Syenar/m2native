//! Playback on the default audio device through cpal (feature `output`).
//! Nothing in the tests or tools opens a device; they render offline.

use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::engine::Engine;
use crate::AudioError;

fn err(e: impl std::fmt::Display) -> AudioError {
    AudioError::Io("audio output".into(), std::io::Error::other(e.to_string()))
}

/// A running output stream; dropping it stops playback.
pub struct Output {
    _stream: cpal::Stream,
    pub rate: u32,
    pub channels: u16,
}

/// The default device's preferred rate, to build the engine at.
pub fn default_rate() -> Option<u32> {
    let dev = cpal::default_host().default_output_device()?;
    dev.default_output_config().ok().map(|c| c.sample_rate().0)
}

impl Output {
    /// Play `engine` on the default device. The device runs at the
    /// engine's rate; its channels beyond two are left silent and a mono
    /// device gets the average.
    pub fn open(engine: Arc<Mutex<Engine>>) -> Result<Self, AudioError> {
        let dev = cpal::default_host().default_output_device().ok_or_else(|| err("no audio output device"))?;
        let def = dev.default_output_config().map_err(err)?;
        let rate = engine.lock().map_err(err)?.driver.rate;
        let channels = def.channels().max(1);
        let config = cpal::StreamConfig { channels, sample_rate: cpal::SampleRate(rate), buffer_size: cpal::BufferSize::Default };
        let mut scratch: Vec<i16> = Vec::new();
        let mut fill = move |frames: usize, put: &mut dyn FnMut(usize, usize, i16)| {
            scratch.clear();
            scratch.resize(frames * 2, 0);
            if let Ok(mut e) = engine.lock() {
                e.render(&mut scratch);
            }
            for f in 0..frames {
                let (l, r) = (scratch[2 * f], scratch[2 * f + 1]);
                if channels == 1 {
                    put(f, 0, ((l as i32 + r as i32) / 2) as i16);
                } else {
                    put(f, 0, l);
                    put(f, 1, r);
                    for c in 2..channels as usize {
                        put(f, c, 0);
                    }
                }
            }
        };
        let ch = channels as usize;
        let on_err = |e: cpal::StreamError| eprintln!("audio output: {e}");
        let stream = match def.sample_format() {
            cpal::SampleFormat::F32 => dev.build_output_stream(
                &config,
                move |data: &mut [f32], _: &cpal::OutputCallbackInfo| {
                    fill(data.len() / ch, &mut |f, c, s| data[f * ch + c] = s as f32 / 32768.0);
                },
                on_err,
                None,
            ),
            _ => dev.build_output_stream(
                &config,
                move |data: &mut [i16], _: &cpal::OutputCallbackInfo| {
                    fill(data.len() / ch, &mut |f, c, s| data[f * ch + c] = s);
                },
                on_err,
                None,
            ),
        }
        .map_err(err)?;
        stream.play().map_err(err)?;
        Ok(Output { _stream: stream, rate, channels })
    }
}
