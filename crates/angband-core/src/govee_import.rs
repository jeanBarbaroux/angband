//! Reprise de la config GoveeControl (`devices.json`, `config.json`, `state.json`) et
//! conversion des actions qui passaient par ses faux `.exe` et `govee.vbs`.
//!
//! Lecture volontairement tolérante : plusieurs écritures d'un même réglage sont acceptées, et ce
//! qui n'est pas compris produit un avertissement. Une action n'est convertie que si sa cible a été
//! reprise ; sinon elle reste telle quelle et continue de passer par l'ancien bricolage.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::config::*;
use crate::govee::*;

/// `%USERPROFILE%\GoveeControl`.
pub fn govee_control_dir() -> PathBuf {
    let base = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("GoveeControl")
}

/// Lit les fichiers du dossier ; un fichier absent est ignoré, un fichier illisible est signalé.
pub fn read_dir(dir: &Path) -> (GoveeConfig, Vec<String>) {
    let mut warnings = Vec::new();
    let mut read = |name: &str| -> Value {
        let text = match std::fs::read_to_string(dir.join(name)) {
            Ok(t) => t,
            Err(e) => {
                warnings.push(format!("{name} : {e}"));
                return Value::Null;
            }
        };
        serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_else(|e| {
            warnings.push(format!("{name} : {e}"));
            Value::Null
        })
    };
    let (devices, config, state) = (read("devices.json"), read("config.json"), read("state.json"));
    let (cfg, more) = import_govee(&devices, &config, &state);
    warnings.extend(more);
    (cfg, warnings)
}

pub fn import_govee(devices: &Value, config: &Value, state: &Value) -> (GoveeConfig, Vec<String>) {
    let mut w = Vec::new();
    let mut out = GoveeConfig {
        lights: lights(devices, &mut w),
        ..GoveeConfig::default()
    };
    if out.lights.is_empty() {
        out.lights = lights(config.get("devices").unwrap_or(&Value::Null), &mut w);
    }
    for (name, members) in named(get(config, &["groups", "groupes"])) {
        let members = get(&members, &["devices", "lights", "members", "ampoules"])
            .cloned()
            .unwrap_or(members);
        let names = if members.as_str() == Some(ALL_LIGHTS) {
            out.lights.iter().map(|l| l.name.clone()).collect()
        } else {
            // Un membre peut être un nom, une adresse MAC ou une IP.
            strings(&members).into_iter().map(|m| light_name(&out, &m)).collect()
        };
        out.groups.insert(name, names);
    }
    for (name, v) in named(get(config, &["presets"])) {
        match look(&v, &out.presets) {
            Some(look) => out.presets.push(Preset { name, look }),
            None => w.push(format!("preset « {name} » non compris : {v}")),
        }
    }
    out.preset_cycle = strings(get(config, &["cycle", "presetCycle", "cyclePresets"]).unwrap_or(&Value::Null));

    let scene_target = scene_target(config, &mut out);
    for (name, v) in named(get(config, &["scenes", "scènes"])) {
        let entries = scene_entries(&v, &scene_target, &out);
        if entries.is_empty() {
            w.push(format!("scène « {name} » non comprise : {v}"));
        } else {
            out.scenes.push(Scene { name, entries });
        }
    }
    out.scene_cycle = strings(get(config, &["sceneCycle"]).unwrap_or(&Value::Null));
    let known = out.clone();
    out.scene_cycle.retain(|s| known.scene(s).is_some());
    out.preset_cycle.retain(|p| known.preset(p).is_some());

    let current = get(state, &["scene", "currentScene", "lastScene"]);
    out.current_scene = match current {
        Some(Value::String(s)) => known.scene(s).map(|s| s.name.clone()),
        _ => None,
    }
    .or_else(|| {
        let i = get(state, &["sceneIndex", "sceneIdx"])?.as_u64()?;
        out.scene_cycle.get(usize::try_from(i).ok()?).cloned()
    });
    (out, w)
}

fn get<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    let map = v.as_object()?;
    keys.iter()
        .find_map(|k| map.iter().find(|(name, _)| name.eq_ignore_ascii_case(k)))
        .map(|(_, v)| v)
        .filter(|v| !v.is_null())
}

fn text(v: &Value, keys: &[&str]) -> Option<String> {
    get(v, keys)?
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Liste de chaînes, ou chaîne seule.
fn strings(v: &Value) -> Vec<String> {
    match v {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a
            .iter()
            .filter_map(|x| x.as_str().map(str::to_owned).or_else(|| text(x, &["name", "nom"])))
            .collect(),
        _ => vec![],
    }
}

/// `{nom: valeur}` ou `[{name: nom, …}]`.
fn named(v: Option<&Value>) -> Vec<(String, Value)> {
    match v {
        Some(Value::Object(m)) => m.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| Some((text(x, &["name", "nom"])?, x.clone())))
            .collect(),
        _ => vec![],
    }
}

fn is_ip(s: &str) -> bool {
    s.parse::<std::net::Ipv4Addr>().is_ok()
}

/// Huit octets hexadécimaux (ou six) séparés par des deux-points.
fn is_mac(s: &str) -> bool {
    let parts: Vec<&str> = s.split(':').collect();
    parts.len() >= 6
        && parts
            .iter()
            .all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()))
}

const IP_KEYS: &[&str] = &["ip", "address", "host", "adresse"];
const ID_KEYS: &[&str] = &["device", "id", "mac", "deviceId"];
const NAME_KEYS: &[&str] = &["name", "nom", "alias", "label", "deviceName"];

fn lights(v: &Value, w: &mut Vec<String>) -> Vec<GoveeLight> {
    // `{devices: […]}` : on descend d'un niveau.
    if let Some(inner) = get(v, &["devices", "lights", "ampoules"]) {
        if inner.is_object() || inner.is_array() {
            return lights(inner, w);
        }
    }
    let entries: Vec<(Option<&str>, &Value)> = match v {
        Value::Object(m) => m.iter().map(|(k, v)| (Some(k.as_str()), v)).collect(),
        Value::Array(a) => a.iter().map(|v| (None, v)).collect(),
        _ => vec![],
    };
    let mut out = Vec::new();
    for (key, v) in entries {
        let plain = v.as_str().map(str::to_owned);
        let pick = |test: fn(&str) -> bool| {
            [plain.as_deref(), key]
                .into_iter()
                .flatten()
                .find(|s| test(s))
                .map(str::to_owned)
        };
        let ip = text(v, IP_KEYS).filter(|s| is_ip(s)).or_else(|| pick(is_ip));
        let mac = text(v, ID_KEYS).filter(|s| is_mac(s)).or_else(|| pick(is_mac));
        let name = text(v, NAME_KEYS).or_else(|| {
            [key, plain.as_deref()]
                .into_iter()
                .flatten()
                .find(|s| !is_ip(s) && !is_mac(s))
                .map(str::to_owned)
        });
        let id = mac.or_else(|| ip.as_ref().map(|ip| format!("ip:{ip}")));
        match (id, name) {
            (Some(id), Some(name)) => out.push(GoveeLight {
                id,
                name,
                ip,
                sku: text(v, &["sku", "model", "modele", "modèle"]).unwrap_or_default(),
            }),
            _ => w.push(format!("ampoule non comprise : {} {v}", key.unwrap_or_default())),
        }
    }
    out
}

/// Nom de l'ampoule désignée par nom, MAC ou IP ; à défaut, le texte d'origine.
fn light_name(cfg: &GoveeConfig, who: &str) -> String {
    cfg.lights
        .iter()
        .find(|l| l.id.eq_ignore_ascii_case(who) || l.ip.as_deref() == Some(who))
        .map_or_else(|| who.to_owned(), |l| l.name.clone())
}

/// Cible des scènes qui n'en précisent pas (`sceneGroup`), sinon toutes les ampoules.
fn scene_target(config: &Value, out: &mut GoveeConfig) -> String {
    match get(config, &["sceneGroup"]) {
        Some(Value::String(s)) if !out.resolve(s).is_empty() => s.clone(),
        Some(v @ Value::Array(_)) => {
            let members: Vec<String> = strings(v).iter().map(|m| light_name(out, m)).collect();
            out.groups.insert("scènes".into(), members);
            "scènes".into()
        }
        _ => ALL_LIGHTS.into(),
    }
}

fn scene_entries(v: &Value, default_target: &str, cfg: &GoveeConfig) -> Vec<SceneEntry> {
    let one = |target: &str, look: Look| SceneEntry {
        target: target.to_owned(),
        look,
        sound: None,
    };
    // Forme de GoveeControl : un état par défaut, remplacé en entier pour les ampoules citées.
    // Celles qui sont hors du groupe des scènes ne sont pas touchées.
    let (default, bulbs) = (get(v, &["default"]), get(v, &["bulbs"]));
    if default.is_some() || bulbs.is_some() {
        let Some(bulbs) = bulbs else {
            let l = default.and_then(|d| look(d, &cfg.presets));
            return l.map(|l| one(default_target, l)).into_iter().collect();
        };
        let ids = cfg.resolve(default_target);
        return cfg
            .lights
            .iter()
            .filter(|l| ids.contains(&l.id))
            .filter_map(|l| {
                let state = get(bulbs, &[&l.name]).or(default)?;
                Some(one(&l.name, look(state, &cfg.presets)?))
            })
            .collect();
    }
    // Une scène peut n'être qu'un état, appliqué au groupe des scènes…
    if let Some(l) = look(v, &cfg.presets) {
        return vec![one(
            &text(v, &["group", "groupe", "target"]).unwrap_or(default_target.into()),
            l,
        )];
    }
    // … ou une table ampoule/groupe → état, directement ou sous une clé.
    let inner = get(v, &["lights", "devices", "ampoules", "states"]).unwrap_or(v);
    match inner {
        Value::Object(m) => m
            .iter()
            .filter_map(|(who, state)| {
                let target = light_name(cfg, who);
                (!cfg.resolve(&target).is_empty())
                    .then(|| look(state, &cfg.presets))
                    .flatten()
                    .map(|l| one(&target, l))
            })
            .collect(),
        Value::Array(a) => a
            .iter()
            .filter_map(|x| {
                let who = text(x, &["name", "nom", "target", "light", "device", "group", "ip"])?;
                Some(one(&light_name(cfg, &who), look(x, &cfg.presets)?))
            })
            .collect(),
        _ => vec![],
    }
}

fn number(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_f64().filter(|f| *f >= 0.0).map(|f| f.round() as u64))
        .or_else(|| v.as_str()?.trim().trim_end_matches(['%', 'K', 'k']).parse().ok())
}

fn rgb(v: &Value) -> Option<Rgb> {
    let byte = |v: &Value| number(v).and_then(|n| u8::try_from(n).ok());
    match v {
        Value::String(s) => Rgb::parse(s).or_else(|| {
            let parts: Vec<u8> = s.split(',').filter_map(|p| p.trim().parse().ok()).collect();
            <[u8; 3]>::try_from(parts).ok().map(|[r, g, b]| Rgb(r, g, b))
        }),
        Value::Array(a) if a.len() == 3 => Some(Rgb(byte(&a[0])?, byte(&a[1])?, byte(&a[2])?)),
        Value::Object(_) => Some(Rgb(
            byte(get(v, &["r"])?)?,
            byte(get(v, &["g"])?)?,
            byte(get(v, &["b"])?)?,
        )),
        _ => None,
    }
}

fn on_off(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => Some(n.as_i64()? != 0),
        Value::String(s) => match s.to_ascii_lowercase().as_str() {
            "on" | "1" | "true" => Some(true),
            "off" | "0" | "false" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// État d'une ampoule : couleur seule, nom de preset, ou objet.
fn look(v: &Value, presets: &[Preset]) -> Option<Look> {
    if let Value::String(s) = v {
        if let Some(p) = presets.iter().find(|p| slug(&p.name) == slug(s)) {
            return Some(p.look.clone());
        }
        if let Some(on) = on_off(v) {
            return Some(Look {
                on: Some(on),
                ..Look::default()
            });
        }
    }
    if let Some(color) = rgb(v) {
        let mut l = Look {
            color: Some(color),
            ..Look::default()
        };
        l.brightness = brightness(v);
        return Some(l);
    }
    let map: &Map<String, Value> = v.as_object()?;
    let mut l = Look::default();
    if let Some(p) = text(v, &["preset"]) {
        l = look(&Value::String(p), presets)?;
    }
    let given = Look {
        on: get(v, &["on", "power", "turn", "state"]).and_then(on_off),
        brightness: brightness(v),
        color: get(v, &["color", "couleur", "rgb", "hex"]).and_then(rgb),
        kelvin: get(
            v,
            &[
                "kelvin",
                "temp",
                "temperature",
                "température",
                "colorTem",
                "colorTemInKelvin",
                "ct",
            ],
        )
        .and_then(number)
        .filter(|k| (1500..=10000).contains(k))
        .map(|k| k as u16),
    };
    l.merge(&given);
    // `colorTemInKelvin: 0` accompagne une couleur : déjà filtré ci-dessus.
    (!map.is_empty() && !l.is_empty()).then_some(l)
}

fn brightness(v: &Value) -> Option<u8> {
    get(v, &["brightness", "bright", "bri", "luminosite", "luminosité", "lum"])
        .and_then(number)
        .map(|n| n.clamp(1, 100) as u8)
}

/// Résultat de la conversion des actions.
#[derive(Debug, Default, PartialEq)]
pub struct Conversion {
    pub converted: usize,
    /// Actions qui dépendent encore de l'ancien bricolage.
    pub left: Vec<String>,
}

/// Remplace, dans tous les profils, les actions GoveeControl reconnues par des actions natives.
pub fn convert_actions(cfg: &mut Config) -> Conversion {
    let mut done = Conversion::default();
    let govee = cfg.govee.clone();
    for profile in cfg.devices.values_mut().flat_map(|d| &mut d.profiles) {
        for action in profile.analog.iter_mut().flatten() {
            let AnalogAction::AppVolume { apps, .. } = action else {
                continue;
            };
            if !apps.iter().any(|a| dimmer_name(a).is_some()) {
                continue;
            }
            let target = match apps.as_slice() {
                [app] => dimmer_name(app).filter(|t| !govee.resolve(t).is_empty()),
                _ => None,
            };
            match target {
                Some(t) => {
                    let name = govee.lights.iter().find(|l| slug(&l.name) == slug(t));
                    *action = AnalogAction::GoveeBrightness {
                        target: name.map_or_else(|| t.to_owned(), |l| l.name.clone()),
                    };
                    done.converted += 1;
                }
                None => done.left.push(format!("{} : {}", profile.name, apps.join(", "))),
            }
        }
        for action in profile.buttons.iter_mut().flatten() {
            let ButtonAction::Run { command } = action else {
                continue;
            };
            let Some(args) = script_args(command) else { continue };
            match button_action(&args, &govee) {
                Some((target, op)) => {
                    *action = ButtonAction::Govee { target, op };
                    done.converted += 1;
                }
                None => done.left.push(format!("{} : {command}", profile.name)),
            }
        }
    }
    done
}

/// `Govee-<nom>.exe` → `<nom>`.
fn dimmer_name(app: &str) -> Option<&str> {
    let head = app.get(..6)?;
    let tail = app.get(app.len().checked_sub(4)?..)?;
    (head.eq_ignore_ascii_case("govee-") && tail.eq_ignore_ascii_case(".exe") && app.len() > 10)
        .then(|| &app[6..app.len() - 4])
}

/// Arguments passés à `govee.vbs` ou `govee.js`, guillemets retirés.
fn script_args(command: &str) -> Option<Vec<String>> {
    let lower = command.to_ascii_lowercase();
    let end = ["govee.vbs", "govee.js"]
        .iter()
        .find_map(|s| lower.find(s).map(|p| p + s.len()))?;
    let rest = command[end..].strip_prefix('"').unwrap_or(&command[end..]);
    let mut args = Vec::new();
    let mut quoted = false;
    let mut cur = String::new();
    for c in rest.chars() {
        match c {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    args.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        args.push(cur);
    }
    Some(args)
}

/// Seules les formes sans ambiguïté sont converties.
fn button_action(args: &[String], cfg: &GoveeConfig) -> Option<(String, GoveeOp)> {
    let all = || ALL_LIGHTS.to_owned();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let verb = |s: &str| {
        Some(match s.to_ascii_lowercase().as_str() {
            "on" => GoveeOp::On,
            "off" => GoveeOp::Off,
            "toggle" => GoveeOp::Toggle,
            _ => return None,
        })
    };
    match args.as_slice() {
        ["scene+"] if !cfg.scenes.is_empty() => Some((all(), GoveeOp::SceneNext)),
        ["scene-"] if !cfg.scenes.is_empty() => Some((all(), GoveeOp::ScenePrev)),
        ["scene", name @ ..] => {
            let name = cfg.scene(&name.join(" "))?.name.clone();
            Some((all(), GoveeOp::Scene { name }))
        }
        [a, b] => {
            // « on cuisine » ou « cuisine on ».
            let (op, target) = verb(a).map(|op| (op, b)).or_else(|| verb(b).map(|op| (op, a)))?;
            (!cfg.resolve(target).is_empty()).then(|| ((*target).to_owned(), op))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::legacy::import_legacy;
    use serde_json::json;

    const MAC: &str = "1F:80:C5:32:32:36:72:4E";

    fn names(c: &GoveeConfig) -> Vec<(&str, &str)> {
        c.lights.iter().map(|l| (l.name.as_str(), l.id.as_str())).collect()
    }

    #[test]
    fn devices_accept_several_shapes() {
        let none = Value::Null;
        for devices in [
            json!([{"name":"cuisine","ip":"10.0.0.2","device":MAC,"sku":"H6008"}]),
            json!({"cuisine":{"ip":"10.0.0.2","mac":MAC}}),
            json!({"devices":[{"nom":"cuisine","ip":"10.0.0.2","id":MAC}]}),
            json!({(MAC):{"name":"cuisine","ip":"10.0.0.2"}}),
            json!({(MAC):"cuisine"}),
            json!({"cuisine":MAC}),
        ] {
            let (c, w) = import_govee(&devices, &none, &none);
            assert_eq!(names(&c), [("cuisine", MAC)], "{devices}");
            assert!(w.is_empty(), "{w:?}");
        }
        let (c, _) = import_govee(&json!({"cuisine":"10.0.0.2"}), &none, &none);
        assert_eq!(names(&c), [("cuisine", "ip:10.0.0.2")]);
        assert_eq!(c.lights[0].ip.as_deref(), Some("10.0.0.2"));
    }

    #[test]
    fn unreadable_light_is_reported() {
        let (c, w) = import_govee(&json!([{"foo":1}]), &Value::Null, &Value::Null);
        assert!(c.lights.is_empty());
        assert_eq!(w.len(), 1);
    }

    #[test]
    fn looks_accept_several_shapes() {
        let red = Some(Rgb(255, 0, 0));
        for v in [
            json!("#ff0000"),
            json!([255, 0, 0]),
            json!({"r":255,"g":0,"b":0}),
            json!({"color":"ff0000"}),
            json!({"color":{"r":255,"g":0,"b":0},"colorTemInKelvin":0}),
        ] {
            assert_eq!(look(&v, &[]).unwrap().color, red, "{v}");
        }
        let l = look(&json!({"temp":4000,"brightness":30}), &[]).unwrap();
        assert_eq!((l.kelvin, l.brightness, l.color), (Some(4000), Some(30), None));
        assert_eq!(look(&json!({"foo":1}), &[]), None);
    }

    fn full() -> (GoveeConfig, Vec<String>) {
        import_govee(
            &json!({"ordinateur":"10.0.0.1","cuisine":"10.0.0.2","cheminee-interieur":"10.0.0.3",
                    "cheminee-exterieur":"10.0.0.4","chambre":"10.0.0.5","chambre-fenetre":"10.0.0.6",
                    "chambre-interieur":"10.0.0.7"}),
            &json!({
                "groups":{"salon":["ordinateur","10.0.0.2"]},
                "presets":{"rouge":"#ff0000","lecture":{"temp":3000,"brightness":80}},
                "cycle":["rouge","lecture","inconnu"],
                "scenes":{"orange":{"color":"#ff8000"},"mixte":{"cuisine":"rouge","salon":"off"},"bizarre":3},
                "sceneCycle":["orange","mixte"],"sceneGroup":"salon"
            }),
            &json!({"scene":"mixte"}),
        )
    }

    #[test]
    fn imports_groups_presets_scenes_and_state() {
        let (c, w) = full();
        assert_eq!(c.groups["salon"], ["ordinateur", "cuisine"]);
        assert_eq!(c.presets.len(), 2);
        assert_eq!(c.preset_cycle, ["rouge", "lecture"]);
        assert_eq!(c.scene("orange").unwrap().entries[0].target, "salon");
        let mixed = &c.scene("mixte").unwrap().entries;
        assert!(mixed.iter().any(|e| e.target == "salon" && e.look.on == Some(false)));
        assert!(mixed
            .iter()
            .any(|e| e.target == "cuisine" && e.look.color == Some(Rgb(255, 0, 0))));
        assert_eq!(c.current_scene.as_deref(), Some("mixte"));
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(w[0].contains("bizarre"));
    }

    /// Les vrais fichiers de Jean, adresses changées : la chambre est hors de `sceneGroup`.
    fn real() -> (GoveeConfig, Vec<String>) {
        import_govee(
            &json!({
                "AA:BB:CC:DD:EE:FF:00:01":{"ip":"10.0.0.1","sku":"H6008","name":"ordinateur"},
                "AA:BB:CC:DD:EE:FF:00:02":{"ip":"10.0.0.2","sku":"H6008","name":"chambre-fenetre"},
                "AA:BB:CC:DD:EE:FF:00:03":{"ip":"10.0.0.3","sku":"H6008","name":"cuisine"}
            }),
            &json!({
                "groups":{"all":"*","hors-chambre":["ordinateur","cuisine"]},
                "presets":{"nuit":{"bright":10,"color":"ff6a00"}},
                "scenes":{
                    "orange":{"default":{"color":"ff7f00"}},
                    "ocean":{"default":{"color":"0060ff","bright":50},
                             "bulbs":{"ordinateur":{"color":"0020ff"},"chambre-fenetre":{"color":"00c0ff"}}},
                    "partielle":{"bulbs":{"cuisine":{"temp":2700}}}
                },
                "sceneCycle":["orange","ocean"],"sceneGroup":"hors-chambre"
            }),
            &json!({"cycle:cuisine":5,"scene":"orange"}),
        )
    }

    #[test]
    fn default_scene_applies_to_the_scene_group() {
        let (c, w) = real();
        assert_eq!(w, Vec::<String>::new());
        let scene = c.scene("orange").unwrap();
        assert_eq!(scene.entries.len(), 1);
        assert_eq!(scene.entries[0].target, "hors-chambre");
        assert_eq!(scene.entries[0].look.color, Some(Rgb(0xff, 0x7f, 0)));
        assert_eq!(c.scene_cycle, ["orange", "ocean"]);
        assert_eq!(c.current_scene.as_deref(), Some("orange"));
    }

    #[test]
    fn bulbs_replace_the_default_and_stay_in_the_scene_group() {
        let (c, _) = real();
        let entries = |name: &str| {
            let scene = c.scene(name).unwrap();
            let one = |e: &SceneEntry| (e.target.clone(), e.look.color, e.look.brightness, e.look.kelvin);
            scene.entries.iter().map(one).collect::<Vec<_>>()
        };
        assert_eq!(
            entries("ocean"),
            [
                ("ordinateur".into(), Some(Rgb(0, 0x20, 0xff)), None, None),
                ("cuisine".into(), Some(Rgb(0, 0x60, 0xff)), Some(50), None),
            ]
        );
        assert_eq!(entries("partielle"), [("cuisine".into(), None, None, Some(2700))]);
    }

    #[test]
    fn bright_is_a_brightness() {
        assert_eq!(real().0.preset("nuit").unwrap().look.brightness, Some(10));
    }

    #[test]
    fn star_group_holds_every_light() {
        let (c, _) = real();
        assert_eq!(c.resolve("all").len(), 3);
    }

    #[test]
    fn jean_actions_become_native() {
        let (mut cfg, _) = import_legacy(include_str!("../tests/fixtures/save-jean.json")).unwrap();
        cfg.govee = full().0;
        let done = convert_actions(&mut cfg);
        // 7 sliders et 6 boutons sur Salon et Chambre.
        assert_eq!((done.converted, done.left), (13, vec![]));
        let salon = cfg.devices["TESTSERIAL01"].profile("Salon").unwrap();
        assert_eq!(
            salon.analog[7],
            Some(AnalogAction::GoveeBrightness {
                target: "cheminee-interieur".into()
            })
        );
        let ops: Vec<_> = salon.buttons[2..]
            .iter()
            .map(|b| match b {
                Some(ButtonAction::Govee { op, .. }) => op.clone(),
                b => panic!("{b:?}"),
            })
            .collect();
        assert_eq!(
            ops,
            [
                GoveeOp::ScenePrev,
                GoveeOp::Scene { name: "orange".into() },
                GoveeOp::SceneNext
            ]
        );
        assert_eq!(convert_actions(&mut cfg), Conversion::default());
    }

    #[test]
    fn unknown_targets_keep_the_old_action() {
        let (mut cfg, _) = import_legacy(include_str!("../tests/fixtures/save-jean.json")).unwrap();
        let before = cfg.clone();
        let done = convert_actions(&mut cfg);
        assert_eq!(cfg, before);
        assert_eq!((done.converted, done.left.len()), (0, 13));
    }

    #[test]
    fn script_arguments() {
        let args = |c: &str| script_args(c).unwrap();
        assert_eq!(
            args(r#"wscript.exe "C:\a b\govee.vbs" scene "bleu nuit""#),
            ["scene", "bleu nuit"]
        );
        assert_eq!(script_args("notepad.exe"), None);
        let (c, _) = full();
        let op = |a: &[&str]| button_action(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &c);
        assert_eq!(op(&["cuisine", "toggle"]), Some(("cuisine".into(), GoveeOp::Toggle)));
        assert_eq!(op(&["off", "salon"]), Some(("salon".into(), GoveeOp::Off)));
        assert_eq!(op(&["off", "garage"]), None);
        assert_eq!(op(&["scene", "inconnue"]), None);
    }
}
