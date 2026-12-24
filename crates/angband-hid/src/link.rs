//! Thread qui possède l'appareil HID et applique la machine à états de [`crate::device`].

use std::thread;
use std::time::Instant;

use crossbeam_channel::{Receiver, Sender};
use hidapi::{HidApi, HidDevice};

use crate::device::{step, DeviceEvent, LinkAction, LinkState, Observation, SCAN_INTERVAL};
use crate::{init_packet, Packet, PRO_PID, PRO_VID};

const READ_TIMEOUT_MS: i32 = 100;

/// Lien avec la PCPanel Pro. Le thread vit aussi longtemps que le processus.
pub struct PanelLink {
    writes: Sender<Vec<Packet>>,
}

impl PanelLink {
    pub fn start(events: Sender<DeviceEvent>) -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        thread::Builder::new()
            .name("angband-hid".into())
            .spawn(move || run(events, rx))
            .expect("thread HID");
        Self { writes: tx }
    }

    /// Met des paquets en file ; ils sont écrits par le thread du lien.
    pub fn send(&self, packets: Vec<Packet>) {
        let _ = self.writes.send(packets);
    }

    /// Un émetteur clonable vers la file d'écriture.
    pub fn sender(&self) -> Sender<Vec<Packet>> {
        self.writes.clone()
    }
}

fn run(events: Sender<DeviceEvent>, writes: Receiver<Vec<Packet>>) {
    let mut api = match HidApi::new() {
        Ok(a) => a,
        Err(e) => {
            tracing::error!("hidapi indisponible : {e}");
            return;
        }
    };
    let mut state = LinkState::Disconnected;
    let mut dev: Option<HidDevice> = None;
    loop {
        let obs = match &dev {
            None => open(&mut api).map_or(Observation::NotFound, |(d, serial)| {
                dev = Some(d);
                Observation::Opened { serial }
            }),
            Some(d) => {
                let mut failed = false;
                // Les paquets en attente sont écrits avant la lecture suivante.
                while let Ok(packets) = writes.try_recv() {
                    if !matches!(state, LinkState::Connected { .. }) {
                        continue;
                    }
                    if packets.iter().any(|p| write(d, p).is_err()) {
                        failed = true;
                        break;
                    }
                }
                if failed {
                    Observation::IoError
                } else {
                    let mut buf = [0u8; 64];
                    match d.read_timeout(&mut buf, READ_TIMEOUT_MS) {
                        Ok(0) => continue,
                        Ok(n) => Observation::Report(buf[..n].to_vec()),
                        Err(e) => {
                            tracing::warn!("lecture HID : {e}");
                            Observation::IoError
                        }
                    }
                }
            }
        };
        if obs == Observation::IoError {
            dev = None;
        }
        let (next, mut actions) = step(state, obs, Instant::now());
        state = next;
        // Échec de l'init : traité comme une erreur d'E/S (déconnexion puis nouveau scan).
        if actions.contains(&LinkAction::WriteInit) && dev.as_ref().is_some_and(|d| write(d, &init_packet()).is_err()) {
            dev = None;
            let (next, retry) = step(state, Observation::IoError, Instant::now());
            state = next;
            actions = retry;
        }
        for a in actions {
            match a {
                LinkAction::Emit(e) => {
                    if events.send(e).is_err() {
                        return;
                    }
                }
                LinkAction::WriteInit => {} // déjà écrit ci-dessus
                LinkAction::WaitThenScan => {
                    // Les écritures demandées pendant la déconnexion sont obsolètes.
                    while writes.try_recv().is_ok() {}
                    thread::sleep(SCAN_INTERVAL);
                }
            }
        }
    }
}

fn open(api: &mut HidApi) -> Option<(HidDevice, String)> {
    if let Err(e) = api.refresh_devices() {
        tracing::warn!("scan HID : {e}");
        return None;
    }
    let info = api
        .device_list()
        .find(|d| d.vendor_id() == PRO_VID && d.product_id() == PRO_PID)?;
    let serial = info.serial_number().unwrap_or("inconnu").to_owned();
    match info.open_device(api) {
        Ok(d) => {
            tracing::info!("PCPanel Pro connectée ({serial})");
            Some((d, serial))
        }
        Err(e) => {
            tracing::warn!("ouverture de la PCPanel : {e}");
            None
        }
    }
}

fn write(d: &HidDevice, p: &Packet) -> hidapi::HidResult<usize> {
    let mut buf = [0u8; 65];
    buf[1..].copy_from_slice(p);
    d.write(&buf)
}
