// Pas de console en version publiée.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bootstrap;
mod official;

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender};
use potard_core::config::store::{config_path, save};
use potard_core::config::Config;
use potard_core::engine::{run_engine, Engine, EngineInput, EngineOutput};
use potard_hid::{DeviceEvent, PanelLink};
use potard_win::WinBackend;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Manager, RunEvent, Wry};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

const TRAY_ID: &str = "potard";

/// État partagé entre le moteur (via ses sorties) et le menu.
#[derive(Default)]
struct Shared {
    config: Config,
    connected: Option<String>,
}

struct AppState {
    shared: Arc<Mutex<Shared>>,
    engine: Sender<EngineInput>,
    saver: Sender<Config>,
}

fn main() {
    let _log_guard = init_logging();
    tracing::info!("Potard {} démarre", potard_core::version());

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_, _, _| {}))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            setup(app.handle())?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("démarrage de Tauri");

    app.run(|_, event| {
        // Aucune fenêtre : seule l'entrée « Quitter » (exit avec code) ferme l'appli.
        if let RunEvent::ExitRequested { api, code: None, .. } = event {
            api.prevent_exit();
        }
    });
}

fn init_logging() -> Option<tracing_appender::non_blocking::WorkerGuard> {
    let dir = config_path().parent()?.join("logs");
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("potard")
        .filename_suffix("log")
        .max_log_files(7)
        .build(dir)
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .init();
    Some(guard)
}

fn setup(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let (config, first_run) = bootstrap::bootstrap();

    let (dev_tx, dev_rx) = crossbeam_channel::unbounded::<DeviceEvent>();
    let (eng_tx, eng_rx) = crossbeam_channel::unbounded::<EngineInput>();
    let (out_tx, out_rx) = crossbeam_channel::unbounded::<EngineOutput>();
    let (save_tx, save_rx) = crossbeam_channel::unbounded::<Config>();

    let link = PanelLink::start(dev_tx);
    let writes = link.sender();
    std::mem::forget(link); // le lien vit autant que l'appli

    // Événements de la PCPanel → moteur.
    let tx = eng_tx.clone();
    thread::Builder::new().name("potard-forward".into()).spawn(move || {
        for e in dev_rx {
            if tx.send(EngineInput::Device(e)).is_err() {
                break;
            }
        }
    })?;

    // Moteur, sur son propre thread (COM y est initialisé).
    let engine_config = config.clone();
    thread::Builder::new().name("potard-engine".into()).spawn(move || {
        let backend = match WinBackend::new(move |packets| {
            let _ = writes.send(packets);
        }) {
            Ok(b) => b,
            Err(e) => {
                tracing::error!("audio Windows indisponible : {e}");
                return;
            }
        };
        run_engine(Engine::new(engine_config, backend), eng_rx, out_tx);
    })?;

    thread::Builder::new()
        .name("potard-save".into())
        .spawn(move || run_saver(save_rx))?;

    let shared = Arc::new(Mutex::new(Shared {
        config,
        connected: None,
    }));
    app.manage(AppState {
        shared: shared.clone(),
        engine: eng_tx,
        saver: save_tx,
    });

    let tray = TrayIconBuilder::with_id(TRAY_ID)
        .icon(app.default_window_icon().cloned().ok_or("icône absente")?)
        .show_menu_on_left_click(true)
        .on_menu_event(on_menu)
        .build(app)?;
    refresh_tray(app, &tray);

    // Sorties du moteur → état partagé, sauvegarde, menu.
    let handle = app.clone();
    thread::Builder::new()
        .name("potard-outputs".into())
        .spawn(move || run_outputs(handle, out_rx))?;

    if first_run {
        #[cfg(not(debug_assertions))]
        if let Err(e) = app.autolaunch().enable() {
            tracing::warn!("démarrage automatique : {e}");
        }
        offer_disable_official(app);
    }
    Ok(())
}

/// Écrit la config au plus une fois par seconde (la dernière reçue).
fn run_saver(rx: Receiver<Config>) {
    while let Ok(mut cfg) = rx.recv() {
        thread::sleep(Duration::from_secs(1));
        if let Some(last) = rx.try_iter().last() {
            cfg = last;
        }
        if let Err(e) = save(&config_path(), &cfg) {
            tracing::error!("{e}");
        }
    }
}

fn run_outputs(app: AppHandle, rx: Receiver<EngineOutput>) {
    for o in rx {
        let state = app.state::<AppState>();
        {
            let mut s = state.shared.lock().unwrap();
            match o {
                EngineOutput::ConfigChanged(cfg) => {
                    let _ = state.saver.send(cfg.clone());
                    s.config = cfg;
                }
                EngineOutput::Connection { serial } => s.connected = serial,
                EngineOutput::ProfileChanged { .. } => {}
            }
        }
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            if let Some(tray) = handle.tray_by_id(TRAY_ID) {
                refresh_tray(&handle, &tray);
            }
        });
    }
}

fn build_menu(app: &AppHandle, s: &Shared) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::new(app)?;
    let device = s.connected.as_ref().and_then(|id| s.config.devices.get(id));
    match device {
        Some(dev) => {
            for p in &dev.profiles {
                let checked = p.name == dev.current_profile;
                menu.append(&CheckMenuItem::with_id(
                    app,
                    format!("profile:{}", p.name),
                    &p.name,
                    true,
                    checked,
                    None::<&str>,
                )?)?;
            }
        }
        None => menu.append(&MenuItem::with_id(
            app,
            "none",
            "PCPanel non connectée",
            false,
            None::<&str>,
        )?)?,
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    let autostart = app.autolaunch().is_enabled().unwrap_or(false);
    menu.append(&CheckMenuItem::with_id(
        app,
        "autostart",
        "Démarrer avec Windows",
        true,
        autostart,
        None::<&str>,
    )?)?;
    if s.config.settings.official_autostart_backup.is_some() {
        menu.append(&MenuItem::with_id(
            app,
            "official-restore",
            "Réactiver le logiciel PCPanel officiel",
            true,
            None::<&str>,
        )?)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "quit", "Quitter", true, None::<&str>)?)?;
    Ok(menu)
}

fn refresh_tray(app: &AppHandle, tray: &TrayIcon) {
    let state = app.state::<AppState>();
    let s = state.shared.lock().unwrap();
    let tooltip = match s.connected.as_ref().and_then(|id| s.config.devices.get(id)) {
        Some(dev) => format!("Potard — {}", dev.current_profile),
        None => "Potard — PCPanel non connectée".to_owned(),
    };
    let _ = tray.set_tooltip(Some(tooltip));
    match build_menu(app, &s) {
        Ok(menu) => {
            let _ = tray.set_menu(Some(menu));
        }
        Err(e) => tracing::error!("menu : {e}"),
    }
}

fn on_menu(app: &AppHandle, event: tauri::menu::MenuEvent) {
    let id = event.id().as_ref().to_owned();
    let state = app.state::<AppState>();
    if let Some(name) = id.strip_prefix("profile:") {
        let _ = state.engine.send(EngineInput::SwitchProfile(name.to_owned()));
    } else if id == "autostart" {
        let auto = app.autolaunch();
        let r = if auto.is_enabled().unwrap_or(false) {
            auto.disable()
        } else {
            auto.enable()
        };
        if let Err(e) = r {
            tracing::warn!("démarrage automatique : {e}");
        }
    } else if id == "official-restore" {
        update_settings(app, |s| official::restore(&mut s.official_autostart_backup));
    } else if id == "quit" {
        app.exit(0);
        return;
    }
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        refresh_tray(app, &tray);
    }
}

/// Modifie les réglages, sauvegarde et transmet la config au moteur.
fn update_settings(app: &AppHandle, f: impl FnOnce(&mut potard_core::config::Settings)) {
    let state = app.state::<AppState>();
    let cfg = {
        let mut s = state.shared.lock().unwrap();
        f(&mut s.config.settings);
        s.config.clone()
    };
    if let Err(e) = save(&config_path(), &cfg) {
        tracing::error!("{e}");
    }
    let _ = state.engine.send(EngineInput::ConfigReplaced(cfg));
}

fn offer_disable_official(app: &AppHandle) {
    if official::autostart_entry().is_none() && !official::is_running() {
        return;
    }
    let handle = app.clone();
    app.dialog()
        .message(
            "Le logiciel PCPanel officiel est actif. Le fermer et désactiver son démarrage automatique ?\n\n\
             (Réversible depuis le menu de Potard.)",
        )
        .title("Potard")
        .buttons(MessageDialogButtons::OkCancelCustom("Oui".into(), "Non".into()))
        .show(move |yes| {
            if yes {
                update_settings(&handle, |s| official::disable(&mut s.official_autostart_backup));
                if let Some(tray) = handle.tray_by_id(TRAY_ID) {
                    refresh_tray(&handle, &tray);
                }
            }
        });
}
