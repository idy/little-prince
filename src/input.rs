//! Buttons from the keyboard, raylib's gamepads and, on Gizlet OS, the
//! handheld's own evdev devices, merged into one pad each frame.
//!
//! Keys and controller buttons follow the mapping a Gizlet Launcher passes in
//! `GIZLET_INPUT_CONFIG` ([`crate::input_config`]). By default arrows or WASD
//! move; Space, Enter or K is A; Backspace or J is B; I is X; U is Y; Esc or P
//! is Start; Tab is Select. L1 and R1 (Q and E) turn the camera left and
//! right, and R and F push the right stick up and down.

use crate::input_config::{self, InputConfig};
use std::sync::OnceLock;

/// A physical button. Face buttons are named by position, Nintendo style:
/// A right, B bottom, X top, Y left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(all(target_os = "linux", feature = "gizlet-os")), allow(dead_code))]
pub enum Button {
    Up,
    Down,
    Left,
    Right,
    A,
    B,
    X,
    Y,
    L1,
    R1,
    L2,
    R2,
    Select,
    Start,
    Home,
    L3,
    R3,
    VolumeUp,
    VolumeDown,
    Power,
}

pub const BUTTONS: usize = 20;

/// The physical state of the controls this frame.
#[derive(Clone, Default)]
pub struct RawPad {
    #[cfg_attr(not(all(target_os = "linux", feature = "gizlet-os")), allow(dead_code))]
    pub buttons: [bool; BUTTONS],
    /// Left X/Y and right X/Y in -1..1, then the left and right triggers in 0..1.
    pub axes: [f32; 6],
}

impl RawPad {
    pub fn set(&mut self, b: Button) {
        self.buttons[b as usize] = true;
    }

    /// Keeps the strongest deflection reported for this axis.
    pub fn merge_axis(&mut self, slot: usize, value: f32) {
        let axis = &mut self.axes[slot];
        if value.abs() > axis.abs() {
            *axis = value;
        }
    }

    /// Presses the D-pad direction the left stick is pushed past 0.6, or
    /// past its dead zone when that is larger, so menus move with the stick.
    fn stick_directions(&mut self, dead: f32) {
        let edge = dead.max(0.6);
        let (x, y) = (self.axes[0], self.axes[1]);
        if y < -edge {
            self.set(Button::Up);
        }
        if y > edge {
            self.set(Button::Down);
        }
        if x < -edge {
            self.set(Button::Left);
        }
        if x > edge {
            self.set(Button::Right);
        }
    }
}

/// The Gizlet buttons in [`input_config::TARGETS`] order.
const MAPPED: [Button; input_config::BUTTONS] = [
    Button::Up,
    Button::Down,
    Button::Left,
    Button::Right,
    Button::A,
    Button::B,
    Button::X,
    Button::Y,
    Button::L1,
    Button::R1,
    Button::L2,
    Button::R2,
    Button::Select,
    Button::Start,
    Button::L3,
    Button::R3,
];

/// The Launcher's key and controller mapping, or the defaults.
fn config() -> &'static InputConfig {
    static CONFIG: OnceLock<InputConfig> = OnceLock::new();
    CONFIG.get_or_init(InputConfig::load)
}

const DIRS: [Button; 4] = [Button::Up, Button::Down, Button::Left, Button::Right];

/// Menu auto-repeat for one direction: how long it has now been held, and
/// whether it repeats this frame. It repeats only while still held, first
/// after 0.38 s and then every 0.11 s.
fn repeat(held: f32, down: bool, dt: f32) -> (f32, bool) {
    const FIRST: f32 = 0.38;
    const EVERY: f32 = 0.11;
    if !down {
        return (0.0, false);
    }
    let now = held + dt;
    let fires = held >= FIRST && ((held - FIRST) / EVERY).floor() != ((now - FIRST) / EVERY).floor();
    (now, fires)
}

/// Applies the walking dead zone and caps speed at full stick deflection.
fn walking_stick(x: f32, y: f32, dead: f32) -> (f32, f32) {
    let magnitude = x.hypot(y);
    if magnitude > dead {
        let scale = magnitude.max(1.0);
        (x / scale, y / scale)
    } else {
        (0.0, 0.0)
    }
}

/// The camera stick past its dead zone, ramping up from zero so small pushes
/// give fine control.
fn camera_stick(x: f32, y: f32, dead: f32) -> (f32, f32) {
    let (x, y) = input_config::deadzone((x, y), dead);
    let m = x.hypot(y);
    (x * m, y * m)
}

pub struct Controls {
    cur: [bool; BUTTONS],
    prev: [bool; BUTTONS],
    /// Seconds each direction has been held, for menu auto-repeat.
    held: [f32; 4],
    repeat: [bool; 4],
    stick: (f32, f32),
    look: (f32, f32),
    swap_ab: bool,
    /// Buttons a `LITTLEPRINCE_SCRIPT` replay holds down.
    pub scripted: Vec<Button>,
    /// During a replay only its buttons count: a key or gamepad touched
    /// meanwhile would take over autoplay and change what is checked.
    pub replay: bool,
    #[cfg(all(target_os = "linux", feature = "gizlet-os"))]
    evdev: crate::evdev::Evdev,
}

impl Controls {
    pub fn new() -> Controls {
        Controls {
            cur: [false; BUTTONS],
            prev: [false; BUTTONS],
            held: [0.0; 4],
            repeat: [false; 4],
            stick: (0.0, 0.0),
            look: (0.0, 0.0),
            swap_ab: config().swap_ab(),
            scripted: Vec::new(),
            replay: false,
            #[cfg(all(target_os = "linux", feature = "gizlet-os"))]
            evdev: crate::evdev::Evdev::default(),
        }
    }

    #[cfg_attr(not(all(target_os = "linux", feature = "gizlet-os")), allow(unused_variables))]
    pub fn poll(&mut self, dt: f32, time: f64) {
        let mut pad = RawPad::default();
        if !self.replay {
            self.read_devices(&mut pad, time);
        }
        if self.swap_ab {
            pad.buttons.swap(Button::A as usize, Button::B as usize);
        }
        for b in &self.scripted {
            pad.set(*b);
        }
        self.apply(pad, dt);
    }

    /// The keyboard, gamepads and the handheld's own buttons.
    #[cfg_attr(not(all(target_os = "linux", feature = "gizlet-os")), allow(unused_variables))]
    fn read_devices(&mut self, pad: &mut RawPad, time: f64) {
        #[cfg(all(target_os = "linux", feature = "gizlet-os"))]
        let handheld = {
            self.evdev.poll(time);
            self.evdev.state(pad)
        };
        #[cfg(not(all(target_os = "linux", feature = "gizlet-os")))]
        let handheld = false;
        // The handheld's own devices replace raylib's view of the same gamepad.
        let mapped = config().resolve(&input_config::read_raylib(!handheld));
        for (b, down) in MAPPED.into_iter().zip(mapped.buttons) {
            if down {
                pad.set(b);
            }
        }
        for (s, (x, y)) in mapped.raw.into_iter().enumerate() {
            pad.merge_axis(2 * s, x);
            pad.merge_axis(2 * s + 1, y);
        }
    }

    fn apply(&mut self, mut pad: RawPad, dt: f32) {
        let [walk, camera] = config().deadzone;
        self.stick = walking_stick(pad.axes[0], pad.axes[1], walk);
        // The right stick turns the camera, and L1 and R1 turn it left and right.
        self.look = camera_stick(pad.axes[2], pad.axes[3], camera);
        let turn = pad.buttons[Button::R1 as usize] as i32 as f32 - pad.buttons[Button::L1 as usize] as i32 as f32;
        if turn != 0.0 {
            self.look.0 = turn;
        }
        pad.stick_directions(walk);
        self.prev = self.cur;
        self.cur = pad.buttons;
        for (i, d) in DIRS.iter().enumerate() {
            (self.held[i], self.repeat[i]) = repeat(self.held[i], self.cur[*d as usize], dt);
        }
    }

    pub fn down(&self, b: Button) -> bool {
        self.cur[b as usize]
    }

    pub fn pressed(&self, b: Button) -> bool {
        self.cur[b as usize] && !self.prev[b as usize]
    }

    /// Pressed, or repeating while held: for menu directions.
    #[allow(dead_code)]
    pub fn nav(&self, b: Button) -> bool {
        self.pressed(b) || DIRS.iter().position(|d| *d == b).is_some_and(|i| self.repeat[i])
    }

    /// The camera stick: right (+x) and down (+y), each -1..1.
    pub fn look(&self) -> (f32, f32) {
        self.look
    }

    /// The walking direction: the stick when it is pushed, else the D-pad.
    pub fn movement(&self) -> (f32, f32) {
        if self.stick != (0.0, 0.0) {
            return self.stick;
        }
        let mut x = 0.0;
        let mut y = 0.0;
        if self.down(Button::Left) {
            x -= 1.0;
        }
        if self.down(Button::Right) {
            x += 1.0;
        }
        if self.down(Button::Up) {
            y -= 1.0;
        }
        if self.down(Button::Down) {
            y += 1.0;
        }
        let l: f32 = f32::hypot(x, y);
        if l > 0.0 {
            (x / l, y / l)
        } else {
            (0.0, 0.0)
        }
    }

    /// The button label to show for an action, after the A/B swap.
    #[allow(dead_code)]
    pub fn label(&self, b: Button) -> &'static str {
        match (b, self.swap_ab) {
            (Button::A, false) | (Button::B, true) => "A",
            (Button::A, true) | (Button::B, false) => "B",
            (Button::X, _) => "X",
            (Button::Y, _) => "Y",
            (Button::Start, _) => "Start",
            (Button::Select, _) => "Select",
            _ => "",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{camera_stick, repeat, walking_stick, Button, RawPad};

    #[test]
    fn idle_controller_preserves_active_sticks_and_triggers() {
        let active = [-0.7, 0.2, -0.9, 0.6, 0.5, 1.0];
        for active_first in [true, false] {
            let mut pad = RawPad::default();
            let idle = [0.0; 6];
            let controllers = if active_first { [active, idle] } else { [idle, active] };
            for axes in controllers {
                for (slot, value) in axes.into_iter().enumerate() {
                    pad.merge_axis(slot, value);
                }
            }
            assert_eq!(pad.axes, active);
            pad.merge_axis(1, -0.4);
            assert_eq!(pad.axes[1], -0.4);
        }
    }

    #[test]
    fn walking_stick_caps_diagonal_speed() {
        let (x, y) = walking_stick(1.0, -1.0, 0.2);
        assert!((x.hypot(y) - 1.0).abs() < 1e-6);
        assert_eq!(x, -y);
        assert!(x > 0.0);
        assert_eq!(walking_stick(1.0, 0.0, 0.2), (1.0, 0.0));
        assert_eq!(walking_stick(0.3, -0.4, 0.2), (0.3, -0.4));
        assert_eq!(walking_stick(0.1, 0.1, 0.2), (0.0, 0.0));
        assert_eq!(walking_stick(0.3, -0.4, 0.5), (0.0, 0.0));
    }

    #[test]
    fn camera_stick_ramps_up_from_its_dead_zone() {
        assert_eq!(camera_stick(0.1, 0.1, 0.18), (0.0, 0.0));
        let (x, y) = camera_stick(1.0, 0.0, 0.18);
        assert!((x - 1.0).abs() < 1e-6 && y == 0.0);
        let (x, _) = camera_stick(0.5, 0.0, 0.18);
        assert!(x > 0.0 && x < 0.5);
    }

    fn directions(x: f32, y: f32, dead: f32) -> [bool; 4] {
        let mut pad = RawPad::default();
        pad.axes[0] = x;
        pad.axes[1] = y;
        pad.stick_directions(dead);
        [Button::Up, Button::Down, Button::Left, Button::Right].map(|b| pad.buttons[b as usize])
    }

    #[test]
    fn menu_directions_respect_the_stick_dead_zone() {
        assert_eq!(directions(0.7, 0.0, 0.2), [false, false, false, true]);
        assert_eq!(directions(-0.5, -0.65, 0.2), [true, false, false, false]);
        assert_eq!(directions(0.7, 0.0, 0.8), [false; 4]);
        assert_eq!(directions(0.0, 0.85, 0.8), [false, true, false, false]);
    }

    /// Counts repeats over `frames` held frames, then one released frame.
    fn run(frames: usize) -> (usize, bool) {
        let (mut held, mut n) = (0.0, 0);
        for _ in 0..frames {
            let (h, fires) = repeat(held, true, 1.0 / 60.0);
            held = h;
            n += fires as usize;
        }
        (n, repeat(held, false, 1.0 / 60.0).1)
    }

    #[test]
    fn repeats_while_held_only() {
        assert_eq!(run(20).0, 0, "no repeat before 0.38 s");
        let (n, on_release) = run(60);
        assert!((5..=6).contains(&n), "about one repeat per 0.11 s after 0.38 s, got {n}");
        assert!(!on_release, "releasing a held direction must not step the menu");
    }
}
