//! Raccourcis clavier et touches média (SendInput).

use angband_core::backend::{BackendError, BackendResult};
use angband_core::config::MediaKey;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    VIRTUAL_KEY,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VirtualKey(pub u16);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyParseError(pub String);

/// `ctrl+shift+a`, `ctrl + alt + delete`, `F13`… → touches virtuelles, modificateurs d'abord.
pub fn parse_keys(s: &str) -> Result<Vec<VirtualKey>, KeyParseError> {
    let tokens: Vec<String> = s.split('+').map(|t| t.trim().to_ascii_lowercase()).collect();
    if tokens.iter().any(String::is_empty) {
        return Err(KeyParseError(s.to_owned()));
    }
    let mut mods = Vec::new();
    let mut keys = Vec::new();
    for t in &tokens {
        let vk = key_code(t).ok_or_else(|| KeyParseError(t.clone()))?;
        if is_modifier(vk) {
            mods.push(VirtualKey(vk));
        } else {
            keys.push(VirtualKey(vk));
        }
    }
    mods.extend(keys);
    Ok(mods)
}

fn is_modifier(vk: u16) -> bool {
    matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B)
}

fn key_code(t: &str) -> Option<u16> {
    let b = t.as_bytes();
    if b.len() == 1 && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit()) {
        return Some(u16::from(b[0].to_ascii_uppercase()));
    }
    if let Some(n) = t.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
        return (1..=24).contains(&n).then_some(0x70 + n - 1);
    }
    Some(match t {
        "ctrl" | "control" => 0x11,
        "shift" => 0x10,
        "alt" => 0x12,
        "win" | "windows" | "meta" => 0x5B,
        "space" => 0x20,
        "enter" | "return" => 0x0D,
        "tab" => 0x09,
        "esc" | "escape" => 0x1B,
        "backspace" => 0x08,
        "delete" | "del" => 0x2E,
        "insert" | "ins" => 0x2D,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" => 0x21,
        "pagedown" => 0x22,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        "printscreen" => 0x2C,
        _ => return None,
    })
}

/// Touches qui nécessitent le drapeau « étendu » pour SendInput.
fn is_extended(vk: u16) -> bool {
    matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0xAD..=0xB3)
}

fn key_input(vk: u16, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    if is_extended(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Appuie les touches dans l'ordre puis les relâche en ordre inverse.
pub fn send_keys(keys: &[VirtualKey]) -> BackendResult {
    let mut inputs: Vec<INPUT> = keys.iter().map(|k| key_input(k.0, false)).collect();
    inputs.extend(keys.iter().rev().map(|k| key_input(k.0, true)));
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        return Err(BackendError::Os(
            "SendInput bloqué (fenêtre administrateur au premier plan ?)".into(),
        ));
    }
    Ok(())
}

pub fn keystroke(keys: &str) -> BackendResult {
    let parsed = parse_keys(keys).map_err(|e| BackendError::Os(format!("raccourci invalide : {}", e.0)))?;
    send_keys(&parsed)
}

pub fn media(key: MediaKey) -> BackendResult {
    let vk = match key {
        MediaKey::PlayPause => 0xB3,
        MediaKey::Stop => 0xB2,
        MediaKey::Prev => 0xB1,
        MediaKey::Next => 0xB0,
        MediaKey::Mute => 0xAD,
    };
    send_keys(&[VirtualKey(vk)])
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: u16 = 0x11;
    const SHIFT: u16 = 0x10;
    const ALT: u16 = 0x12;

    #[test]
    fn parse_ctrl_shift_a() {
        assert_eq!(
            parse_keys("ctrl+shift+a").unwrap(),
            [VirtualKey(CTRL), VirtualKey(SHIFT), VirtualKey(0x41)]
        );
    }

    #[test]
    fn parse_with_spaces() {
        assert_eq!(
            parse_keys("Ctrl + Alt + Delete").unwrap(),
            [VirtualKey(CTRL), VirtualKey(ALT), VirtualKey(0x2E)]
        );
    }

    #[test]
    fn parse_function_key_and_digit() {
        assert_eq!(parse_keys("F13").unwrap(), [VirtualKey(0x7C)]);
        assert_eq!(parse_keys("win+5").unwrap(), [VirtualKey(0x5B), VirtualKey(0x35)]);
    }

    #[test]
    fn parse_rejects_unknown() {
        assert!(parse_keys("ctrl+banana").is_err());
        assert!(parse_keys("").is_err());
    }
}
