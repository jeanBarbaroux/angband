//! Implémentation Windows du trait `Backend` du moteur.

use potard_core::backend::{Backend, BackendError, BackendResult};
use potard_core::config::{EndTarget, MediaKey, MuteMode};
use potard_hid::Packet;

use crate::audio::WinAudio;
use crate::{input, process};

pub struct WinBackend {
    audio: WinAudio,
    lighting: Box<dyn FnMut(Vec<Packet>) + Send>,
}

impl WinBackend {
    /// À créer sur le thread du moteur (COM y est initialisé).
    pub fn new(lighting: impl FnMut(Vec<Packet>) + Send + 'static) -> Result<Self, BackendError> {
        Ok(Self {
            audio: WinAudio::new()?,
            lighting: Box::new(lighting),
        })
    }
}

impl Backend for WinBackend {
    fn set_app_volume(&mut self, apps: &[String], device: Option<&str>, level: f32) -> BackendResult {
        self.audio.set_app_volume(apps, device, level)
    }
    fn set_focus_volume(&mut self, level: f32) -> BackendResult {
        self.audio.set_focus_volume(level)
    }
    fn set_device_volume(&mut self, device: Option<&str>, level: f32) -> BackendResult {
        self.audio.set_device_volume(device, level)
    }
    fn mute_app(&mut self, app: &str, mode: MuteMode) -> BackendResult {
        self.audio.mute_app(app, mode)
    }
    fn mute_device(&mut self, device: Option<&str>, mode: MuteMode) -> BackendResult {
        self.audio.mute_device(device, mode)
    }
    fn set_default_device(&mut self, id: &str) -> BackendResult {
        self.audio.set_default_device(id)
    }
    fn toggle_default_device(&mut self, ids: &[String]) -> BackendResult {
        self.audio.toggle_default_device(ids)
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
    fn send_lighting(&mut self, packets: Vec<Packet>) {
        (self.lighting)(packets)
    }
}
