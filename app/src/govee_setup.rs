//! Reprise de GoveeControl et retrait de son raccourci de démarrage.

use std::path::{Path, PathBuf};

use angband_core::config::store::config_path;
use angband_core::config::Config;
use angband_core::govee_import::{convert_actions, read_dir, Conversion};

#[derive(Debug, Default, PartialEq)]
pub struct Report {
    pub warnings: Vec<String>,
    pub lights: usize,
    pub conversion: Conversion,
}

/// Reprend les fichiers du dossier dans `cfg` et convertit les actions. Si aucune ampoule n'est
/// comprise, la config reste intacte : l'ancien bricolage continue de servir.
pub fn import(cfg: &mut Config, dir: &Path) -> Report {
    let (mut govee, warnings) = read_dir(dir);
    let mut report = Report {
        warnings,
        lights: govee.lights.len(),
        ..Report::default()
    };
    if govee.lights.is_empty() {
        return report;
    }
    govee.imported = true;
    // Garder les ampoules déjà découvertes que GoveeControl ne connaît pas.
    for old in &cfg.govee.lights {
        let same = govee
            .lights
            .iter_mut()
            .find(|l| l.id.eq_ignore_ascii_case(&old.id) || (l.ip.is_some() && l.ip == old.ip));
        match same {
            Some(l) if l.id.starts_with("ip:") => l.id = old.id.clone(),
            Some(_) => {}
            None => govee.lights.push(old.clone()),
        }
    }
    cfg.govee = govee;
    report.conversion = convert_actions(cfg);
    report
}

pub fn log(report: &Report) {
    for w in &report.warnings {
        tracing::warn!("import Govee : {w}");
    }
    for l in &report.conversion.left {
        tracing::warn!("import Govee, action laissée à l'ancien script : {l}");
    }
    tracing::info!(
        "import Govee : {} ampoules, {} actions converties",
        report.lights,
        report.conversion.converted
    );
}

/// Copie `config.json` avant la conversion, pour pouvoir revenir en arrière.
pub fn backup_config() {
    let path = config_path();
    let copy = path.with_file_name("config.avant-govee.json");
    if path.exists() && !copy.exists() {
        if let Err(e) = std::fs::copy(&path, &copy) {
            tracing::warn!("copie de {} : {e}", path.display());
        }
    }
}

const SHORTCUT: &str = "Govee variateurs.lnk";

/// Raccourci des variateurs dans le dossier Démarrage, s'il existe.
pub fn startup_shortcut() -> Option<PathBuf> {
    let base = PathBuf::from(std::env::var_os("APPDATA")?);
    let path = base
        .join(r"Microsoft\Windows\Start Menu\Programs\Startup")
        .join(SHORTCUT);
    path.exists().then_some(path)
}

/// Le déplace à côté de la config de Angband : il suffit de le remettre pour revenir en arrière.
pub fn remove_startup_shortcut() {
    let Some(from) = startup_shortcut() else { return };
    let to = config_path().with_file_name(SHORTCUT);
    match std::fs::rename(&from, &to) {
        Ok(()) => tracing::info!("raccourci des variateurs déplacé dans {}", to.display()),
        Err(e) => tracing::error!("raccourci des variateurs : {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use angband_core::legacy::import_legacy;

    #[test]
    fn unreadable_folder_leaves_the_config_alone() {
        let dir = tempfile::tempdir().unwrap();
        let (mut cfg, _) =
            import_legacy(include_str!("../../crates/angband-core/tests/fixtures/save-jean.json")).unwrap();
        let before = cfg.clone();
        let r = import(&mut cfg, dir.path());
        assert_eq!(cfg, before);
        assert_eq!(r.warnings.len(), 3);
    }

    #[test]
    fn import_keeps_discovered_lights() {
        use angband_core::govee::GoveeLight;
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("devices.json"), r#"{"cuisine":"10.0.0.2"}"#).unwrap();
        let seen = |id: &str, ip: &str| GoveeLight {
            id: id.into(),
            name: id.into(),
            ip: Some(ip.into()),
            sku: "H".into(),
        };
        let mut cfg = Config::default();
        cfg.govee.lights = vec![seen("M1", "10.0.0.2"), seen("M2", "10.0.0.3")];
        import(&mut cfg, dir.path());
        let got: Vec<_> = cfg
            .govee
            .lights
            .iter()
            .map(|l| (l.id.as_str(), l.name.as_str()))
            .collect();
        assert_eq!(got, [("M1", "cuisine"), ("M2", "M2")]);
        assert!(cfg.govee.imported);
    }
}
