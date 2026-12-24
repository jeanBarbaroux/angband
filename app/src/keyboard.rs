//! Clavier : application au premier plan et reprise des layouts Oryx.

use std::io::Write;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::Duration;

use angband_core::config::Config;
use angband_core::engine::EngineInput;
use angband_core::keyboard::Mode;
use angband_keyboard::oryx;
use crossbeam_channel::Sender;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const FOCUS_POLL: Duration = Duration::from_millis(300);

/// Les trois dispositions courantes, au premier lancement.
pub fn default_modes() -> Vec<Mode> {
    [("Bépo", "0002040C"), ("Azerty", "0000040C"), ("Qwerty", "00000409")]
        .map(|(name, layout)| Mode {
            name: name.into(),
            layout: Some(layout.into()),
            ..Mode::default()
        })
        .into()
}

/// Signale au moteur chaque changement d'application au premier plan.
pub fn watch_focus(engine: Sender<EngineInput>) {
    let watch = move || {
        let mut last = None;
        loop {
            let exe = angband_win::focus::foreground_exe();
            if exe.is_some() && exe != last {
                last = exe.clone();
                if engine.send(EngineInput::Focus(exe.unwrap_or_default())).is_err() {
                    return;
                }
            }
            std::thread::sleep(FOCUS_POLL);
        }
    };
    if let Err(e) = std::thread::Builder::new().name("angband-focus".into()).spawn(watch) {
        tracing::error!("suivi de l'application active : {e}");
    }
}

/// Ajoute à la config le layout public désigné par ce lien, et le rend courant.
pub fn import_oryx(cfg: &mut Config, link: &str) -> Result<Vec<String>, String> {
    let (id, revision) = oryx::parse_link(link).ok_or("Ce lien ne ressemble pas à un layout Oryx.")?;
    let mut import = oryx::import(&download(&oryx::query(&id, &revision))?)?;
    let kb = &mut cfg.keyboard;
    let base = import.profile.name.clone();
    let mut n = 2;
    while kb.profiles.iter().any(|p| p.name == import.profile.name) {
        import.profile.name = format!("{base} {n}");
        n += 1;
    }
    kb.current_profile = import.profile.name.clone();
    kb.profiles.push(import.profile);
    Ok(import.warnings)
}

/// Passe par le `curl` livré avec Windows : une seule requête dans la vie de l'appli ne justifie pas
/// d'embarquer un client HTTPS.
fn download(body: &str) -> Result<String, String> {
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut child = Command::new(format!(r"{system}\System32\curl.exe"))
        .args(["--silent", "--show-error", "--fail", "--max-time", "20"])
        .args(["--header", "Content-Type: application/json", "--data-binary", "@-"])
        .arg("https://oryx.zsa.io/graphql")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl : {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(body.as_bytes()).map_err(|e| format!("curl : {e}"))?;
    }
    let out = child.wait_with_output().map_err(|e| format!("curl : {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "Oryx ne répond pas : {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    String::from_utf8(out.stdout).map_err(|_| "réponse d'Oryx illisible".into())
}
