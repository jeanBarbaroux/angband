//! Clavier : application au premier plan, reprise des layouts Oryx, téléchargement du firmware.

use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use angband_core::config::Config;
use angband_core::engine::EngineInput;
use angband_core::keyboard::Mode;
use angband_keyboard::{firmware, oryx};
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

fn download(body: &str) -> Result<String, String> {
    let args = ["--header", "Content-Type: application/json", "--data-binary", "@-"];
    let out =
        curl("https://oryx.zsa.io/graphql", &args, body.as_bytes()).map_err(|e| format!("Oryx ne répond pas : {e}"))?;
    String::from_utf8(out).map_err(|_| "réponse d'Oryx illisible".into())
}

/// Télécharge le dernier firmware dans `dir` et renvoie son chemin.
pub fn save_firmware(dir: &Path) -> Result<PathBuf, String> {
    let bin = curl(firmware::URL, &["--location"], &[]).map_err(|e| format!("Téléchargement impossible : {e}"))?;
    if !firmware::is_image(&bin) {
        return Err("Le fichier reçu de GitHub n'est pas un firmware : rien n'a été enregistré.".into());
    }
    let path = dir.join(firmware::FILE_NAME);
    std::fs::write(&path, bin).map_err(|e| format!("{} : {e}", path.display()))?;
    Ok(path)
}

/// Passe par le `curl` livré avec Windows : deux requêtes, toujours demandées par un clic, ne
/// justifient pas d'embarquer un client HTTPS.
fn curl(url: &str, args: &[&str], body: &[u8]) -> Result<Vec<u8>, String> {
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let mut child = Command::new(format!(r"{system}\System32\curl.exe"))
        .args(["--silent", "--show-error", "--fail", "--max-time", "20"])
        .args(args)
        .arg(url)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(body).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_owned());
    }
    Ok(out.stdout)
}
