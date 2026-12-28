//! Fenêtre de réglages : ouverture, événements et commandes appelées par l'interface.

use std::collections::BTreeMap;
use std::path::Path;
use std::thread;

use angband_core::backend::BackendError;
use angband_core::config::{Config, ANALOG_COUNT};
use angband_core::engine::EngineInput;
use angband_core::govee::{GoveeAct, Look};
use angband_core::govee_import::{convert_actions, govee_control_dir};
use angband_core::legacy::{import_legacy, legacy_save_path};
use angband_core::sound::SoundLook;
use angband_keyboard::Status as KeyboardStatus;
use angband_net::browser::BrowserStatus;
use angband_net::obs::ObsLists;
use angband_win::audio::{self, Flow};
use angband_win::layout;
use serde::Serialize;
use tauri::ipc::Invoke;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder, Wry};
use tauri_plugin_autostart::ManagerExt;

use crate::{extension, govee_setup, keyboard, set_autostart, AppState};

const LABEL: &str = "settings";

/// Affiche la fenêtre, en la créant si elle est fermée.
pub fn open(app: &AppHandle) {
    let app = app.clone();
    // Sous Windows, créer une fenêtre depuis un gestionnaire d'événement bloque l'appli.
    thread::spawn(move || {
        if let Some(w) = app.get_webview_window(LABEL) {
            let _ = w.unminimize();
            let _ = w.set_focus();
            return;
        }
        let built = WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("index.html".into()))
            .title("Angband")
            .inner_size(1120.0, 780.0)
            .min_inner_size(860.0, 600.0)
            .build();
        if let Err(e) = built {
            tracing::error!("fenêtre de réglages : {e}");
        }
    });
}

/// Envoie un événement à la fenêtre, si elle est ouverte.
pub fn emit(app: &AppHandle, event: &str, payload: impl Serialize + Clone) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.emit(event, payload);
    }
}

pub fn is_focused(app: &AppHandle) -> bool {
    app.get_webview_window(LABEL)
        .is_some_and(|w| w.is_focused().unwrap_or(false))
}

pub fn handler() -> impl Fn(Invoke<Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        get_state,
        list_audio,
        obs_lists,
        set_config,
        switch_profile,
        autostart,
        govee_scan,
        govee_identify,
        govee_try,
        import_official,
        import_govee,
        export_extension,
        keyboard_mode,
        keyboard_layer,
        keyboard_unlock,
        key_layouts,
        key_legends,
        import_oryx,
        download_firmware,
    ]
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UiState {
    config: Config,
    connected: Option<String>,
    positions: [Option<u8>; ANALOG_COUNT],
    muted: [bool; ANALOG_COUNT],
    browser: BrowserStatus,
    obs_connected: bool,
    keyboard: KeyboardStatus,
    keyboard_mode: Option<String>,
    autostart: bool,
    has_official: bool,
    has_govee_control: bool,
    version: &'static str,
}

#[tauri::command]
fn get_state(app: AppHandle, state: State<AppState>) -> UiState {
    let s = state.shared.lock().unwrap();
    UiState {
        config: s.config.clone(),
        connected: s.connected.clone(),
        positions: s.positions,
        muted: s.muted,
        browser: state.services.browser.status(),
        obs_connected: state.services.obs.connected(),
        keyboard: state.services.keyboard.status(),
        keyboard_mode: s.keyboard_mode.clone(),
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        has_official: legacy_save_path().exists(),
        has_govee_control: govee_control_dir().is_dir(),
        version: angband_core::version(),
    }
}

#[derive(Serialize)]
struct UiDevice {
    id: String,
    name: String,
    input: bool,
}

#[derive(Serialize)]
struct UiAudio {
    apps: Vec<String>,
    devices: Vec<UiDevice>,
}

#[tauri::command(async)]
fn list_audio() -> UiAudio {
    UiAudio {
        apps: audio::list_apps(),
        devices: audio::list_devices()
            .into_iter()
            .map(|d| UiDevice {
                id: d.id,
                name: d.name,
                input: d.flow == Flow::Capture,
            })
            .collect(),
    }
}

#[derive(Serialize)]
struct UiObs {
    /// `disabled`, `waiting` ou `connected`.
    status: &'static str,
    #[serde(flatten)]
    lists: ObsLists,
}

#[tauri::command(async)]
fn obs_lists(state: State<AppState>) -> UiObs {
    let (status, lists) = match state.services.obs.lists() {
        Ok(lists) => ("connected", lists),
        Err(BackendError::Disabled(_)) => ("disabled", ObsLists::default()),
        Err(_) => ("waiting", ObsLists::default()),
    };
    UiObs { status, lists }
}

fn send(state: &State<AppState>, input: EngineInput) {
    let _ = state.engine.send(input);
}

#[tauri::command]
fn set_config(state: State<AppState>, config: Config) {
    send(&state, EngineInput::ConfigReplaced(config));
}

#[tauri::command]
fn switch_profile(state: State<AppState>, name: String) {
    send(&state, EngineInput::SwitchProfile(name));
}

#[tauri::command]
fn autostart(app: AppHandle, on: bool) -> bool {
    set_autostart(&app, on);
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
fn govee_scan(state: State<AppState>) {
    state.services.govee.scan();
}

#[tauri::command]
fn govee_identify(state: State<AppState>) {
    state.services.govee.identify();
}

/// Essaie un état, ou le suivi du son, sur une cible, sans rien enregistrer.
#[tauri::command]
fn govee_try(state: State<AppState>, target: String, look: Look, sound: Option<SoundLook>) -> Result<(), String> {
    let cmd = {
        let s = state.shared.lock().unwrap();
        s.config
            .govee
            .command(&target, sound.map_or(GoveeAct::Set(look), GoveeAct::Sound))
            .map_err(|e| format!("Introuvable : {e}"))?
    };
    state.services.govee.send(cmd);
    Ok(())
}

/// Reprend profils, OBS et Voicemeeter de l'officiel ; le reste de la config est gardé.
#[tauri::command(async)]
fn import_official(state: State<AppState>) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(legacy_save_path()).map_err(|e| e.to_string())?;
    let (imported, warnings) = import_legacy(&text).map_err(|e| e.to_string())?;
    let mut cfg = state.shared.lock().unwrap().config.clone();
    cfg.devices = imported.devices;
    cfg.settings.obs = imported.settings.obs;
    cfg.settings.voicemeeter = imported.settings.voicemeeter;
    convert_actions(&mut cfg);
    send(&state, EngineInput::ConfigReplaced(cfg));
    Ok(warnings
        .into_iter()
        .map(|w| format!("{}, {} : {}", w.profile, w.control, w.message))
        .collect())
}

#[tauri::command(async)]
fn import_govee(state: State<AppState>) -> Result<Vec<String>, String> {
    let mut cfg = state.shared.lock().unwrap().config.clone();
    let report = govee_setup::import(&mut cfg, &govee_control_dir());
    govee_setup::log(&report);
    if report.lights == 0 {
        return Err(format!(
            "Aucune ampoule comprise dans devices.json. {}",
            report.warnings.join(" ; ")
        ));
    }
    send(&state, EngineInput::ConfigReplaced(cfg));
    let left = report.conversion.left.iter().map(|l| format!("Non convertie : {l}"));
    Ok(report.warnings.iter().cloned().chain(left).collect())
}

/// Écrit l'extension et montre son dossier.
#[tauri::command(async)]
fn export_extension() -> Result<String, String> {
    let path = extension::export()?;
    let dir = path.parent().unwrap_or(Path::new(".")).to_string_lossy().into_owned();
    angband_win::process::run(&dir).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

#[tauri::command]
fn keyboard_mode(state: State<AppState>, name: String) {
    send(&state, EngineInput::KeyboardMode(name));
}

#[tauri::command]
fn keyboard_layer(state: State<AppState>, layer: u8) -> Result<(), String> {
    state.services.keyboard.set_layer(layer).map_err(|e| e.to_string())
}

/// Attend que l'utilisateur maintienne les touches de déverrouillage, pour accepter ses macros.
#[tauri::command]
fn keyboard_unlock(state: State<AppState>) -> Result<(), String> {
    state.services.keyboard.unlock().map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct UiLayout {
    id: String,
    name: String,
    installed: bool,
}

#[tauri::command(async)]
fn key_layouts() -> Vec<UiLayout> {
    layout::list()
        .into_iter()
        .map(|l| UiLayout {
            id: l.id,
            name: l.name,
            installed: l.installed,
        })
        .collect()
}

#[tauri::command(async)]
fn key_legends(id: String) -> Result<BTreeMap<u16, [String; 4]>, String> {
    layout::legends(&id).map_err(|e| e.to_string())
}

#[tauri::command(async)]
fn import_oryx(state: State<AppState>, link: String) -> Result<Vec<String>, String> {
    let mut cfg = state.shared.lock().unwrap().config.clone();
    let warnings = keyboard::import_oryx(&mut cfg, &link)?;
    send(&state, EngineInput::ConfigReplaced(cfg));
    Ok(warnings)
}

/// Enregistre le firmware du clavier dans Téléchargements et montre le dossier.
#[tauri::command(async)]
fn download_firmware(app: AppHandle) -> Result<String, String> {
    let dir = app.path().download_dir().map_err(|e| e.to_string())?;
    let path = keyboard::save_firmware(&dir)?;
    angband_win::process::run(&dir.to_string_lossy()).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}
