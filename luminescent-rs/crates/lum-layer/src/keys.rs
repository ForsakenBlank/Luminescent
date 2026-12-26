//! The keyboard: the compositor's keymap compiled by libxkbcommon, loaded at run time as winit loads it, so
//! building needs no xkbcommon headers.

use std::os::fd::{AsFd, AsRawFd, OwnedFd};

pub struct Keys {
    xkb: &'static xkbcommon_dl::XkbCommon,
    context: *mut xkbcommon_dl::xkb_context,
    keymap: *mut xkbcommon_dl::xkb_keymap,
    state: *mut xkbcommon_dl::xkb_state,
    pub modifiers: egui::Modifiers,
    /// SUPER is held (egui has no place for it on Linux; the keybind recorder wants it with mouse buttons).
    pub logo: bool,
    compose: Option<Compose>,
}

/// The compose key and dead keys: several presses that make one character, from the system's Compose file.
struct Compose {
    xkb: &'static xkbcommon_dl::XkbCommonCompose,
    state: *mut xkbcommon_dl::xkb_compose_state,
}

impl Compose {
    fn new(context: *mut xkbcommon_dl::xkb_context) -> Option<Compose> {
        let xkb = xkbcommon_dl::xkbcommon_compose_option()?;
        let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .filter_map(std::env::var_os)
            .find(|v| !v.is_empty())
            .unwrap_or_else(|| "C".into());
        let locale = std::ffi::CString::new(locale.into_encoded_bytes()).ok()?;
        // SAFETY: called as documented; the state keeps its own reference to the table.
        let state = unsafe {
            let table = (xkb.xkb_compose_table_new_from_locale)(
                context,
                locale.as_ptr(),
                xkbcommon_dl::xkb_compose_compile_flags::XKB_COMPOSE_COMPILE_NO_FLAGS,
            );
            if table.is_null() {
                return None;
            }
            let state = (xkb.xkb_compose_state_new)(
                table,
                xkbcommon_dl::xkb_compose_state_flags::XKB_COMPOSE_STATE_NO_FLAGS,
            );
            (xkb.xkb_compose_table_unref)(table);
            state
        };
        (!state.is_null()).then_some(Compose { xkb, state })
    }

    fn feed(&mut self, sym: u32) -> Composed {
        use xkbcommon_dl::xkb_compose_status as Status;
        // SAFETY: the state is valid while Compose lives; the buffer is long enough for xkb's string.
        unsafe {
            (self.xkb.xkb_compose_state_feed)(self.state, sym);
            match (self.xkb.xkb_compose_state_get_status)(self.state) {
                Status::XKB_COMPOSE_COMPOSED => {
                    let mut buf = [0u8; 64];
                    let get = &self.xkb.xkb_compose_state_get_utf8;
                    let n = get(self.state, buf.as_mut_ptr().cast(), buf.len()).max(0) as usize;
                    (self.xkb.xkb_compose_state_reset)(self.state);
                    Composed::Text(String::from_utf8_lossy(&buf[..n.min(buf.len() - 1)]).into_owned())
                }
                Status::XKB_COMPOSE_COMPOSING => Composed::Waiting,
                Status::XKB_COMPOSE_CANCELLED => {
                    (self.xkb.xkb_compose_state_reset)(self.state);
                    Composed::Waiting
                }
                Status::XKB_COMPOSE_NOTHING => Composed::Nothing,
            }
        }
    }
}

impl Drop for Compose {
    fn drop(&mut self) {
        // SAFETY: made by xkbcommon and released once.
        unsafe { (self.xkb.xkb_compose_state_unref)(self.state) }
    }
}

enum Composed {
    /// Not part of a sequence.
    Nothing,
    /// In the middle of one: the key types nothing.
    Waiting,
    Text(String),
}

impl Keys {
    pub fn from_keymap(fd: OwnedFd, size: u32) -> Option<Keys> {
        let xkb = xkbcommon_dl::xkbcommon_option()?;
        let size = size as usize;
        // SAFETY: a private read-only map of the keymap the compositor sent, unmapped below.
        let map = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ,
                libc::MAP_PRIVATE,
                fd.as_fd().as_raw_fd(),
                0,
            )
        };
        if map == libc::MAP_FAILED {
            return None;
        }
        // SAFETY: the xkbcommon functions are called as documented; the map holds a NUL-terminated keymap string.
        unsafe {
            let context = (xkb.xkb_context_new)(xkbcommon_dl::xkb_context_flags::XKB_CONTEXT_NO_FLAGS);
            let keymap = (xkb.xkb_keymap_new_from_string)(
                context,
                map.cast(),
                xkbcommon_dl::xkb_keymap_format::XKB_KEYMAP_FORMAT_TEXT_V1,
                xkbcommon_dl::xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
            );
            libc::munmap(map, size);
            if keymap.is_null() {
                (xkb.xkb_context_unref)(context);
                return None;
            }
            let state = (xkb.xkb_state_new)(keymap);
            Some(Keys {
                xkb,
                context,
                keymap,
                state,
                modifiers: egui::Modifiers::default(),
                logo: false,
                compose: Compose::new(context),
            })
        }
    }

    pub fn update(&mut self, depressed: u32, latched: u32, locked: u32, group: u32) {
        // SAFETY: the state is valid while Keys lives.
        unsafe {
            (self.xkb.xkb_state_update_mask)(self.state, depressed, latched, locked, 0, 0, group);
        }
        let active = |name: &[u8]| {
            // SAFETY: the names are NUL-terminated constants of xkbcommon-dl.
            unsafe {
                (self.xkb.xkb_state_mod_name_is_active)(
                    self.state,
                    name.as_ptr().cast(),
                    xkbcommon_dl::xkb_state_component::XKB_STATE_MODS_EFFECTIVE,
                ) > 0
            }
        };
        let ctrl = active(xkbcommon_dl::XKB_MOD_NAME_CTRL);
        self.logo = active(xkbcommon_dl::XKB_MOD_NAME_LOGO);
        self.modifiers = egui::Modifiers {
            alt: active(xkbcommon_dl::XKB_MOD_NAME_ALT),
            ctrl,
            shift: active(xkbcommon_dl::XKB_MOD_NAME_SHIFT),
            mac_cmd: false,
            command: ctrl,
        };
    }

    /// The key and the text a key press makes (`key` is the evdev code `wl_keyboard.key` sends).
    pub fn press(&self, key: u32) -> (Option<egui::Key>, String) {
        let code = key + 8;
        // SAFETY: the state is valid; the buffer is long enough and xkb writes a NUL-terminated string into it.
        let (sym, text) = unsafe {
            let sym = (self.xkb.xkb_state_key_get_one_sym)(self.state, code);
            let mut buf = [0u8; 16];
            let n = (self.xkb.xkb_state_key_get_utf8)(self.state, code, buf.as_mut_ptr().cast(), buf.len());
            let n = (n.max(0) as usize).min(buf.len() - 1);
            (sym, String::from_utf8_lossy(&buf[..n]).into_owned())
        };
        (key_of(sym), text)
    }

    /// [`Keys::press`] for a key that was just pressed (not one that repeats), with the compose key and dead keys:
    /// in the middle of a sequence it types nothing and is no key, at its end it is the finished character.
    pub fn press_composed(&mut self, key: u32) -> (Option<egui::Key>, String, bool) {
        let (typed, text) = self.press(key);
        // SAFETY: the state is valid while Keys lives.
        let sym = unsafe { (self.xkb.xkb_state_key_get_one_sym)(self.state, key + 8) };
        match self.compose.as_mut().map(|c| c.feed(sym)) {
            None | Some(Composed::Nothing) => (typed, text, false),
            Some(Composed::Waiting) => (None, String::new(), true),
            Some(Composed::Text(text)) => (None, text, true),
        }
    }

    /// The key without Shift or any other modifier: 1 for the key that types ! with Shift.
    pub fn plain(&self, key: u32) -> Option<egui::Key> {
        let code = key + 8;
        // SAFETY: the state and keymap are valid; xkb gives a pointer to its own list of `n` keysyms, which lives as
        // long as the keymap.
        let sym = unsafe {
            let layout = (self.xkb.xkb_state_key_get_layout)(self.state, code);
            let mut syms = std::ptr::null();
            let n = (self.xkb.xkb_keymap_key_get_syms_by_level)(self.keymap, code, layout, 0, &mut syms);
            if n < 1 || syms.is_null() { None } else { Some(*syms) }
        };
        key_of(sym?)
    }

    /// Whether holding the key types it again and again (letters do, Shift and Ctrl do not).
    pub fn repeats(&self, key: u32) -> bool {
        // SAFETY: the keymap is valid while Keys lives.
        unsafe { (self.xkb.xkb_keymap_key_repeats)(self.keymap, key + 8) > 0 }
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        // SAFETY: each pointer was made by xkbcommon and is released once.
        unsafe {
            (self.xkb.xkb_state_unref)(self.state);
            (self.xkb.xkb_keymap_unref)(self.keymap);
            (self.xkb.xkb_context_unref)(self.context);
        }
    }
}

/// The egui key for an X keysym, for the keys egui's text boxes and our shortcuts use.
pub fn key_of(sym: u32) -> Option<egui::Key> {
    use egui::Key;
    Some(match sym {
        0xff0d | 0xff8d => Key::Enter,
        0xff1b => Key::Escape,
        0xff08 => Key::Backspace,
        0xffff | 0xff9f => Key::Delete,
        0xff63 | 0xff9e => Key::Insert,
        0xff09 | 0xfe20 => Key::Tab,
        0xff51 | 0xff96 => Key::ArrowLeft,
        0xff52 | 0xff97 => Key::ArrowUp,
        0xff53 | 0xff98 => Key::ArrowRight,
        0xff54 | 0xff99 => Key::ArrowDown,
        0xff50 | 0xff95 => Key::Home,
        0xff57 | 0xff9c => Key::End,
        0xff55 | 0xff9a => Key::PageUp,
        0xff56 | 0xff9b => Key::PageDown,
        0x20 => Key::Space,
        0x2c => Key::Comma,
        0x2d | 0xffad => Key::Minus,
        0x2e => Key::Period,
        0x2f | 0xffaf => Key::Slash,
        0x3b => Key::Semicolon,
        0x3d => Key::Equals,
        0x2b | 0xffab => Key::Plus,
        0x27 => Key::Quote,
        0x5b => Key::OpenBracket,
        0x5d => Key::CloseBracket,
        0x5c => Key::Backslash,
        0x60 => Key::Backtick,
        0xffbe..=0xffd5 => return Key::from_name(&format!("F{}", sym - 0xffbe + 1)),
        0xffb0..=0xffb9 => return Key::from_name(&char::from_u32(sym - 0xffb0 + 0x30)?.to_string()),
        0x30..=0x39 | 0x41..=0x5a | 0x61..=0x7a => {
            return Key::from_name(&char::from_u32(sym)?.to_ascii_uppercase().to_string());
        }
        _ => return None,
    })
}

/// A clipboard shortcut: egui's text boxes want these as events of their own, not as keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clip {
    Copy,
    Cut,
    Paste,
}

/// Ctrl+C, X and V, and the older Ctrl+Insert, Shift+Delete and Shift+Insert, as egui-winit reads them.
pub fn clipboard_shortcut(key: egui::Key, m: egui::Modifiers) -> Option<Clip> {
    use egui::Key;
    if m.alt {
        return None;
    }
    match (key, m.ctrl, m.shift) {
        (Key::C, true, _) | (Key::Insert, true, false) => Some(Clip::Copy),
        (Key::X, true, _) | (Key::Delete, false, true) => Some(Clip::Cut),
        (Key::V, true, _) | (Key::Insert, false, true) => Some(Clip::Paste),
        _ => None,
    }
}

/// Text that goes to a text box: printable, and not part of a shortcut.
pub fn typed(text: &str, m: egui::Modifiers) -> bool {
    !m.ctrl && !m.alt && !text.is_empty() && text.chars().all(|c| !c.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Key, Modifiers};

    #[test]
    fn keysyms_become_egui_keys() {
        assert_eq!(key_of(0x61), Some(Key::A), "a");
        assert_eq!(key_of(0x41), Some(Key::A), "A");
        assert_eq!(key_of(0x37), Some(Key::Num7));
        assert_eq!(key_of(0xffb7), Some(Key::Num7), "the keypad's 7");
        assert_eq!(key_of(0xff8d), Some(Key::Enter), "the keypad's Enter");
        assert_eq!(key_of(0xffbe), Some(Key::F1));
        assert_eq!(key_of(0xffc9), Some(Key::F12));
        assert_eq!(key_of(0xffd5), Some(Key::F24), "what some mice send from an extra button");
        assert_eq!(key_of(0xfe20), Some(Key::Tab), "Shift+Tab");
        assert_eq!(key_of(0xffe1), None, "Shift itself");
    }

    #[test]
    fn clipboard_shortcuts_like_egui_winit() {
        let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
        let shift = Modifiers { shift: true, ..Default::default() };
        assert_eq!(clipboard_shortcut(Key::C, ctrl), Some(Clip::Copy));
        assert_eq!(clipboard_shortcut(Key::X, ctrl), Some(Clip::Cut));
        assert_eq!(clipboard_shortcut(Key::V, ctrl), Some(Clip::Paste));
        assert_eq!(clipboard_shortcut(Key::Insert, shift), Some(Clip::Paste));
        assert_eq!(clipboard_shortcut(Key::Delete, shift), Some(Clip::Cut));
        assert_eq!(clipboard_shortcut(Key::V, Modifiers::default()), None);
        assert_eq!(clipboard_shortcut(Key::V, Modifiers { alt: true, ..ctrl }), None);
    }

    #[test]
    fn only_plain_text_is_typed() {
        let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
        assert!(typed("é", Modifiers::default()));
        assert!(!typed("c", ctrl), "Ctrl+C is a shortcut");
        assert!(!typed("\r", Modifiers::default()), "Enter is a key, not text");
        assert!(!typed("", Modifiers::default()));
    }

    #[test]
    fn a_compose_sequence_types_one_letter() {
        let Some(xkb) = xkbcommon_dl::xkbcommon_option() else { return };
        // SAFETY: a context made here and released below; Compose keeps nothing of it but its own references.
        unsafe {
            let context = (xkb.xkb_context_new)(xkbcommon_dl::xkb_context_flags::XKB_CONTEXT_NO_FLAGS);
            if let Some(mut compose) = Compose::new(context) {
                assert!(matches!(compose.feed(0x61), Composed::Nothing), "a plain a");
                // dead_acute, e; a system without Compose files has no sequences
                if matches!(compose.feed(0xfe51), Composed::Waiting) {
                    let Composed::Text(text) = compose.feed(0x65) else { panic!("the sequence did not end") };
                    assert_eq!(text, "é");
                    assert!(matches!(compose.feed(0x65), Composed::Nothing), "and then it is over");
                }
            }
            (xkb.xkb_context_unref)(context);
        }
    }
}
