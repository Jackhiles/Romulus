//! Screens and what the buttons do. Everything is drawn each frame from this state
//! plus the SQLite cache.

use crate::backend::{Cmd, Evt, Handle};
use crate::gfx::{Gfx, H, Image, W, Weight, rgb, rgba};
use crate::input::Action;
use crate::platform;
use crate::systems::{self, Runner};
use library_cache::{Cache, PlatformRow, RomRow, SortOrder};
use sdl2::pixels::Color;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

// Colours of the dark theme (as on the Deck).
const BG: u32 = 0x0b0d12;
const SURFACE: u32 = 0x161921;
const SURFACE_2: u32 = 0x20242f;
const TEXT: u32 = 0xf1f3f7;
const TEXT_2: u32 = 0xc3c8d3;
const MUTED: u32 = 0x8a91a0;
const ACCENT: u32 = 0xff7a45;
const DANGER: u32 = 0xef5350;
const OK: u32 = 0x4caf7d;

const HEADER_H: i32 = 52;
const FOOTER_H: i32 = 40;
const PAD: i32 = 24;
/// Covers kept as textures at once.
const MAX_COVERS: usize = 48;

enum Cover {
    Loading,
    Missing,
    Ready(Image, u64),
}

#[derive(Clone)]
enum Setup {
    /// Typing the server address.
    Address { editing: bool },
    /// Waiting for the code to be approved.
    Pairing { code: Option<String>, url: String },
}

enum Screen {
    Setup(Setup),
    Systems {
        index: usize,
    },
    /// `platform` None: the games on this Vita.
    Games {
        platform: Option<PlatformRow>,
        roms: Vec<RomRow>,
        index: usize,
        top: usize,
    },
}

pub struct App {
    cache: Arc<Mutex<Cache>>,
    be: Handle,
    stack: Vec<Screen>,
    server: String,
    platforms: Vec<PlatformRow>,
    installed: HashSet<i64>,
    downloads: HashMap<i64, (u64, u64)>,
    covers: HashMap<String, Cover>,
    pending: Pending,
    frame: u64,
    toast: Option<(String, bool, Instant)>,
    syncing: Option<String>,
    menu: Option<usize>,
    battery: Option<(u8, bool)>,
    battery_at: Instant,
    pub quit: bool,
    /// The address field wants the on-screen keyboard.
    pub wants_text: Option<bool>,
}

fn lock(m: &Mutex<Cache>) -> std::sync::MutexGuard<'_, Cache> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn size_text(bytes: i64) -> String {
    let b = bytes.max(0) as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.0} MB", b / 1e6)
    } else {
        format!("{:.0} KB", (b / 1e3).max(1.0))
    }
}

/// A stable colour for a platform, from its slug.
fn hue_color(slug: &str, l: f32) -> Color {
    let h = slug
        .bytes()
        .fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32))
        % 360;
    let (s, l) = (0.45f32, l);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h as f32 / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    Color::RGB(
        ((r + m) * 255.0) as u8,
        ((g + m) * 255.0) as u8,
        ((b + m) * 255.0) as u8,
    )
}

const MENU: &[&str] = &["Sync library", "Sign out", "Quit Romulus"];

impl App {
    pub fn new(cache: Arc<Mutex<Cache>>, be: Handle) -> Self {
        let mut app = Self {
            cache,
            be,
            stack: vec![],
            server: String::new(),
            platforms: vec![],
            installed: HashSet::new(),
            downloads: HashMap::new(),
            covers: HashMap::new(),
            pending: vec![],
            frame: 0,
            toast: None,
            syncing: None,
            menu: None,
            battery: platform::battery(),
            battery_at: Instant::now(),
            quit: false,
            wants_text: None,
        };
        app.reload();
        app
    }

    fn reload(&mut self) {
        let c = lock(&self.cache);
        self.platforms = c.platforms().unwrap_or_default();
        self.installed = c.installed_ids().unwrap_or_default().into_iter().collect();
        drop(c);
        // Keep open lists current (a sync may have changed them).
        let fresh: Vec<Option<Vec<RomRow>>> = self
            .stack
            .iter()
            .map(|s| match s {
                Screen::Games { platform, .. } => Some(self.load_roms(platform.as_ref())),
                _ => None,
            })
            .collect();
        for (s, f) in self.stack.iter_mut().zip(fresh) {
            if let (Screen::Games { roms, index, .. }, Some(f)) = (s, f) {
                *roms = f;
                *index = (*index).min(roms.len().saturating_sub(1));
            }
        }
    }

    fn load_roms(&self, p: Option<&PlatformRow>) -> Vec<RomRow> {
        let c = lock(&self.cache);
        match p {
            Some(p) => c.roms(p.id, SortOrder::Title).unwrap_or_default(),
            None => c.installed_roms().unwrap_or_default(),
        }
    }

    fn toast(&mut self, s: impl Into<String>, error: bool) {
        self.toast = Some((s.into(), error, Instant::now()));
    }

    pub fn event(&mut self, e: Evt) {
        match e {
            Evt::Toast(s) => self.toast(s, false),
            Evt::Error(s) => self.toast(s, true),
            Evt::NeedsSignIn(server) => {
                self.server = server.unwrap_or_default();
                self.stack = vec![Screen::Setup(Setup::Address { editing: false })];
            }
            Evt::Pairing { code, url } => {
                if let Some(Screen::Setup(s)) = self.stack.last_mut() {
                    *s = Setup::Pairing {
                        code: Some(code),
                        url,
                    };
                }
            }
            Evt::SignedIn(url) => {
                self.server = url;
                self.stack = vec![Screen::Systems { index: 0 }];
                self.reload();
            }
            Evt::Syncing(s) => self.syncing = Some(s),
            Evt::SyncDone => self.syncing = None,
            Evt::LibraryChanged => self.reload(),
            Evt::Cover { path, w, h, rgba } => {
                // The texture is made on the UI thread in `draw`; keep the pixels.
                self.pending.push((path, w, h, rgba));
            }
            Evt::CoverMissing(path) => {
                self.covers.insert(path, Cover::Missing);
            }
            Evt::Progress { rom, done, total } => {
                self.downloads.insert(rom, (done, total));
            }
            Evt::DownloadEnded(rom) => {
                self.downloads.remove(&rom);
            }
            Evt::Launched => self.quit = true,
        }
    }
}

/// Covers decoded by the backend, waiting for a texture.
type Pending = Vec<(String, u32, u32, Vec<u8>)>;

impl App {
    #[allow(clippy::needless_return)]
    pub fn action(&mut self, a: Action) {
        if let Some(i) = self.menu {
            match a {
                Action::Up => self.menu = Some((i + MENU.len() - 1) % MENU.len()),
                Action::Down => self.menu = Some((i + 1) % MENU.len()),
                Action::Back | Action::Start => self.menu = None,
                Action::Confirm => {
                    self.menu = None;
                    match i {
                        0 => self.be.send(Cmd::Refresh),
                        1 => self.be.send(Cmd::SignOut),
                        _ => self.quit = true,
                    }
                }
                _ => {}
            }
            return;
        }
        let Some(top) = self.stack.last_mut() else {
            return;
        };
        match top {
            Screen::Setup(Setup::Address { editing }) => match a {
                Action::Confirm if !*editing => {
                    *editing = true;
                    self.wants_text = Some(true);
                }
                Action::Confirm | Action::Back if *editing => {
                    *editing = false;
                    self.wants_text = Some(false);
                }
                Action::Start | Action::Triangle => {
                    if self.server.trim().is_empty() {
                        self.toast("Enter your RomM server's address first.", true);
                    } else {
                        let url = self.server.trim().to_string();
                        *top = Screen::Setup(Setup::Pairing {
                            code: None,
                            url: url.clone(),
                        });
                        self.be.send(Cmd::Pair(url));
                    }
                }
                _ => {}
            },
            Screen::Setup(Setup::Pairing { url, .. }) => match a {
                Action::Back => {
                    self.be.send(Cmd::CancelPair);
                    *top = Screen::Setup(Setup::Address { editing: false });
                }
                Action::Confirm => {
                    let url = url.clone();
                    *top = Screen::Setup(Setup::Pairing {
                        code: None,
                        url: url.clone(),
                    });
                    self.be.send(Cmd::Pair(url));
                }
                _ => {}
            },
            Screen::Systems { index } => {
                let n = self.platforms.len() + 1;
                let cols = 3;
                match a {
                    Action::Left => *index = index.saturating_sub(1),
                    Action::Right => *index = (*index + 1).min(n - 1),
                    Action::Up => *index = index.saturating_sub(cols),
                    Action::Down => *index = (*index + cols).min(n - 1),
                    Action::Confirm => {
                        let p = if *index == 0 {
                            None
                        } else {
                            self.platforms.get(*index - 1).cloned()
                        };
                        let roms = self.load_roms(p.as_ref());
                        if roms.is_empty() && p.is_none() {
                            self.toast("Nothing downloaded yet.", false);
                            return;
                        }
                        self.stack.push(Screen::Games {
                            platform: p,
                            roms,
                            index: 0,
                            top: 0,
                        });
                    }
                    Action::Triangle => self.be.send(Cmd::Refresh),
                    Action::Start => self.menu = Some(0),
                    _ => {}
                }
            }
            Screen::Games { roms, index, .. } => {
                let n = roms.len();
                if n == 0 {
                    if a == Action::Back {
                        self.stack.pop();
                    }
                    return;
                }
                let rom = roms[*index].id;
                match a {
                    Action::Up => *index = (*index + n - 1) % n,
                    Action::Down => *index = (*index + 1) % n,
                    Action::L | Action::Left => *index = index.saturating_sub(8),
                    Action::R | Action::Right => *index = (*index + 8).min(n - 1),
                    Action::Back => {
                        self.stack.pop();
                    }
                    Action::Confirm => {
                        if self.downloads.contains_key(&rom) {
                            self.toast("Still downloading.", false);
                        } else if self.installed.contains(&rom) {
                            self.be.send(Cmd::Play(rom));
                        } else {
                            self.downloads.insert(rom, (0, 0));
                            self.be.send(Cmd::Download(rom));
                        }
                    }
                    Action::Square => {
                        if self.downloads.contains_key(&rom) {
                            self.be.send(Cmd::Cancel(rom));
                        } else if self.installed.contains(&rom) {
                            self.be.send(Cmd::Remove(rom));
                        }
                    }
                    Action::Start => self.menu = Some(0),
                    _ => {}
                }
            }
        }
    }

    /// Text from the keyboard for the address field.
    pub fn text(&mut self, t: String, backspace: bool) {
        if let Some(Screen::Setup(Setup::Address { editing: true })) = self.stack.last() {
            if backspace {
                self.server.pop();
            } else if cfg!(target_os = "vita") {
                // The Vita's keyboard hands over the whole text when it closes.
                self.server = t.trim().to_string();
                self.wants_text = Some(false);
                if let Some(Screen::Setup(Setup::Address { editing })) = self.stack.last_mut() {
                    *editing = false;
                }
            } else {
                self.server.push_str(&t);
            }
        }
    }

    pub fn editing(&self) -> bool {
        matches!(
            self.stack.last(),
            Some(Screen::Setup(Setup::Address { editing: true }))
        )
    }
}

// ---- drawing ----

struct Hint(&'static str, &'static str);

fn button_icon(g: &mut Gfx, kind: &str, x: i32, y: i32) -> i32 {
    let s = 22;
    let cy = y + s / 2;
    let cx = x + s / 2;
    match kind {
        "x" | "o" | "sq" | "tri" => {
            g.rrect(x, y, s, s, s / 2, rgb(0x2a2f3b));
            let (col, k) = match kind {
                "x" => (rgb(0x7cb2e8), 0),
                "o" => (rgb(0xff6b6b), 1),
                "sq" => (rgb(0xe399c8), 2),
                _ => (rgb(0x40e2a0), 3),
            };
            g.canvas.set_draw_color(col);
            match k {
                0 => {
                    for o in -1..=1 {
                        let _ = g
                            .canvas
                            .draw_line((cx - 5 + o, cy - 5), (cx + 5 + o, cy + 5));
                        let _ = g
                            .canvas
                            .draw_line((cx + 5 + o, cy - 5), (cx - 5 + o, cy + 5));
                    }
                }
                1 => {
                    g.rrect(cx - 6, cy - 6, 12, 12, 6, col);
                    g.rrect(cx - 4, cy - 4, 8, 8, 4, rgb(0x2a2f3b));
                }
                2 => {
                    g.rect(cx - 5, cy - 5, 10, 2, col);
                    g.rect(cx - 5, cy + 3, 10, 2, col);
                    g.rect(cx - 5, cy - 5, 2, 10, col);
                    g.rect(cx + 3, cy - 5, 2, 10, col);
                }
                _ => {
                    for o in 0..2 {
                        let _ = g.canvas.draw_line((cx, cy - 6 + o), (cx - 6 + o, cy + 4));
                        let _ = g.canvas.draw_line((cx, cy - 6 + o), (cx + 6 - o, cy + 4));
                        let _ = g
                            .canvas
                            .draw_line((cx - 6, cy + 4 - o), (cx + 6, cy + 4 - o));
                    }
                }
            }
            s
        }
        label => {
            let w = g.measure(label, 12, Weight::Bold) + 14;
            g.rrect(x, y, w, s, s / 2, rgb(0x2a2f3b));
            g.text(label, x + 7, y + 3, 12, Weight::Bold, rgb(TEXT));
            w
        }
    }
}

fn footer(g: &mut Gfx, hints: &[Hint]) {
    let y = H - FOOTER_H + 9;
    // Right-aligned: measure first.
    let mut widths = vec![];
    for Hint(b, l) in hints {
        let bw = match *b {
            "x" | "o" | "sq" | "tri" => 22,
            label => g.measure(label, 12, Weight::Bold) + 14,
        };
        widths.push(bw + 8 + g.measure(l, 15, Weight::Regular));
    }
    let total: i32 = widths.iter().sum::<i32>() + 22 * (hints.len() as i32 - 1).max(0);
    let mut x = W - PAD - total;
    for (Hint(b, l), w) in hints.iter().zip(widths) {
        let bw = button_icon(g, b, x, y);
        g.text(l, x + bw + 8, y + 1, 15, Weight::Regular, rgb(MUTED));
        x += w + 22;
    }
}

impl App {
    fn header(&mut self, g: &mut Gfx, title: &str, sub: &str) {
        let tw = g.text(&title.to_uppercase(), PAD, 16, 15, Weight::Bold, rgb(TEXT));
        if !sub.is_empty() {
            g.text(sub, PAD + tw + 12, 16, 15, Weight::Regular, rgb(MUTED));
        }
        let mut x = W - PAD;
        if let Some((pct, charging)) = self.battery {
            let s = format!("{pct}%{}", if charging { " ⚡" } else { "" });
            let w = g.measure(&s, 15, Weight::Bold);
            x -= w;
            let col = if pct <= 15 && !charging {
                DANGER
            } else {
                TEXT_2
            };
            g.text(&s, x, 16, 15, Weight::Bold, rgb(col));
            // Battery outline.
            x -= 34;
            g.rframe(x + 2, 20, 22, 11, 2, 2, rgb(col), rgb(BG));
            g.rect(x + 4, 22, (18 * pct as i32 / 100).max(1), 7, rgb(col));
            g.rect(x + 26, 23, 2, 5, rgb(col));
            x -= 18;
        }
        if let Some(s) = &self.syncing {
            let s = s.clone();
            let w = g.measure(&s, 14, Weight::Regular);
            g.text(&s, x - w, 17, 14, Weight::Regular, rgb(ACCENT));
        }
    }

    fn take_pending(&mut self, g: &mut Gfx) {
        for (path, w, h, px) in std::mem::take(&mut self.pending) {
            if let Some(img) = g.image(w, h, &px) {
                self.covers.insert(path, Cover::Ready(img, self.frame));
            }
        }
        // Forget the least recently drawn covers.
        let ready = self
            .covers
            .values()
            .filter(|c| matches!(c, Cover::Ready(..)))
            .count();
        if ready > MAX_COVERS {
            let mut by_age: Vec<(u64, String)> = self
                .covers
                .iter()
                .filter_map(|(k, c)| match c {
                    Cover::Ready(_, f) => Some((*f, k.clone())),
                    _ => None,
                })
                .collect();
            by_age.sort();
            for (_, k) in by_age.into_iter().take(ready - MAX_COVERS) {
                self.covers.remove(&k);
            }
        }
    }

    /// Draw a cover (asking the backend for it the first time), or a placeholder.
    #[allow(clippy::too_many_arguments)]
    fn cover(
        &mut self,
        g: &mut Gfx,
        path: Option<&str>,
        title: &str,
        slug: &str,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ) {
        g.rrect(x, y, w, h, 10, hue_color(slug, 0.22));
        let Some(path) = path else {
            let lines = g.wrap(title, 16, Weight::Bold, w - 24, 4);
            for (i, l) in lines.iter().enumerate() {
                g.text(
                    l,
                    x + 12,
                    y + h - 24 - (lines.len() - i) as i32 * 21,
                    16,
                    Weight::Bold,
                    rgb(TEXT),
                );
            }
            return;
        };
        match self.covers.get_mut(path) {
            None => {
                self.covers.insert(path.to_string(), Cover::Loading);
                self.be.send(Cmd::Cover(path.to_string()));
            }
            Some(Cover::Ready(img, used)) => {
                *used = self.frame;
                g.draw_cover(img, x, y, w, h, 255);
                // Round the corners by painting the background over them.
                return;
            }
            _ => {}
        }
        let lines = g.wrap(title, 16, Weight::Bold, w - 24, 4);
        for (i, l) in lines.iter().enumerate() {
            g.text(
                l,
                x + 12,
                y + h - 24 - (lines.len() - i) as i32 * 21,
                16,
                Weight::Bold,
                rgb(TEXT),
            );
        }
    }

    pub fn draw(&mut self, g: &mut Gfx) {
        self.frame += 1;
        if self.battery_at.elapsed() > Duration::from_secs(30) {
            self.battery = platform::battery();
            self.battery_at = Instant::now();
        }
        self.take_pending(g);
        g.clear(rgb(BG));
        match self.stack.last() {
            None => {
                g.text_center("Romulus", W / 2, H / 2 - 20, 28, Weight::Bold, rgb(TEXT));
            }
            Some(Screen::Setup(_)) => self.draw_setup(g),
            Some(Screen::Systems { .. }) => self.draw_systems(g),
            Some(Screen::Games { .. }) => self.draw_games(g),
        }
        if let Some(i) = self.menu {
            self.draw_menu(g, i);
        }
        self.draw_toast(g);
    }

    fn draw_setup(&mut self, g: &mut Gfx) {
        let Some(Screen::Setup(s)) = self.stack.last() else {
            return;
        };
        let s = s.clone();
        self.header(g, "Romulus", "Sign in to RomM");
        match s {
            Setup::Address { editing } => {
                g.text(
                    "Your RomM server",
                    PAD * 2,
                    110,
                    28,
                    Weight::Bold,
                    rgb(TEXT),
                );
                g.text(
                    "The address you open RomM at in a browser, e.g. http://192.168.1.20:8080",
                    PAD * 2,
                    152,
                    16,
                    Weight::Regular,
                    rgb(MUTED),
                );
                let (x, y, w, h) = (PAD * 2, 196, W - PAD * 4, 56);
                g.rframe(
                    x,
                    y,
                    w,
                    h,
                    12,
                    2,
                    rgb(if editing { ACCENT } else { SURFACE_2 }),
                    rgb(SURFACE),
                );
                let shown = if self.server.is_empty() {
                    ("http://", MUTED)
                } else {
                    (self.server.as_str(), TEXT)
                };
                let s = shown.0.to_string();
                let tw = g.text_fit(
                    &s,
                    x + 18,
                    y + 14,
                    20,
                    Weight::Regular,
                    rgb(shown.1),
                    w - 36,
                );
                if editing && (self.frame / 30).is_multiple_of(2) {
                    g.rect(x + 20 + tw, y + 14, 2, 26, rgb(ACCENT));
                }
                g.text(
                    "Then approve this Vita on your phone or PC with the code shown next.",
                    PAD * 2,
                    280,
                    16,
                    Weight::Regular,
                    rgb(TEXT_2),
                );
                if editing {
                    footer(g, &[Hint("x", "Done")]);
                } else {
                    footer(g, &[Hint("x", "Edit"), Hint("tri", "Continue")]);
                }
            }
            Setup::Pairing { code, url } => {
                let (code, url) = (code.clone(), url.clone());
                match code {
                    None => {
                        g.text_center(
                            "Connecting to RomM…",
                            W / 2,
                            230,
                            24,
                            Weight::Bold,
                            rgb(TEXT),
                        );
                        g.text_center(&url, W / 2, 268, 16, Weight::Regular, rgb(MUTED));
                    }
                    Some(code) => {
                        g.text(
                            "Approve this Vita",
                            PAD * 2,
                            96,
                            28,
                            Weight::Bold,
                            rgb(TEXT),
                        );
                        let lines = g.wrap(
                            "Scan the code with your phone, or open the address below in a browser where you're signed in to RomM, and enter this code:",
                            16,
                            Weight::Regular,
                            480,
                            4,
                        );
                        for (i, l) in lines.iter().enumerate() {
                            g.text(
                                l,
                                PAD * 2,
                                140 + i as i32 * 22,
                                16,
                                Weight::Regular,
                                rgb(TEXT_2),
                            );
                        }
                        g.text(&code, PAD * 2, 240, 44, Weight::Bold, rgb(ACCENT));
                        let addr = g.fit(&url, 14, Weight::Regular, 480);
                        g.text(&addr, PAD * 2, 304, 14, Weight::Regular, rgb(MUTED));
                        draw_qr(g, &url, W - PAD * 2 - 300, 96, 300);
                    }
                }
                footer(g, &[Hint("x", "New code"), Hint("o", "Back")]);
            }
        }
    }

    fn draw_systems(&mut self, g: &mut Gfx) {
        let Some(&Screen::Systems { index }) = self.stack.last() else {
            return;
        };
        let count: i64 = self.platforms.iter().map(|p| p.rom_count).sum();
        self.header(
            g,
            "Romulus",
            &format!("{} systems · {} games", self.platforms.len(), count),
        );
        let cols = 3;
        let gap = 16;
        let tw = (W - PAD * 2 - gap * (cols - 1)) / cols;
        let th = 116;
        let area_top = HEADER_H + 8;
        let area_h = H - FOOTER_H - area_top;
        let row = index as i32 / cols;
        let visible_rows = (area_h + gap) / (th + gap);
        let first_row = (row - visible_rows + 1).max(0);
        let n = self.platforms.len() + 1;
        for i in 0..n {
            let r = i as i32 / cols - first_row;
            if r < 0 || r >= visible_rows {
                continue;
            }
            let c = i as i32 % cols;
            let x = PAD + c * (tw + gap);
            let y = area_top + r * (th + gap);
            let focused = i == index;
            let (name, sub, slug) = if i == 0 {
                (
                    "On this Vita".to_string(),
                    format!("{} downloaded", self.installed.len()),
                    "installed".to_string(),
                )
            } else {
                let p = &self.platforms[i - 1];
                let runner = systems::runner(&p.slug, &p.fs_slug);
                let how = match runner {
                    Runner::RetroArch(_) => "",
                    Runner::Adrenaline => " · Adrenaline",
                    Runner::Vita => " · Vita",
                    Runner::Unsupported => " · download only",
                };
                (
                    p.name.clone(),
                    format!("{} games{how}", p.rom_count),
                    p.slug.clone(),
                )
            };
            if focused {
                g.rrect(x - 3, y - 3, tw + 6, th + 6, 17, rgb(ACCENT));
            }
            g.rrect(
                x,
                y,
                tw,
                th,
                14,
                hue_color(&slug, if focused { 0.26 } else { 0.18 }),
            );
            g.text(
                &slug.to_uppercase(),
                x + 16,
                y + 14,
                12,
                Weight::Bold,
                hue_color(&slug, 0.72),
            );
            let lines = g.wrap(&name, 19, Weight::Bold, tw - 32, 2);
            let base = y + th - 34 - lines.len() as i32 * 24;
            for (k, l) in lines.iter().enumerate() {
                g.text(l, x + 16, base + k as i32 * 24, 19, Weight::Bold, rgb(TEXT));
            }
            g.text_fit(
                &sub,
                x + 16,
                y + th - 30,
                14,
                Weight::Regular,
                rgb(TEXT_2),
                tw - 32,
            );
        }
        footer(
            g,
            &[
                Hint("x", "Open"),
                Hint("tri", "Sync"),
                Hint("START", "Menu"),
            ],
        );
    }

    fn draw_games(&mut self, g: &mut Gfx) {
        let Some(Screen::Games {
            platform,
            roms,
            index,
            top,
        }) = self.stack.last_mut()
        else {
            return;
        };
        let title = platform
            .as_ref()
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "On this Vita".into());
        let slug = platform
            .as_ref()
            .map(|p| p.slug.clone())
            .unwrap_or_default();
        let fs_slug = platform
            .as_ref()
            .map(|p| p.fs_slug.clone())
            .unwrap_or_default();
        let index = *index;
        let row_h = 38;
        let list_top = HEADER_H + 6;
        let list_h = H - FOOTER_H - list_top - 6;
        let rows = (list_h / row_h) as usize;
        if index < *top {
            *top = index;
        } else if index >= *top + rows {
            *top = index + 1 - rows;
        }
        let top = *top;
        let visible: Vec<RomRow> = roms.iter().skip(top).take(rows).cloned().collect();
        let n = roms.len();
        let current = roms.get(index).cloned();
        self.header(g, &title, &format!("{n} games"));

        let list_w = 470;
        for (k, r) in visible.iter().enumerate() {
            let i = top + k;
            let y = list_top + k as i32 * row_h;
            let focused = i == index;
            if focused {
                g.rrect(PAD - 8, y, list_w, row_h - 4, 9, rgb(ACCENT));
            }
            let mut right = PAD - 8 + list_w - 12;
            if let Some((done, total)) = self.downloads.get(&r.id) {
                let pct = if *total > 0 { done * 100 / total } else { 0 };
                let s = format!("{pct}%");
                let w = g.measure(&s, 14, Weight::Bold);
                right -= w;
                g.text(
                    &s,
                    right,
                    y + 9,
                    14,
                    Weight::Bold,
                    rgb(if focused { TEXT } else { ACCENT }),
                );
                right -= 10;
            } else if self.installed.contains(&r.id) {
                right -= 10;
                g.rrect(
                    right,
                    y + 13,
                    10,
                    10,
                    5,
                    rgb(if focused { TEXT } else { OK }),
                );
                right -= 10;
            }
            let col = if focused { TEXT } else { TEXT_2 };
            let weight = if focused {
                Weight::Bold
            } else {
                Weight::Regular
            };
            g.text_fit(
                &r.title,
                PAD + 6,
                y + 7,
                17,
                weight,
                rgb(col),
                right - PAD - 12,
            );
        }
        if n > rows {
            // Scroll position.
            let track = list_h - 8;
            let bar = (track * rows as i32 / n as i32).max(24);
            let y = list_top + (track - bar) * top as i32 / (n - rows).max(1) as i32;
            g.rrect(PAD - 16, y, 4, bar, 2, rgb(SURFACE_2));
        }

        // Detail panel.
        let px = PAD + list_w + 10;
        let pw = W - px - PAD;
        g.rrect(px, list_top, pw, list_h, 14, rgb(SURFACE));
        let mut hints = vec![];
        if let Some(r) = current {
            let (slug, fs_slug) = if platform_is_none(&slug) {
                self.platform_of(r.platform_id)
            } else {
                (slug, fs_slug)
            };
            let cw = 168;
            let ch = 224;
            self.cover(
                g,
                r.cover_large.as_deref().or(r.cover_small.as_deref()),
                &r.title,
                &slug,
                px + 16,
                list_top + 16,
                cw,
                ch,
            );
            let tx = px + 16 + cw + 16;
            let tw = pw - (tx - px) - 16;
            let lines = g.wrap(&r.title, 20, Weight::Bold, tw, 4);
            let mut y = list_top + 18;
            for l in &lines {
                g.text(l, tx, y, 20, Weight::Bold, rgb(TEXT));
                y += 26;
            }
            y += 6;
            g.text(
                &size_text(r.size_bytes),
                tx,
                y,
                15,
                Weight::Regular,
                rgb(MUTED),
            );
            y += 24;
            let runner = systems::runner(&slug, &fs_slug);
            let how = match runner {
                Runner::RetroArch(core) => format!("RetroArch · {core}"),
                Runner::Adrenaline => "Adrenaline · ux0:pspemu/ISO".into(),
                Runner::Vita => "Vita app (VPK)".into(),
                Runner::Unsupported => "No emulator on the Vita yet".into(),
            };
            g.text_fit(&how, tx, y, 15, Weight::Regular, rgb(MUTED), tw);

            let by = list_top + ch + 36;
            let bx = px + 16;
            let bw = pw - 32;
            if let Some((done, total)) = self.downloads.get(&r.id).copied() {
                let frac = if total > 0 {
                    done as f64 / total as f64
                } else {
                    0.0
                };
                g.text(
                    &if total > 0 {
                        format!(
                            "Downloading {} of {}",
                            size_text(done as i64),
                            size_text(total as i64)
                        )
                    } else {
                        "Starting download…".into()
                    },
                    bx,
                    by,
                    15,
                    Weight::Regular,
                    rgb(TEXT_2),
                );
                g.rrect(bx, by + 28, bw, 10, 5, rgb(SURFACE_2));
                g.rrect(bx, by + 28, ((bw as f64) * frac) as i32, 10, 5, rgb(ACCENT));
                hints.push(Hint("sq", "Stop"));
            } else if self.installed.contains(&r.id) {
                g.rrect(bx, by, bw, 46, 12, rgb(ACCENT));
                let label = match runner {
                    Runner::RetroArch(_) => "Play",
                    Runner::Adrenaline => "Open Adrenaline",
                    _ => "How to play",
                };
                g.text_center(label, bx + bw / 2, by + 11, 19, Weight::Bold, rgb(TEXT));
                g.text("On this Vita", bx, by + 58, 14, Weight::Regular, rgb(OK));
                hints.push(Hint(
                    "x",
                    if label == "Play" {
                        "Play"
                    } else {
                        "How to play"
                    },
                ));
                hints.push(Hint("sq", "Delete"));
            } else {
                g.rframe(bx, by, bw, 46, 12, 2, rgb(ACCENT), rgb(SURFACE));
                g.text_center(
                    "Download",
                    bx + bw / 2,
                    by + 11,
                    19,
                    Weight::Bold,
                    rgb(ACCENT),
                );
                hints.push(Hint("x", "Download"));
            }
        }
        hints.push(Hint("o", "Back"));
        footer(g, &hints);
    }

    fn platform_of(&self, id: i64) -> (String, String) {
        self.platforms
            .iter()
            .find(|p| p.id == id)
            .map(|p| (p.slug.clone(), p.fs_slug.clone()))
            .unwrap_or_default()
    }

    fn draw_menu(&mut self, g: &mut Gfx, focus: usize) {
        g.rect(0, 0, W, H, rgba(0, 170));
        let (w, h) = (360, 40 + MENU.len() as i32 * 48);
        let (x, y) = ((W - w) / 2, (H - h) / 2);
        g.rrect(x, y, w, h, 16, rgb(SURFACE_2));
        for (i, item) in MENU.iter().enumerate() {
            let iy = y + 20 + i as i32 * 48;
            if i == focus {
                g.rrect(x + 12, iy, w - 24, 42, 10, rgb(ACCENT));
            }
            g.text(
                item,
                x + 28,
                iy + 10,
                18,
                Weight::Bold,
                rgb(if i == focus { TEXT } else { TEXT_2 }),
            );
        }
        footer(g, &[Hint("x", "Select"), Hint("o", "Close")]);
    }

    fn draw_toast(&mut self, g: &mut Gfx) {
        let Some((msg, err, at)) = &self.toast else {
            return;
        };
        let life = if *err { 6.0 } else { 3.5 };
        let age = at.elapsed().as_secs_f32();
        if age > life {
            self.toast = None;
            return;
        }
        let (msg, err) = (msg.clone(), *err);
        let lines = g.wrap(&msg, 16, Weight::Regular, 640, 3);
        let w = lines
            .iter()
            .map(|l| g.measure(l, 16, Weight::Regular))
            .max()
            .unwrap_or(0)
            + 36;
        let h = lines.len() as i32 * 22 + 22;
        let x = (W - w) / 2;
        let y = H - FOOTER_H - h - 12;
        let a = ((life - age) * 4.0).clamp(0.0, 1.0);
        g.rrect(
            x,
            y,
            w,
            h,
            12,
            rgba(if err { 0x5a1f22 } else { 0x2a2f3b }, (a * 245.0) as u8),
        );
        for (i, l) in lines.iter().enumerate() {
            g.text(
                l,
                x + 18,
                y + 10 + i as i32 * 22,
                16,
                Weight::Regular,
                rgba(TEXT, (a * 255.0) as u8),
            );
        }
    }
}

fn platform_is_none(slug: &str) -> bool {
    slug.is_empty()
}

fn draw_qr(g: &mut Gfx, text: &str, x: i32, y: i32, size: i32) {
    let Ok(code) = qrcode::QrCode::new(text.as_bytes()) else {
        return;
    };
    let n = code.width() as i32;
    let quiet = 2;
    let m = size / (n + quiet * 2);
    let total = m * (n + quiet * 2);
    g.rrect(x, y, total, total, 10, rgb(0xffffff));
    let colors = code.to_colors();
    for (i, c) in colors.iter().enumerate() {
        if *c == qrcode::Color::Dark {
            let (cx, cy) = (i as i32 % n, i as i32 / n);
            g.rect(x + (cx + quiet) * m, y + (cy + quiet) * m, m, m, rgb(0));
        }
    }
}
