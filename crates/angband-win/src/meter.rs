//! Niveau du son joué par le PC et de celui de la pièce, pour les ampoules qui suivent le son.
//!
//! Seules les crêtes calculées par Windows sont lues : aucun son n'est enregistré ni même examiné.

use std::thread;
use std::time::{Duration, Instant};

use angband_core::sound::{Levels, Listen};
use crossbeam_channel::{Receiver, RecvTimeoutError};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    eCapture, eMultimedia, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_SHAREMODE_SHARED,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL};

use crate::audio::{init_com, Flow};

/// Écart entre deux mesures.
const EVERY: Duration = Duration::from_millis(50);
/// Périphérique par défaut vérifié, ou nouvel essai après un échec, à ce rythme.
const CHECK: Duration = Duration::from_secs(2);
/// Tampon du micro : une seconde, en unités de 100 ns.
const BUFFER: i64 = 10_000_000;

/// Flux du micro : Windows n'en mesure le niveau que s'il est ouvert.
struct Stream {
    client: IAudioClient,
    capture: IAudioCaptureClient,
}

impl Stream {
    /// Jette le son reçu sans le lire.
    fn drain(&self) -> windows::core::Result<()> {
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                self.capture.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

struct Meter {
    id: String,
    info: IAudioMeterInformation,
    stream: Option<Stream>,
}

impl Meter {
    fn open(enumerator: &IMMDeviceEnumerator, flow: Flow) -> windows::core::Result<Self> {
        unsafe {
            let data_flow = if flow == Flow::Capture { eCapture } else { eRender };
            let device = enumerator.GetDefaultAudioEndpoint(data_flow, eMultimedia)?;
            let stream = if flow == Flow::Capture {
                let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
                let format = client.GetMixFormat()?;
                let ready = client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, BUFFER, 0, format, None);
                CoTaskMemFree(Some(format as *const _));
                ready?;
                let capture = client.GetService()?;
                client.Start()?;
                Some(Stream { client, capture })
            } else {
                None
            };
            Ok(Self {
                id: device_id(enumerator, flow).unwrap_or_default(),
                info: device.Activate(CLSCTX_ALL, None)?,
                stream,
            })
        }
    }

    fn peak(&self) -> windows::core::Result<f32> {
        if let Some(s) = &self.stream {
            s.drain()?;
        }
        unsafe { self.info.GetPeakValue() }
    }
}

fn device_id(enumerator: &IMMDeviceEnumerator, flow: Flow) -> Option<String> {
    unsafe {
        let data_flow = if flow == Flow::Capture { eCapture } else { eRender };
        let device = enumerator.GetDefaultAudioEndpoint(data_flow, eMultimedia).ok()?;
        let id = device.GetId().ok()?;
        let text = id.to_string().ok();
        CoTaskMemFree(Some(id.0 as *const _));
        text
    }
}

/// Une source, rouverte quand son périphérique change ou disparaît.
struct Ear {
    flow: Flow,
    meter: Option<Meter>,
    next_check: Option<Instant>,
    /// Une panne qui dure n'est signalée qu'une fois.
    failing: bool,
}

impl Ear {
    fn new(flow: Flow) -> Self {
        Self {
            flow,
            meter: None,
            next_check: None,
            failing: false,
        }
    }

    /// Referme la source : le témoin du micro s'éteint dans Windows.
    fn close(&mut self) {
        *self = Self::new(self.flow);
    }

    fn failed(&mut self, e: &windows::core::Error) {
        if !std::mem::replace(&mut self.failing, true) {
            tracing::warn!("niveau du son indisponible ({:?}) : {e}", self.flow);
        }
        self.meter = None;
    }

    fn level(&mut self, enumerator: &IMMDeviceEnumerator) -> Option<f32> {
        let now = Instant::now();
        if self.next_check.is_none_or(|t| now >= t) {
            self.next_check = Some(now + CHECK);
            let current = device_id(enumerator, self.flow);
            if self.meter.as_ref().is_some_and(|m| Some(&m.id) != current.as_ref()) {
                self.meter = None;
            }
            if self.meter.is_none() {
                match Meter::open(enumerator, self.flow) {
                    Ok(m) => {
                        self.meter = Some(m);
                        self.failing = false;
                    }
                    Err(e) => self.failed(&e),
                }
            }
        }
        match self.meter.as_ref()?.peak() {
            Ok(v) => Some(v),
            Err(e) => {
                self.failed(&e);
                None
            }
        }
    }
}

/// Mesure ce que demande le dernier `Listen` reçu ; ne fait rien, micro fermé, quand il est vide.
pub fn start(rx: Receiver<Listen>, mut heard: impl FnMut(Levels) + Send + 'static) -> std::io::Result<()> {
    thread::Builder::new().name("angband-meter".into()).spawn(move || {
        init_com();
        let mut enumerator: Option<IMMDeviceEnumerator> = None;
        let (mut pc, mut room) = (Ear::new(Flow::Render), Ear::new(Flow::Capture));
        let mut wanted = Listen::default();
        loop {
            let next = if wanted == Listen::default() {
                rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
            } else {
                rx.recv_timeout(EVERY)
            };
            match next {
                Ok(l) => wanted = l,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if !wanted.pc {
                pc.close();
            }
            if !wanted.room {
                room.close();
            }
            if wanted == Listen::default() {
                continue;
            }
            if enumerator.is_none() {
                enumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok();
            }
            let Some(e) = &enumerator else { continue };
            heard(Levels {
                pc: wanted.pc.then(|| pc.level(e)).flatten(),
                room: wanted.room.then(|| room.level(e)).flatten(),
            });
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Il faut une sortie et un micro branchés.
    #[test]
    #[cfg_attr(not(feature = "hw"), ignore)]
    fn measures_the_pc_and_the_microphone() {
        let (listen, rx) = crossbeam_channel::unbounded();
        let (tx, levels) = crossbeam_channel::unbounded();
        start(rx, move |l| {
            let _ = tx.send(l);
        })
        .unwrap();
        listen.send(Listen { pc: true, room: true }).unwrap();
        let got: Vec<Levels> = levels.iter().take(40).collect();
        println!("{got:?}");
        assert!(got.iter().all(|l| l.pc.is_some_and(|v| (0.0..=1.0).contains(&v))));
        // Un vrai micro n'est jamais parfaitement muet.
        assert!(got.iter().any(|l| l.room.is_some_and(|v| v > 0.0)));
        listen.send(Listen::default()).unwrap();
        thread::sleep(EVERY * 4);
        while levels.try_recv().is_ok() {}
        assert!(
            levels.recv_timeout(EVERY * 4).is_err(),
            "la mesure continue après l'arrêt"
        );
    }
}
