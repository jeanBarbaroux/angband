//! Ce que le moteur demande au système (implémenté par `angband-win`).

use angband_hid::Packet;

use crate::config::{
    AnalogAction, EndTarget, MediaKey, MuteMode, Rgb, VoicemeeterButton, VoicemeeterDial, ANALOG_COUNT,
};
use crate::govee::GoveeCommand;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BackendError {
    /// Cible absente (appli fermée, périphérique débranché) : normal, pas d'alerte répétée.
    #[error("cible introuvable : {0}")]
    TargetNotFound(String),
    /// Intégration désactivée dans les réglages.
    #[error("{0} n'est pas activé dans les réglages")]
    Disabled(&'static str),
    #[error("erreur système : {0}")]
    Os(String),
}

pub type BackendResult = Result<(), BackendError>;

/// Commande destinée à une intégration (réseau ou logiciel tiers). Ne doit jamais bloquer le moteur.
#[derive(Debug, Clone, PartialEq)]
pub enum External {
    Govee(GoveeCommand),
    ObsVolume {
        source: String,
        level: f32,
    },
    ObsScene {
        scene: String,
    },
    ObsMute {
        source: String,
        mode: MuteMode,
    },
    VoicemeeterDial {
        dial: VoicemeeterDial,
        level: f32,
    },
    VoicemeeterButton(VoicemeeterButton),
    SiteVolume {
        site: String,
        level: f32,
    },
    SiteMute {
        site: String,
        mode: MuteMode,
    },
    /// Disposition de clavier de Windows.
    KeyLayout(String),
    KeyboardLayer(u8),
    /// Teinte passagère ; `None` : aucune.
    KeyboardTint(Option<Rgb>),
}

pub trait Backend: Send {
    fn set_app_volume(&mut self, apps: &[String], device: Option<&str>, level: f32) -> BackendResult;
    fn set_focus_volume(&mut self, level: f32) -> BackendResult;
    fn set_device_volume(&mut self, device: Option<&str>, level: f32) -> BackendResult;
    fn mute_app(&mut self, app: &str, mode: MuteMode) -> BackendResult;
    fn mute_device(&mut self, device: Option<&str>, mode: MuteMode) -> BackendResult;
    fn set_default_device(&mut self, id: &str) -> BackendResult;
    fn toggle_default_device(&mut self, ids: &[String]) -> BackendResult;
    fn media(&mut self, key: MediaKey) -> BackendResult;
    fn keystroke(&mut self, keys: &str) -> BackendResult;
    fn run(&mut self, command: &str) -> BackendResult;
    fn end_program(&mut self, target: &EndTarget) -> BackendResult;
    fn external(&mut self, cmd: External) -> BackendResult;
    fn send_lighting(&mut self, packets: Vec<Packet>);
    /// Pour chaque commande, `true` si le son qu'elle règle est coupé.
    fn muted(&mut self, _actions: &[Option<AnalogAction>; ANALOG_COUNT]) -> [bool; ANALOG_COUNT] {
        [false; ANALOG_COUNT]
    }
}
