//! Modèle de configuration d'Angband (format propre, versionné).

pub mod store;

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::govee::{GoveeConfig, GoveeOp};
use crate::keyboard::KeyboardConfig;

pub const CONFIG_VERSION: u32 = 1;
pub const ANALOG_COUNT: usize = 9;
pub const BUTTON_COUNT: usize = 5;
pub const KNOB_COUNT: usize = 5;
pub const SLIDER_COUNT: usize = 4;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub version: u32,
    #[serde(default)]
    pub devices: BTreeMap<String, DeviceConfig>,
    #[serde(default)]
    pub settings: Settings,
    #[serde(default)]
    pub govee: GoveeConfig,
    #[serde(default)]
    pub keyboard: KeyboardConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: CONFIG_VERSION,
            devices: BTreeMap::new(),
            settings: Settings::default(),
            govee: GoveeConfig::default(),
            keyboard: KeyboardConfig::default(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub obs: ObsSettings,
    pub voicemeeter: VoicemeeterSettings,
    pub browser: BrowserSettings,
    pub official_autostart_backup: Option<String>,
    /// Couleur d'une commande dont le son est coupé ; `None` : elle garde la sienne.
    pub muted_color: Option<Rgb>,
    /// Affiche brièvement le nom du profil quand il change.
    pub announce_profile: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            obs: ObsSettings::default(),
            voicemeeter: VoicemeeterSettings::default(),
            browser: BrowserSettings::default(),
            official_autostart_backup: None,
            muted_color: Some(Rgb(0xff, 0, 0)),
            announce_profile: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ObsSettings {
    pub enabled: bool,
    pub address: String,
    pub port: u16,
    pub password: Option<String>,
}

impl Default for ObsSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            address: "localhost".into(),
            port: 4455,
            password: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct VoicemeeterSettings {
    pub enabled: bool,
    pub path: String,
}

impl Default for VoicemeeterSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            path: r"C:\Program Files (x86)\VB\Voicemeeter".into(),
        }
    }
}

/// Liaison avec l'extension Firefox (WebSocket sur 127.0.0.1).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct BrowserSettings {
    pub port: u16,
    /// Jeton partagé, généré au premier lancement.
    pub token: String,
}

impl Default for BrowserSettings {
    fn default() -> Self {
        Self {
            port: 47811,
            token: String::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceConfig {
    pub display_name: String,
    pub profiles: Vec<Profile>,
    pub current_profile: String,
    /// Profil à reprendre quand l'application qui a imposé le profil courant n'est plus devant.
    /// Enregistré : quitter Angband pendant un jeu ne fait pas oublier le profil d'avant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_from: Option<String>,
}

impl DeviceConfig {
    pub fn profile(&self, name: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.name == name)
    }

    pub fn current(&self) -> Option<&Profile> {
        self.profile(&self.current_profile)
    }

    /// Premier profil lié à cette application.
    pub fn profile_for_app(&self, exe: &str) -> Option<&Profile> {
        self.profiles
            .iter()
            .find(|p| p.apps.iter().any(|a| a.trim().eq_ignore_ascii_case(exe)))
    }

    /// Garantit un profil courant valide : au moins un profil, et le courant existe.
    /// Renvoie `true` si quelque chose a changé.
    pub fn repair_current(&mut self) -> bool {
        let mut changed = false;
        if self.profiles.is_empty() {
            self.profiles.push(Profile::empty("profile1"));
            changed = true;
        }
        if self.current().is_none() {
            tracing::warn!(
                "profil courant « {} » introuvable, retour à « {} »",
                self.current_profile,
                self.profiles[0].name
            );
            self.current_profile = self.profiles[0].name.clone();
            changed = true;
        }
        changed
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub name: String,
    pub analog: [Option<AnalogAction>; ANALOG_COUNT],
    /// Clic simple.
    pub buttons: [Option<ButtonAction>; BUTTON_COUNT],
    #[serde(default)]
    pub hold: [Option<ButtonAction>; BUTTON_COUNT],
    #[serde(default)]
    pub double: [Option<ButtonAction>; BUTTON_COUNT],
    /// Applications qui activent ce profil quand elles passent au premier plan.
    #[serde(default)]
    pub apps: Vec<String>,
    pub controls: [ControlSettings; ANALOG_COUNT],
    pub lighting: Lighting,
}

impl Profile {
    pub fn empty(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            analog: Default::default(),
            buttons: Default::default(),
            hold: Default::default(),
            double: Default::default(),
            apps: Vec::new(),
            controls: Default::default(),
            lighting: Lighting::default(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ControlSettings {
    pub min_trim: u8,
    pub max_trim: u8,
    pub logarithmic: bool,
    pub button_debounce_ms: u16,
}

impl Default for ControlSettings {
    fn default() -> Self {
        Self {
            min_trim: 0,
            max_trim: 100,
            logarithmic: false,
            button_debounce_ms: 50,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum AnalogAction {
    #[serde(rename_all = "camelCase")]
    AppVolume {
        apps: Vec<String>,
        device: Option<String>,
    },
    FocusVolume,
    #[serde(rename_all = "camelCase")]
    DeviceVolume {
        device: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    ObsSourceVolume {
        source: String,
    },
    Voicemeeter(VoicemeeterDial),
    /// Luminosité d'une ampoule ou d'un groupe Govee (0 = éteint).
    GoveeBrightness {
        target: String,
    },
    /// Volume d'un site web, sous-domaines inclus.
    SiteVolume {
        site: String,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ButtonAction {
    Keystroke {
        keys: String,
    },
    Run {
        command: String,
    },
    Media {
        key: MediaKey,
    },
    EndProgram {
        target: EndTarget,
    },
    SetDefaultDevice {
        device: String,
    },
    ToggleDefaultDevice {
        devices: Vec<String>,
    },
    MuteApp {
        app: String,
        mode: MuteMode,
    },
    MuteDevice {
        device: Option<String>,
        mode: MuteMode,
    },
    ObsSetScene {
        scene: String,
    },
    ObsMuteSource {
        source: String,
        mode: MuteMode,
    },
    Voicemeeter(VoicemeeterButton),
    Profile {
        name: String,
    },
    Govee {
        target: String,
        op: GoveeOp,
    },
    SiteMute {
        site: String,
        mode: MuteMode,
    },
    /// Mode de frappe : disposition Windows, couche et teinte du clavier.
    KeyboardMode {
        name: String,
        /// Un second appui revient au premier mode de la liste.
        #[serde(default)]
        toggle: bool,
    },
    KeyboardModeNext,
    KeyboardLayer {
        layer: u8,
    },
    KeyboardProfile {
        name: String,
    },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MediaKey {
    PlayPause,
    Stop,
    Prev,
    Next,
    Mute,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MuteMode {
    Toggle,
    Mute,
    Unmute,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", content = "name", rename_all = "camelCase")]
pub enum EndTarget {
    Focused,
    Named(String),
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum VmMode {
    Basic,
    Advanced,
}

/// Réglage Voicemeeter, au format de l'officiel :
/// basique `[STRIP|BUS, index, type]`, avancé `[paramètre, mode]`.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VoicemeeterDial {
    pub mode: VmMode,
    pub raw: Vec<Option<String>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VoicemeeterButton {
    pub mode: VmMode,
    pub raw: Vec<Option<String>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Lighting {
    pub mode: LightingMode,
    pub all_color: Rgb,
    pub rainbow: Rainbow,
    pub wave: Wave,
    pub breath: Breath,
    pub knobs: [KnobLight; KNOB_COUNT],
    pub slider_labels: [Rgb; SLIDER_COUNT],
    pub sliders: [SliderLight; SLIDER_COUNT],
    pub logo: LogoLight,
}

impl Default for Lighting {
    fn default() -> Self {
        Self {
            mode: LightingMode::Custom,
            all_color: Rgb::BLACK,
            rainbow: Rainbow::default(),
            wave: Wave::default(),
            breath: Breath::default(),
            knobs: [KnobLight::Static { color: Rgb::BLACK }; KNOB_COUNT],
            slider_labels: [Rgb::BLACK; SLIDER_COUNT],
            sliders: [SliderLight::Static { color: Rgb::BLACK }; SLIDER_COUNT],
            logo: LogoLight::Static { color: Rgb::BLACK },
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum LightingMode {
    #[default]
    Custom,
    AllColor,
    AllRainbow,
    AllWave,
    AllBreath,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Rainbow {
    pub phase_shift: u8,
    pub brightness: u8,
    pub speed: u8,
    pub reverse: bool,
    pub vertical: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Wave {
    pub hue: u8,
    pub brightness: u8,
    pub speed: u8,
    pub reverse: bool,
    pub bounce: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Breath {
    pub hue: u8,
    pub brightness: u8,
    pub speed: u8,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum KnobLight {
    Static { color: Rgb },
    VolumeGradient { from: Rgb, to: Rgb },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum SliderLight {
    Static { color: Rgb },
    VolumeGradient { from: Rgb, to: Rgb },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(tag = "mode", rename_all = "camelCase")]
pub enum LogoLight {
    Static { color: Rgb },
    Rainbow { brightness: u8, speed: u8 },
    Breath { hue: u8, brightness: u8, speed: u8 },
}

/// Couleur RGB, sérialisée en `"#rrggbb"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const BLACK: Rgb = Rgb(0, 0, 0);

    /// Lit `#rrggbb` ou `rrggbb` (casse indifférente).
    pub fn parse(s: &str) -> Option<Rgb> {
        let hex = s.trim().strip_prefix('#').unwrap_or(s.trim());
        if hex.len() != 6 || !hex.is_ascii() {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        Some(Rgb(byte(0)?, byte(2)?, byte(4)?))
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Rgb::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("couleur invalide : {s}")))
    }
}
