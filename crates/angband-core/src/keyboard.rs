//! Clavier Moonlander : profils, modes de frappe et règles par application.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::{ButtonAction, Rgb};

pub const KEY_COUNT: usize = 72;
/// Limites du firmware Angband.
pub const LAYER_MAX: usize = 16;
pub const MACRO_MAX: usize = 32;
pub const ENTRY_MAX: usize = 32;
pub const ACTION_MAX: usize = 32;

pub const KC_NO: u16 = 0;
pub const KC_TRANSPARENT: u16 = 1;

/// Position dans la matrice (ligne, colonne) de chaque touche, dans l'ordre de `LAYOUT_moonlander`.
#[rustfmt::skip]
pub const MATRIX: [(u8, u8); KEY_COUNT] = [
    (0, 0), (0, 1), (0, 2), (0, 3), (0, 4), (0, 5), (0, 6), (6, 0), (6, 1), (6, 2), (6, 3), (6, 4), (6, 5), (6, 6),
    (1, 0), (1, 1), (1, 2), (1, 3), (1, 4), (1, 5), (1, 6), (7, 0), (7, 1), (7, 2), (7, 3), (7, 4), (7, 5), (7, 6),
    (2, 0), (2, 1), (2, 2), (2, 3), (2, 4), (2, 5), (2, 6), (8, 0), (8, 1), (8, 2), (8, 3), (8, 4), (8, 5), (8, 6),
    (3, 0), (3, 1), (3, 2), (3, 3), (3, 4), (3, 5), (9, 1), (9, 2), (9, 3), (9, 4), (9, 5), (9, 6),
    (4, 0), (4, 1), (4, 2), (4, 3), (4, 4), (5, 3), (11, 3), (10, 2), (10, 3), (10, 4), (10, 5), (10, 6),
    (5, 0), (5, 1), (5, 2), (11, 4), (11, 5), (11, 6),
];

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct KeyboardConfig {
    pub profiles: Vec<KeyboardProfile>,
    pub current_profile: String,
    /// Le premier mode est celui de départ.
    pub modes: Vec<Mode>,
    pub rules: Vec<Rule>,
    /// Actions lancées par les touches « action Angband ».
    pub actions: Vec<KeyAction>,
}

impl KeyboardConfig {
    pub fn current(&self) -> Option<&KeyboardProfile> {
        self.profiles.iter().find(|p| p.name == self.current_profile)
    }

    pub fn mode(&self, name: &str) -> Option<&Mode> {
        self.modes.iter().find(|m| m.name == name)
    }

    /// Mode demandé par l'application au premier plan.
    pub fn mode_for_app(&self, exe: &str) -> Option<&Mode> {
        let rule = self
            .rules
            .iter()
            .find(|r| r.apps.iter().any(|a| a.trim().eq_ignore_ascii_case(exe)))?;
        self.mode(&rule.mode)
    }

    /// Profil courant valide et tailles correctes. Renvoie `true` si quelque chose a changé.
    pub fn repair(&mut self) -> bool {
        let before = self.clone();
        for p in &mut self.profiles {
            p.repair();
        }
        self.actions.truncate(ACTION_MAX);
        if self.current().is_none() {
            self.current_profile = self.profiles.first().map_or(String::new(), |p| p.name.clone());
        }
        *self != before
    }
}

/// Façon de taper : une disposition Windows et, au choix, la couche et la teinte qui vont avec.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Mode {
    pub name: String,
    /// Identifiant Windows (`0002040C` pour le bépo) ; `None` : ne pas y toucher.
    pub layout: Option<String>,
    pub layer: Option<u8>,
    pub color: Option<Rgb>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Rule {
    pub apps: Vec<String>,
    pub mode: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct KeyAction {
    pub name: String,
    pub action: Option<ButtonAction>,
}

/// Tout ce qui est écrit dans le clavier.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct KeyboardProfile {
    pub name: String,
    pub layers: Vec<Layer>,
    pub tap_dances: Vec<TapDance>,
    pub combos: Vec<Combo>,
    pub overrides: Vec<KeyOverride>,
    pub alt_repeats: Vec<AltRepeat>,
    pub macros: Vec<Macro>,
    /// Réglages QMK par numéro (7 : durée de l'appui long, etc.). Absent : valeur du clavier gardée.
    pub settings: BTreeMap<u16, u32>,
    pub light: Option<KeyboardLight>,
}

impl KeyboardProfile {
    fn repair(&mut self) {
        self.layers.truncate(LAYER_MAX);
        if self.layers.is_empty() {
            self.layers.push(Layer::filled("Base", KC_NO));
        }
        for l in &mut self.layers {
            l.keys.resize(KEY_COUNT, KC_TRANSPARENT);
            l.colors.resize(KEY_COUNT, None);
        }
        self.tap_dances.truncate(ENTRY_MAX);
        self.combos.truncate(ENTRY_MAX);
        self.overrides.truncate(ENTRY_MAX);
        self.alt_repeats.truncate(ENTRY_MAX);
        self.macros.truncate(MACRO_MAX);
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Layer {
    pub name: String,
    pub keys: Vec<u16>,
    /// `None` : l'animation du clavier reste visible.
    pub colors: Vec<Option<Rgb>>,
}

impl Layer {
    pub fn filled(name: impl Into<String>, key: u16) -> Self {
        Self {
            name: name.into(),
            keys: vec![key; KEY_COUNT],
            colors: vec![None; KEY_COUNT],
        }
    }
}

/// Une touche, jusqu'à quatre gestes. `term` : délai en ms.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct TapDance {
    pub name: String,
    pub tap: u16,
    pub hold: u16,
    pub double_tap: u16,
    pub tap_hold: u16,
    pub term: u16,
}

impl Default for TapDance {
    fn default() -> Self {
        Self {
            name: String::new(),
            tap: 0,
            hold: 0,
            double_tap: 0,
            tap_hold: 0,
            term: 200,
        }
    }
}

/// Plusieurs touches appuyées ensemble en produisent une autre.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Combo {
    pub keys: [u16; 4],
    pub output: u16,
}

/// Une touche en remplace une autre quand certains modificateurs sont tenus.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct KeyOverride {
    pub trigger: u16,
    pub replacement: u16,
    /// Un bit par couche.
    pub layers: u16,
    pub mods: u8,
    pub negative_mods: u8,
    pub suppressed_mods: u8,
    pub options: u8,
}

impl Default for KeyOverride {
    fn default() -> Self {
        Self {
            trigger: 0,
            replacement: 0,
            layers: 0xFFFF,
            mods: 0,
            negative_mods: 0,
            suppressed_mods: 0,
            // Actif, et déclenché par la touche ou le modificateur, comme le firmware par défaut.
            options: 0b1000_0111,
        }
    }
}

/// Ce que produit « répéter autrement » après une touche donnée.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct AltRepeat {
    pub key: u16,
    pub alt: u16,
    pub mods: u8,
    pub options: u8,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Macro {
    pub name: String,
    pub steps: Vec<MacroStep>,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum MacroStep {
    Tap { key: u16 },
    Down { key: u16 },
    Up { key: u16 },
    Delay { ms: u16 },
}

/// Animation générale, sous les couleurs de couche. Numéros d'effet de VialRGB.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct KeyboardLight {
    pub effect: u16,
    pub speed: u8,
    pub hue: u8,
    pub sat: u8,
    pub val: u8,
}

/// Mode de frappe en cours, et retour au précédent quand une règle cesse de s'appliquer.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ModeState {
    current: Option<String>,
    /// `Some` tant qu'une règle s'applique : le mode d'avant.
    before_rule: Option<Option<String>>,
}

impl ModeState {
    /// Mode en cours ; le premier de la liste tant que rien n'a été choisi.
    pub fn current<'a>(&self, cfg: &'a KeyboardConfig) -> Option<&'a Mode> {
        self.current.as_deref().and_then(|n| cfg.mode(n)).or(cfg.modes.first())
    }

    /// `false` tant qu'aucun mode n'a été appliqué depuis le lancement.
    pub fn chosen(&self) -> bool {
        self.current.is_some()
    }

    pub fn set(&mut self, name: &str) {
        self.current = Some(name.to_owned());
    }

    pub fn next(&self, cfg: &KeyboardConfig) -> Option<String> {
        let current = &self.current(cfg)?.name;
        let i = cfg.modes.iter().position(|m| &m.name == current)?;
        Some(cfg.modes[(i + 1) % cfg.modes.len()].name.clone())
    }

    /// L'application au premier plan a changé : mode à appliquer, s'il y en a un.
    pub fn on_focus(&mut self, cfg: &KeyboardConfig, exe: &str) -> Option<String> {
        let current = self.current(cfg).map(|m| m.name.clone());
        let wanted = match cfg.mode_for_app(exe) {
            Some(mode) => {
                self.before_rule.get_or_insert_with(|| current.clone());
                Some(mode.name.clone())
            }
            None => self.before_rule.take()?,
        }?;
        (Some(&wanted) != current.as_ref()).then_some(wanted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> KeyboardConfig {
        let mode = |name: &str| Mode {
            name: name.into(),
            ..Mode::default()
        };
        KeyboardConfig {
            modes: vec![mode("Bépo"), mode("Azerty"), mode("Qwerty")],
            rules: vec![
                Rule {
                    apps: vec!["jeu.exe".into(), "Autre.exe".into()],
                    mode: "Qwerty".into(),
                },
                Rule {
                    apps: vec!["compta.exe".into()],
                    mode: "Azerty".into(),
                },
            ],
            ..KeyboardConfig::default()
        }
    }

    #[test]
    fn matrix_has_no_duplicate() {
        let set: std::collections::HashSet<_> = MATRIX.iter().collect();
        assert_eq!(set.len(), KEY_COUNT);
        assert!(MATRIX.iter().all(|&(r, c)| r < 12 && c < 7));
    }

    #[test]
    fn next_cycles_from_the_first_mode() {
        let c = cfg();
        let mut s = ModeState::default();
        for expected in ["Azerty", "Qwerty", "Bépo"] {
            let n = s.next(&c).unwrap();
            assert_eq!(n, expected);
            s.set(&n);
        }
    }

    #[test]
    fn rule_applies_then_gives_back_the_previous_mode() {
        let c = cfg();
        let mut s = ModeState::default();
        s.set("Azerty");
        assert_eq!(s.on_focus(&c, "JEU.exe").as_deref(), Some("Qwerty"));
        s.set("Qwerty");
        // D'une règle à l'autre, le mode de départ reste mémorisé.
        assert_eq!(s.on_focus(&c, "autre.exe"), None);
        assert_eq!(s.on_focus(&c, "firefox.exe").as_deref(), Some("Azerty"));
        s.set("Azerty");
        assert_eq!(s.on_focus(&c, "code.exe"), None);
    }

    #[test]
    fn rule_restores_the_first_mode_when_nothing_was_chosen() {
        let c = cfg();
        let mut s = ModeState::default();
        s.on_focus(&c, "jeu.exe");
        s.set("Qwerty");
        assert_eq!(s.on_focus(&c, "firefox.exe").as_deref(), Some("Bépo"));
    }

    #[test]
    fn rule_to_a_deleted_mode_is_ignored() {
        let mut c = cfg();
        c.modes.remove(2);
        assert_eq!(ModeState::default().on_focus(&c, "jeu.exe"), None);
    }

    #[test]
    fn repair_fixes_sizes_and_current_profile() {
        let mut c = KeyboardConfig {
            profiles: vec![KeyboardProfile {
                name: "Maison".into(),
                layers: vec![Layer {
                    keys: vec![4],
                    ..Layer::default()
                }],
                ..KeyboardProfile::default()
            }],
            ..KeyboardConfig::default()
        };
        assert!(c.repair());
        assert!(!c.repair());
        let l = &c.current().unwrap().layers[0];
        assert_eq!(
            (l.keys.len(), l.colors.len(), l.keys[0], l.keys[1]),
            (KEY_COUNT, KEY_COUNT, 4, KC_TRANSPARENT)
        );
    }

    #[test]
    fn old_config_without_keyboard_still_loads() {
        let c: crate::config::Config = serde_json::from_str(r#"{"version":1}"#).unwrap();
        assert_eq!(c.keyboard, KeyboardConfig::default());
    }
}
