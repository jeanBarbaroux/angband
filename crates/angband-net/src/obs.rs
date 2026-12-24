//! Client OBS WebSocket 5 (intégré à OBS depuis la version 28).

use std::io;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use angband_core::backend::{BackendError, BackendResult};
use angband_core::config::{MuteMode, ObsSettings};
use base64::prelude::{Engine as _, BASE64_STANDARD};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tungstenite::{Message, WebSocket};

const TIMEOUT: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_secs(10);

const DISABLED: u8 = 0;
const WAITING: u8 = 1;
const CONNECTED: u8 = 2;

#[derive(Debug, Clone, PartialEq)]
pub enum ObsCommand {
    Volume { source: String, level: f32 },
    Scene(String),
    Mute { source: String, mode: MuteMode },
}

enum Event {
    Settings(ObsSettings),
    Command(ObsCommand),
}

#[derive(Clone)]
pub struct Obs {
    tx: Sender<Event>,
    status: Arc<AtomicU8>,
}

impl Obs {
    pub fn start(settings: ObsSettings) -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        let status = Arc::new(AtomicU8::new(if settings.enabled { WAITING } else { DISABLED }));
        let shared = status.clone();
        thread::Builder::new()
            .name("angband-obs".into())
            .spawn(move || run(settings, rx, &shared))
            .expect("thread OBS");
        Self { tx, status }
    }

    pub fn configure(&self, settings: ObsSettings) {
        let _ = self.tx.send(Event::Settings(settings));
    }

    pub fn connected(&self) -> bool {
        self.status.load(Ordering::Relaxed) == CONNECTED
    }

    pub fn send(&self, cmd: ObsCommand) -> BackendResult {
        match self.status.load(Ordering::Relaxed) {
            DISABLED => Err(BackendError::Disabled("OBS")),
            WAITING => Err(BackendError::TargetNotFound("OBS non connecté".into())),
            _ => {
                let _ = self.tx.send(Event::Command(cmd));
                Ok(())
            }
        }
    }
}

type Socket = WebSocket<TcpStream>;

fn run(mut settings: ObsSettings, rx: Receiver<Event>, status: &AtomicU8) {
    let mut socket: Option<Socket> = None;
    let mut retry_at = Instant::now();
    let mut last_error = String::new();
    let mut next_id = 0u64;
    loop {
        if settings.enabled && socket.is_none() && Instant::now() >= retry_at {
            match connect(&settings) {
                Ok(s) => {
                    tracing::info!("OBS connecté");
                    last_error.clear();
                    socket = Some(s);
                }
                Err(e) => {
                    if e != last_error {
                        tracing::warn!("OBS : {e}");
                        last_error = e;
                    }
                    retry_at = Instant::now() + RETRY;
                }
            }
        }
        status.store(
            match (&socket, settings.enabled) {
                (_, false) => DISABLED,
                (None, true) => WAITING,
                (Some(_), true) => CONNECTED,
            },
            Ordering::Relaxed,
        );
        let first = if settings.enabled {
            match rx.recv_timeout(Duration::from_secs(1)) {
                Ok(e) => Some(e),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match rx.recv() {
                Ok(e) => Some(e),
                Err(_) => return,
            }
        };
        let mut commands = Vec::new();
        for event in first.into_iter().chain(rx.try_iter()) {
            match event {
                Event::Command(c) => commands.push(c),
                Event::Settings(s) => {
                    settings = s;
                    socket = None;
                    retry_at = Instant::now();
                }
            }
        }
        let Some(s) = socket.as_mut() else { continue };
        let mut result = Ok(());
        for c in coalesce(commands) {
            next_id += 1;
            result = request(s, &next_id.to_string(), &c);
            if result.is_err() {
                break;
            }
        }
        // Répond aux pings et remarque la fermeture d'OBS.
        if let Err(e) = result.and_then(|()| pump(s)) {
            tracing::info!("OBS déconnecté : {e}");
            socket = None;
            retry_at = Instant::now() + RETRY;
        }
    }
}

/// Ne garde que le dernier volume de chaque source.
fn coalesce(commands: Vec<ObsCommand>) -> Vec<ObsCommand> {
    let mut out: Vec<ObsCommand> = Vec::new();
    for c in commands {
        if let ObsCommand::Volume { source, .. } = &c {
            out.retain(|o| !matches!(o, ObsCommand::Volume { source: s, .. } if s == source));
        }
        out.push(c);
    }
    out
}

fn body(cmd: &ObsCommand) -> (&'static str, Value) {
    match cmd {
        ObsCommand::Volume { source, level } => (
            "SetInputVolume",
            json!({"inputName": source, "inputVolumeMul": level.clamp(0.0, 1.0)}),
        ),
        ObsCommand::Scene(scene) => ("SetCurrentProgramScene", json!({"sceneName": scene})),
        ObsCommand::Mute { source, mode } => match mode {
            MuteMode::Toggle => ("ToggleInputMute", json!({"inputName": source})),
            m => (
                "SetInputMute",
                json!({"inputName": source, "inputMuted": *m == MuteMode::Mute}),
            ),
        },
    }
}

/// Réponse au défi d'authentification d'OBS WebSocket 5.
fn auth(password: &str, salt: &str, challenge: &str) -> String {
    let hash = |text: String| BASE64_STANDARD.encode(Sha256::digest(text));
    hash(hash(format!("{password}{salt}")) + challenge)
}

fn connect(settings: &ObsSettings) -> Result<Socket, String> {
    let text = |e: &dyn std::fmt::Display| e.to_string();
    let addrs = (settings.address.as_str(), settings.port)
        .to_socket_addrs()
        .map_err(|e| text(&e))?;
    let mut last = "adresse introuvable".to_owned();
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, TIMEOUT) {
            Ok(stream) => {
                let _ = stream.set_nodelay(true);
                stream.set_read_timeout(Some(TIMEOUT)).map_err(|e| text(&e))?;
                stream.set_write_timeout(Some(TIMEOUT)).map_err(|e| text(&e))?;
                let url = format!("ws://{addr}/");
                let (mut s, _) = tungstenite::client(url, stream).map_err(|e| text(&e))?;
                identify(&mut s, settings.password.as_deref())?;
                return Ok(s);
            }
            Err(e) => last = e.to_string(),
        }
    }
    Err(last)
}

fn identify(s: &mut Socket, password: Option<&str>) -> Result<(), String> {
    let hello = read_op(s, 0)?;
    let mut data = json!({"rpcVersion": 1, "eventSubscriptions": 0});
    if let Some(a) = hello.get("authentication") {
        let part = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or_default();
        let password = password.ok_or("mot de passe requis")?;
        data["authentication"] = auth(password, part("salt"), part("challenge")).into();
    }
    send(s, json!({"op": 1, "d": data}))?;
    read_op(s, 2)
        .map(|_| ())
        .map_err(|e| format!("identification refusée ({e})"))
}

fn send(s: &mut Socket, v: Value) -> Result<(), String> {
    s.send(Message::text(v.to_string())).map_err(|e| e.to_string())
}

/// Lit jusqu'au message de type `op` et renvoie ses données.
fn read_op(s: &mut Socket, op: u64) -> Result<Value, String> {
    loop {
        match s.read().map_err(|e| e.to_string())? {
            Message::Text(t) => {
                let mut v: Value = serde_json::from_str(&t).map_err(|e| e.to_string())?;
                if v["op"].as_u64() == Some(op) {
                    return Ok(v["d"].take());
                }
            }
            Message::Close(frame) => {
                return Err(frame.map_or("connexion fermée".into(), |f| f.reason.to_string()));
            }
            _ => {}
        }
    }
}

fn request(s: &mut Socket, id: &str, cmd: &ObsCommand) -> Result<(), String> {
    let (kind, data) = body(cmd);
    send(
        s,
        json!({"op": 6, "d": {"requestType": kind, "requestId": id, "requestData": data}}),
    )?;
    loop {
        let r = read_op(s, 7)?;
        if r["requestId"] != id {
            continue;
        }
        if r["requestStatus"]["result"] != true {
            // Source ou scène inconnue : la connexion, elle, reste bonne.
            tracing::warn!("OBS a refusé {kind} : {}", r["requestStatus"]["comment"]);
        }
        return Ok(());
    }
}

/// Lit ce qui est arrivé sans attendre.
fn pump(s: &mut Socket) -> Result<(), String> {
    let wait = |s: &mut Socket, d| s.get_mut().set_read_timeout(Some(d)).map_err(|e| e.to_string());
    wait(s, Duration::from_millis(1))?;
    let r = loop {
        match s.read() {
            Ok(Message::Close(_)) => break Err("connexion fermée".to_owned()),
            Ok(_) => {}
            Err(tungstenite::Error::Io(e))
                if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) =>
            {
                break Ok(())
            }
            Err(e) => break Err(e.to_string()),
        }
    };
    wait(s, TIMEOUT)?;
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn volume(source: &str, level: f32) -> ObsCommand {
        ObsCommand::Volume {
            source: source.into(),
            level,
        }
    }

    #[test]
    fn keeps_only_the_last_volume_per_source() {
        let scene = ObsCommand::Scene("Jeu".into());
        assert_eq!(
            coalesce(vec![
                volume("a", 0.1),
                volume("b", 0.2),
                scene.clone(),
                volume("a", 0.3)
            ]),
            [volume("b", 0.2), scene, volume("a", 0.3)]
        );
    }

    /// Exemple calculé séparément selon la formule de la documentation d'obs-websocket.
    #[test]
    fn auth_string() {
        let secret = BASE64_STANDARD.encode(Sha256::digest("motdepassesel"));
        let expected = BASE64_STANDARD.encode(Sha256::digest(format!("{secret}défi")));
        assert_eq!(auth("motdepasse", "sel", "défi"), expected);
    }

    /// Faux OBS : exige le mot de passe, puis renvoie les requêtes reçues.
    fn fake_obs(listener: TcpListener, seen: Sender<Value>) {
        let (stream, _) = listener.accept().unwrap();
        let mut ws = tungstenite::accept(stream).unwrap();
        let hello = json!({"op":0,"d":{"rpcVersion":1,"authentication":{"salt":"s","challenge":"c"}}});
        ws.send(Message::text(hello.to_string())).unwrap();
        while let Ok(m) = ws.read() {
            let Message::Text(t) = m else { continue };
            let v: Value = serde_json::from_str(&t).unwrap();
            let answer = match v["op"].as_u64() {
                Some(1) => {
                    assert_eq!(v["d"]["authentication"], auth("secret", "s", "c"));
                    json!({"op":2,"d":{"negotiatedRpcVersion":1}})
                }
                _ => {
                    let id = v["d"]["requestId"].clone();
                    json!({"op":7,"d":{"requestId":id,"requestStatus":{"result":true,"code":100}}})
                }
            };
            let _ = seen.send(v["d"].clone());
            ws.send(Message::text(answer.to_string())).unwrap();
        }
    }

    #[test]
    fn authenticates_and_sends_requests() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = crossbeam_channel::unbounded();
        thread::spawn(move || fake_obs(listener, tx));
        let obs = Obs::start(ObsSettings {
            enabled: true,
            address: "127.0.0.1".into(),
            port,
            password: Some("secret".into()),
        });
        let limit = Instant::now() + Duration::from_secs(5);
        while !obs.connected() {
            assert!(Instant::now() < limit, "pas de connexion");
            thread::sleep(Duration::from_millis(5));
        }
        rx.recv_timeout(TIMEOUT).unwrap(); // identification
        obs.send(ObsCommand::Scene("Jeu".into())).unwrap();
        let r = rx.recv_timeout(TIMEOUT).unwrap();
        assert_eq!(r["requestType"], "SetCurrentProgramScene");
        assert_eq!(r["requestData"]["sceneName"], "Jeu");
        obs.send(ObsCommand::Mute {
            source: "Mic".into(),
            mode: MuteMode::Mute,
        })
        .unwrap();
        assert_eq!(rx.recv_timeout(TIMEOUT).unwrap()["requestData"]["inputMuted"], true);
    }

    #[test]
    fn disabled_is_reported() {
        let obs = Obs::start(ObsSettings::default());
        assert_eq!(
            obs.send(ObsCommand::Scene("x".into())),
            Err(BackendError::Disabled("OBS"))
        );
    }
}
