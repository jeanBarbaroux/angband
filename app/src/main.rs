// Pas de console en version publiée.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bootstrap;
mod extension;
mod govee_setup;
mod keyboard;
mod official;
mod osd;
mod saver;
mod window;

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use angband_core::backend::{BackendResult, External};
use angband_core::config::store::config_path;
use angband_core::config::{Config, ANALOG_COUNT};
use angband_core::engine::{run_engine, Engine, EngineInput, EngineOutput};
use angband_hid::{DeviceEvent, PanelLink};
use angband_keyboard::{Keyboard, KeyboardEvent};
use angband_net::browser::Browser;
use angband_net::govee::Govee;
use angband_net::obs::{Obs, ObsCommand};
use angband_win::voicemeeter::Voicemeeter;
use angband_win::WinBackend;
use crossbeam_channel::{Receiver, Sender};
use saver::Saver;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Manager, RunEvent, Wry};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

const TRAY_ID: &str = "angband";

/// État partagé entre le moteur (via ses sorties) et le menu.
#[derive(Default)]
struct Shared {
    config: Config,
    connected: Option<String>,
    positions: [Option<u8>; ANALOG_COUNT],
    muted: [bool; ANALOG_COUNT],
    keyboard_mode: Option<String>,
}

/// Les logiciels et appareils tiers que le moteur peut commander.
#[derive(Clone)]
struct Services {
    govee: Govee,
    obs: Obs,
    voicemeeter: Arc<Mutex<Voicemeeter>>,
    browser: Browser,
    keyboard: Keyboard,
}

impl Services {
    fn run(&self, cmd: External) -> BackendResult {
        match cmd {
            External::Govee(c) => {
                self.govee.send(c);
                Ok(())
            }
            External::ObsVolume { source, level } => self.obs.send(ObsCommand::Volume { source, level }),
            External::ObsScene { scene } => self.obs.send(ObsCommand::Scene(scene)),
            External::ObsMute { source, mode } => self.obs.send(ObsCommand::Mute { source, mode }),
            External::VoicemeeterDial { dial, level } => self.voicemeeter.lock().unwrap().dial(&dial, level),
            External::VoicemeeterButton(b) => self.voicemeeter.lock().unwrap().button(&b),
            External::SiteVolume { site, level } => self.browser.set_volume(&site, level),
            External::SiteMute { site, mode } => self.browser.mute(&site, mode),
            External::KeyLayout(id) => angband_win::layout::activate(&id),
            External::KeyboardLayer(layer) => self.keyboard.set_layer(layer),
            External::KeyboardTint(color) => self.keyboard.set_tint(color),
        }
    }

    /// Transmet aux services ce qui les concerne dans une nouvelle config.
    fn update(&self, old: &Config, new: &Config) {
        if old.govee.lights != new.govee.lights {
            self.govee.set_lights(new.govee.lights.clone());
        }
        if let Some(profile) = new.keyboard.current() {
            if old.keyboard.current() != Some(profile) {
                self.keyboard.set_profile(profile.clone());
            }
        }
        if old.settings.obs != new.settings.obs {
            self.obs.configure(new.settings.obs.clone());
        }
        if old.settings.voicemeeter != new.settings.voicemeeter {
            self.voicemeeter
                .lock()
                .unwrap()
                .configure(new.settings.voicemeeter.clone());
        }
    }
}

struct AppState {
    shared: Arc<Mutex<Shared>>,
    engine: Sender<EngineInput>,
    saver: Saver,
    services: Services,
}

fn main() {
    let _log_guard = init_logging();
    tracing::info!("Angband {} démarre", angband_core::version());

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| window::open(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(window::handler())
        .setup(|app| {
            setup(app.handle())?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("démarrage de Tauri");

    app.run(|app, event| match event {
        // Fermer la fenêtre ne ferme pas l'appli : seule l'entrée « Quitter » (exit avec code) le fait.
        RunEvent::ExitRequested { api, code: None, .. } => api.prevent_exit(),
        RunEvent::Exit => app.state::<AppState>().saver.flush(),
        _ => {}
    });
}

fn init_logging() -> Option<tracing_appender::non_blocking::WorkerGuard> {
    let dir = config_path().parent()?.join("logs");
    let appender = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("angband")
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
    let bootstrap::Boot {
        config,
        first_run,
        govee_control_unused,
    } = bootstrap::bootstrap();

    let (dev_tx, dev_rx) = crossbeam_channel::unbounded::<DeviceEvent>();
    let (eng_tx, eng_rx) = crossbeam_channel::unbounded::<EngineInput>();
    let (out_tx, out_rx) = crossbeam_channel::unbounded::<EngineOutput>();
    let saver = Saver::start(config_path(), Duration::from_secs(1));

    let link = PanelLink::start(dev_tx);
    let writes = link.sender();
    std::mem::forget(link); // le lien vit autant que l'appli

    // Événements de la PCPanel → moteur.
    let tx = eng_tx.clone();
    thread::Builder::new().name("angband-forward".into()).spawn(move || {
        for e in dev_rx {
            if tx.send(EngineInput::Device(e)).is_err() {
                break;
            }
        }
    })?;

    let seen = eng_tx.clone();
    let handle = app.clone();
    let kb_tx = eng_tx.clone();
    let kb_app = app.clone();
    // Ampoules qui suivent le son : elles demandent quoi écouter, et reçoivent les niveaux.
    let (listen_tx, listen_rx) = crossbeam_channel::unbounded();
    let govee = Govee::start(
        config.govee.lights.clone(),
        move |light| {
            let _ = seen.send(EngineInput::GoveeSeen(vec![light]));
        },
        move |listen| {
            let _ = listen_tx.send(listen);
        },
    );
    let lamps = govee.clone();
    angband_win::meter::start(listen_rx, move |levels| lamps.hear(levels))?;
    let services = Services {
        govee,
        obs: Obs::start(config.settings.obs.clone()),
        voicemeeter: Arc::new(Mutex::new(Voicemeeter::new(config.settings.voicemeeter.clone()))),
        browser: Browser::start(&config.settings.browser, move |status| {
            window::emit(&handle, "browser", status);
        }),
        keyboard: Keyboard::start(config.keyboard.current().cloned(), move |e| {
            let _ = match e {
                KeyboardEvent::Ready(content) => kb_tx.send(EngineInput::KeyboardReady(content.map(|p| *p))),
                KeyboardEvent::Action(i) => kb_tx.send(EngineInput::KeyboardAction(i)),
                KeyboardEvent::Status(s) => {
                    window::emit(&kb_app, "keyboard", s);
                    Ok(())
                }
            };
        }),
    };

    // Moteur, sur son propre thread (COM y est initialisé).
    let engine_config = config.clone();
    let engine_services = services.clone();
    let browser = services.browser.clone();
    let handle = app.clone();
    thread::Builder::new().name("angband-engine".into()).spawn(move || {
        let lighting = move |packets| {
            let _ = writes.send(packets);
        };
        let (backend, audio) = WinBackend::new(
            lighting,
            move |cmd| engine_services.run(cmd),
            move |site| browser.muted(site),
        );
        if let Err(e) = audio {
            tracing::error!("audio Windows indisponible : {e}");
            handle
                .dialog()
                .message(
                    "L'audio de Windows ne répond pas : les volumes ne fonctionnent pas pour l'instant.\n\n\
                     Angband réessaiera à chaque mouvement d'une commande.",
                )
                .title("Angband")
                .show(|_| {});
        }
        run_engine(Engine::new(engine_config, backend), eng_rx, out_tx);
    })?;

    let shared = Arc::new(Mutex::new(Shared {
        config,
        ..Shared::default()
    }));
    keyboard::watch_focus(eng_tx.clone());
    app.manage(AppState {
        shared: shared.clone(),
        engine: eng_tx,
        saver,
        services,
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
        .name("angband-outputs".into())
        .spawn(move || run_outputs(handle, out_rx))?;

    if first_run {
        #[cfg(not(debug_assertions))]
        if let Err(e) = app.autolaunch().enable() {
            tracing::warn!("démarrage automatique : {e}");
        }
        offer_disable_official(app);
    }
    if govee_control_unused {
        offer_remove_dimmers(app);
    }
    Ok(())
}

fn run_outputs(app: AppHandle, rx: Receiver<EngineOutput>) {
    for o in rx {
        let state = app.state::<AppState>();
        match o {
            EngineOutput::Analog { index, value } => {
                if let Some(p) = state.shared.lock().unwrap().positions.get_mut(usize::from(index)) {
                    *p = Some(value);
                }
                window::emit(&app, "analog", (index, value));
                continue; // le menu n'affiche pas les positions
            }
            EngineOutput::ConfigChanged(cfg) => {
                state.saver.save(cfg.clone());
                window::emit(&app, "config", &cfg);
                let old = std::mem::replace(&mut state.shared.lock().unwrap().config, cfg.clone());
                state.services.update(&old, &cfg);
            }
            EngineOutput::Connection { serial } => {
                let mut s = state.shared.lock().unwrap();
                s.positions = Default::default();
                s.connected = serial.clone();
                drop(s);
                window::emit(&app, "connection", serial);
            }
            EngineOutput::KeyboardMode(name) => {
                state.shared.lock().unwrap().keyboard_mode = Some(name.clone());
                window::emit(&app, "keyboardMode", name);
            }
            EngineOutput::Muted(muted) => {
                state.shared.lock().unwrap().muted = muted;
                window::emit(&app, "muted", muted);
                continue; // le menu ne montre pas ce qui est coupé
            }
            EngineOutput::ProfileChanged { name, .. } => {
                // Dans la fenêtre de réglages, le changement se voit déjà.
                let wanted = state.shared.lock().unwrap().config.settings.announce_profile;
                if wanted && !window::is_focused(&app) {
                    osd::show(&app, &name);
                }
                continue; // `ConfigChanged` suit et met le menu à jour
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
    menu.append(&MenuItem::with_id(app, "settings", "Réglages…", true, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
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
    let modes = &s.config.keyboard.modes;
    let current = s.keyboard_mode.as_ref().or(modes.first().map(|m| &m.name));
    for m in modes {
        menu.append(&CheckMenuItem::with_id(
            app,
            format!("mode:{}", m.name),
            &m.name,
            true,
            current == Some(&m.name),
            None::<&str>,
        )?)?;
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
        Some(dev) => format!("Angband — {}", dev.current_profile),
        None => "Angband — PCPanel non connectée".to_owned(),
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
    } else if let Some(name) = id.strip_prefix("mode:") {
        let _ = state.engine.send(EngineInput::KeyboardMode(name.to_owned()));
    } else if id == "settings" {
        window::open(app);
    } else if id == "autostart" {
        set_autostart(app, !app.autolaunch().is_enabled().unwrap_or(false));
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

fn set_autostart(app: &AppHandle, on: bool) {
    let auto = app.autolaunch();
    if let Err(e) = if on { auto.enable() } else { auto.disable() } {
        tracing::warn!("démarrage automatique : {e}");
    }
}

/// Modifie les réglages via le moteur, seul propriétaire de la config : il renvoie
/// `ConfigChanged`, qui met à jour l'état partagé et passe par l'unique thread de sauvegarde.
fn update_settings(app: &AppHandle, f: impl FnOnce(&mut angband_core::config::Settings)) {
    let state = app.state::<AppState>();
    let mut settings = state.shared.lock().unwrap().config.settings.clone();
    f(&mut settings);
    let _ = state.engine.send(EngineInput::UpdateSettings(settings));
}

fn offer_disable_official(app: &AppHandle) {
    if official::autostart_entry().is_none() && !official::is_running() {
        return;
    }
    let handle = app.clone();
    app.dialog()
        .message(
            "Le logiciel PCPanel officiel est actif. Le fermer et désactiver son démarrage automatique ?\n\n\
             (Réversible depuis le menu d'Angband.)",
        )
        .title("Angband")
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

/// Les ampoules sont pilotées en direct : les faux « variateurs » n'ont plus à démarrer avec Windows.
fn offer_remove_dimmers(app: &AppHandle) {
    if govee_setup::startup_shortcut().is_none() {
        return;
    }
    app.dialog()
        .message(
            "Angband pilote maintenant les ampoules Govee lui-même. Retirer « Govee variateurs » du démarrage de Windows ?\n\n\
             (Le raccourci est mis de côté dans le dossier d'Angband ; rien d'autre n'est supprimé.)",
        )
        .title("Angband")
        .buttons(MessageDialogButtons::OkCancelCustom("Oui".into(), "Non".into()))
        .show(|yes| {
            if yes {
                govee_setup::remove_startup_shortcut();
            }
        });
}
