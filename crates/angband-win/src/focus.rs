//! Application au premier plan et correspondance des noms d'exécutables.

use windows::core::PWSTR;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// Nom de fichier d'un chemin (`C:\x\Spotify.exe` → `Spotify.exe`), séparateurs `\` ou `/`.
pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// Compare le nom de fichier d'un chemin d'exécutable à un nom (`spotify.exe`), sans casse.
pub fn matches_exe(path: &str, name: &str) -> bool {
    file_name(path).eq_ignore_ascii_case(file_name(name))
}

/// Chemin complet de l'exécutable d'un processus.
pub fn exe_of_pid(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// Pid du processus de la fenêtre au premier plan.
pub fn foreground_pid() -> Option<u32> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        (pid != 0).then_some(pid)
    }
}

/// Nom de fichier de l'exécutable au premier plan (`firefox.exe`).
pub fn foreground_exe() -> Option<String> {
    exe_of_pid(foreground_pid()?).map(|p| file_name(&p).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_match_is_case_insensitive() {
        assert!(matches_exe(r"C:\x\Spotify.exe", "spotify.EXE"));
        assert!(matches_exe("Spotify.exe", "Spotify.exe"));
        assert!(!matches_exe(r"C:\x\Spotify.exe", "spot.exe"));
        assert!(!matches_exe(r"C:\Spotify.exe\other.exe", "Spotify.exe"));
    }

    #[test]
    #[cfg_attr(not(feature = "hw"), ignore)]
    fn foreground_exe_is_some() {
        assert!(foreground_exe().is_some());
    }
}
