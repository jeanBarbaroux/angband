//! Chargement de la config au démarrage (ou import de l'officiel au premier lancement).

use angband_core::config::store::{config_path, load, save};
use angband_core::config::Config;
use angband_core::govee_import::govee_control_dir;
use angband_core::legacy::{import_legacy, legacy_save_path};

use crate::{former_name, govee_setup, keyboard};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Existing,
    ImportLegacy,
    Empty,
}

pub fn choose_source(config_exists: bool, legacy_exists: bool) -> Source {
    match (config_exists, legacy_exists) {
        (true, _) => Source::Existing,
        (false, true) => Source::ImportLegacy,
        (false, false) => Source::Empty,
    }
}

pub struct Boot {
    pub config: Config,
    pub first_run: bool,
    /// GoveeControl vient d'être repris et plus aucune action n'en dépend.
    pub govee_control_unused: bool,
}

pub fn bootstrap() -> Boot {
    former_name::close();
    match former_name::adopt_config(&config_path()) {
        Ok(true) => tracing::info!("config de Potard reprise"),
        Ok(false) => {}
        Err(e) => tracing::error!("reprise de la config de Potard : {e}"),
    }
    let (mut config, first_run) = read_config();
    let mut govee_control_unused = false;
    let mut changed = false;
    if config.settings.browser.token.is_empty() {
        config.settings.browser.token = new_token();
        changed = true;
    }
    if config.keyboard.modes.is_empty() {
        config.keyboard.modes = keyboard::default_modes();
        changed = true;
    }
    changed |= config.keyboard.repair();
    let dir = govee_control_dir();
    if !config.govee.imported && dir.is_dir() {
        govee_setup::backup_config();
        let report = govee_setup::import(&mut config, &dir);
        govee_setup::log(&report);
        govee_control_unused = config.govee.imported && report.conversion.left.is_empty();
        changed = true;
    }
    if changed {
        if let Err(e) = save(&config_path(), &config) {
            tracing::error!("{e}");
        }
    }
    Boot {
        config,
        first_run,
        govee_control_unused,
    }
}

/// 128 bits aléatoires en hexadécimal ; vide (extension refusée) si le système n'en fournit pas.
fn new_token() -> String {
    let mut bytes = [0u8; 16];
    match getrandom::fill(&mut bytes) {
        Ok(()) => bytes.iter().map(|b| format!("{b:02x}")).collect(),
        Err(e) => {
            tracing::error!("jeton de l'extension : {e}");
            String::new()
        }
    }
}

/// Renvoie la config et `true` si c'est un premier lancement.
fn read_config() -> (Config, bool) {
    let path = config_path();
    match choose_source(path.exists(), legacy_save_path().exists()) {
        Source::Existing => match load(&path) {
            Ok(Some(cfg)) => (cfg, false),
            Ok(None) => (Config::default(), true),
            Err(e) => {
                // Config illisible : on la met de côté plutôt que de l'écraser.
                tracing::error!("{e} ; copie de sauvegarde en .bak et config vide");
                let _ = std::fs::copy(&path, path.with_extension("json.bak"));
                (Config::default(), false)
            }
        },
        Source::ImportLegacy => {
            let imported = std::fs::read_to_string(legacy_save_path())
                .map_err(|e| e.to_string())
                .and_then(|text| import_legacy(&text).map_err(|e| e.to_string()));
            match imported {
                Ok((cfg, warnings)) => {
                    for w in warnings {
                        tracing::warn!("import : {} / {} : {}", w.profile, w.control, w.message);
                    }
                    tracing::info!("config officielle importée");
                    if let Err(e) = save(&path, &cfg) {
                        tracing::error!("{e}");
                    }
                    (cfg, true)
                }
                Err(e) => {
                    tracing::error!("import de save.json impossible : {e}");
                    (Config::default(), true)
                }
            }
        }
        Source::Empty => (Config::default(), true),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choose_source_cases() {
        assert_eq!(choose_source(true, true), Source::Existing);
        assert_eq!(choose_source(true, false), Source::Existing);
        assert_eq!(choose_source(false, true), Source::ImportLegacy);
        assert_eq!(choose_source(false, false), Source::Empty);
    }
}
