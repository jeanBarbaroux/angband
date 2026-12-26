//! Client OBS WebSocket 5 (intégré à OBS depuis la version 28).

use std::cmp::Reverse;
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
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tungstenite::{Message, WebSocket};

const TIMEOUT: Duration = Duration::from_secs(2);
const RETRY: Duration = Duration::from_secs(10);
/// Attente maximale des listes : deux requêtes, chacune bornée par `TIMEOUT`.
const LISTS_TIMEOUT: Duration = Duration::from_secs(5);
/// Bit de `inputKindCaps` des sources qui ont du son (`OBS_SOURCE_AUDIO`).
const AUDIO: u64 = 2;

const DISABLED: u8 = 0;
const WAITING: u8 = 1;
const CONNECTED: u8 = 2;

#[derive(Debug, Clone, PartialEq)]
pub enum ObsCommand {
    Volume { source: String, level: f32 },
    Scene(String),
    Mute { source: String, mode: MuteMode },
}

/// Noms à proposer dans les réglages.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ObsLists {
    /// Dans l'ordre d'OBS, de haut en bas.
    pub scenes: Vec<String>,
    /// Sources qui ont du son, par ordre alphabétique.
    pub sources: Vec<String>,
}

enum Event {
    Settings(ObsSettings),
    Command(ObsCommand),
    /// Abandonner l'émetteur vaut « non connecté ».
    Lists(Sender<ObsLists>),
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

    fn ready(&self) -> BackendResult {
        match self.status.load(Ordering::Relaxed) {
            DISABLED => Err(BackendError::Disabled("OBS")),
            WAITING => Err(not_connected()),
            _ => Ok(()),
        }
    }

    pub fn send(&self, cmd: ObsCommand) -> BackendResult {
        self.ready()?;
        let _ = self.tx.send(Event::Command(cmd));
        Ok(())
    }

    /// Demande les scènes et les sources à OBS. Bloque jusqu'à la réponse, 5 secondes au plus.
    pub fn lists(&self) -> Result<ObsLists, BackendError> {
        self.ready()?;
        let (tx, rx) = crossbeam_channel::bounded(1);
        let _ = self.tx.send(Event::Lists(tx));
        rx.recv_timeout(LISTS_TIMEOUT).map_err(|_| not_connected())
    }
}

fn not_connected() -> BackendError {
    BackendError::TargetNotFound("OBS non connecté".into())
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
        let mut asked = Vec::new();
        for event in first.into_iter().chain(rx.try_iter()) {
            match event {
                Event::Command(c) => commands.push(c),
                Event::Lists(reply) => asked.push(reply),
                Event::Settings(s) => {
                    settings = s;
                    socket = None;
                    retry_at = Instant::now();
                }
            }
        }
        let Some(s) = socket.as_mut() else { continue };
        // Les commandes d'abord : un slider n'attend pas les listes.
        let result = coalesce(commands)
            .iter()
            .try_for_each(|c| {
                let (kind, data) = body(c);
                request(s, &mut next_id, kind, data).map(|_| ())
            })
            .and_then(|()| {
                if !asked.is_empty() {
                    let lists = fetch_lists(s, &mut next_id)?;
                    for reply in asked {
                        let _ = reply.send(lists.clone());
                    }
                }
                // Répond aux pings et remarque la fermeture d'OBS.
                pump(s)
            });
        if let Err(e) = result {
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

/// Une liste refusée par OBS reste vide.
fn fetch_lists(s: &mut Socket, next_id: &mut u64) -> Result<ObsLists, String> {
    let scenes = request(s, next_id, "GetSceneList", json!({}))?;
    let inputs = request(s, next_id, "GetInputList", json!({}))?;
    Ok(ObsLists {
        scenes: scenes.as_ref().map(scene_names).unwrap_or_default(),
        sources: inputs.as_ref().map(audio_sources).unwrap_or_default(),
    })
}

fn names<'a>(items: impl IntoIterator<Item = &'a Value>, key: &str) -> Vec<String> {
    items
        .into_iter()
        .filter_map(|i| i[key].as_str().map(str::to_owned))
        .collect()
}

/// OBS envoie la scène du bas en premier et numérote depuis le bas.
fn scene_names(data: &Value) -> Vec<String> {
    let mut scenes: Vec<&Value> = data["scenes"].as_array().into_iter().flatten().collect();
    scenes.sort_by_key(|s| Reverse(s["sceneIndex"].as_u64()));
    names(scenes, "sceneName")
}

/// Avant obs-websocket 5.6, OBS ne dit pas quelles sources ont du son : toutes sont gardées.
fn audio_sources(data: &Value) -> Vec<String> {
    let inputs = data["inputs"].as_array().into_iter().flatten();
    let mut out = names(
        inputs.filter(|i| i["inputKindCaps"].as_u64().is_none_or(|caps| caps & AUDIO != 0)),
        "inputName",
    );
    out.sort_by_cached_key(|n| n.to_lowercase());
    out
}

/// Données de la réponse, ou `None` si OBS a refusé.
fn request(s: &mut Socket, next_id: &mut u64, kind: &str, data: Value) -> Result<Option<Value>, String> {
    *next_id += 1;
    let id = next_id.to_string();
    send(
        s,
        json!({"op": 6, "d": {"requestType": kind, "requestId": id, "requestData": data}}),
    )?;
    loop {
        let mut r = read_op(s, 7)?;
        if r["requestId"] != id.as_str() {
            continue;
        }
        if r["requestStatus"]["result"] != true {
            // Source ou scène inconnue : la connexion, elle, reste bonne.
            tracing::warn!("OBS a refusé {kind} : {}", r["requestStatus"]["comment"]);
            return Ok(None);
        }
        return Ok(Some(r["responseData"].take()));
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

    enum Answer {
        Data(Value),
        Refuse,
        HangUp,
    }

    /// Faux OBS : exige le mot de passe, note les requêtes reçues et y répond avec `answer`.
    fn fake_obs(listener: TcpListener, seen: Sender<Value>, answer: fn(&str) -> Answer) {
        let (stream, _) = listener.accept().unwrap();
        let mut ws = tungstenite::accept(stream).unwrap();
        let hello = json!({"op":0,"d":{"rpcVersion":1,"authentication":{"salt":"s","challenge":"c"}}});
        ws.send(Message::text(hello.to_string())).unwrap();
        while let Ok(m) = ws.read() {
            let Message::Text(t) = m else { continue };
            let v: Value = serde_json::from_str(&t).unwrap();
            let reply = match v["op"].as_u64() {
                Some(1) => {
                    assert_eq!(v["d"]["authentication"], auth("secret", "s", "c"));
                    json!({"op":2,"d":{"negotiatedRpcVersion":1}})
                }
                _ => {
                    let id = v["d"]["requestId"].clone();
                    let (status, data) = match answer(v["d"]["requestType"].as_str().unwrap()) {
                        Answer::Data(d) => (json!({"result":true,"code":100}), d),
                        Answer::Refuse => (json!({"result":false,"code":204,"comment":"non"}), Value::Null),
                        Answer::HangUp => return,
                    };
                    json!({"op":7,"d":{"requestId":id,"requestStatus":status,"responseData":data}})
                }
            };
            let _ = seen.send(v["d"].clone());
            ws.send(Message::text(reply.to_string())).unwrap();
        }
    }

    fn settings(port: u16) -> ObsSettings {
        ObsSettings {
            enabled: true,
            address: "127.0.0.1".into(),
            port,
            password: Some("secret".into()),
        }
    }

    /// Client connecté à un faux OBS, et les requêtes que celui-ci reçoit.
    fn connected(answer: fn(&str) -> Answer) -> (Obs, Receiver<Value>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = crossbeam_channel::unbounded();
        thread::spawn(move || fake_obs(listener, tx, answer));
        let obs = Obs::start(settings(port));
        let limit = Instant::now() + Duration::from_secs(5);
        while !obs.connected() {
            assert!(Instant::now() < limit, "pas de connexion");
            thread::sleep(Duration::from_millis(5));
        }
        rx.recv_timeout(TIMEOUT).unwrap(); // identification
        (obs, rx)
    }

    fn scenes() -> Answer {
        Answer::Data(json!({"scenes": [
            {"sceneIndex": 0, "sceneName": "Fin"},
            {"sceneIndex": 1, "sceneName": "Jeu"},
            {"sceneIndex": 2, "sceneName": "Accueil"},
        ]}))
    }

    fn inputs() -> Answer {
        Answer::Data(json!({"inputs": [
            {"inputName": "micro", "inputKindCaps": 2},
            {"inputName": "Logo", "inputKindCaps": 1},
            {"inputName": "Vidéo", "inputKindCaps": 3},
            {"inputName": "Bureau", "inputKindCaps": 130},
            {"inputName": "Ancien OBS"},
        ]}))
    }

    #[test]
    fn authenticates_and_sends_requests() {
        let (obs, rx) = connected(|_| Answer::Data(Value::Null));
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
        assert_eq!(obs.lists(), Err(BackendError::Disabled("OBS")));
    }

    #[test]
    fn lists_scenes_top_first_and_audio_sources_sorted() {
        let (obs, _rx) = connected(|kind| if kind == "GetSceneList" { scenes() } else { inputs() });
        assert_eq!(
            obs.lists(),
            Ok(ObsLists {
                scenes: ["Accueil", "Jeu", "Fin"].map(str::to_owned).into(),
                sources: ["Ancien OBS", "Bureau", "micro", "Vidéo"].map(str::to_owned).into(),
            })
        );
    }

    #[test]
    fn scenes_without_index_keep_their_order() {
        let data = json!({"scenes": [{"sceneName": "b"}, {"sceneName": "a"}]});
        assert_eq!(scene_names(&data), ["b", "a"]);
    }

    #[test]
    fn a_refused_list_is_empty_and_the_connection_stays() {
        let (obs, rx) = connected(|kind| match kind {
            "GetSceneList" => Answer::Refuse,
            "GetInputList" => inputs(),
            _ => Answer::Data(Value::Null),
        });
        let lists = obs.lists().unwrap();
        assert!(lists.scenes.is_empty());
        assert_eq!(lists.sources.len(), 4);
        obs.send(ObsCommand::Scene("Jeu".into())).unwrap();
        let kinds: Vec<Value> = (0..3)
            .map(|_| rx.recv_timeout(TIMEOUT).unwrap()["requestType"].clone())
            .collect();
        assert_eq!(kinds, ["GetSceneList", "GetInputList", "SetCurrentProgramScene"]);
    }

    #[test]
    fn losing_obs_during_the_lists_is_an_error_not_a_hang() {
        let (obs, _rx) = connected(|kind| {
            if kind == "GetSceneList" {
                scenes()
            } else {
                Answer::HangUp
            }
        });
        let start = Instant::now();
        assert_eq!(obs.lists(), Err(not_connected()));
        assert!(start.elapsed() < LISTS_TIMEOUT, "{:?}", start.elapsed());
    }

    #[test]
    fn lists_without_obs_say_not_connected() {
        // Port libre au moment du test : personne n'y répond.
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert_eq!(Obs::start(settings(port)).lists(), Err(not_connected()));
    }
}
