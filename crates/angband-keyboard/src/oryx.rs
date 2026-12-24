//! Reprise, une fois, d'un layout Oryx (réponse JSON de son API publique).

use std::collections::HashMap;

use angband_core::config::Rgb;
use angband_core::keyboard::*;
use serde_json::Value;

/// Noms QMK et codes en hexadécimal, tirés de `keycodes.h`, `keymap_bepo.h` et `keymap_french.h` de QMK.
const NAMES: &str = include_str!("keynames.tsv");

/// Ordre d'Oryx (moitié gauche puis moitié droite) vers celui d'Angband.
#[rustfmt::skip]
const ORDER: [usize; KEY_COUNT] = [
    0, 1, 2, 3, 4, 5, 6, 14, 15, 16, 17, 18, 19, 20, 28, 29, 30, 31, 32, 33, 34, 42, 43, 44, 45, 46, 47,
    54, 55, 56, 57, 58, 59, 66, 67, 68,
    7, 8, 9, 10, 11, 12, 13, 21, 22, 23, 24, 25, 26, 27, 35, 36, 37, 38, 39, 40, 41, 48, 49, 50, 51, 52, 53,
    61, 62, 63, 64, 65, 60, 69, 70, 71,
];

pub struct Import {
    pub profile: KeyboardProfile,
    /// Ce qui n'a pas pu être repris à l'identique.
    pub warnings: Vec<String>,
}

/// `(identifiant, révision)` d'une adresse `https://configure.zsa.io/moonlander/layouts/ABC/xyz/0`
/// ou d'un identifiant seul.
pub fn parse_link(link: &str) -> Option<(String, String)> {
    let link = link.trim();
    let rest = link.split_once("/layouts/").map_or(link, |(_, r)| r);
    let mut parts = rest.split(['/', '?', '#']).filter(|p| !p.is_empty());
    let ok = |s: &&str| s.len() <= 24 && s.bytes().all(|b| b.is_ascii_alphanumeric());
    let id = parts.next().filter(ok)?;
    let rev = parts.next().filter(ok).unwrap_or("latest");
    Some((id.to_owned(), rev.to_owned()))
}

/// Corps de la requête à envoyer à `https://oryx.zsa.io/graphql`.
pub fn query(id: &str, revision: &str) -> String {
    const Q: &str = "query($h:String!,$r:String!){layout(hashId:$h,geometry:\"moonlander\",revisionId:$r)\
        {title revision{layers{title position color keys} combos{keyIndices layerIdx trigger}}}}";
    serde_json::json!({ "query": Q, "variables": { "h": id, "r": revision } }).to_string()
}

pub fn import(json: &str) -> Result<Import, String> {
    let v: Value = serde_json::from_str(json).map_err(|e| format!("réponse d'Oryx illisible : {e}"))?;
    let layout = &v["data"]["layout"];
    let mut layers: Vec<&Value> = match layout["revision"]["layers"].as_array() {
        Some(l) if !l.is_empty() => l.iter().collect(),
        _ => return Err("Layout introuvable. S'il est privé, rends-le public le temps de la reprise.".into()),
    };
    layers.sort_by_key(|l| l["position"].as_i64().unwrap_or(0));
    let mut c = Converter {
        names: NAMES
            .lines()
            .filter_map(|l| l.split_once('\t'))
            .filter_map(|(n, h)| Some((n, u16::from_str_radix(h, 16).ok()?)))
            .collect(),
        profile: KeyboardProfile {
            name: text(&layout["title"]).unwrap_or("Oryx").to_owned(),
            ..KeyboardProfile::default()
        },
        warnings: Vec::new(),
    };
    if layers.len() > LAYER_MAX {
        c.warnings
            .push(format!("{} couches sur {} reprises", LAYER_MAX, layers.len()));
    }
    for (i, l) in layers.iter().take(LAYER_MAX).enumerate() {
        c.layer(i, l);
    }
    c.combos(&layout["revision"]["combos"]);
    Ok(Import {
        profile: c.profile,
        warnings: c.warnings,
    })
}

struct Converter {
    names: HashMap<&'static str, u16>,
    profile: KeyboardProfile,
    warnings: Vec<String>,
}

fn text(v: &Value) -> Option<&str> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty())
}

fn color(v: &Value) -> Option<Rgb> {
    text(v).and_then(Rgb::parse)
}

impl Converter {
    fn layer(&mut self, index: usize, l: &Value) {
        let name = match text(&l["title"]) {
            Some(t) if t != "Layer" => t.to_owned(),
            _ if index == 0 => "Base".to_owned(),
            _ => format!("Couche {index}"),
        };
        let mut layer = Layer::filled(name.clone(), KC_TRANSPARENT);
        let layer_color = color(&l["color"]);
        for (n, k) in l["keys"].as_array().into_iter().flatten().take(KEY_COUNT).enumerate() {
            let place = format!("{name}, touche {}", n + 1);
            layer.keys[ORDER[n]] = self.key(k, &place);
            layer.colors[ORDER[n]] = color(&k["glowColor"]).or(layer_color);
        }
        self.profile.layers.push(layer);
    }

    fn key(&mut self, k: &Value, place: &str) -> u16 {
        let mut step = |name: &str| {
            let a = &k[name];
            text(&a["code"]).map(|_| self.action(a, place))
        };
        let (tap, hold) = (step("tap"), step("hold"));
        let (double_tap, tap_hold) = (step("doubleTap"), step("tapHold"));
        if double_tap.is_none() && tap_hold.is_none() {
            return match (tap, hold) {
                // Dans Oryx, une touche vide laisse passer celle de la couche du dessous.
                (None, None) => KC_TRANSPARENT,
                (Some(t), None) => t,
                (None, Some(h)) => h,
                (Some(t), Some(h)) => combine(t, h).unwrap_or_else(|| self.dance(k, [t, h, 0, 0], place)),
            };
        }
        let or0 = |x: Option<u16>| x.unwrap_or(KC_NO);
        self.dance(k, [or0(tap), or0(hold), or0(double_tap), or0(tap_hold)], place)
    }

    fn dance(&mut self, k: &Value, [tap, hold, double_tap, tap_hold]: [u16; 4], place: &str) -> u16 {
        let d = TapDance {
            name: String::new(),
            tap,
            hold,
            double_tap,
            tap_hold,
            term: k["tappingTerm"].as_u64().and_then(|t| t.try_into().ok()).unwrap_or(200),
        };
        let all = &mut self.profile.tap_dances;
        let i = all.iter().position(|e| *e == d).unwrap_or_else(|| {
            all.push(d);
            all.len() - 1
        });
        if i >= ENTRY_MAX {
            all.truncate(ENTRY_MAX);
            self.warnings.push(format!(
                "{place} : plus de place pour un double appui, seul l'appui simple est repris"
            ));
            return tap;
        }
        0x5700 | i as u16
    }

    fn action(&mut self, a: &Value, place: &str) -> u16 {
        let code = text(&a["code"]).unwrap_or_default();
        if !a["macro"].is_null() {
            self.warnings.push(format!("{place} : macro à refaire"));
            return KC_NO;
        }
        let layer = a["layer"].as_u64().unwrap_or(0) as u16 & 0x0F;
        let base = match code {
            "TO" => 0x5200 | layer,
            "MO" => 0x5220 | layer,
            "DF" => 0x5240 | layer,
            "TG" => 0x5260 | layer,
            "OSL" => 0x5280 | layer,
            "TT" => 0x52C0 | layer,
            "ALL_T" | "KC_HYPR" => 0x0F00,
            "MEH_T" | "KC_MEH" => 0x0700,
            _ => match self.names.get(code) {
                Some(c) => *c,
                None => {
                    self.warnings
                        .push(format!("{place} : « {code} » inconnu, touche laissée vide"));
                    return KC_NO;
                }
            },
        };
        let mods = modifiers(&a["modifiers"]);
        if mods == 0 || base > 0x1FFF {
            base
        } else {
            base | mods << 8
        }
    }

    fn combos(&mut self, combos: &Value) {
        for c in combos.as_array().into_iter().flatten() {
            let layer = c["layerIdx"].as_u64().unwrap_or(0) as usize;
            let Some(keys) = self.profile.layers.get(layer).map(|l| l.keys.clone()) else {
                continue;
            };
            let inputs: Vec<u16> = c["keyIndices"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|i| Some(keys[*ORDER.get(i.as_u64()? as usize)?]))
                .collect();
            let output = self.action(&c["trigger"], "Combo");
            if !(2..=4).contains(&inputs.len()) || output == KC_NO || self.profile.combos.len() == ENTRY_MAX {
                self.warnings.push("un combo n'a pas pu être repris".into());
                continue;
            }
            let mut combo = Combo {
                output,
                ..Combo::default()
            };
            combo.keys[..inputs.len()].copy_from_slice(&inputs);
            self.profile.combos.push(combo);
        }
    }
}

/// Modificateurs QMK sur 5 bits : Ctrl, Maj, Alt, Win, puis « côté droit ».
fn modifiers(v: &Value) -> u16 {
    let on = |k: &str| v[k].as_bool().unwrap_or(false);
    let side = |s: &str| {
        ["Ctrl", "Shift", "Alt", "Gui"]
            .iter()
            .enumerate()
            .filter(|(_, m)| on(&format!("{s}{m}")))
            .fold(0, |acc, (i, _)| acc | 1 << i)
    };
    match (side("left"), side("right")) {
        (0, 0) => 0,
        (0, r) => r | 0x10,
        (l, r) => l | r,
    }
}

/// Appui court et appui long en un seul code, quand QMK le permet.
fn combine(tap: u16, hold: u16) -> Option<u16> {
    if tap > 0xFF {
        return None;
    }
    match hold {
        0x5220..=0x522F => Some(0x4000 | (hold & 0x0F) << 8 | tap),
        0xE0..=0xE3 => Some(0x2000 | 1 << (hold - 0xE0 + 8) | tap),
        0xE4..=0xE7 => Some(0x3000 | 1 << (hold - 0xE4 + 8) | tap),
        // Ctrl+Maj+Alt(+Win) sans autre touche.
        0x0100..=0x1FFF if hold & 0xFF == 0 => Some(0x2000 | hold | tap),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn run(keys: Value) -> Import {
        let layer = |keys: &Value| json!({ "title": "Layer", "position": 0, "color": null, "keys": keys });
        import(
            &json!({ "data": { "layout": { "title": "Mon layout", "revision": { "layers": [layer(&keys)] } } } })
                .to_string(),
        )
        .unwrap()
    }

    #[test]
    fn order_is_a_permutation() {
        let mut o = ORDER;
        o.sort_unstable();
        assert!(o.iter().enumerate().all(|(i, v)| i == *v));
        // Première touche de la moitié droite, puis les deux touches rouges.
        assert_eq!(
            (MATRIX[ORDER[36]], MATRIX[ORDER[32]], MATRIX[ORDER[68]]),
            ((6, 0), (5, 3), (11, 3))
        );
    }

    #[test]
    fn converts_each_kind_of_key() {
        let r = run(json!([
            { "tap": { "code": "KC_A" }, "glowColor": "#FF0000" },
            { "tap": { "code": "KC_Z" }, "hold": { "code": "KC_LEFT_CTRL" } },
            { "tap": { "code": "KC_GRAVE" }, "hold": { "code": "MO", "layer": 1 } },
            { "tap": { "code": "TG", "layer": 2 } },
            { "hold": { "code": "ALL_T" } },
            { "tap": { "code": "KC_C", "modifiers": { "leftCtrl": true, "leftShift": false } } },
            { "tap": { "code": "BP_EACU" } },
            { "tap": { "code": "KC_A" }, "doubleTap": { "code": "KC_B" }, "tappingTerm": 150 },
            { "tap": { "code": "KC_INCONNU" } },
            { "tap": null, "hold": null },
        ]));
        let k = |i: usize| r.profile.layers[0].keys[ORDER[i]];
        assert_eq!(
            [k(0), k(1), k(2), k(3), k(4), k(5), k(6), k(7), k(8), k(9)],
            [0x04, 0x211D, 0x4135, 0x5262, 0x0F00, 0x0106, 0x1A, 0x5700, 0, 1]
        );
        assert_eq!(r.profile.layers[0].colors[0], Some(Rgb(255, 0, 0)));
        assert_eq!(
            (r.profile.tap_dances[0].double_tap, r.profile.tap_dances[0].term),
            (5, 150)
        );
        assert_eq!(r.warnings.len(), 1);
        assert_eq!(
            (r.profile.name.as_str(), r.profile.layers[0].name.as_str()),
            ("Mon layout", "Base")
        );
    }

    /// Oryx emploie encore des noms que QMK a changés.
    #[test]
    fn former_qmk_names_are_known() {
        let names = [
            "BP_ECUT",
            "BP_DQOT",
            "BP_LGIL",
            "BP_DCRC",
            "BP_APOS",
            "FR_CCIRC",
            "KC_MS_BTN1",
        ];
        let keys: Vec<Value> = names.iter().map(|n| json!({ "tap": { "code": n } })).collect();
        assert_eq!(run(json!(keys)).warnings, Vec::<String>::new());
    }

    #[test]
    fn private_layout_is_explained() {
        assert!(import(r#"{"data":{"layout":null}}"#).is_err_and(|e| e.contains("privé")));
        assert!(import("<html>").is_err());
    }

    #[test]
    fn links() {
        let ok = |a: &str, b: &str| Some((a.to_owned(), b.to_owned()));
        assert_eq!(
            parse_link("https://configure.zsa.io/moonlander/layouts/AbC12/xYz9/0"),
            ok("AbC12", "xYz9")
        );
        assert_eq!(parse_link(" AbC12 "), ok("AbC12", "latest"));
        assert_eq!(parse_link("https://exemple.fr/a b\" & calc"), None);
        assert_eq!(parse_link(""), None);
    }
}
