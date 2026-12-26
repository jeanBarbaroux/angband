//! Serveur WebSocket local pour l'extension Firefox (volume par site).
//!
//! Angband détient l'état voulu de chaque site et l'envoie en entier à chaque connexion. Seules les
//! extensions Firefox qui présentent le jeton sont acceptées.

use std::collections::BTreeMap;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use angband_core::backend::{BackendError, BackendResult};
use angband_core::config::{BrowserSettings, MuteMode};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};
use serde::Serialize;
use serde_json::{json, Value};
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::http::StatusCode;
use tungstenite::protocol::Role;
use tungstenite::{Message, WebSocket};

const HELLO_TIMEOUT: Duration = Duration::from_secs(5);
/// Garde éveillée la page d'arrière-plan de l'extension (Firefox l'arrête après 30 s).
const PING: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
struct SiteState {
    volume: Option<f32>,
    muted: bool,
}

/// Ce que montre l'onglet Navigateur.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct BrowserStatus {
    pub connected: bool,
    pub playing: Vec<String>,
}

struct Client {
    id: u64,
    tx: Sender<String>,
    playing: Vec<String>,
}

#[derive(Default)]
struct State {
    sites: BTreeMap<String, SiteState>,
    clients: Vec<Client>,
    next_id: u64,
}

type OnChange = Arc<dyn Fn(BrowserStatus) + Send + Sync>;

#[derive(Clone)]
pub struct Browser {
    state: Arc<Mutex<State>>,
}

/// `https://www.YouTube.com/watch` → `youtube.com`.
pub fn normalize_site(site: &str) -> String {
    let s = site.trim().to_lowercase();
    let s = s.split_once("://").map_or(s.as_str(), |(_, rest)| rest);
    let host = s.split(['/', '?', '#', ':']).next().unwrap_or_default();
    host.strip_prefix("www.").unwrap_or(host).trim_matches('.').to_owned()
}

impl Browser {
    pub fn start(settings: &BrowserSettings, on_change: impl Fn(BrowserStatus) + Send + Sync + 'static) -> Self {
        let browser = Self { state: Arc::default() };
        match TcpListener::bind((Ipv4Addr::LOCALHOST, settings.port)) {
            Ok(l) => browser.serve(l, settings.token.clone(), Arc::new(on_change)),
            Err(e) => tracing::error!("extension Firefox : port {} indisponible : {e}", settings.port),
        }
        browser
    }

    fn serve(&self, listener: TcpListener, token: String, on_change: OnChange) {
        let state = self.state.clone();
        thread::Builder::new()
            .name("angband-browser".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    let (state, token, on_change) = (state.clone(), token.clone(), on_change.clone());
                    let _ = thread::Builder::new()
                        .name("angband-browser-client".into())
                        .spawn(move || {
                            if let Err(e) = client(stream, &state, &token, &on_change) {
                                tracing::info!("extension Firefox : {e}");
                            }
                        });
                }
            })
            .expect("thread navigateur");
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    pub fn status(&self) -> BrowserStatus {
        status(&self.lock())
    }

    pub fn set_volume(&self, site: &str, level: f32) -> BackendResult {
        self.update(site, |s| s.volume = Some(level.clamp(0.0, 1.0)))
    }

    pub fn mute(&self, site: &str, mode: MuteMode) -> BackendResult {
        self.update(site, |s| {
            s.muted = match mode {
                MuteMode::Mute => true,
                MuteMode::Unmute => false,
                MuteMode::Toggle => !s.muted,
            }
        })
    }

    pub fn muted(&self, site: &str) -> bool {
        self.lock().sites.get(&normalize_site(site)).is_some_and(|s| s.muted)
    }

    /// L'état est retenu même sans navigateur : il sera appliqué à sa connexion.
    fn update(&self, site: &str, f: impl FnOnce(&mut SiteState)) -> BackendResult {
        let site = normalize_site(site);
        if site.is_empty() {
            return Err(BackendError::TargetNotFound("site vide".into()));
        }
        let mut state = self.lock();
        let entry = state.sites.entry(site.clone()).or_default();
        f(entry);
        let msg = json!({"type": "site", "site": site, "volume": entry.volume, "muted": entry.muted}).to_string();
        if state.clients.is_empty() {
            return Err(BackendError::TargetNotFound("extension Firefox non connectée".into()));
        }
        for c in &state.clients {
            let _ = c.tx.send(msg.clone());
        }
        Ok(())
    }
}

fn status(state: &State) -> BrowserStatus {
    let mut playing: Vec<String> = state.clients.iter().flat_map(|c| c.playing.clone()).collect();
    playing.sort();
    playing.dedup();
    BrowserStatus {
        connected: !state.clients.is_empty(),
        playing,
    }
}

#[allow(clippy::result_large_err)] // signature imposée par tungstenite
fn check_origin(req: &Request, resp: Response) -> Result<Response, ErrorResponse> {
    let origin = req.headers().get("origin").and_then(|o| o.to_str().ok());
    if origin.is_some_and(|o| o.starts_with("moz-extension://")) {
        return Ok(resp);
    }
    let mut refused = ErrorResponse::new(None);
    *refused.status_mut() = StatusCode::FORBIDDEN;
    Err(refused)
}

fn same_token(a: &str, b: &str) -> bool {
    !b.is_empty() && a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn client(stream: TcpStream, state: &Mutex<State>, token: &str, on_change: &OnChange) -> Result<(), String> {
    let text = |e: &dyn std::fmt::Display| e.to_string();
    let _ = stream.set_nodelay(true);
    stream.set_read_timeout(Some(HELLO_TIMEOUT)).map_err(|e| text(&e))?;
    let write_half = stream.try_clone().map_err(|e| text(&e))?;
    let mut ws = tungstenite::accept_hdr(stream, check_origin).map_err(|e| text(&e))?;

    let hello = match ws.read().map_err(|e| text(&e))? {
        Message::Text(t) => serde_json::from_str::<Value>(&t).unwrap_or_default(),
        _ => Value::Null,
    };
    if hello["type"] != "hello" || !same_token(hello["token"].as_str().unwrap_or_default(), token) {
        let _ = ws.send(Message::text(json!({"type": "error", "reason": "token"}).to_string()));
        let _ = ws.close(None);
        let _ = ws.flush();
        return Err("jeton refusé".into());
    }
    ws.get_mut().set_read_timeout(None).map_err(|e| text(&e))?;

    let (tx, rx) = crossbeam_channel::unbounded();
    let id = {
        let mut s = state.lock().unwrap();
        s.next_id += 1;
        let id = s.next_id;
        let _ = tx.send(json!({"type": "state", "sites": s.sites}).to_string());
        s.clients.push(Client {
            id,
            tx,
            playing: vec![],
        });
        id
    };
    tracing::info!("extension Firefox connectée");
    let notify = || on_change(status(&state.lock().unwrap()));
    notify();
    // Lecture et écriture sur deux threads : aucune attente active.
    let writer = thread::Builder::new()
        .name("angband-browser-tx".into())
        .spawn(move || write_loop(WebSocket::from_raw_socket(write_half, Role::Server, None), rx));

    let end = loop {
        match ws.read() {
            Ok(Message::Text(t)) => {
                let v: Value = serde_json::from_str(&t).unwrap_or_default();
                if v["type"] == "playing" {
                    let sites = v["sites"].as_array().cloned().unwrap_or_default();
                    let playing = sites.iter().filter_map(Value::as_str).map(normalize_site).collect();
                    if let Some(c) = state.lock().unwrap().clients.iter_mut().find(|c| c.id == id) {
                        c.playing = playing;
                    }
                    notify();
                }
            }
            Ok(Message::Close(_)) => break Ok(()),
            Ok(_) => {}
            Err(tungstenite::Error::ConnectionClosed) => break Ok(()),
            Err(e) => break Err(e.to_string()),
        }
    };
    // Retirer le client ferme sa file, donc son thread d'écriture.
    state.lock().unwrap().clients.retain(|c| c.id != id);
    if let Ok(w) = writer {
        let _ = w.join();
    }
    notify();
    end
}

fn write_loop(mut ws: WebSocket<TcpStream>, rx: Receiver<String>) {
    loop {
        let msg = match rx.recv_timeout(PING) {
            Ok(m) => m,
            Err(RecvTimeoutError::Timeout) => json!({"type": "ping"}).to_string(),
            Err(RecvTimeoutError::Disconnected) => return,
        };
        if ws.send(Message::text(msg)).is_err() {
            // Débloque la lecture, qui fera le ménage.
            let _ = ws.get_mut().shutdown(std::net::Shutdown::Both);
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tungstenite::client::IntoClientRequest;

    type Ws = WebSocket<TcpStream>;

    fn start() -> (Browser, u16, Receiver<BrowserStatus>) {
        let b = Browser { state: Arc::default() };
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let (tx, rx) = crossbeam_channel::unbounded();
        b.serve(
            l,
            "jeton".into(),
            Arc::new(move |s| {
                let _ = tx.send(s);
            }),
        );
        (b, port, rx)
    }

    fn open(port: u16, origin: &str) -> Option<Ws> {
        let mut req = format!("ws://127.0.0.1:{port}/").into_client_request().unwrap();
        req.headers_mut().insert("origin", origin.parse().unwrap());
        let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(HELLO_TIMEOUT)).unwrap();
        tungstenite::client(req, s).ok().map(|(ws, _)| ws)
    }

    fn say(ws: &mut Ws, v: Value) {
        ws.send(Message::text(v.to_string())).unwrap();
    }

    fn hear(ws: &mut Ws) -> Value {
        serde_json::from_str(ws.read().unwrap().to_text().unwrap()).unwrap()
    }

    #[test]
    fn sites_are_normalized() {
        assert_eq!(normalize_site(" https://www.YouTube.com/watch?v=1 "), "youtube.com");
        assert_eq!(normalize_site("music.youtube.com"), "music.youtube.com");
        assert_eq!(normalize_site("localhost:8080"), "localhost");
    }

    #[test]
    fn web_pages_and_bad_tokens_are_refused() {
        let (_b, port, _) = start();
        assert!(open(port, "https://exemple.fr").is_none());
        let mut ws = open(port, "moz-extension://abc").unwrap();
        say(&mut ws, json!({"type":"hello","token":"faux!"}));
        assert_eq!(hear(&mut ws)["type"], "error");
    }

    #[test]
    fn empty_token_never_matches() {
        assert!(!same_token("", ""));
    }

    #[test]
    fn state_is_sent_on_connection_then_updated() {
        let (b, port, events) = start();
        assert!(b.set_volume("www.youtube.com", 0.25).is_err(), "pas encore connecté");
        let mut ws = open(port, "moz-extension://abc").unwrap();
        say(&mut ws, json!({"type":"hello","token":"jeton"}));
        let state = hear(&mut ws);
        assert_eq!(state["type"], "state");
        assert_eq!(state["sites"]["youtube.com"]["volume"], 0.25);

        b.mute("youtube.com", MuteMode::Toggle).unwrap();
        let m = hear(&mut ws);
        assert_eq!((&m["site"], &m["muted"]), (&json!("youtube.com"), &json!(true)));
        assert!(b.muted("www.youtube.com") && !b.muted("deezer.com"));

        assert!(events.recv_timeout(HELLO_TIMEOUT).unwrap().connected);
        say(
            &mut ws,
            json!({"type":"playing","sites":["www.youtube.com","deezer.com"]}),
        );
        assert_eq!(
            events.recv_timeout(HELLO_TIMEOUT).unwrap().playing,
            ["deezer.com", "youtube.com"]
        );
        drop(ws);
        assert_eq!(events.recv_timeout(HELLO_TIMEOUT).unwrap(), BrowserStatus::default());
    }
}
