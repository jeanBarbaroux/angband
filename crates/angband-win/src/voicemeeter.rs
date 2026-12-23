//! Voicemeeter, par sa DLL officielle chargée à la demande (`VoicemeeterRemote64.dll`).

use std::ffi::{c_char, CString};
use std::path::Path;

use angband_core::backend::{BackendError, BackendResult};
use angband_core::config::{VmMode, VoicemeeterButton, VoicemeeterDial, VoicemeeterSettings};
use windows::core::{s, HSTRING, PCSTR};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

const DLL: &str = "VoicemeeterRemote64.dll";

/// Type générique renvoyé par `GetProcAddress`.
type Raw = unsafe extern "system" fn() -> isize;
type Call0 = unsafe extern "system" fn() -> i32;
type SetFloat = unsafe extern "system" fn(*const c_char, f32) -> i32;
type GetFloat = unsafe extern "system" fn(*const c_char, *mut f32) -> i32;
type SetText = unsafe extern "system" fn(*const c_char, *const c_char) -> i32;

struct Api {
    module: HMODULE,
    logout: Call0,
    dirty: Call0,
    set_float: SetFloat,
    get_float: GetFloat,
    set_text: SetText,
}

// La DLL accepte les appels depuis n'importe quel thread ; `Voicemeeter` les fait un par un.
unsafe impl Send for Api {}

impl Drop for Api {
    fn drop(&mut self) {
        unsafe {
            (self.logout)();
            let _ = FreeLibrary(self.module);
        }
    }
}

impl Api {
    fn load(dir: &str) -> Result<Self, BackendError> {
        let path = Path::new(dir).join(DLL);
        if !path.is_absolute() || !path.exists() {
            return Err(BackendError::TargetNotFound(path.display().to_string()));
        }
        unsafe {
            let module = LoadLibraryW(&HSTRING::from(path.as_path()))
                .map_err(|e| BackendError::Os(format!("{DLL} : {}", e.message())))?;
            match Self::bind(module) {
                Ok(api) => Ok(api),
                Err(e) => {
                    let _ = FreeLibrary(module);
                    Err(e)
                }
            }
        }
    }

    /// # Safety
    /// `module` doit être la DLL Voicemeeter Remote : les signatures en dépendent.
    unsafe fn bind(module: HMODULE) -> Result<Self, BackendError> {
        let find = |name: PCSTR| {
            GetProcAddress(module, name).ok_or_else(|| BackendError::Os(format!("{DLL} : fonction absente")))
        };
        let login = std::mem::transmute::<Raw, Call0>(find(s!("VBVMR_Login"))?);
        let logout = std::mem::transmute::<Raw, Call0>(find(s!("VBVMR_Logout"))?);
        let api = |logout| -> Result<Self, BackendError> {
            Ok(Self {
                module,
                logout,
                dirty: std::mem::transmute::<Raw, Call0>(find(s!("VBVMR_IsParametersDirty"))?),
                set_float: std::mem::transmute::<Raw, SetFloat>(find(s!("VBVMR_SetParameterFloat"))?),
                get_float: std::mem::transmute::<Raw, GetFloat>(find(s!("VBVMR_GetParameterFloat"))?),
                set_text: std::mem::transmute::<Raw, SetText>(find(s!("VBVMR_SetParameterStringA"))?),
            })
        };
        // 0 : connecté ; 1 : connecté, mais Voicemeeter n'est pas lancé.
        match login() {
            0 | 1 => api(logout),
            code => Err(BackendError::Os(format!("Voicemeeter : connexion refusée ({code})"))),
        }
    }

    fn set(&self, param: &str, value: f32) -> BackendResult {
        let name = c_string(param)?;
        check(param, unsafe { (self.set_float)(name.as_ptr(), value) })
    }

    fn get(&self, param: &str) -> Result<f32, BackendError> {
        let name = c_string(param)?;
        let mut value = 0f32;
        unsafe {
            // Rafraîchit les valeurs lues par la DLL.
            (self.dirty)();
            check(param, (self.get_float)(name.as_ptr(), &mut value))?;
        }
        Ok(value)
    }
}

fn c_string(s: &str) -> Result<CString, BackendError> {
    CString::new(s).map_err(|_| BackendError::Os("paramètre Voicemeeter invalide".into()))
}

fn check(param: &str, code: i32) -> BackendResult {
    match code {
        0 => Ok(()),
        -2 => Err(BackendError::TargetNotFound("Voicemeeter n'est pas lancé".into())),
        c => Err(BackendError::Os(format!("Voicemeeter : {param} refusé ({c})"))),
    }
}

#[derive(Default)]
pub struct Voicemeeter {
    settings: VoicemeeterSettings,
    api: Option<Api>,
}

impl Voicemeeter {
    pub fn new(settings: VoicemeeterSettings) -> Self {
        Self { settings, api: None }
    }

    pub fn configure(&mut self, settings: VoicemeeterSettings) {
        if settings != self.settings {
            *self = Self::new(settings);
        }
    }

    fn api(&mut self) -> Result<&Api, BackendError> {
        if !self.settings.enabled {
            return Err(BackendError::Disabled("Voicemeeter"));
        }
        if self.api.is_none() {
            self.api = Some(Api::load(&self.settings.path)?);
        }
        Ok(self.api.as_ref().expect("chargée ci-dessus"))
    }

    pub fn dial(&mut self, dial: &VoicemeeterDial, level: f32) -> BackendResult {
        let (param, range) = dial_param(dial).ok_or_else(incomplete)?;
        self.api()?.set(&param, range.value(level))
    }

    pub fn button(&mut self, button: &VoicemeeterButton) -> BackendResult {
        let (param, press) = button_param(button).ok_or_else(incomplete)?;
        let api = self.api()?;
        match press {
            Press::Set(on) => api.set(&param, f32::from(u8::from(on))),
            Press::Toggle => {
                let on = api.get(&param)? >= 0.5;
                api.set(&param, f32::from(u8::from(!on)))
            }
            Press::Text(text) => {
                let (name, text) = (c_string(&param)?, c_string(&text)?);
                check(&param, unsafe { (api.set_text)(name.as_ptr(), text.as_ptr()) })
            }
        }
    }
}

fn incomplete() -> BackendError {
    BackendError::TargetNotFound("réglage Voicemeeter incomplet".into())
}

/// Plage d'un réglage. « -Inf » vaut -60 dB, le minimum des curseurs de Voicemeeter.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Range {
    min: f32,
    max: f32,
}

impl Range {
    fn value(self, level: f32) -> f32 {
        self.min + level.clamp(0.0, 1.0) * (self.max - self.min)
    }

    fn parse(mode: &str) -> Option<Self> {
        let (min, max) = match mode {
            "NEG_12_TO_12" => (-12.0, 12.0),
            "ZERO_TO_10" => (0.0, 10.0),
            "NEG_40_TO_12" => (-40.0, 12.0),
            "NEG_60_TO_12" | "NEG_INF_TO_12" => (-60.0, 12.0),
            "NEG_INF_TO_ZERO" => (-60.0, 0.0),
            _ => return None,
        };
        Some(Self { min, max })
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Press {
    Set(bool),
    Toggle,
    Text(String),
}

fn raw(v: &[Option<String>], i: usize) -> Option<&str> {
    v.get(i)?.as_deref()
}

/// `[STRIP|BUS, index]` → `Strip[0]`.
fn channel(v: &[Option<String>]) -> Option<String> {
    let kind = match raw(v, 0)?.to_ascii_uppercase().as_str() {
        "STRIP" => "Strip",
        "BUS" => "Bus",
        _ => return None,
    };
    Some(format!("{kind}[{}]", raw(v, 1)?.parse::<u8>().ok()?))
}

fn dial_param(d: &VoicemeeterDial) -> Option<(String, Range)> {
    match d.mode {
        VmMode::Advanced => Some((
            raw(&d.raw, 0)?.to_owned(),
            Range::parse(raw(&d.raw, 1).unwrap_or("NEG_INF_TO_12"))?,
        )),
        VmMode::Basic => {
            let (name, range) = match raw(&d.raw, 2)? {
                "GAIN" => ("Gain", "NEG_INF_TO_12"),
                "AUDIBILITY" => ("Audibility", "ZERO_TO_10"),
                "COMP" => ("Comp", "ZERO_TO_10"),
                "GATE" => ("Gate", "ZERO_TO_10"),
                "LIMIT" => ("Limit", "NEG_40_TO_12"),
                "EQGAIN1" => ("EQGain1", "NEG_12_TO_12"),
                "EQGAIN2" => ("EQGain2", "NEG_12_TO_12"),
                "EQGAIN3" => ("EQGain3", "NEG_12_TO_12"),
                "REVERB" => ("Reverb", "ZERO_TO_10"),
                "DELAY" => ("Delay", "ZERO_TO_10"),
                "FX1" => ("Fx1", "ZERO_TO_10"),
                "FX2" => ("Fx2", "ZERO_TO_10"),
                "RETURNREVERB" => ("ReturnReverb", "ZERO_TO_10"),
                "RETURNDELAY" => ("ReturnDelay", "ZERO_TO_10"),
                "RETURNFX1" => ("ReturnFx1", "ZERO_TO_10"),
                "RETURNFX2" => ("ReturnFx2", "ZERO_TO_10"),
                _ => return None,
            };
            Some((format!("{}.{name}", channel(&d.raw)?), Range::parse(range)?))
        }
    }
}

fn button_param(b: &VoicemeeterButton) -> Option<(String, Press)> {
    match b.mode {
        VmMode::Advanced => {
            let param = raw(&b.raw, 0)?.to_owned();
            let press = match raw(&b.raw, 1).unwrap_or("TOGGLE") {
                "ENABLE" => Press::Set(true),
                "DISABLE" => Press::Set(false),
                "TOGGLE" => Press::Toggle,
                "STRING" => Press::Text(raw(&b.raw, 2).unwrap_or_default().to_owned()),
                _ => return None,
            };
            Some((param, press))
        }
        VmMode::Basic => {
            let name = match raw(&b.raw, 2)? {
                "MONO" => "Mono",
                "MUTE" => "Mute",
                "SOLO" => "Solo",
                "MC" => "MC",
                "EQ" => "EQ.on",
                "SEL" => "Sel",
                "MIXA" => "mode.Amix",
                "MIXB" => "mode.Bmix",
                "REPEAT" => "mode.Repeat",
                "COMPOSITE" => "mode.Composite",
                n @ ("A1" | "A2" | "A3" | "A4" | "A5" | "B1" | "B2" | "B3") => n,
                _ => return None,
            };
            Some((format!("{}.{name}", channel(&b.raw)?), Press::Toggle))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(v: &[&str]) -> Vec<Option<String>> {
        v.iter().map(|s| Some(s.to_string())).collect()
    }

    fn dial(mode: VmMode, v: &[&str]) -> Option<(String, Range)> {
        dial_param(&VoicemeeterDial { mode, raw: list(v) })
    }

    fn button(mode: VmMode, v: &[&str]) -> Option<(String, Press)> {
        button_param(&VoicemeeterButton { mode, raw: list(v) })
    }

    #[test]
    fn basic_dial_maps_to_a_parameter_and_range() {
        let (p, r) = dial(VmMode::Basic, &["STRIP", "1", "GAIN"]).unwrap();
        assert_eq!(p, "Strip[1].Gain");
        assert_eq!((r.value(0.0), r.value(1.0)), (-60.0, 12.0));
        assert_eq!(r.value(0.5), -24.0);
        assert_eq!(dial(VmMode::Basic, &["STRIP", "x", "GAIN"]), None);
        assert_eq!(dial(VmMode::Basic, &["STRIP"]), None);
    }

    #[test]
    fn advanced_forms() {
        let (p, r) = dial(VmMode::Advanced, &["Bus[0].Gain", "NEG_INF_TO_ZERO"]).unwrap();
        assert_eq!((p.as_str(), r.value(1.0)), ("Bus[0].Gain", 0.0));
        assert_eq!(
            button(VmMode::Advanced, &["Strip[0].Mute", "TOGGLE"]),
            Some(("Strip[0].Mute".into(), Press::Toggle))
        );
        assert_eq!(
            button(VmMode::Advanced, &["Command.Load", "STRING", "a.xml"]),
            Some(("Command.Load".into(), Press::Text("a.xml".into())))
        );
    }

    #[test]
    fn basic_button() {
        assert_eq!(
            button(VmMode::Basic, &["BUS", "2", "EQ"]),
            Some(("Bus[2].EQ.on".into(), Press::Toggle))
        );
    }

    #[test]
    fn disabled_and_missing_dll_are_reported() {
        let d = VoicemeeterDial {
            mode: VmMode::Basic,
            raw: list(&["STRIP", "0", "GAIN"]),
        };
        let mut v = Voicemeeter::default();
        assert_eq!(v.dial(&d, 0.5), Err(BackendError::Disabled("Voicemeeter")));
        v.configure(VoicemeeterSettings {
            enabled: true,
            path: r"C:\n-existe-pas".into(),
        });
        assert!(matches!(v.dial(&d, 0.5), Err(BackendError::TargetNotFound(_))));
    }
}
