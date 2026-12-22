//! Chargement de la config au démarrage (ou import de l'officiel au premier lancement).

use potard_core::config::store::{config_path, load, save};
use potard_core::config::Config;
use potard_core::legacy::{import_legacy, legacy_save_path};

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

/// Renvoie la config et `true` si c'est un premier lancement.
pub fn bootstrap() -> (Config, bool) {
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
