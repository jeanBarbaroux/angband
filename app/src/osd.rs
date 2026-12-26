//! Annonce brève à l'écran, sans prendre le focus ni gêner la souris.

use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use tauri::{AppHandle, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const LABEL: &str = "osd";
const WIDTH: f64 = 420.0;
const HEIGHT: f64 = 84.0;
/// Écart avec le bas de l'écran, hors barre des tâches.
const MARGIN: f64 = 72.0;
const SHOWN: Duration = Duration::from_millis(1400);

/// Numéro de la dernière annonce : une annonce remplacée ne doit pas cacher la suivante.
static LAST: AtomicU64 = AtomicU64::new(0);

pub fn show(app: &AppHandle, text: &str) {
    let id = LAST.fetch_add(1, Ordering::SeqCst) + 1;
    let app = app.clone();
    let text = serde_json::Value::from(text).to_string();
    // Sous Windows, créer une fenêtre depuis un gestionnaire d'événement bloque l'appli.
    let shown = thread::Builder::new().name("angband-osd".into()).spawn(move || {
        let window = match display(&app, &text) {
            Ok(w) => w,
            Err(e) => return tracing::warn!("annonce à l'écran : {e}"),
        };
        thread::sleep(SHOWN);
        if LAST.load(Ordering::SeqCst) == id {
            let _ = window.hide();
        }
    });
    if let Err(e) = shown {
        tracing::warn!("annonce à l'écran : {e}");
    }
}

/// `text` : chaîne JavaScript.
fn display(app: &AppHandle, text: &str) -> tauri::Result<WebviewWindow> {
    let window = match app.get_webview_window(LABEL) {
        Some(w) => {
            w.eval(format!("announce({text})"))?;
            w
        }
        None => {
            let w = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("osd.html".into()))
                .initialization_script(format!("window.first = {text};"))
                .title("Angband")
                .inner_size(WIDTH, HEIGHT)
                .visible(false)
                .focused(false)
                .focusable(false)
                .decorations(false)
                .transparent(true)
                .shadow(false)
                .resizable(false)
                .skip_taskbar(true)
                .always_on_top(true)
                .build()?;
            w.set_ignore_cursor_events(true)?;
            w
        }
    };
    place(app, &window)?;
    window.show()?;
    Ok(window)
}

/// En bas, au milieu de l'écran où se trouve la souris.
fn place(app: &AppHandle, window: &WebviewWindow) -> tauri::Result<()> {
    let at_cursor = app
        .cursor_position()
        .ok()
        .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten());
    let Some(monitor) = at_cursor.or(app.primary_monitor()?) else {
        return Ok(());
    };
    let (area, scale) = (monitor.work_area(), monitor.scale_factor());
    let x = f64::from(area.position.x) + (f64::from(area.size.width) - WIDTH * scale) / 2.0;
    let y = f64::from(area.position.y) + f64::from(area.size.height) - (HEIGHT + MARGIN) * scale;
    window.set_position(PhysicalPosition::new(x, y))
}
