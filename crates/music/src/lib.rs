//! Music for the focused game: one track at a time, looped, faded in and out. Menu
//! sounds are synthesized here too ([`Player::sound`]), or come from a sound pack ([`pack`]),
//! which may also bring music for the menus: it plays while nothing else does.
//!
//! Played natively rather than in the web view: the AppImage's WebKit is built without
//! its media framework. Playback runs on its own thread; [`Player`] only sends it
//! commands, so the UI never waits on audio.

// Android has no playback (see `run`), so the fade helpers go unused there.
#![cfg_attr(target_os = "android", allow(dead_code, unused_imports))]

pub mod pack;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const FADE_IN: Duration = Duration::from_millis(900);
const FADE_OUT: Duration = Duration::from_millis(350);
const TICK: Duration = Duration::from_millis(20);
/// How often to look whether the menu music may be heard.
const LOOK: Duration = Duration::from_millis(200);
/// Between a game's music and the menu music: going from game to game doesn't start it.
const PAUSE: Duration = Duration::from_millis(1200);

enum Cmd {
    Play(PathBuf),
    Tune(Vec<u8>),
    Stop,
    Menu(Option<PathBuf>),
    Volume(f32),
}

/// When there is no menu music: a game runs, or the window isn't used.
type Quiet = dyn Fn() -> bool + Send;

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
/// Longest menu sound from a file, in seconds.
#[cfg_attr(target_os = "android", allow(dead_code))]
const MAX_FILE_SOUND: usize = 8;
/// Files are as loud as can be; the synthesized sounds are not.
const FILE_LEVEL: f32 = 0.6;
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

/// A pack's menu sounds by their names in [`pack::CUES`].
#[cfg(not(target_os = "android"))]
pub type Sounds = HashMap<&'static str, rodio::buffer::SamplesBuffer>;
#[cfg(target_os = "android")]
pub type Sounds = HashMap<&'static str, ()>;

#[cfg(not(target_os = "android"))]
type Playing = rodio::Player;
#[cfg(target_os = "android")]
type Playing = ();

/// A sound pack in use.
#[derive(Default)]
struct Files {
    sounds: Sounds,
    /// The last of each, which the next one cuts off: held buttons don't pile up.
    playing: HashMap<&'static str, Playing>,
}

/// Handle to the music thread. Cheap to clone; dropping the last one ends the thread.
#[derive(Clone)]
pub struct Player {
    tx: Sender<Cmd>,
    /// None inside: there is no audio device.
    output: Arc<OnceLock<Option<Output>>>,
    files: Arc<Mutex<Files>>,
}

impl Player {
    /// Start the music thread. Without an audio device it logs once and does nothing.
    /// `quiet`: when there is no menu music.
    pub fn new(volume: f32, quiet: impl Fn() -> bool + Send + 'static) -> Self {
        let (tx, rx) = channel();
        let output = Arc::new(OnceLock::new());
        let o = output.clone();
        let _ = std::thread::Builder::new()
            .name("music".into())
            .spawn(move || run(rx, volume.clamp(0.0, 1.0), &o, &quiet));
        Self {
            tx,
            output,
            files: Arc::default(),
        }
    }

    /// Use a pack's menu sounds, or with none the synthesized ones.
    pub fn set_sounds(&self, sounds: Sounds) {
        let playing = HashMap::new();
        *self.files.lock().unwrap_or_else(|e| e.into_inner()) = Files { sounds, playing };
    }

    /// Music for the menus, looped: heard while nothing else plays.
    pub fn menu(&self, path: Option<PathBuf>) {
        let _ = self.tx.send(Cmd::Menu(path));
    }

    /// Play the pack's sound of that name. False when it has none.
    fn file_sound(&self, out: &Output, cue: &str, gain: f32) -> bool {
        let mut files = self.files.lock().unwrap_or_else(|e| e.into_inner());
        let Some((name, sound)) = files
            .sounds
            .get_key_value(cue)
            .map(|(n, s)| (*n, s.clone()))
        else {
            return false;
        };
        let playing = start(out, sound, gain * FILE_LEVEL);
        files.playing.insert(name, playing);
        true
    }

    /// Play a menu sound over whatever is playing, right away: the pack's `cue`, or else
    /// `notes`. False when there is no audio device to play it on.
    pub fn sound(&self, cue: &str, notes: &[Note], gain: f32) -> bool {
        match self.output.get() {
            // Still opening the device: skip this one.
            None => true,
            Some(None) => false,
            Some(Some(out)) => {
                let gain = gain.clamp(0.0, 1.0);
                if !self.file_sound(out, cue, gain) {
                    mix(out, render(notes, gain));
                }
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

#[cfg(target_os = "android")]
fn start(_out: &Output, _sound: (), _gain: f32) -> Playing {}

#[cfg(not(target_os = "android"))]
fn start(out: &Output, sound: rodio::buffer::SamplesBuffer, gain: f32) -> Playing {
    let p = rodio::Player::connect_new(out);
    p.set_volume(gain as _);
    p.append(sound);
    p
}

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
fn run(rx: Receiver<Cmd>, _volume: f32, output: &OnceLock<Option<Output>>, _quiet: &Quiet) {
    let _ = output.set(None);
    tracing::info!("game music is not available on Android");
    // Drain commands until the last Player is dropped.
    while rx.recv().is_ok() {}
}

/// What plays now, on the music thread.
#[cfg(not(target_os = "android"))]
struct Deck {
    out: Output,
    volume: f32,
    /// A game's music or tune.
    front: Option<Track>,
    /// The menu music, under it.
    menu: Option<Menu>,
    /// When the last game's music ended.
    ended: Option<Instant>,
}

#[cfg(not(target_os = "android"))]
struct Track {
    player: rodio::Player,
    /// Since when it is fading in.
    rising: Option<Instant>,
}

#[cfg(not(target_os = "android"))]
struct Menu {
    path: PathBuf,
    /// Opened when it is first heard.
    track: Option<Track>,
    on: bool,
}

#[cfg(not(target_os = "android"))]
impl Track {
    fn looped(out: &Output, path: &std::path::Path) -> Option<Self> {
        let file = std::fs::File::open(path)
            .inspect_err(|e| tracing::debug!("music file {}: {e}", path.display()))
            .ok()?;
        let src = rodio::Decoder::new_looped(std::io::BufReader::new(file))
            .inspect_err(|e| tracing::debug!("can't play {}: {e}", path.display()))
            .ok()?;
        let player = rodio::Player::connect_new(out);
        player.set_volume(0.0 as _);
        player.append(src);
        Some(Self {
            player,
            rising: Some(Instant::now()),
        })
    }

    fn fade_out(&mut self) {
        self.rising = None;
        // rodio's Float is f32 or f64 depending on its features.
        #[allow(clippy::unnecessary_cast)]
        let from = self.player.volume() as f32;
        let start = Instant::now();
        while start.elapsed() < FADE_OUT && !self.player.empty() {
            let level = from * (1.0 - fade(start.elapsed(), FADE_OUT, 1.0));
            self.player.set_volume(level as _);
            std::thread::sleep(TICK);
        }
        self.player.set_volume(0.0 as _);
    }

    /// Set the volume, as far as the fade is. True while it goes on.
    fn rise(&mut self, volume: f32) -> bool {
        let Some(since) = self.rising else {
            return false;
        };
        self.player
            .set_volume(fade(since.elapsed(), FADE_IN, volume) as _);
        if since.elapsed() >= FADE_IN {
            self.rising = None;
        }
        self.rising.is_some()
    }
}

#[cfg(not(target_os = "android"))]
impl Deck {
    fn obey(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Play(path) => {
                self.clear();
                self.front = Track::looped(&self.out, &path);
            }
            Cmd::Tune(wav) => {
                self.clear();
                match rodio::Decoder::new(std::io::Cursor::new(wav)) {
                    Ok(src) => {
                        let player = rodio::Player::connect_new(&self.out);
                        player.set_volume(self.volume as _);
                        player.append(src);
                        self.front = Some(Track {
                            player,
                            rising: None,
                        });
                    }
                    Err(e) => tracing::debug!("can't play a tune: {e}"),
                }
            }
            Cmd::Stop => self.end_front(),
            Cmd::Menu(path) => {
                if self.menu.as_ref().map(|m| &m.path) != path.as_ref() {
                    self.hush_menu();
                    self.menu = path.map(|path| Menu {
                        path,
                        track: None,
                        on: false,
                    });
                }
            }
            Cmd::Volume(v) => {
                self.volume = v;
                let menu = self.menu.as_ref().filter(|m| m.on);
                let tracks = self.front.iter().chain(menu.and_then(|m| m.track.as_ref()));
                for t in tracks.filter(|t| t.rising.is_none()) {
                    t.player.set_volume(v as _);
                }
            }
        }
    }

    fn end_front(&mut self) {
        if let Some(mut t) = self.front.take() {
            t.fade_out();
            self.ended = Some(Instant::now());
        }
    }

    /// Silence, for something else to start.
    fn clear(&mut self) {
        self.end_front();
        self.hush_menu();
    }

    fn hush_menu(&mut self) {
        if let Some(m) = self.menu.as_mut().filter(|m| m.on) {
            m.on = false;
            if let Some(t) = &mut m.track {
                t.fade_out();
                t.player.pause();
            }
        }
    }

    /// Go on with the fades, and with the menu music where it may be heard. Says when to
    /// look again; None: at the next command.
    fn tick(&mut self, quiet: &dyn Fn() -> bool) -> Option<Duration> {
        // A tune ends by itself.
        if self.front.as_ref().is_some_and(|t| t.player.empty()) {
            self.front = None;
            self.ended = Some(Instant::now());
        }
        let mut rising = self.front.as_mut().is_some_and(|t| t.rise(self.volume));
        if self.menu.is_none() {
            return rising.then_some(TICK);
        }
        let waiting = self.ended.is_some_and(|t| t.elapsed() < PAUSE);
        if self.front.is_some() || quiet() {
            self.hush_menu();
        } else if let Some(m) = self.menu.as_mut().filter(|m| !m.on && !waiting) {
            m.on = true;
            match &mut m.track {
                // Where it was.
                Some(t) => {
                    t.rising = Some(Instant::now());
                    t.player.play();
                }
                None => m.track = Track::looped(&self.out, &m.path),
            }
        }
        if let Some(t) = self.menu.as_mut().filter(|m| m.on)
            && let Some(t) = &mut t.track
        {
            rising |= t.rise(self.volume);
        }
        Some(if rising { TICK } else { LOOK })
    }
}

#[cfg(not(target_os = "android"))]
fn run(rx: Receiver<Cmd>, volume: f32, output: &OnceLock<Option<Output>>, quiet: &Quiet) {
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
    let mut deck = Deck {
        out: stream.mixer().clone(),
        volume,
        front: None,
        menu: None,
        ended: None,
    };
    loop {
        let cmd = match deck.tick(quiet) {
            Some(wait) => rx.recv_timeout(wait),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        match cmd {
            Ok(c) => deck.obey(c),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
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
        let p = Player::new(0.5, || false);
        p.menu(Some(PathBuf::from("/nonexistent/menu.mp3")));
        p.play(PathBuf::from("/nonexistent/track.mp3"));
        p.tune(b"not a sound".to_vec());
        p.set_volume(0.2);
        p.stop();
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn menu_music_gives_way() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let d = tempfile::tempdir().unwrap();
        let file = |name: &str| {
            let p = d.path().join(name);
            std::fs::write(&p, pack::tests::wav(80_000)).unwrap();
            p
        };
        // Without a device: nothing is taken from the mixer, so nothing ends by itself.
        let (out, _source) = rodio::mixer::mixer(
            rodio::ChannelCount::MIN,
            rodio::SampleRate::new(RATE).unwrap(),
        );
        let mut deck = Deck {
            out,
            volume: 0.5,
            front: None,
            menu: None,
            ended: None,
        };
        let playing = AtomicBool::new(false);
        let quiet = || playing.load(Ordering::Relaxed);
        let heard = |d: &Deck| {
            let t = d.menu.as_ref().and_then(|m| m.track.as_ref());
            t.is_some_and(|t| !t.player.is_paused())
        };
        assert_eq!(deck.tick(&quiet), None);
        deck.obey(Cmd::Menu(Some(file("menu.wav"))));
        assert_eq!(deck.tick(&quiet), Some(TICK));
        assert!(heard(&deck));
        // A game's own music.
        deck.obey(Cmd::Play(file("game.wav")));
        deck.tick(&quiet);
        assert!(!heard(&deck) && deck.front.is_some());
        // Not at once after it, but soon.
        deck.obey(Cmd::Stop);
        assert_eq!(deck.tick(&quiet), Some(LOOK));
        assert!(!heard(&deck));
        deck.ended = None;
        deck.tick(&quiet);
        assert!(heard(&deck));
        // A game runs.
        playing.store(true, Ordering::Relaxed);
        deck.tick(&quiet);
        assert!(!heard(&deck));
        playing.store(false, Ordering::Relaxed);
        deck.tick(&quiet);
        assert!(heard(&deck));
        // A file that is gone is tried once, not all the time.
        deck.obey(Cmd::Menu(Some(d.path().join("none.wav"))));
        assert_eq!(deck.tick(&quiet), Some(LOOK));
        assert!(deck.menu.as_ref().is_some_and(|m| m.on));
        deck.obey(Cmd::Menu(None));
        assert_eq!(deck.tick(&quiet), None);
    }
}
