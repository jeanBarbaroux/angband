//! Implémentation Windows du trait `Backend` du moteur.

use std::time::{Duration, Instant};

use angband_core::backend::{Backend, BackendError, BackendResult, External};
use angband_core::config::{AnalogAction, EndTarget, MediaKey, MuteMode, ANALOG_COUNT};
use angband_hid::Packet;

use crate::audio::WinAudio;
use crate::{input, process};

/// Délai entre deux tentatives quand l'audio Windows ne répond pas.
const AUDIO_RETRY: Duration = Duration::from_secs(5);

type Lighting = Box<dyn FnMut(Vec<Packet>) + Send>;
type Integrations = Box<dyn FnMut(External) -> BackendResult + Send>;
type SiteMuted = Box<dyn FnMut(&str) -> bool + Send>;

pub struct WinBackend {
    audio: Option<WinAudio>,
    last_try: Instant,
    lighting: Lighting,
    integrations: Integrations,
    site_muted: SiteMuted,
}

impl WinBackend {
    /// À créer sur le thread du moteur (COM y est initialisé). Si l'audio est indisponible, tout le
    /// reste fonctionne et l'audio est retenté à l'usage.
    pub fn new(
        lighting: impl FnMut(Vec<Packet>) + Send + 'static,
        integrations: impl FnMut(External) -> BackendResult + Send + 'static,
        site_muted: impl FnMut(&str) -> bool + Send + 'static,
    ) -> (Self, BackendResult) {
        let (audio, state) = match WinAudio::new() {
            Ok(a) => (Some(a), Ok(())),
            Err(e) => (None, Err(e)),
        };
        let backend = Self {
            audio,
            last_try: Instant::now(),
            lighting: Box::new(lighting),
            integrations: Box::new(integrations),
            site_muted: Box::new(site_muted),
        };
        (backend, state)
    }

    fn audio(&mut self) -> Result<&mut WinAudio, BackendError> {
        if self.audio.is_none() && self.last_try.elapsed() >= AUDIO_RETRY {
            self.last_try = Instant::now();
            self.audio = Some(WinAudio::new()?);
            tracing::info!("audio Windows de nouveau disponible");
        }
        self.audio
            .as_mut()
            .ok_or_else(|| BackendError::Os("audio Windows indisponible".into()))
    }
}

impl Backend for WinBackend {
    fn set_app_volume(&mut self, apps: &[String], device: Option<&str>, level: f32) -> BackendResult {
        self.audio()?.set_app_volume(apps, device, level)
    }
    fn set_focus_volume(&mut self, level: f32) -> BackendResult {
        self.audio()?.set_focus_volume(level)
    }
    fn set_device_volume(&mut self, device: Option<&str>, level: f32) -> BackendResult {
        self.audio()?.set_device_volume(device, level)
    }
    fn mute_app(&mut self, app: &str, mode: MuteMode) -> BackendResult {
        self.audio()?.mute_app(app, mode)
    }
    fn mute_device(&mut self, device: Option<&str>, mode: MuteMode) -> BackendResult {
        self.audio()?.mute_device(device, mode)
    }
    fn set_default_device(&mut self, id: &str) -> BackendResult {
        self.audio()?.set_default_device(id)
    }
    fn toggle_default_device(&mut self, ids: &[String]) -> BackendResult {
        self.audio()?.toggle_default_device(ids)
    }
    fn media(&mut self, key: MediaKey) -> BackendResult {
        input::media(key)
    }
    fn keystroke(&mut self, keys: &str) -> BackendResult {
        input::keystroke(keys)
    }
    fn run(&mut self, command: &str) -> BackendResult {
        process::run(command)
    }
    fn end_program(&mut self, target: &EndTarget) -> BackendResult {
        process::end_program(target)
    }
    fn external(&mut self, cmd: External) -> BackendResult {
        (self.integrations)(cmd)
    }
    fn send_lighting(&mut self, packets: Vec<Packet>) {
        (self.lighting)(packets)
    }
    fn muted(&mut self, actions: &[Option<AnalogAction>; ANALOG_COUNT]) -> [bool; ANALOG_COUNT] {
        let mut muted = self.audio().map(|a| a.muted(actions)).unwrap_or_default();
        for (m, action) in muted.iter_mut().zip(actions) {
            if let Some(AnalogAction::SiteVolume { site }) = action {
                *m = (self.site_muted)(site);
            }
        }
        muted
    }
}
