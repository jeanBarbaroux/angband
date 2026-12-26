//! Moteur : transforme les événements de la PCPanel en actions, gère les profils.

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use angband_hid::{DeviceEvent, InputEvent};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};

use crate::backend::{Backend, BackendError, BackendResult, External};
use crate::config::*;
use crate::control::{analog_level, Debouncer};
use crate::govee::{GoveeAct, Look, SeenLight};
use crate::keyboard::{KeyboardProfile, ModeState};
use crate::lighting_pro::encode_pro;

/// Course minimale (sur 255, soit 2 %) avant qu'une commande prenne la main sur une ampoule.
const TAKEOVER: u8 = 6;
/// Durée d'appui à partir de laquelle un bouton est « maintenu ».
const HOLD: Duration = Duration::from_millis(500);
/// Attente du second appui d'un double-clic, après le premier relâchement.
const DOUBLE: Duration = Duration::from_millis(300);
/// Le son peut être coupé ailleurs que dans Angband : l'état est relu à ce rythme.
const MUTE_POLL: Duration = Duration::from_secs(1);
/// Régler Angband ne doit pas quitter le profil qu'on est en train de régler.
const OWN_EXE: &str = "angband.exe";

#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)] // une config entière circule rarement
pub enum EngineInput {
    Device(DeviceEvent),
    SwitchProfile(String),
    ConfigReplaced(Config),
    UpdateSettings(Settings),
    GoveeSeen(Vec<SeenLight>),
    /// Le clavier est prêt ; son contenu n'est utile que si aucun profil n'existe.
    KeyboardReady(Option<KeyboardProfile>),
    /// Touche « action Angband ».
    KeyboardAction(u8),
    KeyboardMode(String),
    /// Application au premier plan.
    Focus(String),
}

#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::large_enum_variant)] // une config entière circule rarement
pub enum EngineOutput {
    ProfileChanged {
        serial: String,
        name: String,
    },
    ConfigChanged(Config),
    Connection {
        serial: Option<String>,
    },
    Analog {
        index: u8,
        value: u8,
    },
    KeyboardMode(String),
    /// Commandes dont le son est coupé.
    Muted([bool; ANALOG_COUNT]),
}

pub struct Engine<B: Backend> {
    config: Config,
    backend: B,
    debouncer: Debouncer,
    active: Option<String>,
    positions: [Option<u8>; ANALOG_COUNT],
    /// Position de repos de chaque commande ; `None` une fois qu'elle a pris la main (Govee).
    rest: [Rest; ANALOG_COUNT],
    failing: HashSet<String>,
    mode: ModeState,
    presses: [Press; BUTTON_COUNT],
    muted: [bool; ANALOG_COUNT],
    /// Dernier état envoyé dans les sorties.
    reported_muted: [bool; ANALOG_COUNT],
    /// Prochaine lecture de l'état coupé ; `None` : dès que possible.
    next_mute_check: Option<Instant>,
    /// Dernière application au premier plan, hors Angband.
    focused: Option<String>,
}

/// Où en est un bouton qui a une action de maintien ou de double-clic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Press {
    #[default]
    Idle,
    Down(Instant),
    /// Relâché une fois : un second appui ferait un double-clic.
    Released(Instant),
}

#[derive(Debug, Clone, Copy)]
enum Gesture {
    Click,
    Hold,
    Double,
}

/// Règle « le premier mouvement prend la main » pour les ampoules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rest {
    Unknown,
    At(u8),
    Taken,
}

impl<B: Backend> Engine<B> {
    pub fn new(config: Config, backend: B) -> Self {
        Self {
            config,
            backend,
            debouncer: Debouncer::new(),
            active: None,
            positions: [None; ANALOG_COUNT],
            rest: [Rest::Unknown; ANALOG_COUNT],
            failing: HashSet::new(),
            mode: ModeState::default(),
            presses: Default::default(),
            muted: Default::default(),
            reported_muted: Default::default(),
            next_mute_check: None,
            focused: None,
        }
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn handle(&mut self, input: EngineInput, now: Instant) -> Vec<EngineOutput> {
        let mut out = Vec::new();
        self.finish_gestures(now, &mut out);
        match input {
            EngineInput::Device(DeviceEvent::Connected { serial }) => {
                if !self.config.devices.contains_key(&serial) {
                    self.config.devices.insert(
                        serial.clone(),
                        DeviceConfig {
                            display_name: "PCPanel Pro".into(),
                            profiles: vec![Profile::empty("profile1")],
                            current_profile: "profile1".into(),
                            auto_from: None,
                        },
                    );
                    out.push(EngineOutput::ConfigChanged(self.config.clone()));
                }
                let repaired = self
                    .config
                    .devices
                    .get_mut(&serial)
                    .is_some_and(DeviceConfig::repair_current);
                if repaired && !out.iter().any(|o| matches!(o, EngineOutput::ConfigChanged(_))) {
                    out.push(EngineOutput::ConfigChanged(self.config.clone()));
                }
                self.active = Some(serial.clone());
                self.positions = [None; ANALOG_COUNT];
                self.presses = Default::default();
                self.release_control();
                self.relight();
                out.push(EngineOutput::Connection { serial: Some(serial) });
                if let Some(exe) = self.focused.clone() {
                    self.follow_app(&exe, &mut out);
                }
            }
            EngineInput::Device(DeviceEvent::Disconnected) => {
                self.active = None;
                self.presses = Default::default();
                out.push(EngineOutput::Connection { serial: None });
            }
            EngineInput::Device(DeviceEvent::Input { input, initial }) => {
                if self.active.is_none() {
                    return out;
                }
                match input {
                    InputEvent::Analog { index, value } => {
                        let i = usize::from(index);
                        if i < ANALOG_COUNT {
                            self.positions[i] = Some(value);
                            self.track_rest(i, value, initial);
                            self.apply_analog(i);
                            out.push(EngineOutput::Analog { index, value });
                        }
                    }
                    // Bouton maintenu pendant la (re)connexion : ce n'est pas un appui.
                    InputEvent::Button { .. } if initial => {}
                    InputEvent::Button { index, pressed } => self.on_button(usize::from(index), pressed, now, &mut out),
                }
            }
            EngineInput::SwitchProfile(name) => self.switch_profile(&name, &mut out),
            EngineInput::UpdateSettings(settings) => {
                self.config.settings = settings;
                out.push(EngineOutput::ConfigChanged(self.config.clone()));
            }
            EngineInput::ConfigReplaced(cfg) => {
                self.config = cfg;
                self.config.keyboard.repair();
                if let Some(dev) = self.active.as_ref().and_then(|s| self.config.devices.get_mut(s)) {
                    dev.repair_current();
                }
                self.presses = Default::default();
                self.release_control();
                self.failing.clear();
                self.relight();
                self.reapply_positions();
                out.push(EngineOutput::ConfigChanged(self.config.clone()));
            }
            EngineInput::GoveeSeen(seen) => {
                if self.config.govee.merge_seen(&seen) {
                    out.push(EngineOutput::ConfigChanged(self.config.clone()));
                }
            }
            EngineInput::KeyboardReady(content) => {
                if let (Some(mut profile), true) = (content, self.config.keyboard.profiles.is_empty()) {
                    profile.name = "Clavier".into();
                    self.config.keyboard.profiles.push(profile);
                    self.config.keyboard.repair();
                    out.push(EngineOutput::ConfigChanged(self.config.clone()));
                }
                // Le clavier repart de sa couche de base : on lui redonne celle du mode en cours.
                if self.mode.chosen() {
                    self.apply_mode(false);
                }
            }
            EngineInput::KeyboardAction(i) => {
                let action = self
                    .config
                    .keyboard
                    .actions
                    .get(usize::from(i))
                    .and_then(|a| a.action.clone());
                if let Some(action) = action {
                    self.run_action(format!("touche{i}"), &action, &mut out);
                }
            }
            EngineInput::KeyboardMode(name) => self.set_mode(&name, &mut out),
            EngineInput::Focus(exe) => {
                if !exe.eq_ignore_ascii_case(OWN_EXE) {
                    self.follow_app(&exe, &mut out);
                    self.focused = Some(exe.clone());
                }
                if let Some(name) = self.mode.on_focus(&self.config.keyboard, &exe) {
                    self.set_mode(&name, &mut out);
                }
            }
        }
        out
    }

    /// Prochain moment où `tick` aura quelque chose à faire.
    pub fn next_deadline(&self) -> Option<Instant> {
        let presses = (0..BUTTON_COUNT).filter_map(|i| self.press_deadline(i).map(|(at, _)| at));
        let mutes = self
            .watches_mutes()
            .then(|| self.next_mute_check.unwrap_or_else(Instant::now));
        presses.chain(mutes).min()
    }

    /// À appeler après chaque lot et à chaque échéance.
    pub fn tick(&mut self, now: Instant) -> Vec<EngineOutput> {
        let mut out = Vec::new();
        self.finish_gestures(now, &mut out);
        if self.next_mute_check.is_none_or(|at| now >= at) {
            self.next_mute_check = Some(now + MUTE_POLL);
            let muted = self.read_mutes();
            if muted != self.muted {
                self.light(muted);
            }
        }
        if self.muted != self.reported_muted {
            self.reported_muted = self.muted;
            out.push(EngineOutput::Muted(self.muted));
        }
        out
    }

    /// Profil de l'application au premier plan, ou retour à celui d'avant.
    fn follow_app(&mut self, exe: &str, out: &mut Vec<EngineOutput>) {
        let Some(dev) = self.active.as_ref().and_then(|s| self.config.devices.get_mut(s)) else {
            return;
        };
        let wanted = dev.profile_for_app(exe).map(|p| p.name.clone());
        let (name, home) = match wanted {
            Some(name) if name == dev.current_profile => return,
            Some(name) => (name, dev.auto_from.take().or(Some(dev.current_profile.clone()))),
            None => match dev.auto_from.take() {
                Some(home) => (home, None),
                None => return,
            },
        };
        self.change_profile(&name, home, out);
    }

    fn set_mode(&mut self, name: &str, out: &mut Vec<EngineOutput>) {
        if self.config.keyboard.mode(name).is_none() {
            tracing::warn!("mode de frappe inconnu : {name}");
            return;
        }
        self.mode.set(name);
        self.apply_mode(true);
        out.push(EngineOutput::KeyboardMode(name.to_owned()));
    }

    fn apply_mode(&mut self, with_layout: bool) {
        let Some(mode) = self.mode.current(&self.config.keyboard).cloned() else {
            return;
        };
        if let (Some(layout), true) = (mode.layout, with_layout) {
            let r = self.backend.external(External::KeyLayout(layout));
            self.report("disposition".into(), r);
        }
        if let Some(layer) = mode.layer {
            let r = self.backend.external(External::KeyboardLayer(layer));
            self.report("couche du clavier".into(), r);
        }
        let r = self.backend.external(External::KeyboardTint(mode.color));
        self.report("teinte du clavier".into(), r);
    }

    /// Comme `handle` pour chaque entrée, mais seule la dernière valeur de chaque commande
    /// analogique est appliquée.
    pub fn handle_batch(&mut self, inputs: Vec<EngineInput>, now: Instant) -> Vec<EngineOutput> {
        let mut last: HashMap<u8, usize> = HashMap::new();
        for (pos, input) in inputs.iter().enumerate() {
            if let Some(index) = analog_index(input) {
                last.insert(index, pos);
            }
        }
        let mut out = Vec::new();
        for (pos, input) in inputs.into_iter().enumerate() {
            if analog_index(&input).is_some_and(|i| last.get(&i) != Some(&pos)) {
                continue;
            }
            out.extend(self.handle(input, now));
        }
        out
    }

    fn device(&self) -> Option<&DeviceConfig> {
        self.config.devices.get(self.active.as_ref()?)
    }

    fn profile(&self) -> Option<&Profile> {
        self.device()?.current()
    }

    fn relight(&mut self) {
        // `tick` signalera un éventuel changement ; ici, on évite seulement un éclair de couleur.
        let muted = self.read_mutes();
        self.next_mute_check = None;
        self.light(muted);
    }

    /// Envoie l'éclairage du profil, avec la couleur « coupé » par-dessus.
    fn light(&mut self, muted: [bool; ANALOG_COUNT]) {
        let color = self.config.settings.muted_color;
        let Some(p) = self.profile() else { return };
        let mut lighting = p.lighting.clone();
        if let Some(color) = color {
            for i in (0..ANALOG_COUNT).filter(|&i| muted[i]) {
                match i.checked_sub(KNOB_COUNT) {
                    None => lighting.knobs[i] = KnobLight::Static { color },
                    Some(s) => lighting.sliders[s] = SliderLight::Static { color },
                }
            }
        }
        self.backend.send_lighting(encode_pro(&lighting));
        self.muted = muted;
    }

    /// Inutile de lire l'état du son si aucune lumière ne peut le montrer.
    fn watches_mutes(&self) -> bool {
        self.config.settings.muted_color.is_some()
            && self
                .profile()
                .is_some_and(|p| p.lighting.mode == LightingMode::Custom && p.analog.iter().any(Option::is_some))
    }

    fn read_mutes(&mut self) -> [bool; ANALOG_COUNT] {
        match self.profile() {
            Some(p) if self.watches_mutes() => {
                let actions = p.analog.clone();
                self.backend.muted(&actions)
            }
            _ => Default::default(),
        }
    }

    /// Les commandes Govee devront à nouveau bouger avant d'agir.
    fn release_control(&mut self) {
        self.rest = self.positions.map(|p| p.map_or(Rest::Unknown, Rest::At));
    }

    fn track_rest(&mut self, i: usize, value: u8, initial: bool) {
        self.rest[i] = match self.rest[i] {
            Rest::At(from) if !initial && value.abs_diff(from) >= TAKEOVER => Rest::Taken,
            Rest::Unknown => Rest::At(value),
            Rest::At(_) if initial => Rest::At(value),
            r => r,
        };
    }

    fn reapply_positions(&mut self) {
        for i in 0..ANALOG_COUNT {
            if self.positions[i].is_some() {
                self.apply_analog(i);
            }
        }
    }

    fn apply_analog(&mut self, i: usize) {
        let Some(raw) = self.positions[i] else { return };
        let Some(p) = self.profile() else { return };
        let Some(action) = p.analog[i].clone() else { return };
        let level = analog_level(raw, &p.controls[i]);
        let result = match &action {
            AnalogAction::AppVolume { apps, device } => self.backend.set_app_volume(apps, device.as_deref(), level),
            AnalogAction::FocusVolume => self.backend.set_focus_volume(level),
            AnalogAction::DeviceVolume { device } => self.backend.set_device_volume(device.as_deref(), level),
            AnalogAction::ObsSourceVolume { source } => self.backend.external(External::ObsVolume {
                source: source.clone(),
                level,
            }),
            AnalogAction::Voicemeeter(dial) => self.backend.external(External::VoicemeeterDial {
                dial: dial.clone(),
                level,
            }),
            AnalogAction::SiteVolume { site } => self.backend.external(External::SiteVolume {
                site: site.clone(),
                level,
            }),
            AnalogAction::GoveeBrightness { .. } if self.rest[i] != Rest::Taken => return,
            AnalogAction::GoveeBrightness { target } => self
                .config
                .govee
                .command(target, GoveeAct::Set(Look::from_level(level)))
                .map_err(BackendError::TargetNotFound)
                .and_then(|c| self.backend.external(External::Govee(c))),
        };
        self.report(format!("analog{i}"), result);
    }

    fn on_button(&mut self, i: usize, pressed: bool, now: Instant, out: &mut Vec<EngineOutput>) {
        let Some(p) = self.profile() else { return };
        if i >= BUTTON_COUNT {
            return;
        }
        let window = p.controls[i].button_debounce_ms;
        let (has_hold, has_double) = (p.hold[i].is_some(), p.double[i].is_some());
        if pressed {
            if !self.debouncer.accept(i, pressed, now, window) {
                return;
            }
            if let Press::Released(_) = self.presses[i] {
                self.presses[i] = Press::Idle;
                self.run_gesture(i, Gesture::Double, out);
            } else if has_hold || has_double {
                self.presses[i] = Press::Down(now);
            } else {
                // Sans autre geste possible, le clic part à l'appui, sans attente.
                self.run_gesture(i, Gesture::Click, out);
            }
        } else if let Press::Down(_) = self.presses[i] {
            if has_double {
                self.presses[i] = Press::Released(now);
            } else {
                self.presses[i] = Press::Idle;
                self.run_gesture(i, Gesture::Click, out);
            }
        }
    }

    /// Échéance d'un bouton et geste qu'elle décidera.
    fn press_deadline(&self, i: usize) -> Option<(Instant, Gesture)> {
        match self.presses[i] {
            Press::Idle => None,
            Press::Down(at) => {
                let holds = self.profile().is_some_and(|p| p.hold[i].is_some());
                holds.then_some((at + HOLD, Gesture::Hold))
            }
            Press::Released(at) => Some((at + DOUBLE, Gesture::Click)),
        }
    }

    fn finish_gestures(&mut self, now: Instant, out: &mut Vec<EngineOutput>) {
        for i in 0..BUTTON_COUNT {
            if let Some((_, gesture)) = self.press_deadline(i).filter(|(at, _)| now >= *at) {
                self.presses[i] = Press::Idle;
                self.run_gesture(i, gesture, out);
            }
        }
    }

    fn run_gesture(&mut self, i: usize, gesture: Gesture, out: &mut Vec<EngineOutput>) {
        let Some(p) = self.profile() else { return };
        let (list, key) = match gesture {
            Gesture::Click => (&p.buttons, "button"),
            Gesture::Hold => (&p.hold, "hold"),
            Gesture::Double => (&p.double, "double"),
        };
        if let Some(action) = list[i].clone() {
            self.run_action(format!("{key}{i}"), &action, out);
        }
    }

    fn run_action(&mut self, key: String, action: &ButtonAction, out: &mut Vec<EngineOutput>) {
        let b = &mut self.backend;
        let result = match action {
            ButtonAction::Keystroke { keys } => b.keystroke(keys),
            ButtonAction::Run { command } => b.run(command),
            ButtonAction::Media { key } => b.media(*key),
            ButtonAction::EndProgram { target } => b.end_program(target),
            ButtonAction::SetDefaultDevice { device } => b.set_default_device(device),
            ButtonAction::ToggleDefaultDevice { devices } => b.toggle_default_device(devices),
            ButtonAction::MuteApp { app, mode } => b.mute_app(app, *mode),
            ButtonAction::MuteDevice { device, mode } => b.mute_device(device.as_deref(), *mode),
            ButtonAction::ObsSetScene { scene } => b.external(External::ObsScene { scene: scene.clone() }),
            ButtonAction::ObsMuteSource { source, mode } => b.external(External::ObsMute {
                source: source.clone(),
                mode: *mode,
            }),
            ButtonAction::Voicemeeter(button) => b.external(External::VoicemeeterButton(button.clone())),
            ButtonAction::SiteMute { site, mode } => b.external(External::SiteMute {
                site: site.clone(),
                mode: *mode,
            }),
            ButtonAction::Govee { target, op } => {
                let before = self.config.govee.clone();
                let planned = self.config.govee.plan(target, op);
                if self.config.govee != before {
                    // Position des cycles : mémorisée pour le prochain lancement.
                    out.push(EngineOutput::ConfigChanged(self.config.clone()));
                }
                planned
                    .map_err(BackendError::TargetNotFound)
                    .and_then(|cmds| cmds.into_iter().try_for_each(|c| b.external(External::Govee(c))))
            }
            ButtonAction::Profile { name } => {
                self.switch_profile(name, out);
                Ok(())
            }
            ButtonAction::KeyboardMode { name, toggle } => {
                let kb = &self.config.keyboard;
                let active = self.mode.current(kb).is_some_and(|m| &m.name == name);
                let home = kb.modes.first().filter(|_| *toggle && active).map(|m| m.name.clone());
                self.set_mode(home.as_ref().unwrap_or(name), out);
                Ok(())
            }
            ButtonAction::KeyboardModeNext => {
                if let Some(name) = self.mode.next(&self.config.keyboard) {
                    self.set_mode(&name, out);
                }
                Ok(())
            }
            ButtonAction::KeyboardLayer { layer } => b.external(External::KeyboardLayer(*layer)),
            ButtonAction::KeyboardProfile { name } => {
                let kb = &mut self.config.keyboard;
                if kb.profiles.iter().any(|p| &p.name == name) {
                    kb.current_profile = name.clone();
                    out.push(EngineOutput::ConfigChanged(self.config.clone()));
                    Ok(())
                } else {
                    Err(BackendError::TargetNotFound(name.clone()))
                }
            }
        };
        self.report(key, result);
        // L'action a pu couper ou rétablir un son : le voyant suit tout de suite.
        self.next_mute_check = None;
    }

    /// Profil choisi par l'utilisateur : il reste, quelle que soit l'application quittée ensuite.
    fn switch_profile(&mut self, name: &str, out: &mut Vec<EngineOutput>) {
        self.change_profile(name, None, out);
    }

    fn change_profile(&mut self, name: &str, auto_from: Option<String>, out: &mut Vec<EngineOutput>) {
        let Some(serial) = self.active.clone() else { return };
        let Some(dev) = self.config.devices.get_mut(&serial) else {
            return;
        };
        if dev.profile(name).is_none() {
            tracing::warn!("profil inconnu : {name}");
            return;
        }
        dev.current_profile = name.to_owned();
        dev.auto_from = auto_from;
        self.presses = Default::default();
        // Les mêmes commandes ont d'autres actions : leurs erreurs doivent être journalisées à neuf.
        self.failing.clear();
        self.release_control();
        self.relight();
        self.reapply_positions();
        out.push(EngineOutput::ProfileChanged {
            serial,
            name: name.to_owned(),
        });
        out.push(EngineOutput::ConfigChanged(self.config.clone()));
    }

    /// Journalise une erreur une seule fois tant que la même commande échoue.
    fn report(&mut self, key: String, result: BackendResult) {
        match result {
            Ok(()) => {
                self.failing.remove(&key);
            }
            Err(e) => {
                if self.failing.insert(key.clone()) {
                    match e {
                        BackendError::TargetNotFound(_) => tracing::debug!("{key} : {e}"),
                        _ => tracing::warn!("{key} : {e}"),
                    }
                }
            }
        }
    }
}

fn analog_index(input: &EngineInput) -> Option<u8> {
    match input {
        EngineInput::Device(DeviceEvent::Input {
            input: InputEvent::Analog { index, .. },
            ..
        }) => Some(*index),
        _ => None,
    }
}

/// Boucle du moteur : attend une entrée ou une échéance, vide la file, traite le lot.
pub fn run_engine<B: Backend>(mut engine: Engine<B>, rx: Receiver<EngineInput>, out: Sender<EngineOutput>) {
    loop {
        let first = match engine.next_deadline() {
            Some(at) => rx.recv_deadline(at),
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let mut batch = match first {
            Ok(input) => vec![input],
            Err(RecvTimeoutError::Timeout) => vec![],
            Err(RecvTimeoutError::Disconnected) => return,
        };
        batch.extend(rx.try_iter());
        let now = Instant::now();
        let mut done = engine.handle_batch(batch, now);
        done.extend(engine.tick(now));
        for o in done {
            let _ = out.send(o);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyboard::{KeyAction, Mode, Rule};
    use crate::legacy::import_legacy;
    use angband_hid::Packet;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    #[derive(Debug, Clone, PartialEq)]
    enum Call {
        App(Vec<String>, f32),
        Focus(f32),
        Device(Option<String>, f32),
        Media(MediaKey),
        Run(String),
        Lighting(Vec<Packet>),
        External(External),
    }

    #[derive(Clone, Default)]
    struct Fake {
        calls: Arc<Mutex<Vec<Call>>>,
        fail_app: Arc<Mutex<u32>>,
        muted: Arc<Mutex<[bool; ANALOG_COUNT]>>,
    }

    impl Fake {
        fn calls(&self) -> Vec<Call> {
            self.calls.lock().unwrap().clone()
        }
        fn clear(&self) {
            self.calls.lock().unwrap().clear();
        }
        fn push(&self, c: Call) -> BackendResult {
            self.calls.lock().unwrap().push(c);
            Ok(())
        }
    }

    impl Backend for Fake {
        fn set_app_volume(&mut self, apps: &[String], _: Option<&str>, level: f32) -> BackendResult {
            self.push(Call::App(apps.to_vec(), level))?;
            let mut f = self.fail_app.lock().unwrap();
            if *f > 0 {
                *f -= 1;
                return Err(BackendError::TargetNotFound(apps.join(",")));
            }
            Ok(())
        }
        fn set_focus_volume(&mut self, level: f32) -> BackendResult {
            self.push(Call::Focus(level))
        }
        fn set_device_volume(&mut self, device: Option<&str>, level: f32) -> BackendResult {
            self.push(Call::Device(device.map(str::to_owned), level))
        }
        fn mute_app(&mut self, _: &str, _: MuteMode) -> BackendResult {
            Ok(())
        }
        fn mute_device(&mut self, _: Option<&str>, _: MuteMode) -> BackendResult {
            Ok(())
        }
        fn set_default_device(&mut self, _: &str) -> BackendResult {
            Ok(())
        }
        fn toggle_default_device(&mut self, _: &[String]) -> BackendResult {
            Ok(())
        }
        fn media(&mut self, key: MediaKey) -> BackendResult {
            self.push(Call::Media(key))
        }
        fn keystroke(&mut self, _: &str) -> BackendResult {
            Ok(())
        }
        fn run(&mut self, command: &str) -> BackendResult {
            self.push(Call::Run(command.into()))
        }
        fn end_program(&mut self, _: &EndTarget) -> BackendResult {
            Ok(())
        }
        fn external(&mut self, cmd: External) -> BackendResult {
            self.push(Call::External(cmd))
        }
        fn send_lighting(&mut self, packets: Vec<Packet>) {
            let _ = self.push(Call::Lighting(packets));
        }
        fn muted(&mut self, _: &[Option<AnalogAction>; ANALOG_COUNT]) -> [bool; ANALOG_COUNT] {
            *self.muted.lock().unwrap()
        }
    }

    const SERIAL: &str = "TESTSERIAL01";

    fn engine() -> (Engine<Fake>, Fake) {
        let (cfg, _) = import_legacy(include_str!("../tests/fixtures/save-jean.json")).unwrap();
        let fake = Fake::default();
        let mut e = Engine::new(cfg, fake.clone());
        e.handle(dev(DeviceEvent::Connected { serial: SERIAL.into() }), Instant::now());
        fake.clear();
        (e, fake)
    }

    fn dev(e: DeviceEvent) -> EngineInput {
        EngineInput::Device(e)
    }

    fn analog(index: u8, value: u8) -> EngineInput {
        dev(DeviceEvent::Input {
            input: InputEvent::Analog { index, value },
            initial: false,
        })
    }

    fn press(index: u8) -> EngineInput {
        dev(DeviceEvent::Input {
            input: InputEvent::Button { index, pressed: true },
            initial: false,
        })
    }

    fn lighting_of(e: &Engine<Fake>, profile: &str) -> Vec<Packet> {
        encode_pro(&e.config().devices[SERIAL].profile(profile).unwrap().lighting)
    }

    #[test]
    fn connected_sends_lighting() {
        let (cfg, _) = import_legacy(include_str!("../tests/fixtures/save-jean.json")).unwrap();
        let fake = Fake::default();
        let mut e = Engine::new(cfg, fake.clone());
        let out = e.handle(dev(DeviceEvent::Connected { serial: SERIAL.into() }), Instant::now());
        assert_eq!(fake.calls(), vec![Call::Lighting(lighting_of(&e, "profile1"))]);
        assert!(out.contains(&EngineOutput::Connection {
            serial: Some(SERIAL.into())
        }));
    }

    #[test]
    fn slider_sets_app_volume() {
        let (mut e, fake) = engine();
        e.handle(analog(6, 255), Instant::now());
        assert_eq!(fake.calls(), vec![Call::App(vec!["firefox.exe".into()], 1.0)]);
    }

    #[test]
    fn log_setting_applies() {
        let (mut e, fake) = engine();
        e.handle(analog(6, 128), Instant::now());
        let Call::App(_, level) = fake.calls()[0].clone() else {
            panic!()
        };
        assert!((level - 0.0914).abs() < 0.002, "{level}");
    }

    #[test]
    fn knob_sets_device_and_focus_volume() {
        let (mut e, fake) = engine();
        e.handle(analog(3, 255), Instant::now());
        e.handle(analog(5, 0), Instant::now());
        assert_eq!(fake.calls(), vec![Call::Device(None, 1.0), Call::Focus(0.0)]);
    }

    #[test]
    fn media_button() {
        let (mut e, fake) = engine();
        e.handle(press(4), Instant::now());
        assert_eq!(fake.calls(), vec![Call::Media(MediaKey::Next)]);
    }

    #[test]
    fn button_switches_profile_and_relights() {
        let (mut e, fake) = engine();
        let out = e.handle(press(0), Instant::now());
        assert_eq!(e.config().devices[SERIAL].current_profile, "Salon");
        assert_eq!(fake.calls(), vec![Call::Lighting(lighting_of(&e, "Salon"))]);
        assert!(out.contains(&EngineOutput::ProfileChanged {
            serial: SERIAL.into(),
            name: "Salon".into()
        }));
        assert!(out.iter().any(|o| matches!(o, EngineOutput::ConfigChanged(_))));
        fake.clear();
        e.handle(press(2), Instant::now() + Duration::from_secs(1));
        assert_eq!(
            fake.calls(),
            vec![Call::Run(
                r"wscript.exe C:\Users\user\GoveeControl\govee.vbs scene-".into()
            )]
        );
    }

    #[test]
    fn profile_switch_reapplies_positions() {
        let (mut e, fake) = engine();
        e.handle(analog(5, 100), Instant::now());
        fake.clear();
        e.handle(EngineInput::SwitchProfile("Salon".into()), Instant::now());
        let level = analog_level(100, &ControlSettings::default());
        assert_eq!(
            fake.calls(),
            vec![
                Call::Lighting(lighting_of(&e, "Salon")),
                Call::App(vec!["Govee-ordinateur.exe".into()], level)
            ]
        );
    }

    #[test]
    fn debounced_button() {
        let (mut e, fake) = engine();
        let t0 = Instant::now();
        e.handle(press(4), t0);
        e.handle(press(4), t0 + Duration::from_millis(10));
        assert_eq!(fake.calls(), vec![Call::Media(MediaKey::Next)]);
    }

    #[test]
    fn release_does_nothing() {
        let (mut e, fake) = engine();
        let release = dev(DeviceEvent::Input {
            input: InputEvent::Button {
                index: 4,
                pressed: false,
            },
            initial: false,
        });
        e.handle(release, Instant::now());
        assert_eq!(fake.calls(), vec![]);
    }

    #[test]
    fn coalesces_analog_bursts() {
        let (mut e, fake) = engine();
        let batch: Vec<_> = (0..50).map(|v| analog(6, v * 5)).chain([analog(7, 255)]).collect();
        e.handle_batch(batch, Instant::now());
        let level = analog_level(245, &e.config().devices[SERIAL].current().unwrap().controls[6]);
        assert_eq!(
            fake.calls(),
            vec![
                Call::App(vec!["firefox.exe".into()], level),
                Call::App(vec!["Spotify.exe".into()], 1.0)
            ]
        );
    }

    #[test]
    fn missing_target_is_silent_and_retried() {
        let (mut e, fake) = engine();
        *fake.fail_app.lock().unwrap() = 3;
        for v in [10, 20, 30, 40] {
            e.handle(analog(6, v), Instant::now());
        }
        assert_eq!(fake.calls().len(), 4);
    }

    #[test]
    fn unknown_profile_is_ignored() {
        let (mut e, fake) = engine();
        let out = e.handle(EngineInput::SwitchProfile("Inexistant".into()), Instant::now());
        assert!(out.is_empty());
        assert_eq!(e.config().devices[SERIAL].current_profile, "profile1");
        assert_eq!(fake.calls(), vec![]);
    }

    #[test]
    fn unknown_device_gets_empty_profile() {
        let mut e = Engine::new(Config::default(), Fake::default());
        let out = e.handle(dev(DeviceEvent::Connected { serial: "NEW".into() }), Instant::now());
        assert_eq!(e.config().devices["NEW"].current_profile, "profile1");
        assert!(out.iter().any(|o| matches!(o, EngineOutput::ConfigChanged(_))));
    }

    #[test]
    fn dangling_current_profile_is_repaired_on_connect() {
        let (mut cfg, _) = import_legacy(include_str!("../tests/fixtures/save-jean.json")).unwrap();
        cfg.devices.get_mut(SERIAL).unwrap().current_profile = "disparu".into();
        let fake = Fake::default();
        let mut e = Engine::new(cfg, fake.clone());
        let out = e.handle(dev(DeviceEvent::Connected { serial: SERIAL.into() }), Instant::now());
        assert_eq!(e.config().devices[SERIAL].current_profile, "profile1");
        assert_eq!(fake.calls(), vec![Call::Lighting(lighting_of(&e, "profile1"))]);
        assert!(out.iter().any(|o| matches!(o, EngineOutput::ConfigChanged(_))));
    }

    #[test]
    fn settings_update_is_kept_after_later_changes() {
        let (mut e, _) = engine();
        let mut settings = e.config().settings.clone();
        settings.official_autostart_backup = Some("cmd".into());
        let out = e.handle(EngineInput::UpdateSettings(settings), Instant::now());
        let Some(EngineOutput::ConfigChanged(cfg)) = out.last() else {
            panic!("{out:?}")
        };
        assert_eq!(cfg.settings.official_autostart_backup.as_deref(), Some("cmd"));
        let out = e.handle(press(0), Instant::now());
        let Some(EngineOutput::ConfigChanged(cfg)) = out.last() else {
            panic!("{out:?}")
        };
        assert_eq!(cfg.settings.official_autostart_backup.as_deref(), Some("cmd"));
    }

    /// Slider 5 → ampoule « bureau » dans les deux premiers profils.
    fn govee_engine() -> (Engine<Fake>, Fake) {
        let (mut e, fake) = engine();
        let mut cfg = e.config().clone();
        cfg.govee.lights.push(crate::govee::GoveeLight {
            id: "A".into(),
            name: "bureau".into(),
            ..Default::default()
        });
        for p in &mut cfg.devices.get_mut(SERIAL).unwrap().profiles {
            p.analog = Default::default();
            p.analog[5] = Some(AnalogAction::GoveeBrightness {
                target: "bureau".into(),
            });
            p.controls[5] = ControlSettings::default();
        }
        e.handle(EngineInput::ConfigReplaced(cfg), Instant::now());
        fake.clear();
        (e, fake)
    }

    fn initial(input: InputEvent) -> EngineInput {
        dev(DeviceEvent::Input { input, initial: true })
    }

    fn look(l: Look) -> Call {
        Call::External(External::Govee(crate::govee::GoveeCommand {
            ids: vec!["A".into()],
            act: GoveeAct::Set(l),
        }))
    }

    #[test]
    fn first_movement_takes_control_of_govee() {
        let (mut e, fake) = govee_engine();
        let now = Instant::now();
        e.handle(initial(InputEvent::Analog { index: 5, value: 100 }), now);
        e.handle(analog(5, 103), now);
        assert_eq!(fake.calls(), vec![], "moins de 2 % : rien");
        e.handle(analog(5, 128), now);
        e.handle(analog(5, 127), now);
        e.handle(analog(5, 0), now);
        assert_eq!(
            fake.calls(),
            vec![
                look(Look::from_level(128.0 / 255.0)),
                look(Look::from_level(127.0 / 255.0)),
                look(Look::from_level(0.0))
            ]
        );
    }

    #[test]
    fn profile_switch_releases_govee_control() {
        let (mut e, fake) = govee_engine();
        let now = Instant::now();
        e.handle(analog(5, 10), now);
        e.handle(analog(5, 200), now);
        fake.clear();
        e.handle(EngineInput::SwitchProfile("Salon".into()), now);
        e.handle(analog(5, 201), now);
        assert!(!fake.calls().iter().any(|c| matches!(c, Call::External(_))));
        e.handle(analog(5, 220), now);
        assert!(fake.calls().iter().any(|c| matches!(c, Call::External(_))));
    }

    #[test]
    fn button_held_during_connection_is_ignored() {
        let (mut e, fake) = engine();
        e.handle(
            initial(InputEvent::Button {
                index: 4,
                pressed: true,
            }),
            Instant::now(),
        );
        assert_eq!(fake.calls(), vec![]);
        e.handle(press(4), Instant::now());
        assert_eq!(fake.calls(), vec![Call::Media(MediaKey::Next)]);
    }

    #[test]
    fn error_log_is_cleared_on_profile_switch() {
        let (mut e, fake) = engine();
        *fake.fail_app.lock().unwrap() = 1;
        e.handle(analog(6, 10), Instant::now());
        assert!(e.failing.contains("analog6"));
        e.positions = [None; ANALOG_COUNT];
        e.handle(EngineInput::SwitchProfile("Salon".into()), Instant::now());
        assert!(e.failing.is_empty());
    }

    #[test]
    fn replaced_config_is_repaired_and_saved() {
        let (mut e, _) = engine();
        let mut cfg = e.config().clone();
        cfg.devices.get_mut(SERIAL).unwrap().current_profile = "disparu".into();
        let out = e.handle(EngineInput::ConfigReplaced(cfg), Instant::now());
        assert_eq!(e.config().devices[SERIAL].current_profile, "profile1");
        assert!(matches!(out.last(), Some(EngineOutput::ConfigChanged(_))));
    }

    #[test]
    fn input_while_disconnected_is_ignored() {
        let (mut e, fake) = engine();
        e.handle(dev(DeviceEvent::Disconnected), Instant::now());
        e.handle(analog(6, 255), Instant::now());
        assert_eq!(fake.calls(), vec![]);
    }

    fn keyboard_engine() -> (Engine<Fake>, Fake) {
        let mut cfg = Config::default();
        let mode = |name: &str, layout: &str, layer| Mode {
            name: name.into(),
            layout: Some(layout.into()),
            layer,
            color: None,
        };
        cfg.keyboard.modes = vec![mode("Bépo", "0002040C", Some(0)), mode("Qwerty", "00000409", Some(2))];
        cfg.keyboard.rules = vec![Rule {
            apps: vec!["jeu.exe".into()],
            mode: "Qwerty".into(),
        }];
        cfg.keyboard.actions = vec![KeyAction {
            name: "Pause".into(),
            action: Some(ButtonAction::Media {
                key: MediaKey::PlayPause,
            }),
        }];
        let f = Fake::default();
        (Engine::new(cfg, f.clone()), f)
    }

    fn mode_calls(layout: &str, layer: u8) -> Vec<Call> {
        vec![
            Call::External(External::KeyLayout(layout.into())),
            Call::External(External::KeyboardLayer(layer)),
            Call::External(External::KeyboardTint(None)),
        ]
    }

    #[test]
    fn keyboard_works_without_a_panel() {
        let (mut e, f) = keyboard_engine();
        let now = Instant::now();
        e.handle(EngineInput::KeyboardAction(0), now);
        e.handle(EngineInput::KeyboardAction(9), now); // sans action : rien
        assert_eq!(f.calls(), [Call::Media(MediaKey::PlayPause)]);
    }

    #[test]
    fn toggled_mode_comes_back_to_the_first_one() {
        let (mut e, _) = keyboard_engine();
        let now = Instant::now();
        let mut cfg = e.config().clone();
        cfg.keyboard.actions[0].action = Some(ButtonAction::KeyboardMode {
            name: "Qwerty".into(),
            toggle: true,
        });
        e.handle(EngineInput::ConfigReplaced(cfg), now);
        let first = e.config().keyboard.modes[0].name.clone();
        for expected in ["Qwerty", &first, "Qwerty"] {
            let out = e.handle(EngineInput::KeyboardAction(0), now);
            assert_eq!(out, [EngineOutput::KeyboardMode(expected.into())]);
        }
    }

    #[test]
    fn focus_rule_switches_layout_and_layer_then_back() {
        let (mut e, f) = keyboard_engine();
        let now = Instant::now();
        assert!(e.handle(EngineInput::Focus("firefox.exe".into()), now).is_empty());
        let out = e.handle(EngineInput::Focus("jeu.exe".into()), now);
        assert_eq!(out, [EngineOutput::KeyboardMode("Qwerty".into())]);
        assert_eq!(f.calls(), mode_calls("00000409", 2));
        f.clear();
        e.handle(EngineInput::Focus("firefox.exe".into()), now);
        assert_eq!(f.calls(), mode_calls("0002040C", 0));
    }

    #[test]
    fn plugging_the_keyboard_restores_the_layer_but_not_the_layout() {
        let (mut e, f) = keyboard_engine();
        let now = Instant::now();
        e.handle(EngineInput::KeyboardReady(None), now);
        assert!(f.calls().is_empty(), "rien tant qu'aucun mode n'a été choisi");
        e.handle(EngineInput::KeyboardMode("Qwerty".into()), now);
        f.clear();
        e.handle(EngineInput::KeyboardReady(None), now);
        assert_eq!(f.calls(), mode_calls("00000409", 2)[1..]);
    }

    #[test]
    fn keyboard_content_is_adopted_only_without_a_profile() {
        let (mut e, _) = keyboard_engine();
        let now = Instant::now();
        assert_eq!(
            e.handle(EngineInput::KeyboardReady(Some(KeyboardProfile::default())), now)
                .len(),
            1
        );
        assert_eq!(e.config().keyboard.current_profile, "Clavier");
        assert!(e
            .handle(EngineInput::KeyboardReady(Some(KeyboardProfile::default())), now)
            .is_empty());
        assert_eq!(e.config().keyboard.profiles.len(), 1);
    }

    const MS: Duration = Duration::from_millis(1);

    fn release(index: u8) -> EngineInput {
        dev(DeviceEvent::Input {
            input: InputEvent::Button { index, pressed: false },
            initial: false,
        })
    }

    fn edit(e: &mut Engine<Fake>, f: impl FnOnce(&mut DeviceConfig)) {
        let mut cfg = e.config().clone();
        f(cfg.devices.get_mut(SERIAL).unwrap());
        e.handle(EngineInput::ConfigReplaced(cfg), Instant::now());
    }

    /// Bouton 4 : clic → suivant ; maintien → précédent ; double-clic → lecture.
    fn gesture_engine(hold: bool, double: bool) -> (Engine<Fake>, Fake) {
        let (mut e, fake) = engine();
        let media = |on: bool, key| on.then_some(ButtonAction::Media { key });
        edit(&mut e, |d| {
            let p = &mut d.profiles[0];
            p.hold[4] = media(hold, MediaKey::Prev);
            p.double[4] = media(double, MediaKey::PlayPause);
        });
        fake.clear();
        (e, fake)
    }

    #[test]
    fn hold_fires_while_still_pressed_and_replaces_the_click() {
        let (mut e, fake) = gesture_engine(true, false);
        let t0 = Instant::now();
        e.handle(press(4), t0);
        e.tick(t0 + 499 * MS);
        assert_eq!(fake.calls(), vec![]);
        e.tick(t0 + 500 * MS);
        assert_eq!(fake.calls(), vec![Call::Media(MediaKey::Prev)]);
        e.handle(release(4), t0 + 900 * MS);
        e.tick(t0 + 2000 * MS);
        assert_eq!(fake.calls().len(), 1, "le relâchement ne clique pas");
    }

    #[test]
    fn short_press_clicks_on_release_when_a_hold_exists() {
        let (mut e, fake) = gesture_engine(true, false);
        let t0 = Instant::now();
        e.handle(press(4), t0);
        e.handle(release(4), t0 + 120 * MS);
        assert_eq!(fake.calls(), vec![Call::Media(MediaKey::Next)]);
    }

    #[test]
    fn double_click_replaces_both_clicks() {
        let (mut e, fake) = gesture_engine(true, true);
        let t0 = Instant::now();
        e.handle(press(4), t0);
        e.handle(release(4), t0 + 80 * MS);
        e.handle(press(4), t0 + 200 * MS);
        e.handle(release(4), t0 + 280 * MS);
        e.tick(t0 + 2000 * MS);
        assert_eq!(fake.calls(), vec![Call::Media(MediaKey::PlayPause)]);
    }

    #[test]
    fn single_click_waits_for_a_possible_double() {
        let (mut e, fake) = gesture_engine(false, true);
        let t0 = Instant::now();
        e.handle(press(4), t0);
        e.handle(release(4), t0 + 80 * MS);
        assert_eq!(e.press_deadline(4).unwrap().0, t0 + 380 * MS);
        e.tick(t0 + 379 * MS);
        assert_eq!(fake.calls(), vec![]);
        // Un nouvel appui trop tardif : le premier clic part, le second recommence un geste.
        e.handle(press(4), t0 + 400 * MS);
        assert_eq!(fake.calls(), vec![Call::Media(MediaKey::Next)]);
        e.handle(release(4), t0 + 450 * MS);
        e.tick(t0 + 750 * MS);
        assert_eq!(fake.calls().len(), 2);
    }

    #[test]
    fn unplugging_cancels_a_pending_hold() {
        let (mut e, fake) = gesture_engine(true, false);
        let t0 = Instant::now();
        e.handle(press(4), t0);
        e.handle(dev(DeviceEvent::Disconnected), t0 + 100 * MS);
        e.handle(dev(DeviceEvent::Connected { serial: SERIAL.into() }), t0 + 200 * MS);
        e.tick(t0 + 2000 * MS);
        assert!(!fake.calls().iter().any(|c| matches!(c, Call::Media(_))));
    }

    fn current(e: &Engine<Fake>) -> &str {
        &e.config().devices[SERIAL].current_profile
    }

    fn focus(e: &mut Engine<Fake>, exe: &str) {
        e.handle(EngineInput::Focus(exe.into()), Instant::now());
    }

    #[test]
    fn app_brings_its_profile_then_gives_back_the_previous_one() {
        let (mut e, _) = engine();
        edit(&mut e, |d| {
            d.profiles.iter_mut().find(|p| p.name == "Salon").unwrap().apps = vec!["jeu.exe".into()]
        });
        focus(&mut e, "firefox.exe");
        assert_eq!(current(&e), "profile1");
        focus(&mut e, "JEU.exe");
        assert_eq!(current(&e), "Salon");
        focus(&mut e, "angband.exe");
        assert_eq!(current(&e), "Salon", "les réglages d'Angband ne comptent pas");
        focus(&mut e, "firefox.exe");
        assert_eq!(current(&e), "profile1");
        assert_eq!(e.config().devices[SERIAL].auto_from, None);
    }

    #[test]
    fn profile_chosen_by_hand_is_kept() {
        let (mut e, _) = engine();
        let third = e.config().devices[SERIAL].profiles[2].name.clone();
        edit(&mut e, |d| d.profiles[1].apps = vec!["jeu.exe".into()]);
        focus(&mut e, "jeu.exe");
        e.handle(EngineInput::SwitchProfile(third.clone()), Instant::now());
        focus(&mut e, "firefox.exe");
        assert_eq!(current(&e), third);
    }

    #[test]
    fn app_already_open_counts_when_the_panel_is_plugged_in() {
        let (mut e, _) = engine();
        edit(&mut e, |d| d.profiles[1].apps = vec!["jeu.exe".into()]);
        let wanted = e.config().devices[SERIAL].profiles[1].name.clone();
        e.handle(dev(DeviceEvent::Disconnected), Instant::now());
        focus(&mut e, "jeu.exe");
        assert_eq!(current(&e), "profile1");
        e.handle(dev(DeviceEvent::Connected { serial: SERIAL.into() }), Instant::now());
        assert_eq!(current(&e), wanted);
    }

    #[test]
    fn muted_controls_change_color_then_get_theirs_back() {
        let (mut e, fake) = engine();
        edit(&mut e, |d| d.profiles[0].lighting = Lighting::default());
        let t0 = Instant::now();
        e.tick(t0);
        fake.clear();
        let mut muted = [false; ANALOG_COUNT];
        muted[1] = true;
        muted[6] = true;
        *fake.muted.lock().unwrap() = muted;
        assert!(e.tick(t0 + 500 * MS).is_empty(), "pas avant l'échéance");
        assert_eq!(e.tick(t0 + MUTE_POLL), [EngineOutput::Muted(muted)]);
        let red = Rgb(255, 0, 0);
        let mut shown = Lighting::default();
        shown.knobs[1] = KnobLight::Static { color: red };
        shown.sliders[1] = SliderLight::Static { color: red };
        assert_eq!(fake.calls(), vec![Call::Lighting(encode_pro(&shown))]);
        e.tick(t0 + 2 * MUTE_POLL);
        assert_eq!(fake.calls().len(), 1, "rien n'a changé : rien n'est renvoyé");
        *fake.muted.lock().unwrap() = Default::default();
        e.tick(t0 + 3 * MUTE_POLL);
        assert_eq!(fake.calls()[1], Call::Lighting(encode_pro(&Lighting::default())));
    }

    #[test]
    fn muted_color_can_be_turned_off() {
        let (mut e, fake) = engine();
        *fake.muted.lock().unwrap() = [true; ANALOG_COUNT];
        let mut settings = e.config().settings.clone();
        settings.muted_color = None;
        e.handle(EngineInput::UpdateSettings(settings), Instant::now());
        assert_eq!(e.next_deadline(), None, "plus rien à surveiller");
        e.tick(Instant::now());
        assert!(!fake.calls().iter().any(|c| matches!(c, Call::Lighting(_))));
    }

    #[test]
    fn loop_fires_a_hold_without_any_new_input() {
        let (e, fake) = gesture_engine(true, false);
        let (tx, rx) = crossbeam_channel::unbounded();
        let (out, _outputs) = crossbeam_channel::unbounded();
        let run = std::thread::spawn(move || run_engine(e, rx, out));
        tx.send(press(4)).unwrap();
        std::thread::sleep(HOLD + 300 * MS);
        assert_eq!(fake.calls(), vec![Call::Media(MediaKey::Prev)]);
        drop(tx);
        run.join().unwrap();
    }
}
