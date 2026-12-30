//! Universal Input Engine for FerroDeck v3.0.
//!
//! Inspects Android `InputDevice` source flags and vendor IDs on every incoming event,
//! switches a single `InputMode` enum in 1 frame, and produces adaptive hint bar labels
//! plus normalized `LogicalAction` events for TV Remotes, Xbox/PlayStation gamepads,
//! and Keyboard + Mouse ergonomics.

#![allow(dead_code)]

// Android InputDevice source bitmasks
pub const SOURCE_KEYBOARD: i32 = 0x0000_0101;
pub const SOURCE_DPAD: i32 = 0x0000_0201;
pub const SOURCE_GAMEPAD: i32 = 0x0000_0401;
pub const SOURCE_TOUCHSCREEN: i32 = 0x0000_1002;
pub const SOURCE_MOUSE: i32 = 0x0000_2002;
pub const SOURCE_JOYSTICK: i32 = 0x0100_0010;
pub const SOURCE_CLASS_POINTER: i32 = 0x0000_0002;
pub const SOURCE_CLASS_JOYSTICK: i32 = 0x0000_0010;

// Well-known USB/BT vendor IDs
pub const VENDOR_SONY: i32 = 0x054C;
pub const VENDOR_MICROSOFT: i32 = 0x045E;
pub const VENDOR_NINTENDO: i32 = 0x057E;

// Android KeyEvent constants
pub const ACTION_DOWN: i32 = 0;
pub const ACTION_UP: i32 = 1;

pub const KEY_BACK: i32 = 4;
pub const KEY_HOME: i32 = 3;
pub const KEY_DPAD_UP: i32 = 19;
pub const KEY_DPAD_DOWN: i32 = 20;
pub const KEY_DPAD_LEFT: i32 = 21;
pub const KEY_DPAD_RIGHT: i32 = 22;
pub const KEY_DPAD_CENTER: i32 = 23;
pub const KEY_VOLUME_UP: i32 = 24;
pub const KEY_VOLUME_DOWN: i32 = 25;
pub const KEY_TAB: i32 = 61;
pub const KEY_ENTER: i32 = 66;
pub const KEY_DEL: i32 = 67;
pub const KEY_SLASH: i32 = 76;
pub const KEY_MENU: i32 = 82;
pub const KEY_SEARCH: i32 = 84;
pub const KEY_BUTTON_A: i32 = 96;
pub const KEY_BUTTON_B: i32 = 97;
pub const KEY_BUTTON_X: i32 = 99;
pub const KEY_BUTTON_Y: i32 = 100;
pub const KEY_BUTTON_L1: i32 = 102;
pub const KEY_BUTTON_R1: i32 = 103;
pub const KEY_BUTTON_START: i32 = 108;
pub const KEY_BUTTON_SELECT: i32 = 109;
pub const KEY_ESCAPE: i32 = 111;
pub const KEY_F2: i32 = 132;
pub const KEY_NUMPAD_ENTER: i32 = 160;
pub const KEY_VOLUME_MUTE: i32 = 164;
pub const KEY_CHANNEL_UP: i32 = 166;
pub const KEY_CHANNEL_DOWN: i32 = 167;
pub const KEY_SETTINGS: i32 = 176;
pub const KEY_PROG_RED: i32 = 183;
pub const KEY_PROG_YELLOW: i32 = 185;
pub const KEY_ASSIST: i32 = 219;
pub const KEY_VOICE_ASSIST: i32 = 231;
pub const KEY_K: i32 = 39;
pub const KEY_M: i32 = 41;

// Android meta state flags
pub const META_CTRL_MASK: i32 = 0x7000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum InputMode {
    #[default]
    Remote,
    GamepadXbox,
    GamepadPs,
    KeyboardMouse,
}

impl InputMode {
    pub fn as_str(self) -> &'static str {
        match self {
            InputMode::Remote => "remote",
            InputMode::GamepadXbox => "xbox",
            InputMode::GamepadPs => "ps",
            InputMode::KeyboardMouse => "kbm",
        }
    }

    pub fn hints(self) -> InputHints {
        match self {
            InputMode::Remote => InputHints {
                nav: "D-Pad Navigate",
                ok: "OK Select",
                menu: "Hold OK Options",
                back: "Back Return",
                search: "Mic Search",
                tabs: "CH+/− Tabs",
                control: "Menu Control Center",
            },
            InputMode::GamepadXbox => InputHints {
                nav: "D-Pad / LS Navigate",
                ok: "A Select",
                menu: "Y Options",
                back: "B Return",
                search: "X Search",
                tabs: "LB / RB Tabs",
                control: "Start Control Center",
            },
            InputMode::GamepadPs => InputHints {
                nav: "D-Pad / LS Navigate",
                ok: "Cross Select",
                menu: "Triangle Options",
                back: "Circle Return",
                search: "Square Search",
                tabs: "L1 / R1 Tabs",
                control: "Options Control Center",
            },
            InputMode::KeyboardMouse => InputHints {
                nav: "Arrows / Hover",
                ok: "Enter / Click",
                menu: "Right Click / M",
                back: "Esc Return",
                search: "/ or Ctrl+K Search",
                tabs: "Tab Switch View",
                control: "F2 Control Center",
            },
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct InputHints {
    pub nav: &'static str,
    pub ok: &'static str,
    pub menu: &'static str,
    pub back: &'static str,
    pub search: &'static str,
    pub tabs: &'static str,
    pub control: &'static str,
}

/// Detect active `InputMode` from Android `InputDevice` source flags and vendor ID.
pub fn detect_input_mode(source_flags: i32, vendor_id: i32, key_code: i32, current: InputMode) -> InputMode {
    let is_gamepad = (source_flags & SOURCE_GAMEPAD) == SOURCE_GAMEPAD
        || (source_flags & SOURCE_JOYSTICK) == SOURCE_JOYSTICK
        || (source_flags & SOURCE_CLASS_JOYSTICK) != 0
        || matches!(
            key_code,
            KEY_BUTTON_A
                | KEY_BUTTON_B
                | KEY_BUTTON_X
                | KEY_BUTTON_Y
                | KEY_BUTTON_L1
                | KEY_BUTTON_R1
                | KEY_BUTTON_START
                | KEY_BUTTON_SELECT
        );
    if is_gamepad {
        return if vendor_id == VENDOR_SONY {
            InputMode::GamepadPs
        } else {
            InputMode::GamepadXbox
        };
    }

    let is_mouse = (source_flags & SOURCE_MOUSE) == SOURCE_MOUSE
        || ((source_flags & SOURCE_CLASS_POINTER) != 0 && (source_flags & SOURCE_TOUCHSCREEN) != SOURCE_TOUCHSCREEN);
    if is_mouse {
        return InputMode::KeyboardMouse;
    }

    let is_keyboard_only = (source_flags & SOURCE_KEYBOARD) == SOURCE_KEYBOARD
        && (source_flags & SOURCE_DPAD) != SOURCE_DPAD
        && matches!(key_code, KEY_TAB | KEY_SLASH | KEY_F2 | KEY_ESCAPE | KEY_M | KEY_K);
    if is_keyboard_only {
        return InputMode::KeyboardMouse;
    }

    if (source_flags & SOURCE_DPAD) == SOURCE_DPAD
        || matches!(key_code, KEY_CHANNEL_UP | KEY_CHANNEL_DOWN | KEY_PROG_RED | KEY_PROG_YELLOW | KEY_VOICE_ASSIST)
    {
        return InputMode::Remote;
    }

    current
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogicalAction {
    Up,
    Down,
    Left,
    Right,
    Select,
    ContextMenu,
    Back,
    Search,
    Voice,
    TabPrev,
    TabNext,
    ControlCenter,
    Settings,
    VolumeUp,
    VolumeDown,
    VolumeMute,
    None,
}

/// Normalize a raw Android key event into a FerroDeck `LogicalAction`.
pub fn map_key_to_action(key_code: i32, meta_state: i32, search_typing: bool) -> LogicalAction {
    // Allow plain letters while actively typing in search
    if search_typing && (key_code == KEY_M || key_code == KEY_K || key_code == KEY_SLASH) && (meta_state & META_CTRL_MASK) == 0 {
        return LogicalAction::None;
    }

    match key_code {
        KEY_DPAD_UP => LogicalAction::Up,
        KEY_DPAD_DOWN => LogicalAction::Down,
        KEY_DPAD_LEFT => LogicalAction::Left,
        KEY_DPAD_RIGHT => LogicalAction::Right,
        KEY_DPAD_CENTER | KEY_ENTER | KEY_NUMPAD_ENTER | KEY_BUTTON_A => LogicalAction::Select,
        KEY_MENU | KEY_BUTTON_Y | KEY_M => LogicalAction::ContextMenu,
        KEY_BACK | KEY_ESCAPE | KEY_BUTTON_B => LogicalAction::Back,
        KEY_SEARCH | KEY_BUTTON_X | KEY_SLASH | KEY_PROG_RED | KEY_PROG_YELLOW => LogicalAction::Search,
        KEY_K if (meta_state & META_CTRL_MASK) != 0 => LogicalAction::Search,
        KEY_VOICE_ASSIST | KEY_ASSIST => LogicalAction::Voice,
        KEY_CHANNEL_DOWN | KEY_BUTTON_L1 => LogicalAction::TabPrev,
        KEY_CHANNEL_UP | KEY_BUTTON_R1 | KEY_TAB => LogicalAction::TabNext,
        KEY_BUTTON_START | KEY_BUTTON_SELECT | KEY_F2 => LogicalAction::ControlCenter,
        KEY_SETTINGS => LogicalAction::Settings,
        KEY_VOLUME_UP => LogicalAction::VolumeUp,
        KEY_VOLUME_DOWN => LogicalAction::VolumeDown,
        KEY_VOLUME_MUTE => LogicalAction::VolumeMute,
        _ => LogicalAction::None,
    }
}

#[derive(Clone, Debug)]
pub struct RawInputEvent {
    pub key_code: i32,
    pub scan_code: i32,
    pub action: i32,
    pub repeat: i32,
    pub source_flags: i32,
    pub vendor_id: i32,
    pub meta_state: i32,
    pub timestamp_ms: i64,
}

#[derive(Clone, Copy, Debug)]
pub struct RawPointerEvent {
    pub kind: PointerKind,
    pub x: f32,
    pub y: f32,
    pub scroll_delta: f32,
    pub button: i32,
    pub source_flags: i32,
    pub vendor_id: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerKind {
    Hover = 0,
    Down = 1,
    Up = 2,
    Scroll = 3,
}

impl PointerKind {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => PointerKind::Down,
            2 => PointerKind::Up,
            3 => PointerKind::Scroll,
            _ => PointerKind::Hover,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_sony_ps_and_xbox_and_kbm() {
        assert_eq!(detect_input_mode(SOURCE_GAMEPAD, VENDOR_SONY, KEY_BUTTON_A, InputMode::Remote), InputMode::GamepadPs);
        assert_eq!(detect_input_mode(SOURCE_GAMEPAD, VENDOR_MICROSOFT, KEY_BUTTON_A, InputMode::Remote), InputMode::GamepadXbox);
        assert_eq!(detect_input_mode(SOURCE_MOUSE, 0, 0, InputMode::Remote), InputMode::KeyboardMouse);
        assert_eq!(detect_input_mode(SOURCE_DPAD, 0, KEY_DPAD_RIGHT, InputMode::GamepadPs), InputMode::Remote);
    }

    #[test]
    fn maps_actions_for_all_modes() {
        assert_eq!(map_key_to_action(KEY_BUTTON_X, 0, false), LogicalAction::Search);
        assert_eq!(map_key_to_action(KEY_BUTTON_Y, 0, false), LogicalAction::ContextMenu);
        assert_eq!(map_key_to_action(KEY_F2, 0, false), LogicalAction::ControlCenter);
        assert_eq!(map_key_to_action(KEY_K, META_CTRL_MASK, true), LogicalAction::Search);
        assert_eq!(map_key_to_action(KEY_M, 0, true), LogicalAction::None);
        assert_eq!(map_key_to_action(KEY_TAB, 0, false), LogicalAction::TabNext);
    }
}
