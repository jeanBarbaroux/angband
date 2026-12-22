//! Détection et (dés)activation du démarrage automatique du logiciel PCPanel officiel.

use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
use winreg::RegKey;

pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
pub const RUN_VALUE: &str = "PCPanel Software";

/// Vrai si la commande de démarrage lance le logiciel officiel.
pub fn parse_run_value(command: &str) -> bool {
    command.to_ascii_lowercase().contains("pcpanel.exe")
}

const EXE: &str = "PCPanel.exe";

/// Commande de démarrage automatique de l'officiel, si elle est enregistrée.
pub fn autostart_entry() -> Option<String> {
    let key = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_KEY, KEY_READ)
        .ok()?;
    let value: String = key.get_value(RUN_VALUE).ok()?;
    parse_run_value(&value).then_some(value)
}

pub fn is_running() -> bool {
    !potard_win::process::pids_named(EXE).is_empty()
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
    if let Err(e) = potard_win::process::end_program(&potard_core::config::EndTarget::Named(EXE.into())) {
        tracing::debug!("fermeture de PCPanel : {e}");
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
    fn recognises_official_run_value() {
        assert!(parse_run_value(
            r#""C:\Users\user\AppData\Local\PCPanel Software\PCPanel.exe" quiet"#
        ));
        assert!(parse_run_value(r"C:\x\pcpanel.EXE"));
        assert!(!parse_run_value(r#""C:\Program Files\Potard\potard.exe""#));
    }
}
