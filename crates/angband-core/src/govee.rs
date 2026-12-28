//! Modèle Govee : ampoules, groupes, presets, scènes, et traduction des actions en commandes.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::config::Rgb;
use crate::sound::SoundLook;

/// Cible spéciale : toutes les ampoules connues.
pub const ALL_LIGHTS: &str = "*";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct GoveeConfig {
    /// `true` quand la config GoveeControl a été reprise (ou n'est plus à proposer).
    pub imported: bool,
    pub lights: Vec<GoveeLight>,
    /// Nom du groupe → noms d'ampoules.
    pub groups: BTreeMap<String, Vec<String>>,
    pub presets: Vec<Preset>,
    pub preset_cycle: Vec<String>,
    pub scenes: Vec<Scene>,
    pub scene_cycle: Vec<String>,
    pub current_scene: Option<String>,
    /// Dernier preset appliqué par cible (position des cycles).
    pub current_presets: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct GoveeLight {
    /// Adresse MAC annoncée par l'ampoule, ou `ip:<adresse>` tant qu'elle est inconnue.
    pub id: String,
    pub name: String,
    pub ip: Option<String>,
    pub sku: String,
}

/// État voulu ou connu d'une ampoule ; `None` = inchangé / inconnu.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Look {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brightness: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Rgb>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kelvin: Option<u16>,
}

impl Look {
    pub fn is_empty(&self) -> bool {
        *self == Look::default()
    }

    /// Slider → luminosité ; 0 éteint l'ampoule.
    pub fn from_level(level: f32) -> Look {
        match (level.clamp(0.0, 1.0) * 100.0).round() as u8 {
            0 => Look {
                on: Some(false),
                ..Look::default()
            },
            b => Look {
                brightness: Some(b),
                ..Look::default()
            },
        }
    }

    /// Applique `other` par-dessus. Couleur et température s'excluent.
    pub fn merge(&mut self, other: &Look) {
        if other.on.is_some() {
            self.on = other.on;
        }
        if other.brightness.is_some() {
            self.brightness = other.brightness;
        }
        if other.color.is_some() {
            self.color = other.color;
            self.kelvin = None;
        }
        if other.kelvin.is_some() {
            self.kelvin = other.kelvin;
            self.color = None;
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub name: String,
    pub look: Look,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Scene {
    pub name: String,
    pub entries: Vec<SceneEntry>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SceneEntry {
    pub target: String,
    pub look: Look,
    /// Suit le son au lieu d'appliquer `look`, gardé pour le jour où on y revient.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound: Option<SoundLook>,
}

impl SceneEntry {
    fn act(&self) -> GoveeAct {
        match &self.sound {
            Some(s) => GoveeAct::Sound(s.clone()),
            None => GoveeAct::Set(self.look.clone()),
        }
    }
}

/// Ce que fait un bouton sur sa cible (les scènes portent leurs propres cibles).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GoveeOp {
    On,
    Off,
    Toggle,
    Brightness { delta: i8 },
    Color { color: Rgb },
    Temperature { kelvin: u16 },
    Preset { name: String },
    PresetCycle,
    PresetPrev,
    Scene { name: String },
    SceneNext,
    ScenePrev,
}

/// Commande prête pour le service Govee : `ids` désigne des ampoules par identifiant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GoveeCommand {
    pub ids: Vec<String>,
    pub act: GoveeAct,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GoveeAct {
    /// Fixe l'état ; une ampoule qui suivait le son s'arrête.
    Set(Look),
    /// Allume ou éteint. Une ampoule qui suit le son le retrouve en se rallumant.
    Power(bool),
    Toggle,
    /// Suit le son jusqu'au prochain réglage.
    Sound(SoundLook),
    Step(i8),
}

/// Ampoule vue sur le réseau.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeenLight {
    pub id: String,
    pub ip: String,
    pub sku: String,
}

/// Forme comparable d'un nom : minuscules, sans accents, mots séparés par des tirets.
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars().flat_map(char::to_lowercase) {
        let c = match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
            'ç' => 'c',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' | 'õ' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            // Accents combinants (texte décomposé).
            '\u{300}'..='\u{36f}' => continue,
            c => c,
        };
        if c.is_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_owned()
}

fn next_name(cycle: &[String], current: Option<&str>, step: isize) -> Option<String> {
    let len = cycle.len() as isize;
    if len == 0 {
        return None;
    }
    let pos = current.and_then(|c| cycle.iter().position(|n| slug(n) == slug(c)));
    let next = match pos {
        Some(p) => (p as isize + step).rem_euclid(len),
        None if step < 0 => len - 1,
        None => 0,
    };
    cycle.get(next as usize).cloned()
}

impl GoveeConfig {
    /// Identifiants des ampoules visées ; vide si la cible est inconnue.
    pub fn resolve(&self, target: &str) -> Vec<String> {
        if target == ALL_LIGHTS {
            return self.lights.iter().map(|l| l.id.clone()).collect();
        }
        let wanted = slug(target);
        if let Some(l) = self.lights.iter().find(|l| slug(&l.name) == wanted) {
            return vec![l.id.clone()];
        }
        let Some((_, members)) = self.groups.iter().find(|(name, _)| slug(name) == wanted) else {
            return vec![];
        };
        let members: Vec<String> = members.iter().map(|m| slug(m)).collect();
        self.lights
            .iter()
            .filter(|l| members.contains(&slug(&l.name)))
            .map(|l| l.id.clone())
            .collect()
    }

    pub fn preset(&self, name: &str) -> Option<&Preset> {
        self.presets.iter().find(|p| slug(&p.name) == slug(name))
    }

    pub fn scene(&self, name: &str) -> Option<&Scene> {
        self.scenes.iter().find(|s| slug(&s.name) == slug(name))
    }

    fn scene_order(&self) -> Vec<String> {
        if self.scene_cycle.is_empty() {
            self.scenes.iter().map(|s| s.name.clone()).collect()
        } else {
            self.scene_cycle.clone()
        }
    }

    fn preset_order(&self) -> Vec<String> {
        if self.preset_cycle.is_empty() {
            self.presets.iter().map(|p| p.name.clone()).collect()
        } else {
            self.preset_cycle.clone()
        }
    }

    /// Traduit une action en commandes et avance la position des cycles.
    /// `Err` porte le nom de ce qui est introuvable.
    pub fn plan(&mut self, target: &str, op: &GoveeOp) -> Result<Vec<GoveeCommand>, String> {
        let set = |look: Look| GoveeAct::Set(look);
        let act = match op {
            GoveeOp::On | GoveeOp::Off => GoveeAct::Power(*op == GoveeOp::On),
            GoveeOp::Toggle => GoveeAct::Toggle,
            GoveeOp::Brightness { delta } => GoveeAct::Step(*delta),
            GoveeOp::Color { color } => set(Look {
                color: Some(*color),
                ..Look::default()
            }),
            GoveeOp::Temperature { kelvin } => set(Look {
                kelvin: Some(*kelvin),
                ..Look::default()
            }),
            GoveeOp::Preset { name } => return self.apply_preset(target, name),
            GoveeOp::PresetCycle | GoveeOp::PresetPrev => {
                let step = if *op == GoveeOp::PresetCycle { 1 } else { -1 };
                let current = self.current_presets.get(target).map(String::as_str);
                let name = next_name(&self.preset_order(), current, step).ok_or("aucun preset")?;
                return self.apply_preset(target, &name);
            }
            GoveeOp::Scene { name } => return self.apply_scene(name),
            GoveeOp::SceneNext | GoveeOp::ScenePrev => {
                let step = if *op == GoveeOp::SceneNext { 1 } else { -1 };
                let name = next_name(&self.scene_order(), self.current_scene.as_deref(), step).ok_or("aucune scène")?;
                return self.apply_scene(&name);
            }
        };
        Ok(vec![self.command(target, act)?])
    }

    pub fn command(&self, target: &str, act: GoveeAct) -> Result<GoveeCommand, String> {
        let ids = self.resolve(target);
        if ids.is_empty() {
            return Err(format!("ampoule ou groupe « {target} »"));
        }
        Ok(GoveeCommand { ids, act })
    }

    fn apply_preset(&mut self, target: &str, name: &str) -> Result<Vec<GoveeCommand>, String> {
        let p = self.preset(name).ok_or_else(|| format!("preset « {name} »"))?.clone();
        let cmd = self.command(target, GoveeAct::Set(p.look))?;
        self.current_presets.insert(target.to_owned(), p.name);
        Ok(vec![cmd])
    }

    fn apply_scene(&mut self, name: &str) -> Result<Vec<GoveeCommand>, String> {
        let s = self.scene(name).ok_or_else(|| format!("scène « {name} »"))?.clone();
        // Une ampoule absente n'empêche pas le reste de la scène.
        let cmds: Vec<GoveeCommand> = s
            .entries
            .iter()
            .filter_map(|e| self.command(&e.target, e.act()).ok())
            .collect();
        if cmds.is_empty() {
            return Err(format!("ampoules de la scène « {name} »"));
        }
        self.current_scene = Some(s.name);
        Ok(cmds)
    }

    /// Met à jour IP et modèles, ajoute les nouvelles ampoules. `true` si quelque chose a changé.
    pub fn merge_seen(&mut self, seen: &[SeenLight]) -> bool {
        let before = self.lights.clone();
        for s in seen {
            let by_id = self.lights.iter().position(|l| l.id.eq_ignore_ascii_case(&s.id));
            // Ampoule importée sans adresse MAC : reconnue par son IP.
            let found = by_id.or_else(|| self.lights.iter().position(|l| l.id == format!("ip:{}", s.ip)));
            match found {
                Some(i) => {
                    let l = &mut self.lights[i];
                    if by_id.is_none() {
                        l.id = s.id.clone();
                    }
                    l.ip = Some(s.ip.clone());
                    if !s.sku.is_empty() {
                        l.sku = s.sku.clone();
                    }
                }
                None => {
                    let hex: String = s.id.chars().filter(char::is_ascii_alphanumeric).collect();
                    let tail = &hex[hex.len().saturating_sub(4)..];
                    let sku = if s.sku.is_empty() { "Govee" } else { &s.sku };
                    self.lights.push(GoveeLight {
                        id: s.id.clone(),
                        name: format!("{sku} {tail}"),
                        ip: Some(s.ip.clone()),
                        sku: s.sku.clone(),
                    });
                }
            }
        }
        self.lights != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn light(id: &str, name: &str) -> GoveeLight {
        GoveeLight {
            id: id.into(),
            name: name.into(),
            ip: Some("10.0.0.1".into()),
            sku: "H6008".into(),
        }
    }

    fn color(c: Rgb) -> Look {
        Look {
            color: Some(c),
            ..Look::default()
        }
    }

    fn cfg() -> GoveeConfig {
        let scene = |name: &str, c| Scene {
            name: name.into(),
            entries: vec![SceneEntry {
                target: "salon".into(),
                look: color(c),
                sound: None,
            }],
        };
        GoveeConfig {
            lights: vec![
                light("A", "Cuisine"),
                light("B", "Cheminée intérieur"),
                light("C", "Chambre"),
            ],
            groups: [("Salon".to_owned(), vec!["cuisine".into(), "cheminee-interieur".into()])].into(),
            presets: vec![
                Preset {
                    name: "rouge".into(),
                    look: color(Rgb(255, 0, 0)),
                },
                Preset {
                    name: "bleu".into(),
                    look: color(Rgb(0, 0, 255)),
                },
            ],
            scenes: vec![
                scene("orange", Rgb(255, 128, 0)),
                scene("nuit", Rgb(0, 0, 9)),
                scene("jour", Rgb(9, 9, 9)),
            ],
            ..GoveeConfig::default()
        }
    }

    #[test]
    fn slug_ignores_accents_and_separators() {
        assert_eq!(slug("Cheminée  Intérieur"), "cheminee-interieur");
        assert_eq!(slug("chemine\u{301}e_interieur "), "cheminee-interieur");
    }

    #[test]
    fn resolves_lights_groups_and_all() {
        let c = cfg();
        assert_eq!(c.resolve("cheminee-interieur"), ["B"]);
        assert_eq!(c.resolve("salon"), ["A", "B"]);
        assert_eq!(c.resolve(ALL_LIGHTS), ["A", "B", "C"]);
        assert!(c.resolve("garage").is_empty());
    }

    #[test]
    fn slider_zero_turns_off() {
        assert_eq!(Look::from_level(0.0).on, Some(false));
        assert_eq!(Look::from_level(0.0).brightness, None);
        assert_eq!(Look::from_level(0.5).brightness, Some(50));
        assert_eq!(Look::from_level(1.0).brightness, Some(100));
    }

    #[test]
    fn scenes_cycle_both_ways_from_current() {
        let mut c = cfg();
        c.plan(ALL_LIGHTS, &GoveeOp::Scene { name: "Orange".into() }).unwrap();
        assert_eq!(c.current_scene.as_deref(), Some("orange"));
        c.plan(ALL_LIGHTS, &GoveeOp::ScenePrev).unwrap();
        assert_eq!(c.current_scene.as_deref(), Some("jour"));
        let cmds = c.plan(ALL_LIGHTS, &GoveeOp::SceneNext).unwrap();
        assert_eq!(c.current_scene.as_deref(), Some("orange"));
        assert_eq!(cmds[0].ids, ["A", "B"]);
    }

    #[test]
    fn sound_entry_follows_the_sound_instead_of_its_look() {
        let mut c = cfg();
        c.scenes[0].entries[0].sound = Some(SoundLook::default());
        let cmds = c.plan(ALL_LIGHTS, &GoveeOp::Scene { name: "orange".into() }).unwrap();
        assert_eq!(cmds[0].act, GoveeAct::Sound(SoundLook::default()));
    }

    #[test]
    fn scenes_saved_before_sound_still_load() {
        let old = r##"{"target":"salon","look":{"color":"#ff8000"}}"##;
        let e: SceneEntry = serde_json::from_str(old).unwrap();
        assert_eq!(e.sound, None);
        assert_eq!(serde_json::to_string(&e).unwrap(), old);
    }

    #[test]
    fn preset_cycle_position_is_per_target() {
        let mut c = cfg();
        c.plan("cuisine", &GoveeOp::PresetCycle).unwrap();
        c.plan("cuisine", &GoveeOp::PresetCycle).unwrap();
        c.plan("chambre", &GoveeOp::PresetCycle).unwrap();
        assert_eq!(c.current_presets["cuisine"], "bleu");
        assert_eq!(c.current_presets["chambre"], "rouge");
        c.plan("cuisine", &GoveeOp::PresetPrev).unwrap();
        assert_eq!(c.current_presets["cuisine"], "rouge");
    }

    #[test]
    fn unknown_names_do_not_move_the_cycle() {
        let mut c = cfg();
        assert!(c.plan(ALL_LIGHTS, &GoveeOp::Scene { name: "x".into() }).is_err());
        assert!(c.plan("garage", &GoveeOp::On).is_err());
        assert_eq!(c.current_scene, None);
    }

    #[test]
    fn color_and_temperature_exclude_each_other() {
        let mut l = color(Rgb(1, 2, 3));
        l.merge(&Look {
            kelvin: Some(4000),
            ..Look::default()
        });
        assert_eq!((l.color, l.kelvin), (None, Some(4000)));
    }

    #[test]
    fn seen_lights_update_ip_adopt_mac_and_get_added() {
        let mut c = cfg();
        c.lights.push(GoveeLight {
            id: "ip:10.0.0.9".into(),
            name: "Bureau".into(),
            ip: Some("10.0.0.9".into()),
            sku: String::new(),
        });
        let seen = |id: &str, ip: &str| SeenLight {
            id: id.into(),
            ip: ip.into(),
            sku: "H6008".into(),
        };
        let all = [
            seen("a", "10.0.0.7"),
            seen("AA:BB:CC:DD", "10.0.0.9"),
            seen("11:22:33:44", "10.0.0.8"),
        ];
        assert!(c.merge_seen(&all));
        assert_eq!(c.lights[0].ip.as_deref(), Some("10.0.0.7"));
        assert_eq!(c.lights[3].id, "AA:BB:CC:DD");
        assert_eq!(c.lights[3].name, "Bureau");
        assert_eq!(c.lights[4].name, "H6008 3344");
        assert!(!c.merge_seen(&all));
    }
}
