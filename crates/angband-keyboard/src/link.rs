//! Thread qui possède le clavier : connexion, événements, écritures.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use angband_core::backend::{BackendError, BackendResult};
use angband_core::config::Rgb;
use angband_core::keyboard::KeyboardProfile;
use crossbeam_channel::{Receiver, Sender};
use hidapi::{HidApi, HidDevice};
use serde::Serialize;

use crate::image::{image_of, key_at, profile_of, to_hsv, Image};
use crate::proto::{self, parse_event, Caps, Event, Firmware, Packet, Wire, WireError, WireResult};
use crate::sync;

const VID: u16 = 0x3297;
const PID_A: u16 = 0x1969;
/// Révision B : autre mémoire et autre chargeur de démarrage, firmware Angband incompatible.
const PID_B: u16 = 0x1972;
/// Interface « raw HID » de QMK.
const USAGE_PAGE: u16 = 0xFF60;
const USAGE: u16 = 0x61;

const SCAN: Duration = Duration::from_secs(2);
const READ_MS: i32 = 20;
/// Une écriture en mémoire peut bloquer le clavier quelques centaines de millisecondes.
const REPLY: Duration = Duration::from_secs(2);
const UNLOCK_POLL: Duration = Duration::from_millis(120);
/// Pauses entre deux identifications d'un clavier qui n'a pas l'air d'avoir le firmware d'Angband.
const RETRY_MIN: Duration = Duration::from_secs(2);
const RETRY_MAX: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    #[default]
    Absent,
    /// Révision B, non prise en charge.
    RevB,
    /// Firmware d'origine : à flasher.
    Stock,
    /// Vial sans les ajouts d'Angband : à flasher.
    Vial,
    /// Lecture ou écriture en cours.
    Busy,
    Ready,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub state: State,
    pub layer: u8,
    /// Des macros attendent que le clavier soit déverrouillé.
    pub macros_waiting: bool,
    pub unlocking: bool,
    /// Touches à maintenir pour déverrouiller.
    pub unlock_keys: Vec<usize>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum KeyboardEvent {
    /// Prêt ; contenu du clavier si aucun profil n'était fourni.
    Ready(Option<Box<KeyboardProfile>>),
    Action(u8),
    Status(Status),
}

enum Command {
    Profile(Box<KeyboardProfile>),
    Layer(u8),
    Tint(Option<Rgb>),
    Unlock,
}

/// Accès au clavier. Le thread vit autant que le processus.
#[derive(Clone)]
pub struct Keyboard {
    tx: Sender<Command>,
    status: Arc<Mutex<Status>>,
}

impl Keyboard {
    pub fn start(profile: Option<KeyboardProfile>, events: impl Fn(KeyboardEvent) + Send + 'static) -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        let status = Arc::new(Mutex::new(Status::default()));
        let mut worker = Worker {
            rx,
            events: Box::new(events),
            status: status.clone(),
            profile,
        };
        thread::Builder::new()
            .name("angband-keyboard".into())
            .spawn(move || worker.run())
            .expect("thread du clavier");
        Self { tx, status }
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    /// Profil à garder dans le clavier, tout de suite ou à la prochaine connexion.
    pub fn set_profile(&self, profile: KeyboardProfile) {
        let _ = self.tx.send(Command::Profile(Box::new(profile)));
    }

    pub fn set_layer(&self, layer: u8) -> BackendResult {
        self.send(Command::Layer(layer))
    }

    pub fn set_tint(&self, color: Option<Rgb>) -> BackendResult {
        self.send(Command::Tint(color))
    }

    pub fn unlock(&self) -> BackendResult {
        self.send(Command::Unlock)
    }

    fn send(&self, c: Command) -> BackendResult {
        if !matches!(self.status().state, State::Ready | State::Busy) {
            return Err(BackendError::TargetNotFound("clavier".into()));
        }
        let _ = self.tx.send(c);
        Ok(())
    }
}

/// Clavier ouvert. Les événements reçus pendant une demande sont mis de côté.
struct Usb {
    dev: HidDevice,
    pending: VecDeque<Event>,
}

impl Usb {
    fn read(&mut self, timeout_ms: i32) -> WireResult<Option<Packet>> {
        let mut p = [0; 32];
        match self.dev.read_timeout(&mut p, timeout_ms) {
            Ok(0) => Ok(None),
            Ok(_) => Ok(Some(p)),
            Err(e) => Err(WireError::Usb(e.to_string())),
        }
    }

    /// Une réponse d'avant notre demande serait prise pour la nôtre.
    fn drain(&mut self) -> WireResult<()> {
        while self.read(0)?.is_some() {}
        Ok(())
    }

    /// Attend sans rien demander ; la lecture échoue au débranchement.
    fn idle(&mut self, pause: Duration) -> WireResult<()> {
        let end = Instant::now() + pause;
        while Instant::now() < end {
            self.read(1000)?;
        }
        self.drain()
    }
}

impl Wire for Usb {
    fn request(&mut self, packet: Packet) -> WireResult<Packet> {
        let mut report = [0; 33];
        report[1..].copy_from_slice(&packet);
        self.dev.write(&report).map_err(|e| WireError::Usb(e.to_string()))?;
        let deadline = Instant::now() + REPLY;
        while Instant::now() < deadline {
            if let Some(p) = self.read(READ_MS)? {
                match parse_event(&p) {
                    Some(e) => self.pending.push_back(e),
                    None => return Ok(p),
                }
            }
        }
        Err(WireError::Timeout)
    }
}

struct Worker {
    rx: Receiver<Command>,
    events: Box<dyn Fn(KeyboardEvent) + Send>,
    status: Arc<Mutex<Status>>,
    profile: Option<KeyboardProfile>,
}

impl Worker {
    fn update(&self, f: impl FnOnce(&mut Status)) {
        let mut s = self.status.lock().unwrap();
        let before = s.clone();
        f(&mut s);
        if *s != before {
            let new = s.clone();
            drop(s);
            (self.events)(KeyboardEvent::Status(new));
        }
    }

    fn run(&mut self) {
        let mut api = match HidApi::new() {
            Ok(a) => a,
            Err(e) => {
                tracing::error!("hidapi indisponible : {e}");
                return;
            }
        };
        loop {
            match find(&mut api) {
                Found::Nothing => self.update(|s| *s = Status::default()),
                Found::RevB => self.update(|s| {
                    *s = Status {
                        state: State::RevB,
                        ..Status::default()
                    }
                }),
                Found::Keyboard(dev) => {
                    let mut usb = Usb {
                        dev,
                        pending: VecDeque::new(),
                    };
                    if let Err(e) = self.serve(&mut usb) {
                        tracing::warn!("clavier : {e}");
                    }
                    self.update(|s| *s = Status::default());
                }
            }
            thread::sleep(SCAN);
            // Seul le dernier profil demandé compte pour un clavier absent.
            while let Ok(c) = self.rx.try_recv() {
                if let Command::Profile(p) = c {
                    self.profile = Some(*p);
                }
            }
        }
    }

    /// Sert un clavier jusqu'à son débranchement.
    fn serve(&mut self, usb: &mut Usb) -> WireResult<()> {
        usb.drain()?;
        let caps = match proto::identify(usb)? {
            Firmware::Angband(caps) => caps,
            other => {
                let show = |state| {
                    tracing::info!("clavier sans firmware Angband ({state:?})");
                    self.update(|s| {
                        *s = Status {
                            state,
                            ..Status::default()
                        }
                    });
                };
                show(state_of(other));
                wait_for_angband(
                    |pause| {
                        usb.idle(pause)?;
                        proto::identify(usb)
                    },
                    show,
                )?
            }
        };
        self.update(|s| s.state = State::Busy);
        let mut now = sync::read(usb, &caps)?;
        let content = match &self.profile {
            Some(_) => None,
            None => {
                let p = profile_of(&now);
                self.profile = Some(p.clone());
                Some(Box::new(p))
            }
        };
        let keys = proto::lock_status(usb)?.keys;
        self.update(|s| s.unlock_keys = keys.iter().filter_map(|(r, c)| key_at(*r, *c)).collect());
        self.write(usb, &caps, &mut now)?;
        tracing::info!("clavier prêt");
        (self.events)(KeyboardEvent::Ready(content));

        let mut last_poll = Instant::now();
        loop {
            self.commands(usb, &caps, &mut now)?;
            if self.status.lock().unwrap().unlocking && last_poll.elapsed() >= UNLOCK_POLL {
                last_poll = Instant::now();
                if proto::unlock_poll(usb)? {
                    self.update(|s| s.unlocking = false);
                    self.write(usb, &caps, &mut now)?;
                }
            }
            if let Some(e) = usb.read(READ_MS)?.as_ref().and_then(|p| parse_event(p)) {
                usb.pending.push_back(e);
            }
            while let Some(e) = usb.pending.pop_front() {
                match e {
                    Event::Layer(l) => self.update(|s| s.layer = l),
                    Event::Action { index, pressed: true } => (self.events)(KeyboardEvent::Action(index)),
                    Event::Action { .. } => {}
                }
            }
        }
    }

    fn commands(&mut self, usb: &mut Usb, caps: &Caps, now: &mut Image) -> WireResult<()> {
        // Pendant un déverrouillage, le clavier ignore tout le reste : les demandes attendent.
        if self.status.lock().unwrap().unlocking {
            return Ok(());
        }
        let mut changed = false;
        while let Ok(c) = self.rx.try_recv() {
            match c {
                Command::Profile(p) => {
                    self.profile = Some(*p);
                    changed = true;
                }
                Command::Layer(l) => refused(proto::set_layer(usb, l))?,
                Command::Tint(c) => refused(proto::set_tint(usb, c.map_or([0; 3], to_hsv)))?,
                Command::Unlock => {
                    proto::unlock_start(usb)?;
                    self.update(|s| s.unlocking = true);
                    break;
                }
            }
        }
        if changed {
            self.write(usb, caps, now)?;
        }
        Ok(())
    }

    fn write(&self, usb: &mut Usb, caps: &Caps, now: &mut Image) -> WireResult<()> {
        let Some(profile) = &self.profile else { return Ok(()) };
        let wanted = match image_of(profile, caps, now) {
            Ok(w) => w,
            Err(e) => {
                self.update(|s| {
                    s.state = State::Ready;
                    s.error = Some(e.to_string());
                });
                return Ok(());
            }
        };
        self.update(|s| s.state = State::Busy);
        let written = sync::write(usb, now, &wanted);
        let (done, error) = match written {
            Ok(done) => (done, None),
            Err(WireError::Refused(what)) => (true, Some(WireError::Refused(what).to_string())),
            Err(e) => return Err(e),
        };
        self.update(|s| {
            s.state = State::Ready;
            s.macros_waiting = !done;
            s.error = error;
        });
        Ok(())
    }
}

fn state_of(other: Firmware) -> State {
    match other {
        Firmware::Vial => State::Vial,
        _ => State::Stock,
    }
}

/// Un autre logiciel (Keymapp) qui parle au clavier en même temps peut fausser l'identification : on
/// recommence, de moins en moins souvent, jusqu'à la bonne réponse ou au débranchement.
/// `attempt` attend la durée donnée puis identifie ; `show` reçoit chaque changement d'état.
fn wait_for_angband(
    mut attempt: impl FnMut(Duration) -> WireResult<Firmware>,
    mut show: impl FnMut(State),
) -> WireResult<Caps> {
    let mut pause = RETRY_MIN;
    let mut shown = None;
    loop {
        match attempt(pause) {
            Ok(Firmware::Angband(caps)) => return Ok(caps),
            Ok(other) => {
                let state = state_of(other);
                if shown.replace(state) != Some(state) {
                    show(state);
                }
            }
            // Muet, mais toujours branché.
            Err(WireError::Timeout) => {}
            Err(e) => return Err(e),
        }
        pause = (pause * 2).min(RETRY_MAX);
    }
}

/// Un refus n'est pas une panne : il est journalisé et le clavier reste connecté.
fn refused(r: WireResult<()>) -> WireResult<()> {
    match r {
        Err(WireError::Refused(what)) => {
            tracing::warn!("clavier : {what} refusée");
            Ok(())
        }
        r => r,
    }
}

enum Found {
    Nothing,
    RevB,
    Keyboard(HidDevice),
}

fn find(api: &mut HidApi) -> Found {
    if let Err(e) = api.refresh_devices() {
        tracing::warn!("recherche du clavier : {e}");
        return Found::Nothing;
    }
    if api
        .device_list()
        .any(|d| d.vendor_id() == VID && d.product_id() == PID_B)
    {
        return Found::RevB;
    }
    let raw = api.device_list().find(|d| {
        d.vendor_id() == VID && d.product_id() == PID_A && d.usage_page() == USAGE_PAGE && d.usage() == USAGE
    });
    match raw.map(|d| d.open_device(api)) {
        Some(Ok(d)) => Found::Keyboard(d),
        Some(Err(e)) => {
            tracing::warn!("ouverture du clavier : {e}");
            Found::Nothing
        }
        None => Found::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAPS: Caps = Caps {
        layers: 16,
        macros: 32,
        macro_bytes: 4096,
        entries: [32; 4],
        leds: 72,
    };

    /// Donne à chaque essai la réponse suivante et note les pauses.
    fn retry(answers: Vec<WireResult<Firmware>>) -> (WireResult<Caps>, Vec<u64>, Vec<State>) {
        let (mut waits, mut states) = (Vec::new(), Vec::new());
        let mut answers = answers.into_iter();
        let found = wait_for_angband(
            |pause| {
                waits.push(pause.as_secs());
                answers.next().expect("un essai de trop")
            },
            |s| states.push(s),
        );
        (found, waits, states)
    }

    #[test]
    fn a_misread_keyboard_is_identified_again() {
        let (found, waits, states) = retry(vec![
            Ok(Firmware::Other),
            Err(WireError::Timeout),
            Ok(Firmware::Vial),
            Ok(Firmware::Angband(CAPS)),
        ]);
        assert_eq!(found.unwrap(), CAPS);
        assert_eq!(waits, [2, 4, 8, 16]);
        assert_eq!(states, [State::Stock, State::Vial]);
    }

    #[test]
    fn retries_slow_down_and_stop_when_unplugged() {
        let mut answers: Vec<_> = (0..7).map(|_| Ok(Firmware::Other)).collect();
        answers.push(Err(WireError::Usb("débranché".into())));
        let (found, waits, _) = retry(answers);
        assert!(matches!(found, Err(WireError::Usb(_))));
        assert_eq!(waits, [2, 4, 8, 16, 32, 60, 60, 60]);
    }
}
