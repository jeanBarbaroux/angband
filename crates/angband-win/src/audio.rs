//! Volume et muet des applications et périphériques (WASAPI).

use angband_core::backend::{BackendError, BackendResult};
use angband_core::config::{AnalogAction, MuteMode, ANALOG_COUNT};
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, EDataFlow, IAudioSessionControl2, IAudioSessionManager2,
    IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};

use crate::focus::{exe_of_pid, foreground_exe, matches_exe};
use crate::policy_config::{IPolicyConfig, CLSID_POLICY_CONFIG};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    Render,
    Capture,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub flow: Flow,
}

fn os(e: windows::core::Error) -> BackendError {
    BackendError::Os(e.message())
}

/// Initialise COM (MTA) sur le thread courant ; sans effet s'il l'est déjà.
pub fn init_com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

/// Contrôle audio. Doit être créé et utilisé sur un même thread (COM initialisé en MTA).
pub struct WinAudio {
    enumerator: IMMDeviceEnumerator,
}

// L'énumérateur est créé en MTA : utilisable depuis n'importe quel thread MTA.
unsafe impl Send for WinAudio {}

impl WinAudio {
    pub fn new() -> Result<Self, BackendError> {
        init_com();
        let enumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.map_err(os)?;
        Ok(Self { enumerator })
    }

    fn device(&self, id: Option<&str>) -> Result<IMMDevice, BackendError> {
        unsafe {
            match id {
                Some(id) => self
                    .enumerator
                    .GetDevice(&HSTRING::from(id))
                    .map_err(|_| BackendError::TargetNotFound(id.to_owned())),
                None => self
                    .enumerator
                    .GetDefaultAudioEndpoint(eRender, eMultimedia)
                    .map_err(os),
            }
        }
    }

    fn devices(&self, flow: EDataFlow) -> Vec<IMMDevice> {
        unsafe {
            let Ok(col) = self.enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else {
                return vec![];
            };
            let n = col.GetCount().unwrap_or(0);
            (0..n).filter_map(|i| col.Item(i).ok()).collect()
        }
    }

    /// Sessions audio dont l'exécutable correspond à l'un des noms, sur `device` ou tous les rendus.
    fn sessions(&self, apps: &[String], device: Option<&str>) -> Result<Vec<ISimpleAudioVolume>, BackendError> {
        let devices = match device {
            Some(id) => vec![self.device(Some(id))?],
            None => self.devices(eRender),
        };
        let mut out = Vec::new();
        for d in devices {
            unsafe {
                let Ok(mgr) = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                    continue;
                };
                let Ok(list) = mgr.GetSessionEnumerator() else { continue };
                for i in 0..list.GetCount().unwrap_or(0) {
                    let Ok(ctl) = list.GetSession(i) else { continue };
                    let Ok(ctl2) = ctl.cast::<IAudioSessionControl2>() else {
                        continue;
                    };
                    let Ok(pid) = ctl2.GetProcessId() else { continue };
                    let Some(exe) = exe_of_pid(pid) else { continue };
                    if apps.iter().any(|a| matches_exe(&exe, a)) {
                        if let Ok(v) = ctl.cast::<ISimpleAudioVolume>() {
                            out.push(v);
                        }
                    }
                }
            }
        }
        if out.is_empty() {
            return Err(BackendError::TargetNotFound(apps.join(", ")));
        }
        Ok(out)
    }

    pub fn set_app_volume(&mut self, apps: &[String], device: Option<&str>, level: f32) -> BackendResult {
        for v in self.sessions(apps, device)? {
            unsafe { v.SetMasterVolume(level.clamp(0.0, 1.0), std::ptr::null()) }.map_err(os)?;
        }
        Ok(())
    }

    pub fn set_focus_volume(&mut self, level: f32) -> BackendResult {
        let exe = foreground_exe().ok_or_else(|| BackendError::TargetNotFound("premier plan".into()))?;
        self.set_app_volume(&[exe], None, level)
    }

    fn endpoint(&self, device: Option<&str>) -> Result<IAudioEndpointVolume, BackendError> {
        unsafe { self.device(device)?.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) }.map_err(os)
    }

    pub fn set_device_volume(&mut self, device: Option<&str>, level: f32) -> BackendResult {
        unsafe {
            self.endpoint(device)?
                .SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null())
        }
        .map_err(os)
    }

    pub fn mute_app(&mut self, app: &str, mode: MuteMode) -> BackendResult {
        let sessions = self.sessions(&[app.to_owned()], None)?;
        let target = match mode {
            MuteMode::Mute => true,
            MuteMode::Unmute => false,
            MuteMode::Toggle => !unsafe { sessions[0].GetMute() }.map_err(os)?.as_bool(),
        };
        for v in sessions {
            unsafe { v.SetMute(target, std::ptr::null()) }.map_err(os)?;
        }
        Ok(())
    }

    pub fn mute_device(&mut self, device: Option<&str>, mode: MuteMode) -> BackendResult {
        let ep = self.endpoint(device)?;
        unsafe {
            let target = match mode {
                MuteMode::Mute => true,
                MuteMode::Unmute => false,
                MuteMode::Toggle => !ep.GetMute().map_err(os)?.as_bool(),
            };
            ep.SetMute(target, std::ptr::null()).map_err(os)
        }
    }

    /// Pour chaque commande, `true` si l'appli ou le périphérique qu'elle règle est coupé.
    /// Les sessions ne sont parcourues qu'une fois.
    pub fn muted(&self, actions: &[Option<AnalogAction>; ANALOG_COUNT]) -> [bool; ANALOG_COUNT] {
        let apps = |a: &AnalogAction| matches!(a, AnalogAction::AppVolume { .. } | AnalogAction::FocusVolume);
        let sessions = if actions.iter().flatten().any(apps) {
            self.session_mutes()
        } else {
            vec![]
        };
        std::array::from_fn(|i| match &actions[i] {
            Some(AnalogAction::AppVolume { apps, device }) => all_muted(&sessions, apps, device.as_deref()),
            Some(AnalogAction::FocusVolume) => foreground_exe().is_some_and(|exe| all_muted(&sessions, &[exe], None)),
            Some(AnalogAction::DeviceVolume { device }) => self
                .endpoint(device.as_deref())
                .and_then(|ep| unsafe { ep.GetMute() }.map_err(os))
                .is_ok_and(|m| m.as_bool()),
            _ => false,
        })
    }

    fn session_mutes(&self) -> Vec<SessionMute> {
        let mut out = Vec::new();
        for d in self.devices(eRender) {
            unsafe {
                let device = d.GetId().ok().and_then(|id| id.to_string().ok()).unwrap_or_default();
                let Ok(mgr) = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                    continue;
                };
                let Ok(list) = mgr.GetSessionEnumerator() else { continue };
                for i in 0..list.GetCount().unwrap_or(0) {
                    let Ok(ctl) = list.GetSession(i) else { continue };
                    let pid = ctl.cast::<IAudioSessionControl2>().and_then(|c| c.GetProcessId());
                    let muted = ctl.cast::<ISimpleAudioVolume>().and_then(|v| v.GetMute());
                    if let (Some(exe), Ok(muted)) = (pid.ok().and_then(exe_of_pid), muted) {
                        out.push(SessionMute {
                            device: device.clone(),
                            exe,
                            muted: muted.as_bool(),
                        });
                    }
                }
            }
        }
        out
    }

    pub fn set_default_device(&mut self, id: &str) -> BackendResult {
        self.device(Some(id))?;
        unsafe {
            let policy: IPolicyConfig = CoCreateInstance(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL).map_err(os)?;
            let wid = HSTRING::from(id);
            for role in [eConsole, eMultimedia, eCommunications] {
                policy.SetDefaultEndpoint(PCWSTR(wid.as_ptr()), role).ok().map_err(os)?;
            }
        }
        Ok(())
    }

    fn default_id(&self, flow: EDataFlow) -> Option<String> {
        unsafe {
            let d = self.enumerator.GetDefaultAudioEndpoint(flow, eMultimedia).ok()?;
            d.GetId().ok()?.to_string().ok()
        }
    }

    pub fn toggle_default_device(&mut self, ids: &[String]) -> BackendResult {
        let flow = ids
            .first()
            .map(|id| if id.starts_with("{0.0.1.") { eCapture } else { eRender })
            .unwrap_or(eRender);
        let current = self.default_id(flow);
        let next = next_in_cycle(ids, current.as_deref())
            .ok_or_else(|| BackendError::TargetNotFound("liste de périphériques vide".into()))?
            .to_owned();
        self.set_default_device(&next)
    }
}

struct SessionMute {
    device: String,
    exe: String,
    muted: bool,
}

/// Une appli peut avoir plusieurs sessions : elle n'est coupée que si toutes le sont.
fn all_muted(sessions: &[SessionMute], apps: &[String], device: Option<&str>) -> bool {
    let mut ours = sessions
        .iter()
        .filter(|s| device.is_none_or(|d| s.device.eq_ignore_ascii_case(d)))
        .filter(|s| apps.iter().any(|a| matches_exe(&s.exe, a)))
        .peekable();
    ours.peek().is_some() && ours.all(|s| s.muted)
}

/// Périphériques audio actifs (sorties et entrées).
pub fn list_devices() -> Vec<AudioDevice> {
    let Ok(audio) = WinAudio::new() else { return vec![] };
    let mut out = Vec::new();
    for (flow, kind) in [(eRender, Flow::Render), (eCapture, Flow::Capture)] {
        for d in audio.devices(flow) {
            unsafe {
                let Ok(id) = d.GetId() else { continue };
                let id = id.to_string().unwrap_or_default();
                let name = d
                    .OpenPropertyStore(STGM_READ)
                    .and_then(|s| s.GetValue(&PKEY_Device_FriendlyName))
                    .map(|v| v.to_string())
                    .unwrap_or_else(|_| id.clone());
                out.push(AudioDevice { id, name, flow: kind });
            }
        }
    }
    out
}

/// Exécutables qui ont une session audio en ce moment, triés, sans doublon.
pub fn list_apps() -> Vec<String> {
    let Ok(audio) = WinAudio::new() else { return vec![] };
    let mut out = Vec::new();
    for d in audio.devices(eRender) {
        unsafe {
            let Ok(mgr) = d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(list) = mgr.GetSessionEnumerator() else { continue };
            for i in 0..list.GetCount().unwrap_or(0) {
                let pid = list
                    .GetSession(i)
                    .and_then(|c| c.cast::<IAudioSessionControl2>())
                    .and_then(|c| c.GetProcessId());
                let exe = pid.ok().and_then(exe_of_pid);
                if let Some(name) = exe.as_deref().and_then(|e| e.rsplit(['\\', '/']).next()) {
                    out.push(name.to_owned());
                }
            }
        }
    }
    out.sort_by_key(|n| n.to_lowercase());
    out.dedup();
    out
}

/// Prochain périphérique de la liste après le défaut actuel (ou le premier).
pub fn next_in_cycle<'a>(ids: &'a [String], current: Option<&str>) -> Option<&'a str> {
    let pos = current.and_then(|c| ids.iter().position(|i| i.eq_ignore_ascii_case(c)));
    match pos {
        Some(p) => ids.get((p + 1) % ids.len()),
        None => ids.first(),
    }
    .map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids() -> Vec<String> {
        vec!["a".into(), "b".into(), "c".into()]
    }

    #[test]
    fn toggle_cycles_after_current() {
        assert_eq!(next_in_cycle(&ids(), Some("a")), Some("b"));
        assert_eq!(next_in_cycle(&ids(), Some("c")), Some("a"));
        assert_eq!(next_in_cycle(&ids(), Some("zzz")), Some("a"));
        assert_eq!(next_in_cycle(&ids(), None), Some("a"));
        assert_eq!(next_in_cycle(&[], Some("a")), None);
    }

    #[test]
    fn app_is_muted_only_when_all_its_sessions_are() {
        let session = |device: &str, exe: &str, muted| SessionMute {
            device: device.into(),
            exe: format!(r"C:\x\{exe}"),
            muted,
        };
        let s = [
            session("casque", "Discord.exe", true),
            session("enceintes", "discord.exe", false),
            session("casque", "jeu.exe", true),
        ];
        let muted = |app: &str, device| all_muted(&s, &[app.to_owned()], device);
        assert!(!muted("discord.exe", None));
        assert!(muted("discord.exe", Some("CASQUE")));
        assert!(muted("jeu.exe", None));
        assert!(!muted("absent.exe", None), "une appli fermée n'est pas « coupée »");
    }

    #[test]
    #[cfg_attr(not(feature = "hw"), ignore)]
    fn lists_default_render_device() {
        let _audio = WinAudio::new().unwrap();
        assert!(list_devices().iter().any(|d| d.flow == Flow::Render));
    }

    #[test]
    #[cfg_attr(not(feature = "hw"), ignore)]
    fn reads_mutes_fast_enough_to_poll() {
        let audio = WinAudio::new().unwrap();
        let mut actions: [Option<AnalogAction>; ANALOG_COUNT] = Default::default();
        actions[0] = Some(AnalogAction::DeviceVolume { device: None });
        actions[1] = Some(AnalogAction::FocusVolume);
        let expected = unsafe { audio.endpoint(None).unwrap().GetMute() }.unwrap().as_bool();
        let start = std::time::Instant::now();
        let muted = audio.muted(&actions);
        let took = start.elapsed();
        println!("{took:?}");
        assert_eq!(muted[0], expected);
        assert!(took < std::time::Duration::from_millis(200), "{took:?}");
    }

    #[test]
    #[cfg_attr(not(feature = "hw"), ignore)]
    fn missing_app_is_target_not_found() {
        let mut audio = WinAudio::new().unwrap();
        let r = audio.set_app_volume(&["n-existe-pas-1234.exe".into()], None, 0.5);
        assert!(matches!(r, Err(BackendError::TargetNotFound(_))), "{r:?}");
    }
}
