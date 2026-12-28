//! Music for the focused game: one track at a time, looped, faded in and out. Menu
//! sounds are synthesized here too ([`Player::sound`]).
//!
//! Played natively rather than in the web view: the AppImage's WebKit is built without
//! its media framework. Playback runs on its own thread; [`Player`] only sends it
//! commands, so the UI never waits on audio.

// Android has no playback (see `run`), so the fade helpers go unused there.
#![cfg_attr(target_os = "android", allow(dead_code, unused_imports))]

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

const FADE_IN: Duration = Duration::from_millis(900);
const FADE_OUT: Duration = Duration::from_millis(350);
const TICK: Duration = Duration::from_millis(20);

enum Cmd {
    Play(PathBuf),
    Tune(Vec<u8>),
    Stop,
    Volume(f32),
}

/// A note of a menu sound: a short tone, gliding from `freq` to `to` when given.
#[derive(Clone, Debug)]
pub struct Note {
    /// Start, in seconds after the sound begins.
    pub at: f32,
    /// Length in seconds.
    pub len: f32,
    /// Hz.
    pub freq: f32,
    pub to: Option<f32>,
    /// A triangle wave instead of a sine.
    pub triangle: bool,
    /// Loudest level, 0-1.
    pub peak: f32,
}

const RATE: u32 = 48_000;
/// Longest menu sound, so a bad value can't fill the memory.
const MAX_SOUND: f32 = 2.0;
/// Seconds a note takes to reach its peak (no click at the start).
const ATTACK: f32 = 0.004;

/// The samples of a menu sound (mono, [`RATE`]).
pub fn render(notes: &[Note], gain: f32) -> Vec<f32> {
    let ok = |n: &&Note| n.at >= 0.0 && n.len > 0.0 && n.at + n.len <= MAX_SOUND && n.freq > 0.0;
    let end = notes.iter().filter(ok).map(|n| n.at + n.len);
    let len = end.fold(0.0f32, f32::max);
    let mut out = vec![0.0f32; (len * RATE as f32).ceil() as usize];
    for n in notes.iter().filter(ok) {
        let first = (n.at * RATE as f32) as usize;
        let count = (n.len * RATE as f32) as usize;
        let ratio = n.to.filter(|t| *t > 0.0).unwrap_or(n.freq) / n.freq;
        let mut phase = 0.0f32;
        for (i, s) in out.iter_mut().skip(first).take(count).enumerate() {
            let t = i as f32 / RATE as f32;
            phase = (phase + n.freq * ratio.powf(t / n.len) / RATE as f32).fract();
            let wave = if n.triangle {
                1.0 - 4.0 * ((phase + 0.25).fract() - 0.5).abs()
            } else {
                (phase * std::f32::consts::TAU).sin()
            };
            // Quick rise, exponential fade to silence.
            let fade = 0.0005f32.powf((t - ATTACK).max(0.0) / (n.len - ATTACK).max(ATTACK));
            *s += wave * n.peak * (t / ATTACK).min(1.0) * fade;
        }
    }
    for s in &mut out {
        *s = (*s * gain).clamp(-1.0, 1.0);
    }
    out
}

/// Where menu sounds are mixed in, once the audio device is open.
#[cfg(not(target_os = "android"))]
type Output = rodio::mixer::Mixer;
#[cfg(target_os = "android")]
type Output = ();

/// Handle to the music thread. Cheap to clone; dropping the last one ends the thread.
#[derive(Clone)]
pub struct Player {
    tx: Sender<Cmd>,
    /// None inside: there is no audio device.
    output: Arc<OnceLock<Option<Output>>>,
}

impl Player {
    /// Start the music thread. Without an audio device it logs once and does nothing.
    pub fn new(volume: f32) -> Self {
        let (tx, rx) = channel();
        let output = Arc::new(OnceLock::new());
        let o = output.clone();
        let _ = std::thread::Builder::new()
            .name("music".into())
            .spawn(move || run(rx, volume.clamp(0.0, 1.0), &o));
        Self { tx, output }
    }

    /// Play a menu sound over whatever is playing, right away. False when there is no
    /// audio device to play it on.
    pub fn sound(&self, notes: &[Note], gain: f32) -> bool {
        match self.output.get() {
            // Still opening the device: skip this one.
            None => true,
            Some(None) => false,
            Some(Some(out)) => {
                mix(out, render(notes, gain.clamp(0.0, 1.0)));
                true
            }
        }
    }

    /// Fade out what is playing and fade in `path`, looped.
    pub fn play(&self, path: PathBuf) {
        let _ = self.tx.send(Cmd::Play(path));
    }

    /// Play a short tune (a WAV file) once, instead of what is playing.
    pub fn tune(&self, wav: Vec<u8>) {
        let _ = self.tx.send(Cmd::Tune(wav));
    }

    /// Fade out and stop.
    pub fn stop(&self) {
        let _ = self.tx.send(Cmd::Stop);
    }

    /// 0.0 to 1.0.
    pub fn set_volume(&self, v: f32) {
        let _ = self.tx.send(Cmd::Volume(v.clamp(0.0, 1.0)));
    }
}

/// Volume of a fade at `elapsed` (linear, 0 → `to` over `len`).
pub fn fade(elapsed: Duration, len: Duration, to: f32) -> f32 {
    if len.is_zero() {
        return to;
    }
    (elapsed.as_secs_f32() / len.as_secs_f32()).clamp(0.0, 1.0) * to
}

#[cfg(target_os = "android")]
fn mix(_out: &Output, _samples: Vec<f32>) {}

#[cfg(not(target_os = "android"))]
fn mix(out: &Output, samples: Vec<f32>) {
    if samples.is_empty() {
        return;
    }
    let mono = rodio::ChannelCount::MIN;
    if let Some(rate) = rodio::SampleRate::new(RATE) {
        // rodio's Sample is f32 or f64 depending on its features.
        #[allow(clippy::useless_conversion)]
        let samples: Vec<rodio::Sample> = samples.into_iter().map(Into::into).collect();
        out.add(rodio::buffer::SamplesBuffer::new(mono, rate, samples));
    }
}

#[cfg(target_os = "android")]
fn run(rx: Receiver<Cmd>, _volume: f32, output: &OnceLock<Option<Output>>) {
    let _ = output.set(None);
    tracing::info!("game music is not available on Android");
    // Drain commands until the last Player is dropped.
    while rx.recv().is_ok() {}
}

#[cfg(not(target_os = "android"))]
fn run(rx: Receiver<Cmd>, mut volume: f32, output: &OnceLock<Option<Output>>) {
    let stream = match rodio::DeviceSinkBuilder::open_default_sink() {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!("no audio output for game music and menu sounds: {e}");
            let _ = output.set(None);
            // Keep draining so senders never block or fail loudly.
            while rx.recv().is_ok() {}
            return;
        }
    };
    let _ = output.set(Some(stream.mixer().clone()));
    let mut sink: Option<rodio::Player> = None;
    // (start, target) of a running fade-in.
    let mut fading_in: Option<Instant> = None;

    let fade_out = |s: &rodio::Player| {
        // rodio's Float is f32 or f64 depending on its features.
        #[allow(clippy::unnecessary_cast)]
        let from = s.volume() as f32;
        let start = Instant::now();
        while start.elapsed() < FADE_OUT {
            s.set_volume((from * (1.0 - fade(start.elapsed(), FADE_OUT, 1.0))) as _);
            std::thread::sleep(TICK);
        }
        s.stop();
    };

    loop {
        let cmd = if fading_in.is_some() {
            match rx.recv_timeout(TICK) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match rx.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            }
        };
        match cmd {
            Some(Cmd::Play(path)) => {
                if let Some(s) = sink.take() {
                    fade_out(&s);
                }
                let file = match std::fs::File::open(&path) {
                    Ok(f) => f,
                    Err(e) => {
                        tracing::debug!("music file {}: {e}", path.display());
                        continue;
                    }
                };
                match rodio::Decoder::new_looped(std::io::BufReader::new(file)) {
                    Ok(src) => {
                        let s = rodio::Player::connect_new(stream.mixer());
                        s.set_volume(0.0 as _);
                        s.append(src);
                        sink = Some(s);
                        fading_in = Some(Instant::now());
                    }
                    Err(e) => tracing::debug!("can't play {}: {e}", path.display()),
                }
            }
            Some(Cmd::Tune(wav)) => {
                if let Some(s) = sink.take() {
                    fade_out(&s);
                }
                fading_in = None;
                match rodio::Decoder::new(std::io::Cursor::new(wav)) {
                    Ok(src) => {
                        let s = rodio::Player::connect_new(stream.mixer());
                        s.set_volume(volume as _);
                        s.append(src);
                        sink = Some(s);
                    }
                    Err(e) => tracing::debug!("can't play a tune: {e}"),
                }
            }
            Some(Cmd::Stop) => {
                if let Some(s) = sink.take() {
                    fade_out(&s);
                }
                fading_in = None;
            }
            Some(Cmd::Volume(v)) => {
                volume = v;
                if fading_in.is_none()
                    && let Some(s) = &sink
                {
                    s.set_volume(volume as _);
                }
            }
            None => {}
        }
        if let (Some(start), Some(s)) = (fading_in, &sink) {
            s.set_volume(fade(start.elapsed(), FADE_IN, volume) as _);
            if start.elapsed() >= FADE_IN {
                fading_in = None;
            }
        } else if sink.is_none() {
            fading_in = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fades_are_linear_and_clamped() {
        let len = Duration::from_millis(1000);
        assert_eq!(fade(Duration::ZERO, len, 0.8), 0.0);
        assert!((fade(Duration::from_millis(500), len, 0.8) - 0.4).abs() < 1e-6);
        assert_eq!(fade(Duration::from_secs(5), len, 0.8), 0.8);
        assert_eq!(fade(Duration::ZERO, Duration::ZERO, 0.5), 0.5);
    }

    #[test]
    fn renders_menu_sounds() {
        let note = |at, len, freq, to, triangle| Note {
            at,
            len,
            freq,
            to,
            triangle,
            peak: 0.3,
        };
        let out = render(
            &[
                note(0.0, 0.05, 660.0, None, true),
                note(0.045, 0.08, 520.0, Some(880.0), false),
            ],
            0.5,
        );
        assert_eq!(out.len(), 6000); // 0.125 s
        let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.1 && peak <= 0.3, "{peak}");
        // Silent at both ends: no clicks.
        assert!(out[0].abs() < 0.01 && out[5999].abs() < 0.01);
        // Silence, and nonsense values, are harmless.
        assert!(render(&[], 1.0).is_empty());
        assert!(render(&[note(0.0, 1e9, 440.0, None, false)], 1.0).is_empty());
        assert!(render(&[note(0.0, f32::NAN, 440.0, None, false)], 1.0).is_empty());
        assert!(
            render(&[note(0.0, 0.1, 440.0, None, false)], 0.0)
                .iter()
                .all(|s| *s == 0.0)
        );
    }

    #[test]
    fn player_survives_missing_files() {
        // Works with or without an audio device; must never panic or block.
        let p = Player::new(0.5);
        p.play(PathBuf::from("/nonexistent/track.mp3"));
        p.tune(b"not a sound".to_vec());
        p.set_volume(0.2);
        p.stop();
    }
}
