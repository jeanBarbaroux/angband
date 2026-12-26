//! Lecture et écriture de `%APPDATA%\Angband\config.json`.

use std::path::{Path, PathBuf};

use super::Config;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("lecture/écriture de la config : {0}")]
    Io(#[from] std::io::Error),
    #[error("config illisible : {0}")]
    Json(#[from] serde_json::Error),
}

/// `%APPDATA%\Angband\config.json`.
pub fn config_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("Angband").join("config.json")
}

/// `Ok(None)` si le fichier n'existe pas.
pub fn load(path: &Path) -> Result<Option<Config>, ConfigError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(serde_json::from_str(&text)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Écriture atomique : fichier `.tmp` puis renommage.
pub fn save(path: &Path, cfg: &Config) -> Result<(), ConfigError> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, serde_json::to_vec_pretty(cfg)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::*;

    fn sample() -> Config {
        let mut p = Profile::empty("profile1");
        p.analog[5] = Some(AnalogAction::FocusVolume);
        p.analog[6] = Some(AnalogAction::AppVolume {
            apps: vec!["firefox.exe".into()],
            device: None,
        });
        p.buttons[0] = Some(ButtonAction::Profile { name: "Salon".into() });
        p.buttons[2] = Some(ButtonAction::Media { key: MediaKey::Prev });
        p.buttons[3] = Some(ButtonAction::EndProgram {
            target: EndTarget::Named("x.exe".into()),
        });
        p.controls[5].logarithmic = true;
        p.lighting.sliders[0] = SliderLight::VolumeGradient {
            from: Rgb(255, 128, 0),
            to: Rgb(255, 128, 0),
        };
        let mut cfg = Config::default();
        cfg.devices.insert(
            "TESTSERIAL01".into(),
            DeviceConfig {
                display_name: "pcpanel1".into(),
                profiles: vec![p],
                current_profile: "profile1".into(),
                auto_from: None,
            },
        );
        cfg
    }

    #[test]
    fn roundtrip_preserves_config() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Angband").join("config.json");
        let cfg = sample();
        save(&path, &cfg).unwrap();
        assert_eq!(load(&path).unwrap(), Some(cfg));
    }

    #[test]
    fn missing_file_is_none() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(&dir.path().join("absent.json")).unwrap(), None);
    }

    #[test]
    fn save_is_atomic() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        save(&path, &sample()).unwrap();
        save(&path, &sample()).unwrap();
        assert!(path.exists());
        assert!(!dir.path().join("config.json.tmp").exists());
    }

    #[test]
    fn rgb_serializes_as_hex() {
        assert_eq!(serde_json::to_string(&Rgb(255, 128, 0)).unwrap(), "\"#ff8000\"");
        assert_eq!(serde_json::from_str::<Rgb>("\"#FF8000\"").unwrap(), Rgb(255, 128, 0));
        assert_eq!(Rgb::parse("ff8000"), Some(Rgb(255, 128, 0)));
        assert_eq!(Rgb::parse("pas une couleur"), None);
    }
}
