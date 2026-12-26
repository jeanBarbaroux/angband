//! Import de la config du logiciel PCPanel officiel (2.2, `save.json`).
//!
//! Lecture tolérante via `serde_json::Value` : une entrée illisible devient « aucune action »
//! (avec un avertissement si son type est inconnu), jamais une erreur d'import.

use std::path::PathBuf;

use serde_json::Value;

use crate::config::*;

#[derive(Debug, Clone, PartialEq)]
pub struct ImportWarning {
    pub profile: String,
    pub control: String,
    pub message: String,
}

#[derive(Debug, thiserror::Error)]
pub enum LegacyError {
    #[error("save.json illisible : {0}")]
    Json(#[from] serde_json::Error),
    #[error("save.json : structure inattendue ({0})")]
    Shape(&'static str),
}

/// `%LOCALAPPDATA%\PCPanel Software\save.json`.
pub fn legacy_save_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("PCPanel Software").join("save.json")
}

pub fn import_legacy(json: &str) -> Result<(Config, Vec<ImportWarning>), LegacyError> {
    let root: Value = serde_json::from_str(json)?;
    let devices = root
        .get("devices")
        .and_then(Value::as_object)
        .ok_or(LegacyError::Shape("champ devices absent"))?;

    let mut warnings = Vec::new();
    let mut cfg = Config::default();
    for (serial, dev) in devices {
        let mut profiles: Vec<Profile> = dev
            .get("profiles")
            .and_then(Value::as_array)
            .map(|ps| {
                let names = profile_names(ps);
                ps.iter()
                    .zip(names)
                    .map(|(p, name)| import_profile(p, name, &mut warnings))
                    .collect()
            })
            .unwrap_or_default();
        if profiles.is_empty() {
            profiles.push(Profile::empty("profile1"));
        }
        let mut device = DeviceConfig {
            display_name: str_of(dev.get("displayName")).unwrap_or_else(|| serial.clone()),
            profiles,
            current_profile: str_of(dev.get("currentProfile")).unwrap_or_default(),
            auto_from: None,
        };
        device.repair_current();
        cfg.devices.insert(serial.clone(), device);
    }

    let obs = &mut cfg.settings.obs;
    obs.enabled = root.get("obsEnabled").and_then(Value::as_bool).unwrap_or(false);
    if let Some(a) = str_of(root.get("obsAddress")) {
        obs.address = a;
    }
    if let Some(port) = root.get("obsPort").and_then(|v| match v {
        Value::String(s) => s.trim().parse().ok(),
        Value::Number(n) => n.as_u64().and_then(|n| u16::try_from(n).ok()),
        _ => None,
    }) {
        obs.port = port;
    }
    obs.password = str_of(root.get("obsPassword"));
    let vm = &mut cfg.settings.voicemeeter;
    vm.enabled = root.get("voicemeeterEnabled").and_then(Value::as_bool).unwrap_or(false);
    if let Some(p) = str_of(root.get("voicemeeterPath")) {
        vm.path = p;
    }

    Ok((cfg, warnings))
}

/// Chaîne non vide, sinon `None`.
fn str_of(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Élément `i` d'une entrée `dialData`/`buttonData`.
fn field(d: &[Value], i: usize) -> Option<String> {
    str_of(d.get(i))
}

/// Noms des profils ; ceux qui n'en ont pas deviennent « profil 1 », « profil 2 »…, sans collision.
fn profile_names(profiles: &[Value]) -> Vec<String> {
    let given: Vec<Option<String>> = profiles.iter().map(|p| str_of(p.get("name"))).collect();
    let mut n = 0;
    given
        .iter()
        .map(|name| {
            name.clone().unwrap_or_else(|| loop {
                n += 1;
                let candidate = format!("profil {n}");
                if !given.iter().flatten().any(|g| *g == candidate) {
                    break candidate;
                }
            })
        })
        .collect()
}

fn import_profile(p: &Value, name: String, warnings: &mut Vec<ImportWarning>) -> Profile {
    let mut profile = Profile::empty(name.clone());

    let mut warn = |control: String, message: String| {
        warnings.push(ImportWarning {
            profile: name.clone(),
            control,
            message,
        })
    };

    for (i, entry) in entries(p.get("dialData")).take(ANALOG_COUNT).enumerate() {
        if let Some(d) = entry {
            match dial(d).and_then(|a| not_empty(a, d)) {
                Ok(a) => profile.analog[i] = a,
                Err(m) => warn(format!("commande analogique {}", i + 1), m),
            }
        }
    }
    for (i, entry) in entries(p.get("buttonData")).take(BUTTON_COUNT).enumerate() {
        if let Some(d) = entry {
            match button(d).and_then(|b| not_empty(b, d)) {
                Ok(b) => profile.buttons[i] = b,
                Err(m) => warn(format!("bouton {}", i + 1), m),
            }
        }
    }
    if let Some(ks) = p.get("knobSettings").and_then(Value::as_array) {
        for (i, k) in ks.iter().take(ANALOG_COUNT).enumerate() {
            profile.controls[i] = control_settings(k);
        }
    }
    if let Some(l) = p.get("lightingConfig") {
        profile.lighting = lighting(l);
    }
    profile
}

/// Itère les entrées d'un tableau `dialData`/`buttonData` : `None` pour null / tableau vide.
fn entries(v: Option<&Value>) -> impl Iterator<Item = Option<&[Value]>> {
    v.and_then(Value::as_array).into_iter().flatten().map(|e| {
        e.as_array()
            .map(Vec::as_slice)
            .filter(|a| a.first().is_some_and(|t| !t.is_null()))
    })
}

/// Une entrée d'un type connu mais sans paramètres mérite un avertissement.
fn not_empty<T>(action: Option<T>, d: &[Value]) -> Result<Option<T>, String> {
    match (action, field(d, 0)) {
        (None, Some(kind)) => Err(format!("entrée {kind} sans paramètres, ignorée")),
        (action, _) => Ok(action),
    }
}

/// `Err(message)` si le type est inconnu ou l'entrée dangereusement incomplète ; `Ok(None)` si l'entrée est connue mais vide.
fn dial(d: &[Value]) -> Result<Option<AnalogAction>, String> {
    let kind = field(d, 0).unwrap_or_default();
    Ok(match kind.as_str() {
        "app_volume" => {
            let apps: Vec<String> = [field(d, 1), field(d, 2)].into_iter().flatten().collect();
            (!apps.is_empty()).then(|| AnalogAction::AppVolume {
                apps,
                device: field(d, 3),
            })
        }
        "focus_volume" => Some(AnalogAction::FocusVolume),
        "device_volume" => Some(AnalogAction::DeviceVolume { device: field(d, 1) }),
        "obs_dial" => field(d, 2).map(|source| AnalogAction::ObsSourceVolume { source }),
        "voicemeeter_dial" => vm_mode(d).map(|mode| AnalogAction::Voicemeeter(VoicemeeterDial { mode, raw: raw(d) })),
        "" => None,
        _ => return Err(format!("type inconnu : {kind}")),
    })
}

fn button(d: &[Value]) -> Result<Option<ButtonAction>, String> {
    use ButtonAction as B;
    let kind = field(d, 0).unwrap_or_default();
    Ok(match kind.as_str() {
        "keystroke" => field(d, 1).map(|keys| B::Keystroke { keys }),
        "shortcut" => field(d, 1).map(|command| B::Run { command }),
        "media" => media(field(d, 1).as_deref()).map(|key| B::Media { key }),
        // Une entrée incomplète ne doit jamais devenir « fermer l'appli au premier plan ».
        "end_program" => match (field(d, 1).as_deref(), field(d, 2)) {
            (Some("specific"), Some(name)) => Some(B::EndProgram {
                target: EndTarget::Named(name),
            }),
            (Some("specific"), None) | (None, _) => return Err("entrée end_program incomplète".into()),
            (Some(_), _) => Some(B::EndProgram {
                target: EndTarget::Focused,
            }),
        },
        "sound_device" => field(d, 1).map(|device| B::SetDefaultDevice { device }),
        "toggle_device" => field(d, 1).map(|ids| B::ToggleDefaultDevice {
            devices: ids
                .split('|')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
        }),
        "mute_app" => field(d, 1).map(|app| B::MuteApp {
            app,
            mode: mute_mode(field(d, 2)),
        }),
        "mute_device" => Some(B::MuteDevice {
            device: field(d, 1),
            mode: mute_mode(field(d, 2)),
        }),
        "obs_button" => match field(d, 1).as_deref() {
            Some("set_scene") => field(d, 2).map(|scene| B::ObsSetScene { scene }),
            Some("mute_source") => field(d, 2).map(|source| B::ObsMuteSource {
                source,
                mode: mute_mode(field(d, 3)),
            }),
            _ => None,
        },
        "voicemeeter_button" => vm_mode(d).map(|mode| B::Voicemeeter(VoicemeeterButton { mode, raw: raw(d) })),
        "profile" => field(d, 1).map(|name| B::Profile { name }),
        "" => None,
        _ => return Err(format!("type inconnu : {kind}")),
    })
}

fn media(s: Option<&str>) -> Option<MediaKey> {
    Some(match s? {
        "media1" => MediaKey::PlayPause,
        "media2" => MediaKey::Stop,
        "media3" => MediaKey::Prev,
        "media4" => MediaKey::Next,
        "media5" => MediaKey::Mute,
        _ => return None,
    })
}

fn mute_mode(s: Option<String>) -> MuteMode {
    match s.map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("mute") => MuteMode::Mute,
        Some("unmute") => MuteMode::Unmute,
        _ => MuteMode::Toggle,
    }
}

fn vm_mode(d: &[Value]) -> Option<VmMode> {
    match field(d, 1).as_deref() {
        Some("basic") => Some(VmMode::Basic),
        Some("advanced") => Some(VmMode::Advanced),
        _ => None,
    }
}

/// Paramètres après le type et le mode, sans les `null` de fin.
fn raw(d: &[Value]) -> Vec<Option<String>> {
    let mut v: Vec<Option<String>> = d.iter().skip(2).map(|x| str_of(Some(x))).collect();
    while v.last().is_some_and(Option::is_none) {
        v.pop();
    }
    v
}

fn control_settings(k: &Value) -> ControlSettings {
    let d = ControlSettings::default();
    let num = |key: &str| k.get(key).and_then(Value::as_u64);
    ControlSettings {
        min_trim: num("minTrim").map_or(d.min_trim, |n| n.min(100) as u8),
        max_trim: num("maxTrim").map_or(d.max_trim, |n| n.min(100) as u8),
        logarithmic: k.get("logarithmic").and_then(Value::as_bool).unwrap_or(d.logarithmic),
        button_debounce_ms: num("buttonDebounce").map_or(d.button_debounce_ms, |n| n.min(u16::MAX as u64) as u16),
    }
}

fn byte(v: &Value, key: &str) -> u8 {
    v.get(key).and_then(Value::as_i64).map_or(0, |n| n.clamp(0, 255) as u8)
}

fn flag(v: &Value, key: &str) -> bool {
    match v.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(n) => n.as_i64().is_some_and(|n| n != 0),
        None => false,
    }
}

fn color(v: &Value, key: &str) -> Rgb {
    v.get(key)
        .and_then(Value::as_str)
        .and_then(Rgb::parse)
        .unwrap_or(Rgb::BLACK)
}

fn lighting(l: &Value) -> Lighting {
    let mut out = Lighting {
        mode: match l.get("lightingMode").and_then(Value::as_str) {
            Some("ALL_COLOR") => LightingMode::AllColor,
            Some("ALL_RAINBOW") => LightingMode::AllRainbow,
            Some("ALL_WAVE") => LightingMode::AllWave,
            Some("ALL_BREATH") => LightingMode::AllBreath,
            _ => LightingMode::Custom,
        },
        all_color: color(l, "allColor"),
        rainbow: Rainbow {
            phase_shift: byte(l, "rainbowPhaseShift"),
            brightness: byte(l, "rainbowBrightness"),
            speed: byte(l, "rainbowSpeed"),
            reverse: flag(l, "rainbowReverse"),
            vertical: flag(l, "rainbowVertical"),
        },
        wave: Wave {
            hue: byte(l, "waveHue"),
            brightness: byte(l, "waveBrightness"),
            speed: byte(l, "waveSpeed"),
            reverse: flag(l, "waveReverse"),
            bounce: flag(l, "waveBounce"),
        },
        breath: Breath {
            hue: byte(l, "breathHue"),
            brightness: byte(l, "breathBrightness"),
            speed: byte(l, "breathSpeed"),
        },
        ..Lighting::default()
    };
    let list = |key: &str| l.get(key).and_then(Value::as_array).cloned().unwrap_or_default();

    for (i, k) in list("knobConfigs").iter().take(KNOB_COUNT).enumerate() {
        out.knobs[i] = match k.get("mode").and_then(Value::as_str) {
            Some("VOLUME_GRADIENT") => KnobLight::VolumeGradient {
                from: color(k, "color1"),
                to: color(k, "color2"),
            },
            _ => KnobLight::Static {
                color: color(k, "color1"),
            },
        };
    }
    for (i, s) in list("sliderLabelConfigs").iter().take(SLIDER_COUNT).enumerate() {
        out.slider_labels[i] = color(s, "color");
    }
    for (i, s) in list("sliderConfigs").iter().take(SLIDER_COUNT).enumerate() {
        out.sliders[i] = match s.get("mode").and_then(Value::as_str) {
            Some("VOLUME_GRADIENT") => SliderLight::VolumeGradient {
                from: color(s, "color1"),
                to: color(s, "color2"),
            },
            _ => SliderLight::Static {
                color: color(s, "color1"),
            },
        };
    }
    if let Some(logo) = l.get("logoConfig") {
        out.logo = match logo.get("mode").and_then(Value::as_str) {
            Some("RAINBOW") => LogoLight::Rainbow {
                brightness: byte(logo, "brightness"),
                speed: byte(logo, "speed"),
            },
            Some("BREATH") => LogoLight::Breath {
                hue: byte(logo, "hue"),
                brightness: byte(logo, "brightness"),
                speed: byte(logo, "speed"),
            },
            _ => LogoLight::Static {
                color: color(logo, "color"),
            },
        };
    }
    out
}
