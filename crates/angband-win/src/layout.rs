//! Dispositions de clavier de Windows : liste, changement, et caractères produits par chaque touche.

use std::collections::BTreeMap;

use angband_core::backend::{BackendError, BackendResult};
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM, WPARAM};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumValueW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ,
    RRF_RT_REG_SZ,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayoutList, LoadKeyboardLayoutW, MapVirtualKeyExW, ToUnicodeEx, UnloadKeyboardLayout, HKL,
    KLF_NOTELLSHELL, MAPVK_VSC_TO_VK_EX, VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, PostMessageW, GUITHREADINFO,
    WM_INPUTLANGCHANGEREQUEST,
};

/// Dispositions toujours proposées, même absentes de la liste de l'utilisateur.
const USUAL: [&str; 3] = ["0002040C", "0000040C", "00000409"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    /// Identifiant Windows, 8 chiffres hexadécimaux en majuscules.
    pub id: String,
    pub name: String,
    pub installed: bool,
}

/// Code HID (page clavier) → code matériel « set 1 » de Windows, pour les touches à caractère.
#[rustfmt::skip]
const SCANCODES: [(u16, u32); 50] = [
    (0x04, 0x1E), (0x05, 0x30), (0x06, 0x2E), (0x07, 0x20), (0x08, 0x12), (0x09, 0x21), (0x0A, 0x22), (0x0B, 0x23),
    (0x0C, 0x17), (0x0D, 0x24), (0x0E, 0x25), (0x0F, 0x26), (0x10, 0x32), (0x11, 0x31), (0x12, 0x18), (0x13, 0x19),
    (0x14, 0x10), (0x15, 0x13), (0x16, 0x1F), (0x17, 0x14), (0x18, 0x16), (0x19, 0x2F), (0x1A, 0x11), (0x1B, 0x2D),
    (0x1C, 0x15), (0x1D, 0x2C), (0x1E, 0x02), (0x1F, 0x03), (0x20, 0x04), (0x21, 0x05), (0x22, 0x06), (0x23, 0x07),
    (0x24, 0x08), (0x25, 0x09), (0x26, 0x0A), (0x27, 0x0B), (0x2C, 0x39), (0x2D, 0x0C), (0x2E, 0x0D), (0x2F, 0x1A),
    (0x30, 0x1B), (0x31, 0x2B), (0x32, 0x2B), (0x33, 0x27), (0x34, 0x28), (0x35, 0x29), (0x36, 0x33), (0x37, 0x34),
    (0x38, 0x35), (0x64, 0x56),
];

fn valid_id(id: &str) -> bool {
    id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

fn reg_string(root: HKEY, path: &str, name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 256];
    let mut size = std::mem::size_of_val(&buf) as u32;
    let r = unsafe {
        RegGetValueW(
            root,
            &HSTRING::from(path),
            name,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let len = (size as usize / 2).saturating_sub(1);
    (r == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&buf[..len]))
}

/// Dispositions activées par l'utilisateur, dans l'ordre de Windows.
fn installed() -> Vec<String> {
    let mut found = Vec::new();
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Keyboard Layout\Preload"),
            None,
            KEY_READ,
            &mut key,
        ) != ERROR_SUCCESS
        {
            return Vec::new();
        }
        for i in 0.. {
            let mut name = [0u16; 32];
            let mut len = name.len() as u32;
            if RegEnumValueW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None) != ERROR_SUCCESS
            {
                break;
            }
            let name = String::from_utf16_lossy(&name[..len as usize]);
            let id = reg_string(
                HKEY_CURRENT_USER,
                r"Keyboard Layout\Preload",
                PCWSTR(HSTRING::from(&name).as_ptr()),
            );
            if let (Ok(order), Some(id)) = (name.parse::<u32>(), id) {
                // Une variante (le bépo) est inscrite comme remplaçante de la disposition de sa langue.
                let id = reg_string(
                    HKEY_CURRENT_USER,
                    r"Keyboard Layout\Substitutes",
                    PCWSTR(HSTRING::from(&id).as_ptr()),
                )
                .unwrap_or(id);
                found.push((order, id.to_ascii_uppercase()));
            }
        }
        let _ = RegCloseKey(key);
    }
    found.sort();
    found.into_iter().map(|(_, id)| id).filter(|id| valid_id(id)).collect()
}

/// Nom donné par Windows à une disposition ; `None` si elle n'existe pas sur ce PC.
fn name_of(id: &str) -> Option<String> {
    reg_string(
        HKEY_LOCAL_MACHINE,
        &format!(r"SYSTEM\CurrentControlSet\Control\Keyboard Layouts\{id}"),
        w!("Layout Text"),
    )
}

pub fn list() -> Vec<Layout> {
    let installed = installed();
    let mut ids = installed.clone();
    ids.extend(USUAL.map(str::to_owned));
    let mut seen = std::collections::HashSet::new();
    ids.into_iter()
        .filter(|id| seen.insert(id.clone()))
        .filter_map(|id| {
            Some(Layout {
                name: name_of(&id)?,
                installed: installed.contains(&id),
                id,
            })
        })
        .collect()
}

fn handle(id: &str) -> Result<HKL, BackendError> {
    // Windows remplace en silence une disposition inconnue par une autre : on vérifie avant.
    if !valid_id(id) || name_of(id).is_none() {
        return Err(BackendError::TargetNotFound(format!("disposition {id}")));
    }
    unsafe { LoadKeyboardLayoutW(&HSTRING::from(id), KLF_NOTELLSHELL) }.map_err(|e| BackendError::Os(e.to_string()))
}

/// Dispositions chargées dans la session.
fn loaded() -> Vec<isize> {
    unsafe {
        let mut all = vec![HKL::default(); GetKeyboardLayoutList(None).max(0) as usize];
        let n = GetKeyboardLayoutList(Some(&mut all)).max(0) as usize;
        all.iter().take(n).map(|h| h.0 as isize).collect()
    }
}

/// Fenêtre qui reçoit les frappes.
fn focused_window() -> Option<HWND> {
    unsafe {
        let top = GetForegroundWindow();
        if top.0.is_null() {
            return None;
        }
        let mut info = GUITHREADINFO {
            cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        let known = GetGUIThreadInfo(GetWindowThreadProcessId(top, None), &mut info).is_ok();
        Some(if known && !info.hwndFocus.0.is_null() {
            info.hwndFocus
        } else {
            top
        })
    }
}

/// Demande la disposition à la fenêtre active. Windows l'étend aux autres, sauf si l'utilisateur a
/// choisi une disposition par fenêtre. Une appli lancée en administrateur refuse la demande.
pub fn activate(id: &str) -> BackendResult {
    let layout = handle(id)?;
    let window = focused_window().ok_or_else(|| BackendError::TargetNotFound("fenêtre active".into()))?;
    unsafe {
        PostMessageW(
            Some(window),
            WM_INPUTLANGCHANGEREQUEST,
            WPARAM(0),
            LPARAM(layout.0 as isize),
        )
    }
    .map_err(|e| BackendError::Os(e.to_string()))
}

/// Caractères de chaque touche, par code HID : seule, avec Maj, avec AltGr, avec les deux.
/// Une touche morte donne `◌` suivi de son accent.
pub fn legends(id: &str) -> Result<BTreeMap<u16, [String; 4]>, BackendError> {
    let before = loaded();
    let layout = handle(id)?;
    let map = SCANCODES
        .iter()
        .map(|&(hid, scan)| {
            let text = |shift, altgr| character(layout, scan, shift, altgr);
            (
                hid,
                [
                    text(false, false),
                    text(true, false),
                    text(false, true),
                    text(true, true),
                ],
            )
        })
        .collect();
    // Lire une disposition ne doit pas l'ajouter à la barre des langues.
    if !before.contains(&(layout.0 as isize)) {
        let _ = unsafe { UnloadKeyboardLayout(layout) };
    }
    Ok(map)
}

fn character(layout: HKL, scan: u32, shift: bool, altgr: bool) -> String {
    let mut keys = [0u8; 256];
    if shift {
        keys[usize::from(VK_SHIFT.0)] = 0x80;
    }
    if altgr {
        keys[usize::from(VK_CONTROL.0)] = 0x80;
        keys[usize::from(VK_MENU.0)] = 0x80;
    }
    let mut buf = [0u16; 8];
    // Drapeau 4 : ne modifie pas l'état du clavier, sinon une touche morte fausserait la frappe en cours.
    let n = unsafe {
        let vk = MapVirtualKeyExW(scan, MAPVK_VSC_TO_VK_EX, Some(layout));
        ToUnicodeEx(vk, scan, &keys, &mut buf, 4, Some(layout))
    };
    let len = (n.unsigned_abs() as usize).min(buf.len());
    let text: String = String::from_utf16_lossy(&buf[..len])
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    if n < 0 && !text.is_empty() {
        format!("◌{text}")
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les dispositions chargées sont communes à la session.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn rejects_unknown_layouts() {
        for id in ["", "zzzzzzzz", "0002040", "FFFF040C"] {
            assert!(matches!(activate(id), Err(BackendError::TargetNotFound(_))), "{id}");
        }
    }

    /// Ces trois dispositions sont livrées avec Windows.
    #[test]
    fn legends_follow_the_layout() {
        let _one_at_a_time = ONE.lock().unwrap();
        let key = |id: &str, hid: u16| legends(id).unwrap()[&hid].clone();
        assert_eq!(key("00000409", 0x14)[..2], ["q", "Q"]);
        assert_eq!(key("0000040C", 0x14)[..2], ["a", "A"]);
        assert_eq!(key("0002040C", 0x14)[..2], ["b", "B"]);
        assert_eq!(key("0002040C", 0x1A)[0], "é");
        assert_eq!(key("0000040C", 0x08)[2], "€");
        // Touche morte : l'accent circonflexe de l'azerty.
        assert_eq!(key("0000040C", 0x2F)[0], "◌^");
    }

    #[test]
    fn usual_layouts_are_listed() {
        let ids: Vec<_> = list().into_iter().map(|l| l.id).collect();
        assert!(USUAL.iter().all(|u| ids.iter().any(|i| i == u)), "{ids:?}");
    }

    #[test]
    fn legends_leave_the_session_as_it_was() {
        let _one_at_a_time = ONE.lock().unwrap();
        let before = loaded();
        for id in USUAL {
            legends(id).unwrap();
        }
        assert_eq!(loaded(), before);
    }
}
