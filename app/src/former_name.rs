//! Le projet s'appelait Potard : reprise de sa config et de son démarrage automatique.

use std::path::{Path, PathBuf};

use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
use winreg::RegKey;

use crate::official::RUN_KEY;

const FORMER: &str = "Potard";

fn former_config(new: &Path) -> Option<PathBuf> {
    Some(new.parent()?.parent()?.join(FORMER).join("config.json"))
}

/// Copie la config de Potard si Angband n'en a pas encore. L'ancienne reste en place.
pub fn adopt_config(new: &Path) -> std::io::Result<bool> {
    let Some(old) = former_config(new).filter(|p| p.is_file()) else {
        return Ok(false);
    };
    if new.exists() {
        return Ok(false);
    }
    if let Some(dir) = new.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::copy(old, new)?;
    Ok(true)
}

/// Ferme Potard s'il tourne : les deux répondraient aux mêmes commandes.
pub fn close() {
    let running = angband_win::process::processes()
        .into_iter()
        .filter(|(_, path)| angband_win::focus::matches_exe(path, "potard.exe"));
    for (pid, _) in running {
        match angband_win::process::terminate(pid) {
            Ok(()) => tracing::info!("Potard, l'ancienne version, a été fermé"),
            Err(e) => tracing::warn!("fermeture de Potard : {e}"),
        }
    }
}

/// Retire Potard du démarrage de Windows. Renvoie `true` s'il y était.
pub fn remove_autostart() -> bool {
    let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_READ | KEY_SET_VALUE) else {
        return false;
    };
    let ours = key
        .get_value::<String, _>(FORMER)
        .is_ok_and(|v| v.to_ascii_lowercase().contains("potard.exe"));
    ours && key.delete_value(FORMER).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_the_former_config_once() {
        let dir = tempfile::tempdir().unwrap();
        let new = dir.path().join("Angband").join("config.json");
        assert!(!adopt_config(&new).unwrap(), "rien à reprendre");
        std::fs::create_dir_all(dir.path().join(FORMER)).unwrap();
        let old = dir.path().join(FORMER).join("config.json");
        std::fs::write(&old, "ancienne").unwrap();
        assert!(adopt_config(&new).unwrap());
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "ancienne");
        std::fs::write(&new, "nouvelle").unwrap();
        assert!(!adopt_config(&new).unwrap());
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "nouvelle");
        assert!(old.exists());
    }
}
