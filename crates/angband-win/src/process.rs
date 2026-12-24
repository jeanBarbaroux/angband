//! Lancer et fermer des programmes.

use std::path::Path;

use angband_core::backend::{BackendError, BackendResult};
use angband_core::config::EndTarget;
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    CreateProcessW, OpenProcess, TerminateProcess, CREATE_NO_WINDOW, PROCESS_INFORMATION, PROCESS_TERMINATE,
    STARTUPINFOW,
};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::focus::{foreground_pid, matches_exe};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunKind {
    /// Fichier, dossier ou URL : ouvert par le shell (`ShellExecuteW`).
    Shell(String),
    /// Ligne de commande lancée telle quelle (`CreateProcessW`).
    CommandLine(String),
}

pub fn classify_run(command: &str, exists: impl Fn(&Path) -> bool) -> RunKind {
    let trimmed = command.trim();
    let unquoted = trimmed.trim_matches('"');
    let is_url = unquoted.contains("://") && !unquoted.contains(' ');
    if is_url || exists(Path::new(unquoted)) {
        RunKind::Shell(unquoted.to_owned())
    } else {
        RunKind::CommandLine(trimmed.to_owned())
    }
}

pub fn run(command: &str) -> BackendResult {
    match classify_run(command, Path::exists) {
        RunKind::Shell(target) => {
            // Le moteur est en MTA ; le shell demande un thread STA. Sans attendre la fin : un
            // dialogue de Windows ne doit pas figer la PCPanel.
            std::thread::Builder::new()
                .name("angband-shell".into())
                .spawn(move || {
                    if let Err(e) = shell_open(&target) {
                        tracing::warn!("{e}");
                    }
                })
                .map(|_| ())
                .map_err(|e| BackendError::Os(e.to_string()))
        }
        RunKind::CommandLine(line) => {
            let mut wide: Vec<u16> = line.encode_utf16().chain([0]).collect();
            let si = STARTUPINFOW {
                cb: std::mem::size_of::<STARTUPINFOW>() as u32,
                ..Default::default()
            };
            let mut pi = PROCESS_INFORMATION::default();
            unsafe {
                CreateProcessW(
                    PCWSTR::null(),
                    Some(PWSTR(wide.as_mut_ptr())),
                    None,
                    None,
                    false,
                    CREATE_NO_WINDOW,
                    None,
                    PCWSTR::null(),
                    &si,
                    &mut pi,
                )
                .map_err(|e| BackendError::Os(format!("lancement de « {line} » : {}", e.message())))?;
                let _ = CloseHandle(pi.hThread);
                let _ = CloseHandle(pi.hProcess);
            }
            Ok(())
        }
    }
}

/// Ouvre un fichier, un dossier ou une URL. À appeler sur un thread dédié (COM y passe en STA).
fn shell_open(target: &str) -> BackendResult {
    let (verb, file) = (HSTRING::from("open"), HSTRING::from(target));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        // Le thread se termine juste après : l'ouverture doit être achevée au retour.
        fMask: SEE_MASK_NOASYNC,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let r = ShellExecuteExW(&mut info);
        if com.is_ok() {
            CoUninitialize();
        }
        r.map_err(|e| BackendError::Os(format!("impossible d'ouvrir {target} : {}", e.message())))
    }
}

/// Pids des processus dont l'exécutable s'appelle `name` (sans casse).
pub fn pids_named(name: &str) -> Vec<u32> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut e = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            let exe = String::from_utf16_lossy(&e.szExeFile[..len]);
            if matches_exe(&exe, name) {
                out.push(e.th32ProcessID);
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// Tous les processus visibles, avec le chemin complet de leur exécutable quand il est lisible.
pub fn processes() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut e = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            if let Some(path) = crate::focus::exe_of_pid(e.th32ProcessID) {
                out.push((e.th32ProcessID, path));
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

pub fn terminate(pid: u32) -> BackendResult {
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, false, pid).map_err(|e| BackendError::Os(e.message()))?;
        let r = TerminateProcess(h, 1);
        let _ = CloseHandle(h);
        r.map_err(|e| BackendError::Os(e.message()))
    }
}

pub fn end_program(target: &EndTarget) -> BackendResult {
    let pids = match target {
        EndTarget::Focused => foreground_pid().into_iter().collect(),
        EndTarget::Named(name) => pids_named(name),
    };
    if pids.is_empty() {
        return Err(BackendError::TargetNotFound(format!("{target:?}")));
    }
    pids.into_iter().try_for_each(terminate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_detects_existing_path() {
        let exists = |p: &Path| p == Path::new(r"C:\Apps\Spotify.exe") || p == Path::new(r"C:\Mes Jeux");
        assert_eq!(
            classify_run(r"C:\Apps\Spotify.exe", exists),
            RunKind::Shell(r"C:\Apps\Spotify.exe".into())
        );
        assert_eq!(
            classify_run(r#" "C:\Mes Jeux" "#, exists),
            RunKind::Shell(r"C:\Mes Jeux".into())
        );
        assert_eq!(
            classify_run("https://youtube.com", exists),
            RunKind::Shell("https://youtube.com".into())
        );
        assert_eq!(
            classify_run(r"wscript.exe C:\x\govee.vbs scene-", exists),
            RunKind::CommandLine(r"wscript.exe C:\x\govee.vbs scene-".into())
        );
    }
}
