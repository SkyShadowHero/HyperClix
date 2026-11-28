//! DOM `KeyboardEvent.code` + modifier mapping to Android `KEYCODE_*` and `META_*`.

pub(crate) fn android_meta(shift: bool, ctrl: bool, alt: bool, meta: bool) -> u32 {
    let mut flags = 0u32;
    if shift {
        flags |= 0x0001 | 0x0040; // META_SHIFT_ON | META_SHIFT_LEFT_ON
    }
    if alt {
        flags |= 0x0002 | 0x0010; // META_ALT_ON | META_ALT_LEFT_ON
    }
    if ctrl {
        flags |= 0x1000 | 0x2000; // META_CTRL_ON | META_CTRL_LEFT_ON
    }
    if meta {
        flags |= 0x10000 | 0x20000; // META_META_ON | META_META_LEFT_ON
    }
    flags
}

pub(crate) fn dom_code_to_android_key(code: &str) -> Option<u32> {
    Some(match code {
        "Digit0" => 7,
        "Digit1" => 8,
        "Digit2" => 9,
        "Digit3" => 10,
        "Digit4" => 11,
        "Digit5" => 12,
        "Digit6" => 13,
        "Digit7" => 14,
        "Digit8" => 15,
        "Digit9" => 16,
        "KeyA" => 29,
        "KeyB" => 30,
        "KeyC" => 31,
        "KeyD" => 32,
        "KeyE" => 33,
        "KeyF" => 34,
        "KeyG" => 35,
        "KeyH" => 36,
        "KeyI" => 37,
        "KeyJ" => 38,
        "KeyK" => 39,
        "KeyL" => 40,
        "KeyM" => 41,
        "KeyN" => 42,
        "KeyO" => 43,
        "KeyP" => 44,
        "KeyQ" => 45,
        "KeyR" => 46,
        "KeyS" => 47,
        "KeyT" => 48,
        "KeyU" => 49,
        "KeyV" => 50,
        "KeyW" => 51,
        "KeyX" => 52,
        "KeyY" => 53,
        "KeyZ" => 54,
        "Comma" => 55,
        "Period" => 56,
        "AltLeft" => 57,
        "AltRight" => 58,
        "ShiftLeft" => 59,
        "ShiftRight" => 60,
        "Tab" => 61,
        "Space" => 62,
        "Enter" | "NumpadEnter" => 66,
        "Backspace" => 67,
        "Backquote" => 68,
        "Minus" => 69,
        "Equal" => 70,
        "BracketLeft" => 71,
        "BracketRight" => 72,
        "Backslash" => 73,
        "Semicolon" => 74,
        "Quote" => 75,
        "Slash" => 76,
        "PageUp" => 92,
        "PageDown" => 93,
        "Escape" => 111,
        "Delete" => 112,
        "ControlLeft" => 113,
        "ControlRight" => 114,
        "CapsLock" => 115,
        "MetaLeft" => 117,
        "MetaRight" => 118,
        "Home" => 122,
        "End" => 123,
        "Insert" => 124,
        "ArrowUp" => 19,
        "ArrowDown" => 20,
        "ArrowLeft" => 21,
        "ArrowRight" => 22,
        "F1" => 131,
        "F2" => 132,
        "F3" => 133,
        "F4" => 134,
        "F5" => 135,
        "F6" => 136,
        "F7" => 137,
        "F8" => 138,
        "F9" => 139,
        "F10" => 140,
        "F11" => 141,
        "F12" => 142,
        _ => return None,
    })
}
