//! Calcul des commandes analogiques (courbe, bornes) et anti-rebond des boutons.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::config::ControlSettings;

/// Base de la courbe « logarithmique » historique (0–100 → 1–101 exponentiel).
const LOG_BASE: f64 = 1.04723275;
const MAX_DEBOUNCE_MS: u16 = 200;

/// Valeur brute 0–255 → niveau 0.0..=1.0, avec courbe et bornes.
pub fn analog_level(raw: u8, s: &ControlSettings) -> f32 {
    let x = f64::from(raw) / 255.0;
    let c = if s.logarithmic {
        (LOG_BASE.powf(100.0 * x) - 1.0) / (LOG_BASE.powf(100.0) - 1.0)
    } else {
        x
    };
    let min = f64::from(s.min_trim.min(100)) / 100.0;
    let max = f64::from(s.max_trim.min(100)) / 100.0;
    (min + c * (max - min)) as f32
}

/// Anti-rebond par bouton : un appui est accepté si aucun appui n'a été accepté dans la fenêtre.
#[derive(Debug, Default)]
pub struct Debouncer {
    last_accepted: HashMap<usize, Instant>,
}

impl Debouncer {
    pub fn new() -> Self {
        Self::default()
    }

    /// `true` si l'appui doit déclencher l'action. Les relâchements renvoient toujours `false`.
    pub fn accept(&mut self, button: usize, pressed: bool, now: Instant, window_ms: u16) -> bool {
        if !pressed {
            return false;
        }
        let window = Duration::from_millis(u64::from(window_ms.min(MAX_DEBOUNCE_MS)));
        match self.last_accepted.get(&button) {
            Some(&last) if now.saturating_duration_since(last) < window => false,
            _ => {
                self.last_accepted.insert(button, now);
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lin() -> ControlSettings {
        ControlSettings::default()
    }

    fn log() -> ControlSettings {
        ControlSettings {
            logarithmic: true,
            ..Default::default()
        }
    }

    fn close(a: f32, b: f32, tol: f32) {
        assert!((a - b).abs() <= tol, "{a} != {b} (±{tol})");
    }

    #[test]
    fn linear_endpoints() {
        close(analog_level(0, &lin()), 0.0, 1e-6);
        close(analog_level(255, &lin()), 1.0, 1e-6);
    }

    #[test]
    fn linear_mid() {
        close(analog_level(128, &lin()), 0.502, 0.001);
    }

    #[test]
    fn log_mid() {
        close(analog_level(128, &log()), 0.0914, 0.002);
    }

    #[test]
    fn log_endpoints() {
        close(analog_level(0, &log()), 0.0, 1e-6);
        close(analog_level(255, &log()), 1.0, 1e-6);
    }

    #[test]
    fn trims() {
        let s = ControlSettings {
            min_trim: 20,
            max_trim: 80,
            ..Default::default()
        };
        close(analog_level(0, &s), 0.2, 1e-6);
        close(analog_level(255, &s), 0.8, 1e-6);
    }

    #[test]
    fn debounce_rejects_bounce() {
        let mut d = Debouncer::new();
        let t0 = Instant::now();
        assert!(d.accept(0, true, t0, 50));
        assert!(!d.accept(0, true, t0 + Duration::from_millis(30), 50));
        assert!(d.accept(0, true, t0 + Duration::from_millis(60), 50));
        assert!(
            d.accept(1, true, t0 + Duration::from_millis(61), 50),
            "autre bouton indépendant"
        );
    }

    #[test]
    fn debounce_ignores_release() {
        let mut d = Debouncer::new();
        assert!(!d.accept(0, false, Instant::now(), 50));
    }

    #[test]
    fn debounce_window_clamped() {
        let mut d = Debouncer::new();
        let t0 = Instant::now();
        assert!(d.accept(0, true, t0, 1000));
        assert!(d.accept(0, true, t0 + Duration::from_millis(201), 1000));
    }
}
