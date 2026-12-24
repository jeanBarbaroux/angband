//! Contenu du clavier tel qu'il est stocké, et conversion depuis et vers un profil.

use std::collections::BTreeMap;

use angband_core::config::Rgb;
use angband_core::keyboard::*;

use crate::proto::Caps;

const ROWS: usize = 12;
const COLS: usize = 7;
pub const LAYER_BYTES: usize = ROWS * COLS * 2;

/// Position (ligne, colonne) de la touche éclairée par chaque LED.
#[rustfmt::skip]
const LEDS: [(u8, u8); KEY_COUNT] = [
    (0, 0), (1, 0), (2, 0), (3, 0), (4, 0), (0, 1), (1, 1), (2, 1), (3, 1), (4, 1), (0, 2), (1, 2), (2, 2), (3, 2), (4, 2),
    (0, 3), (1, 3), (2, 3), (3, 3), (4, 3), (0, 4), (1, 4), (2, 4), (3, 4), (4, 4), (0, 5), (1, 5), (2, 5), (3, 5),
    (0, 6), (1, 6), (2, 6), (5, 0), (5, 1), (5, 2), (5, 3),
    (6, 6), (7, 6), (8, 6), (9, 6), (10, 6), (6, 5), (7, 5), (8, 5), (9, 5), (10, 5), (6, 4), (7, 4), (8, 4), (9, 4), (10, 4),
    (6, 3), (7, 3), (8, 3), (9, 3), (10, 3), (6, 2), (7, 2), (8, 2), (9, 2), (10, 2), (6, 1), (7, 1), (8, 1), (9, 1),
    (6, 0), (7, 0), (8, 0), (11, 6), (11, 5), (11, 4), (11, 3),
];

pub fn key_at(row: u8, col: u8) -> Option<usize> {
    MATRIX.iter().position(|m| *m == (row, col))
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Image {
    /// Codes de touche en gros-boutiste, couche par couche.
    pub keymap: Vec<u8>,
    /// Teinte, saturation, valeur par couche et par LED ; zéro : pas de couleur.
    pub colors: Vec<Vec<[u8; 3]>>,
    pub entries: [Vec<[u8; 10]>; 4],
    pub macros: Vec<u8>,
    pub settings: BTreeMap<u16, u32>,
    pub light: [u8; 6],
}

#[derive(Debug, thiserror::Error, PartialEq)]
#[error("les macros prennent {used} octets, le clavier en accepte {max}")]
pub struct MacrosTooLong {
    pub used: usize,
    pub max: usize,
}

/// Ce qui doit être dans le clavier pour ce profil. Ce que le profil ne règle pas reste comme dans `now`.
pub fn image_of(p: &KeyboardProfile, caps: &Caps, now: &Image) -> Result<Image, MacrosTooLong> {
    let layers = usize::from(caps.layers);
    let mut keymap = Vec::with_capacity(layers * LAYER_BYTES);
    let mut colors = Vec::with_capacity(layers);
    for i in 0..layers {
        let layer = p.layers.get(i);
        let mut grid = [[KC_NO; COLS]; ROWS];
        for (k, (row, col)) in MATRIX.iter().enumerate() {
            grid[usize::from(*row)][usize::from(*col)] =
                layer.and_then(|l| l.keys.get(k)).copied().unwrap_or(KC_TRANSPARENT);
        }
        keymap.extend(grid.iter().flatten().flat_map(|k| k.to_be_bytes()));
        let of_led = |(row, col): &(u8, u8)| {
            let color = key_at(*row, *col).and_then(|k| *layer?.colors.get(k)?);
            color.map_or([0; 3], to_hsv)
        };
        colors.push(LEDS.iter().map(of_led).take(usize::from(caps.leds)).collect());
    }
    let rows = |n: u8, used: Vec<[u8; 10]>, empty: [u8; 10]| {
        let mut v = used;
        v.resize(usize::from(n), empty);
        v
    };
    let dance = |d: &TapDance| words([d.tap, d.hold, d.double_tap, d.tap_hold, d.term]);
    let ko = |o: &KeyOverride| {
        let mut e = words([o.trigger, o.replacement, o.layers, 0, 0]);
        e[6..].copy_from_slice(&[o.mods, o.negative_mods, o.suppressed_mods, o.options]);
        e
    };
    let entries = [
        rows(
            caps.entries[0],
            p.tap_dances.iter().map(dance).collect(),
            dance(&TapDance::default()),
        ),
        rows(
            caps.entries[1],
            p.combos
                .iter()
                .map(|c| words([c.keys[0], c.keys[1], c.keys[2], c.keys[3], c.output]))
                .collect(),
            [0; 10],
        ),
        rows(
            caps.entries[2],
            p.overrides.iter().map(ko).collect(),
            ko(&KeyOverride {
                options: 0b0000_0111, // inactif
                ..KeyOverride::default()
            }),
        ),
        rows(
            caps.entries[3],
            p.alt_repeats
                .iter()
                .map(|a| {
                    let mut e = words([a.key, a.alt, 0, 0, 0]);
                    e[4] = a.mods;
                    e[5] = a.options;
                    e
                })
                .collect(),
            [0; 10],
        ),
    ];
    let mut settings = now.settings.clone();
    for (id, value) in &p.settings {
        // Un réglage inconnu de ce firmware serait refusé à chaque écriture.
        settings.entry(*id).and_modify(|v| *v = *value);
    }
    Ok(Image {
        keymap,
        colors,
        entries,
        macros: encode_macros(&p.macros, caps)?,
        settings,
        light: p.light.map_or(now.light, |l| {
            let [lo, hi] = l.effect.to_le_bytes();
            [lo, hi, l.speed, l.hue, l.sat, l.val]
        }),
    })
}

/// Reprend le contenu du clavier dans un profil. Les couches et cases vides de la fin sont omises.
pub fn profile_of(img: &Image) -> KeyboardProfile {
    let mut layers: Vec<Layer> = img
        .keymap
        .as_chunks::<LAYER_BYTES>()
        .0
        .iter()
        .zip(&img.colors)
        .enumerate()
        .map(|(i, (bytes, colors))| Layer {
            name: if i == 0 { "Base".into() } else { format!("Couche {i}") },
            keys: MATRIX
                .iter()
                .map(|(r, c)| {
                    let at = (usize::from(*r) * COLS + usize::from(*c)) * 2;
                    u16::from_be_bytes([bytes[at], bytes[at + 1]])
                })
                .collect(),
            colors: MATRIX
                .iter()
                .map(|m| {
                    let led = LEDS.iter().position(|l| l == m)?;
                    colors.get(led).filter(|c| **c != [0; 3]).map(|c| from_hsv(*c))
                })
                .collect(),
        })
        .collect();
    while layers.len() > 1
        && layers.last().is_some_and(|l| {
            l.keys.iter().all(|k| matches!(*k, KC_NO | KC_TRANSPARENT)) && l.colors.iter().all(Option::is_none)
        })
    {
        layers.pop();
    }
    let word = |e: &[u8; 10], i: usize| u16::from_le_bytes([e[i * 2], e[i * 2 + 1]]);
    let light = img.light;
    KeyboardProfile {
        name: String::new(),
        layers,
        tap_dances: used(
            &img.entries[0],
            |e| e[..8] != [0; 8],
            |e| TapDance {
                name: String::new(),
                tap: word(e, 0),
                hold: word(e, 1),
                double_tap: word(e, 2),
                tap_hold: word(e, 3),
                term: word(e, 4),
            },
        ),
        combos: used(
            &img.entries[1],
            |e| *e != [0; 10],
            |e| Combo {
                keys: [word(e, 0), word(e, 1), word(e, 2), word(e, 3)],
                output: word(e, 4),
            },
        ),
        overrides: used(
            &img.entries[2],
            |e| e[..4] != [0; 4],
            |e| KeyOverride {
                trigger: word(e, 0),
                replacement: word(e, 1),
                layers: word(e, 2),
                mods: e[6],
                negative_mods: e[7],
                suppressed_mods: e[8],
                options: e[9],
            },
        ),
        alt_repeats: used(
            &img.entries[3],
            |e| e[..4] != [0; 4],
            |e| AltRepeat {
                key: word(e, 0),
                alt: word(e, 1),
                mods: e[4],
                options: e[5],
            },
        ),
        macros: decode_macros(&img.macros),
        settings: img.settings.clone(),
        light: Some(KeyboardLight {
            effect: u16::from_le_bytes([light[0], light[1]]),
            speed: light[2],
            hue: light[3],
            sat: light[4],
            val: light[5],
        }),
    }
}

/// Cases converties, sans les vides de la fin (les numéros des autres doivent rester les mêmes).
fn used<T>(rows: &[[u8; 10]], is_used: fn(&[u8; 10]) -> bool, f: impl Fn(&[u8; 10]) -> T) -> Vec<T> {
    let n = rows.iter().rposition(is_used).map_or(0, |i| i + 1);
    rows[..n].iter().map(f).collect()
}

fn words(w: [u16; 5]) -> [u8; 10] {
    let mut out = [0; 10];
    for (o, v) in out.as_chunks_mut::<2>().0.iter_mut().zip(w) {
        o.copy_from_slice(&v.to_le_bytes());
    }
    out
}

// --- Macros ------------------------------------------------------------------
// Suite de macros terminées par un zéro. Chaque étape commence par 1 ; aucun autre octet nul.

fn encode_macros(macros: &[Macro], caps: &Caps) -> Result<Vec<u8>, MacrosTooLong> {
    let mut out = Vec::new();
    for i in 0..usize::from(caps.macros) {
        for step in macros.get(i).map_or(&[][..], |m| &m.steps) {
            encode_step(step, &mut out);
        }
        out.push(0);
    }
    let max = usize::from(caps.macro_bytes);
    if out.len() > max {
        return Err(MacrosTooLong { used: out.len(), max });
    }
    out.resize(max, 0);
    Ok(out)
}

fn encode_step(step: &MacroStep, out: &mut Vec<u8>) {
    let (code, key) = match *step {
        MacroStep::Tap { key } => (1, key),
        MacroStep::Down { key } => (2, key),
        MacroStep::Up { key } => (3, key),
        MacroStep::Delay { ms } => {
            let ms = ms.min(255 * 254);
            out.extend([1, 4, (ms % 255) as u8 + 1, (ms / 255) as u8 + 1]);
            return;
        }
    };
    match key.to_le_bytes() {
        [0, 0] => {}
        [lo, 0] => out.extend([1, code, lo]),
        // Un octet nul couperait la macro : 0xNN00 s'écrit 0xFFNN.
        [0, hi] => out.extend([1, code + 4, hi, 0xFF]),
        [lo, hi] => out.extend([1, code + 4, lo, hi]),
    }
}

fn decode_macros(bytes: &[u8]) -> Vec<Macro> {
    let mut out: Vec<Macro> = Vec::new();
    let mut steps = Vec::new();
    let mut it = bytes.iter().copied();
    while let Some(b) = it.next() {
        if b == 0 {
            out.push(Macro {
                name: String::new(),
                steps: std::mem::take(&mut steps),
            });
            if out.len() == MACRO_MAX {
                break;
            }
            continue;
        }
        if b != 1 {
            tracing::warn!("macro : caractère {b} ignoré (texte brut non repris)");
            continue;
        }
        let Some(code) = it.next() else { break };
        let mut byte = || it.next().unwrap_or(0);
        let step = match code {
            1..=3 => key_step(code, u16::from(byte())),
            4 => {
                let (lo, hi) = (byte(), byte());
                MacroStep::Delay {
                    ms: u16::from(lo.saturating_sub(1)) + u16::from(hi.saturating_sub(1)) * 255,
                }
            }
            5..=7 => match (byte(), byte()) {
                (hi, 0xFF) => key_step(code - 4, u16::from(hi) << 8),
                (lo, hi) => key_step(code - 4, u16::from_le_bytes([lo, hi])),
            },
            _ => break,
        };
        steps.push(step);
    }
    let n = out.iter().rposition(|m| !m.steps.is_empty()).map_or(0, |i| i + 1);
    out.truncate(n);
    out
}

fn key_step(code: u8, key: u16) -> MacroStep {
    match code {
        1 => MacroStep::Tap { key },
        2 => MacroStep::Down { key },
        _ => MacroStep::Up { key },
    }
}

// --- Couleurs ----------------------------------------------------------------

/// Teinte, saturation, valeur sur 255. Le noir garde une teinte de 1 : `0 0 0` veut dire « pas de couleur ».
pub fn to_hsv(Rgb(r, g, b): Rgb) -> [u8; 3] {
    let (r, g, b) = (f32::from(r), f32::from(g), f32::from(b));
    let max = r.max(g).max(b);
    let delta = max - r.min(g).min(b);
    if max == 0.0 {
        return [1, 0, 0];
    }
    let hue = if delta == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        (b - r) / delta + 2.0
    } else {
        (r - g) / delta + 4.0
    };
    [
        (hue / 6.0 * 256.0).round() as u32 as u8,
        (delta / max * 255.0).round() as u8,
        max as u8,
    ]
}

pub fn from_hsv([h, s, v]: [u8; 3]) -> Rgb {
    let hue = f32::from(h) / 256.0 * 6.0;
    let (s, v) = (f32::from(s) / 255.0, f32::from(v));
    let channel = |n: f32| {
        let k = (n + hue).rem_euclid(6.0);
        (v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)).round() as u8
    };
    Rgb(channel(5.0), channel(3.0), channel(1.0))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const CAPS: Caps = Caps {
        layers: 16,
        macros: 32,
        macro_bytes: 4096,
        entries: [32; 4],
        leds: 72,
    };

    /// Un profil qui remplit chaque rubrique.
    pub fn sample() -> KeyboardProfile {
        let mut base = Layer::filled("Base", 4);
        base.keys[71] = 0x5221;
        base.colors[0] = Some(Rgb(255, 0, 0));
        base.colors[71] = Some(Rgb(0, 255, 255)); // teinte sans arrondi
        KeyboardProfile {
            layers: vec![base, Layer::filled("Couche 1", 5)],
            tap_dances: vec![
                TapDance::default(),
                TapDance {
                    tap: 4,
                    hold: 0x5221,
                    ..TapDance::default()
                },
            ],
            combos: vec![Combo {
                keys: [4, 5, 0, 0],
                output: 41,
            }],
            overrides: vec![KeyOverride {
                trigger: 42,
                replacement: 76,
                mods: 2,
                ..KeyOverride::default()
            }],
            alt_repeats: vec![AltRepeat {
                key: 80,
                alt: 79,
                mods: 0,
                options: 8,
            }],
            macros: vec![Macro {
                name: String::new(),
                steps: vec![
                    MacroStep::Down { key: 225 },
                    MacroStep::Tap { key: 0x0204 },
                    MacroStep::Up { key: 225 },
                    MacroStep::Tap { key: 0x7C00 },
                    MacroStep::Delay { ms: 1234 },
                ],
            }],
            settings: BTreeMap::from([(7, 180)]),
            light: Some(KeyboardLight {
                effect: 2,
                speed: 100,
                hue: 10,
                sat: 200,
                val: 150,
            }),
            ..KeyboardProfile::default()
        }
    }

    #[test]
    fn profile_survives_a_round_trip() {
        let now = Image {
            settings: BTreeMap::from([(7, 200)]),
            ..Image::default()
        };
        assert_eq!(profile_of(&image_of(&sample(), &CAPS, &now).unwrap()), sample());
    }

    #[test]
    fn each_led_lights_an_existing_key() {
        let all: std::collections::HashSet<_> = LEDS.iter().filter_map(|(r, c)| key_at(*r, *c)).collect();
        assert_eq!(all.len(), KEY_COUNT);
    }

    #[test]
    fn unknown_setting_is_not_sent() {
        let img = image_of(&sample(), &CAPS, &Image::default()).unwrap();
        assert!(img.settings.is_empty());
    }

    #[test]
    fn macro_bytes_contain_no_stray_zero() {
        let bytes = encode_macros(&sample().macros, &CAPS).unwrap();
        let end = bytes.iter().position(|b| *b == 0).unwrap();
        assert_eq!(
            bytes[..end],
            [1, 2, 225, 1, 5, 4, 2, 1, 3, 225, 1, 5, 0x7C, 0xFF, 1, 4, 215, 5]
        );
        assert!(bytes[end..].iter().all(|b| *b == 0));
    }

    #[test]
    fn too_many_macros_are_refused() {
        let long = Macro {
            steps: vec![MacroStep::Tap { key: 4 }; 2000],
            ..Macro::default()
        };
        assert_eq!(
            encode_macros(&[long], &CAPS),
            Err(MacrosTooLong { used: 6032, max: 4096 })
        );
    }

    #[test]
    fn colours() {
        assert_eq!(to_hsv(Rgb(255, 0, 0)), [0, 255, 255]);
        assert_eq!(to_hsv(Rgb(0, 0, 255)), [171, 255, 255]);
        assert_eq!(to_hsv(Rgb::BLACK), [1, 0, 0]);
        assert_eq!(from_hsv([1, 0, 0]), Rgb::BLACK);
        for c in [Rgb(255, 128, 0), Rgb(12, 200, 90), Rgb(255, 255, 255)] {
            let Rgb(r, g, b) = from_hsv(to_hsv(c));
            assert!(r.abs_diff(c.0) < 5 && g.abs_diff(c.1) < 5 && b.abs_diff(c.2) < 5, "{c}");
        }
    }
}
