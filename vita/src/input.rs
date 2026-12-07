//! Buttons → actions, with key repeat for held directions.
//!
//! On the Vita the built-in controls are SDL joystick 0 with a fixed button order; on a
//! PC a keyboard or game controller stands in (arrows, Enter = ✕, Escape = ○).

use sdl2::controller::Button;
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Up,
    Down,
    Left,
    Right,
    /// ✕: confirm.
    Confirm,
    /// ○: back.
    Back,
    /// □
    Square,
    /// △
    Triangle,
    L,
    R,
    Start,
    Select,
}

const FIRST_REPEAT: Duration = Duration::from_millis(380);
const REPEAT: Duration = Duration::from_millis(75);

#[derive(Default)]
pub struct Input {
    held: Option<(Action, Instant, Instant)>,
    /// Text typed (PC keyboard) or entered with the Vita's on-screen keyboard.
    pub text: Option<String>,
}

/// SDL's Vita joystick button order.
fn vita_button(b: u8) -> Option<Action> {
    Some(match b {
        0 => Action::Triangle,
        1 => Action::Back,
        2 => Action::Confirm,
        3 => Action::Square,
        4 => Action::L,
        5 => Action::R,
        6 => Action::Down,
        7 => Action::Left,
        8 => Action::Up,
        9 => Action::Right,
        10 => Action::Select,
        11 => Action::Start,
        _ => return None,
    })
}

fn pad_button(b: Button) -> Option<Action> {
    Some(match b {
        Button::DPadUp => Action::Up,
        Button::DPadDown => Action::Down,
        Button::DPadLeft => Action::Left,
        Button::DPadRight => Action::Right,
        Button::A => Action::Confirm,
        Button::B => Action::Back,
        Button::X => Action::Square,
        Button::Y => Action::Triangle,
        Button::LeftShoulder => Action::L,
        Button::RightShoulder => Action::R,
        Button::Start => Action::Start,
        Button::Back => Action::Select,
        _ => return None,
    })
}

fn key(k: Keycode) -> Option<Action> {
    Some(match k {
        Keycode::Up => Action::Up,
        Keycode::Down => Action::Down,
        Keycode::Left => Action::Left,
        Keycode::Right => Action::Right,
        Keycode::Return | Keycode::Space => Action::Confirm,
        Keycode::Escape | Keycode::Backspace => Action::Back,
        Keycode::X => Action::Square,
        Keycode::Y => Action::Triangle,
        Keycode::Q => Action::L,
        Keycode::E => Action::R,
        Keycode::F1 => Action::Start,
        Keycode::Tab => Action::Select,
        _ => return None,
    })
}

fn repeats(a: Action) -> bool {
    matches!(
        a,
        Action::Up | Action::Down | Action::Left | Action::Right | Action::L | Action::R
    )
}

impl Input {
    /// Turn one SDL event into actions (pushed onto `out`). Returns false on quit.
    pub fn event(&mut self, e: &Event, out: &mut Vec<Action>) -> bool {
        let (pressed, released) = match *e {
            Event::Quit { .. } => return false,
            Event::TextInput { ref text, .. } => {
                self.text.get_or_insert_with(String::new).push_str(text);
                (None, None)
            }
            Event::KeyDown {
                keycode: Some(k),
                repeat: false,
                ..
            } => (key(k), None),
            Event::KeyUp {
                keycode: Some(k), ..
            } => (None, key(k)),
            Event::JoyButtonDown { button_idx, .. } if cfg!(target_os = "vita") => {
                (vita_button(button_idx), None)
            }
            Event::JoyButtonUp { button_idx, .. } if cfg!(target_os = "vita") => {
                (None, vita_button(button_idx))
            }
            Event::ControllerButtonDown { button, .. } => (pad_button(button), None),
            Event::ControllerButtonUp { button, .. } => (None, pad_button(button)),
            _ => (None, None),
        };
        if let Some(a) = pressed {
            out.push(a);
            if repeats(a) {
                let now = Instant::now();
                self.held = Some((a, now, now));
            }
        }
        if let Some(a) = released
            && self.held.is_some_and(|(h, _, _)| h == a)
        {
            self.held = None;
        }
        true
    }

    /// Repeats for a held direction, once per frame.
    pub fn tick(&mut self, out: &mut Vec<Action>) {
        if let Some((a, since, last)) = &mut self.held {
            let now = Instant::now();
            if now.duration_since(*since) >= FIRST_REPEAT && now.duration_since(*last) >= REPEAT {
                *last = now;
                out.push(*a);
            }
        }
    }
}
