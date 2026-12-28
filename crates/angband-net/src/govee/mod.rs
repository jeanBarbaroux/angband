//! Service Govee : protocole LAN en UDP (découverte 4001, réponses 4002, commandes 4003).

mod fleet;
mod protocol;

use std::io;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::thread;
use std::time::{Duration, Instant};

use angband_core::govee::{GoveeCommand, GoveeLight, SeenLight};
use angband_core::sound::{Levels, Listen};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use socket2::{Domain, Protocol, SockRef, Socket, Type};

use fleet::Fleet;
use protocol::{Msg, Reply};

const SCAN_ADDR: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
/// Écart minimal entre deux scans automatiques.
const RESCAN: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug)]
struct Ports {
    scan: u16,
    listen: u16,
    command: u16,
}

const PORTS: Ports = Ports {
    scan: 4001,
    listen: 4002,
    command: 4003,
};

enum Event {
    Lights(Vec<GoveeLight>),
    Command(GoveeCommand),
    Scan,
    Identify,
    Heard(Levels),
    Packet(Ipv4Addr, Vec<u8>),
}

/// Accès au service ; clonable, jamais bloquant.
#[derive(Clone)]
pub struct Govee {
    tx: Sender<Event>,
}

impl Govee {
    /// `seen` est appelé pour chaque ampoule qui répond à un scan, `listen` quand le son à écouter change :
    /// les niveaux mesurés reviennent alors par `hear`.
    pub fn start(
        lights: Vec<GoveeLight>,
        seen: impl FnMut(SeenLight) + Send + 'static,
        listen: impl FnMut(Listen) + Send + 'static,
    ) -> Self {
        Self::start_on(PORTS, lights, seen, listen)
    }

    fn start_on(
        ports: Ports,
        lights: Vec<GoveeLight>,
        seen: impl FnMut(SeenLight) + Send + 'static,
        listen: impl FnMut(Listen) + Send + 'static,
    ) -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        let packets = tx.clone();
        thread::Builder::new()
            .name("angband-govee".into())
            .spawn(move || run(ports, lights, rx, packets, seen, listen))
            .expect("thread Govee");
        Self { tx }
    }

    pub fn set_lights(&self, lights: Vec<GoveeLight>) {
        let _ = self.tx.send(Event::Lights(lights));
    }
    pub fn send(&self, cmd: GoveeCommand) {
        let _ = self.tx.send(Event::Command(cmd));
    }
    pub fn scan(&self) {
        let _ = self.tx.send(Event::Scan);
    }
    pub fn hear(&self, levels: Levels) {
        let _ = self.tx.send(Event::Heard(levels));
    }
    /// Chaque ampoule prend une couleur différente quelques secondes, puis retrouve son état.
    pub fn identify(&self) {
        let _ = self.tx.send(Event::Identify);
    }
}

/// Tout part du port 4002 : les réponses des ampoules reviennent alors sur un échange que le
/// pare-feu de Windows a vu sortir.
fn open_socket(port: u16) -> io::Result<UdpSocket> {
    let bind = |port: u16| -> io::Result<UdpSocket> {
        let s = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))?;
        // `govee.js` peut encore écouter sur le même port.
        s.set_reuse_address(true)?;
        s.bind(&SocketAddr::from((Ipv4Addr::UNSPECIFIED, port)).into())?;
        Ok(s.into())
    };
    bind(port).or_else(|e| {
        tracing::warn!("port Govee {port} indisponible ({e}) : ampoules commandées sans retour d'état");
        bind(0)
    })
}

fn receive(socket: UdpSocket, tx: Sender<Event>) {
    let mut buf = [0u8; 2048];
    loop {
        match socket.recv_from(&mut buf) {
            Ok((n, SocketAddr::V4(from))) => {
                if tx.send(Event::Packet(*from.ip(), buf[..n].to_vec())).is_err() {
                    return;
                }
            }
            Ok(_) => {}
            // Windows signale ici les envois refusés par une ampoule éteinte : sans gravité.
            Err(_) => thread::sleep(Duration::from_millis(50)),
        }
    }
}

fn send_scan(socket: &UdpSocket, port: u16) {
    let to = SocketAddrV4::new(SCAN_ADDR, port);
    let text = Msg::Scan.encode();
    let interfaces = if_addrs::get_if_addrs().unwrap_or_default();
    for ip in interfaces.iter().filter_map(|i| match i.ip() {
        std::net::IpAddr::V4(ip) if !ip.is_loopback() => Some(ip),
        _ => None,
    }) {
        // Une découverte par carte réseau, doublée comme les commandes.
        if SockRef::from(socket).set_multicast_if_v4(&ip).is_ok() {
            for _ in 0..2 {
                if let Err(e) = socket.send_to(text.as_bytes(), to) {
                    tracing::debug!("scan Govee depuis {ip} : {e}");
                }
            }
        }
    }
}

fn run(
    ports: Ports,
    mut lights: Vec<GoveeLight>,
    rx: Receiver<Event>,
    packets: Sender<Event>,
    mut seen: impl FnMut(SeenLight),
    mut listen: impl FnMut(Listen),
) {
    // Sans ampoule ni recherche demandée : aucun port ouvert, rien sur le réseau.
    while lights.is_empty() {
        match rx.recv() {
            Ok(Event::Lights(l)) => lights = l,
            Ok(Event::Scan) => break,
            Ok(_) => {}
            Err(_) => return,
        }
    }
    let socket = match open_socket(ports.listen) {
        Ok(s) => s,
        Err(e) => {
            tracing::error!("Govee indisponible : {e}");
            return;
        }
    };
    match socket.try_clone() {
        Ok(s) => {
            let _ = thread::Builder::new()
                .name("angband-govee-rx".into())
                .spawn(move || receive(s, packets));
        }
        Err(e) => tracing::warn!("réponses Govee indisponibles : {e}"),
    }
    let mut fleet = Fleet::new(lights, Instant::now());
    send_scan(&socket, ports.scan);
    let mut last_scan = Instant::now();
    let mut listening = Listen::default();
    loop {
        let now = Instant::now();
        for (ip, msg) in fleet.tick(now) {
            if let Err(e) = socket.send_to(msg.encode().as_bytes(), (ip, ports.command)) {
                tracing::debug!("envoi Govee à {ip} : {e}");
            }
        }
        if fleet.listening() != listening {
            listening = fleet.listening();
            listen(listening);
        }
        if fleet.wants_scan() && now.duration_since(last_scan) >= RESCAN {
            last_scan = now;
            send_scan(&socket, ports.scan);
        }
        let first = match rx.recv_timeout(fleet.next_deadline(now).saturating_duration_since(now)) {
            Ok(e) => e,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        // Toute la file d'un coup : seules les dernières valeurs partiront.
        for event in std::iter::once(first).chain(rx.try_iter()) {
            let now = Instant::now();
            match event {
                Event::Lights(l) => fleet.set_lights(l, now),
                Event::Command(c) => fleet.command(&c, now),
                Event::Heard(levels) => fleet.hear(levels, now),
                Event::Identify => fleet.identify(now),
                Event::Scan => {
                    last_scan = now;
                    send_scan(&socket, ports.scan);
                }
                Event::Packet(from, bytes) => match protocol::decode(&bytes) {
                    Some(Reply::Seen(light)) => seen(light),
                    Some(Reply::Status(look)) => fleet.status(from, look, now),
                    None => {}
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use angband_core::config::Rgb;
    use angband_core::govee::{GoveeAct, GoveeConfig, GoveeOp, Look, Scene, SceneEntry, ALL_LIGHTS};
    use angband_core::sound::{SoundLook, SoundSource};
    use serde_json::{json, Value};
    use std::sync::{Arc, Mutex};

    const WAIT: Duration = Duration::from_secs(5);

    /// Ampoule simulée sur la boucle locale : elle garde son état et répond à `devStatus`.
    struct Bulb {
        state: Arc<Mutex<Look>>,
        port: u16,
    }

    impl Bulb {
        fn start(state: Look) -> Self {
            let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
            let port = socket.local_addr().unwrap().port();
            let state = Arc::new(Mutex::new(state));
            let shared = state.clone();
            thread::spawn(move || {
                let mut buf = [0u8; 512];
                loop {
                    // Windows signale ici un client déjà parti.
                    let Ok((n, from)) = socket.recv_from(&mut buf) else {
                        continue;
                    };
                    let v: Value = serde_json::from_slice(&buf[..n]).unwrap();
                    let data = &v["msg"]["data"];
                    let mut look = shared.lock().unwrap();
                    match v["msg"]["cmd"].as_str().unwrap() {
                        "turn" => look.on = Some(data["value"] == 1),
                        "brightness" => look.brightness = Some(data["value"].as_u64().unwrap() as u8),
                        "colorwc" => {
                            assert_eq!(data["colorTemInKelvin"], 0);
                            let c = |k: &str| data["color"][k].as_u64().unwrap() as u8;
                            look.color = Some(Rgb(c("r"), c("g"), c("b")));
                        }
                        "devStatus" => {
                            let Rgb(r, g, b) = look.color.unwrap();
                            let status = json!({"msg": {"cmd": "devStatus", "data": {
                                "onOff": u8::from(look.on.unwrap()),
                                "brightness": look.brightness,
                                "color": {"r": r, "g": g, "b": b},
                                "colorTemInKelvin": 0,
                            }}});
                            // La recherche part en multicast et n'atteint pas la boucle locale. La
                            // réponse d'annonce est donc envoyée ici, juste après l'état : la voir
                            // arriver prouve que le service a déjà traité cet état.
                            let hello = json!({"msg": {"cmd": "scan", "data": {
                                "ip": "127.0.0.1", "device": "AA:BB", "sku": "H6008",
                            }}});
                            for m in [status, hello] {
                                let _ = socket.send_to(m.to_string().as_bytes(), from);
                            }
                        }
                        other => panic!("commande inattendue : {other}"),
                    }
                }
            });
            Self { state, port }
        }

        fn wait_for(&self, expected: &Look) {
            let limit = Instant::now() + WAIT;
            while *self.state.lock().unwrap() != *expected {
                assert!(
                    Instant::now() < limit,
                    "{:?} au lieu de {expected:?}",
                    self.state.lock().unwrap()
                );
                thread::sleep(Duration::from_millis(5));
            }
        }
    }

    /// Service relié à l'ampoule, dont il connaît déjà l'état, et ce qu'elle a annoncé.
    fn linked(bulb: &Bulb, listen: impl FnMut(Listen) + Send + 'static) -> (Govee, GoveeConfig, SeenLight) {
        let ports = Ports {
            scan: 9,
            listen: 0,
            command: bulb.port,
        };
        let config = GoveeConfig {
            lights: vec![GoveeLight {
                id: "AA:BB".into(),
                name: "Salon".into(),
                ip: Some("127.0.0.1".into()),
                sku: String::new(),
            }],
            ..GoveeConfig::default()
        };
        let (tx, rx) = crossbeam_channel::unbounded();
        let govee = Govee::start_on(
            ports,
            config.lights.clone(),
            move |l| {
                let _ = tx.send(l);
            },
            listen,
        );
        let seen = rx.recv_timeout(WAIT).expect("aucune réponse de l'ampoule");
        (govee, config, seen)
    }

    /// Même chemin qu'un bouton : l'action de la config devient des commandes.
    fn press(govee: &Govee, config: &mut GoveeConfig, op: GoveeOp) {
        for cmd in config.plan(ALL_LIGHTS, &op).unwrap() {
            govee.send(cmd);
        }
    }

    fn look(on: bool, brightness: u8, color: Rgb) -> Look {
        Look {
            on: Some(on),
            brightness: Some(brightness),
            color: Some(color),
            kelvin: None,
        }
    }

    const WHITE: Rgb = Rgb(255, 255, 255);

    #[test]
    fn buttons_turn_a_bulb_on_and_off_and_color_it() {
        let bulb = Bulb::start(look(false, 70, WHITE));
        let (govee, mut config, _) = linked(&bulb, |_| {});
        press(&govee, &mut config, GoveeOp::On);
        bulb.wait_for(&look(true, 70, WHITE));
        let orange = Rgb(255, 128, 0);
        press(&govee, &mut config, GoveeOp::Color { color: orange });
        bulb.wait_for(&look(true, 70, orange));
        press(&govee, &mut config, GoveeOp::Off);
        bulb.wait_for(&look(false, 70, orange));
    }

    #[test]
    fn brightness_step_starts_from_the_reported_brightness() {
        let bulb = Bulb::start(look(true, 30, WHITE));
        let (govee, mut config, _) = linked(&bulb, |_| {});
        press(&govee, &mut config, GoveeOp::Brightness { delta: 15 });
        bulb.wait_for(&look(true, 45, WHITE));
    }

    /// Sans état reçu, l'ampoule serait supposée allumée et resterait éteinte.
    #[test]
    fn toggle_turns_on_a_bulb_that_reported_being_off() {
        let bulb = Bulb::start(look(false, 70, WHITE));
        let (govee, mut config, _) = linked(&bulb, |_| {});
        press(&govee, &mut config, GoveeOp::Toggle);
        bulb.wait_for(&look(true, 70, WHITE));
    }

    #[test]
    fn sound_scene_asks_to_listen_and_follows_the_levels() {
        let bulb = Bulb::start(look(true, 70, WHITE));
        let (tx, rx) = crossbeam_channel::unbounded();
        let (govee, mut config, _) = linked(&bulb, move |l| {
            let _ = tx.send(l);
        });
        let sound = SoundLook {
            source: SoundSource::Pc,
            loud: SoundLook::default().calm,
            speed: 100,
            ..SoundLook::default()
        };
        config.scenes.push(Scene {
            name: "Son".into(),
            entries: vec![SceneEntry {
                target: ALL_LIGHTS.into(),
                look: Look::default(),
                sound: Some(sound.clone()),
            }],
        });
        press(&govee, &mut config, GoveeOp::SceneNext);
        assert_eq!(rx.recv_timeout(WAIT), Ok(Listen { pc: true, room: false }));
        bulb.wait_for(&look(true, sound.min, sound.calm));
        let playing = govee.clone();
        let (stop, stopped) = crossbeam_channel::bounded::<()>(0);
        let player = thread::spawn(move || {
            while stopped.recv_timeout(Duration::from_millis(50)) == Err(RecvTimeoutError::Timeout) {
                playing.hear(Levels {
                    pc: Some(0.5),
                    room: None,
                });
            }
        });
        bulb.wait_for(&look(true, sound.max, sound.calm));
        drop(stop);
        player.join().unwrap();
        press(&govee, &mut config, GoveeOp::Color { color: WHITE });
        assert_eq!(rx.recv_timeout(WAIT), Ok(Listen::default()));
    }

    #[test]
    fn discovery_reply_gives_identifier_address_and_model() {
        let bulb = Bulb::start(look(true, 70, WHITE));
        let (_govee, _, seen) = linked(&bulb, |_| {});
        assert_eq!(
            seen,
            SeenLight {
                id: "AA:BB".into(),
                ip: "127.0.0.1".into(),
                sku: "H6008".into(),
            }
        );
    }

    /// Une fausse ampoule sur la boucle locale reçoit la dernière valeur du slider, deux fois.
    #[test]
    fn slider_burst_reaches_a_lamp_over_udp() {
        let lamp = UdpSocket::bind("127.0.0.1:0").unwrap();
        lamp.set_read_timeout(Some(Duration::from_millis(600))).unwrap();
        let ports = Ports {
            scan: 9,
            listen: 0,
            command: lamp.local_addr().unwrap().port(),
        };
        let light = GoveeLight {
            id: "A".into(),
            name: "test".into(),
            ip: Some("127.0.0.1".into()),
            sku: String::new(),
        };
        let g = Govee::start_on(ports, vec![light], |_| {}, |_| {});
        for b in 1..=80u8 {
            g.send(GoveeCommand {
                ids: vec!["A".into()],
                act: GoveeAct::Set(Look::from_level(f32::from(b) / 100.0)),
            });
        }
        let mut got = Vec::new();
        let mut buf = [0u8; 512];
        while let Ok(n) = lamp.recv(&mut buf) {
            got.push(String::from_utf8_lossy(&buf[..n]).into_owned());
        }
        let last = Msg::Brightness(80).encode();
        assert_eq!(got.iter().filter(|m| **m == last).count(), 2, "{got:?}");
        assert!(got.contains(&Msg::Turn(true).encode()));
        assert!(got.len() < 20, "débit non limité : {} paquets", got.len());
    }
}
