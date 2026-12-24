//! Détection et (dés)activation du démarrage automatique du logiciel PCPanel officiel.

use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
use winreg::RegKey;

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE: &str = "PCPanel Software";

/// Vrai si la commande de démarrage lance le logiciel officiel.
pub fn parse_run_value(command: &str) -> bool {
    command.to_ascii_lowercase().contains("pcpanel.exe")
}

/// Commande de démarrage automatique de l'officiel, si elle est enregistrée.
pub fn autostart_entry() -> Option<String> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_KEY, KEY_READ)
        .ok()?;
    let value: String = key.get_value(RUN_VALUE).ok()?;
    parse_run_value(&value).then_some(value)
}

/// Vrai si l'exécutable est dans le dossier d'installation de l'officiel (il tourne sous `javaw.exe`).
pub fn is_official_process(exe_path: &str, install_dir: &str) -> bool {
    let dir = install_dir.trim_end_matches(['\\', '/']).to_ascii_lowercase();
    let path = exe_path.to_ascii_lowercase();
    path.strip_prefix(&dir)
        .is_some_and(|rest| rest.starts_with(['\\', '/']))
}

fn install_dir() -> String {
    angband_core::legacy::legacy_save_path()
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn official_pids() -> Vec<u32> {
    let dir = install_dir();
    angband_win::process::processes()
        .into_iter()
        .filter(|(_, path)| is_official_process(path, &dir))
        .map(|(pid, _)| pid)
        .collect()
}

pub fn is_running() -> bool {
    !official_pids().is_empty()
}

/// Supprime le démarrage automatique de l'officiel (en gardant la commande) et le ferme.
pub fn disable(backup: &mut Option<String>) {
    if let Some(entry) = autostart_entry() {
        let removed = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)
            .and_then(|k| k.delete_value(RUN_VALUE));
        match removed {
            Ok(()) => *backup = Some(entry),
            Err(e) => tracing::error!("désactivation du démarrage de PCPanel : {e}"),
        }
    }
    for pid in official_pids() {
        match angband_win::process::terminate(pid) {
            Ok(()) => tracing::info!("logiciel officiel fermé (pid {pid})"),
            Err(e) => tracing::warn!("fermeture de PCPanel (pid {pid}) : {e}"),
        }
    }
}

/// Remet la commande de démarrage automatique de l'officiel.
pub fn restore(backup: &mut Option<String>) {
    let Some(entry) = backup.clone() else { return };
    let written = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)
        .and_then(|k| k.set_value(RUN_VALUE, &entry));
    match written {
        Ok(()) => *backup = None,
        Err(e) => tracing::error!("réactivation du démarrage de PCPanel : {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_official_processes_by_install_dir() {
        let dir = r"C:\Users\user\AppData\Local\PCPanel Software";
        assert!(is_official_process(
            r"C:\Users\user\AppData\Local\PCPanel Software\jre\bin\javaw.exe",
            dir
        ));
        assert!(is_official_process(
            r"c:\users\user\appdata\local\pcpanel software\sndctrl.exe",
            dir
        ));
        assert!(!is_official_process(r"C:\Program Files\Java\bin\javaw.exe", dir));
        assert!(!is_official_process(
            r"C:\Users\user\AppData\Local\PCPanel Software Other\x.exe",
            dir
        ));
    }

    #[test]
    fn recognises_official_run_value() {
        assert!(parse_run_value(
            r#""C:\Users\user\AppData\Local\PCPanel Software\PCPanel.exe" quiet"#
        ));
        assert!(parse_run_value(r"C:\x\pcpanel.EXE"));
        assert!(!parse_run_value(r#""C:\Program Files\Angband\angband.exe""#));
    }
}
