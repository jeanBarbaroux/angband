//! Encodage de l'éclairage pour la PCPanel Pro.

use angband_hid::Packet;

use crate::config::{KnobLight, Lighting, LightingMode, LogoLight, Rgb, SliderLight};

const PREFIX_PRO: u8 = 5;
const MODE_ANIMATION: u8 = 4;
const PART_SLIDER: u8 = 0;
const PART_SLIDER_LABEL: u8 = 1;
const PART_KNOB: u8 = 2;
const PART_LOGO: u8 = 3;
const SLOT: usize = 7;
const UNSET: u8 = 0xff;

/// Paquets d'éclairage pour une configuration (couleurs brutes, sans mise à l'échelle).
pub fn encode_pro(l: &Lighting) -> Vec<Packet> {
    let anim = |bytes: &[u8]| packet(&[&[PREFIX_PRO, MODE_ANIMATION], bytes].concat());
    match l.mode {
        LightingMode::AllColor => vec![anim(&[2, l.all_color.0, l.all_color.1, l.all_color.2])],
        LightingMode::AllRainbow => {
            let r = &l.rainbow;
            let kind = if r.vertical { 2 } else { 1 };
            vec![anim(&[
                kind,
                r.phase_shift,
                UNSET,
                r.brightness,
                r.speed,
                r.reverse as u8,
            ])]
        }
        LightingMode::AllWave => {
            let w = &l.wave;
            vec![anim(&[
                3,
                w.hue,
                UNSET,
                w.brightness,
                w.speed,
                w.reverse as u8,
                w.bounce as u8,
            ])]
        }
        LightingMode::AllBreath => {
            let b = &l.breath;
            vec![anim(&[4, b.hue, UNSET, b.brightness, b.speed])]
        }
        LightingMode::Custom => vec![
            slots(
                PART_KNOB,
                l.knobs.iter().map(|k| match *k {
                    KnobLight::Static { color } => slot(1, color, None),
                    KnobLight::VolumeGradient { from, to } => slot(2, from, Some(to)),
                }),
            ),
            slots(PART_SLIDER_LABEL, l.slider_labels.iter().map(|&c| slot(1, c, None))),
            slots(
                PART_SLIDER,
                l.sliders.iter().map(|s| match *s {
                    SliderLight::Static { color } => slot(1, color, Some(color)),
                    SliderLight::VolumeGradient { from, to } => slot(3, from, Some(to)),
                }),
            ),
            packet(&match l.logo {
                LogoLight::Static { color: Rgb(r, g, b) } => vec![PREFIX_PRO, PART_LOGO, 1, r, g, b],
                LogoLight::Rainbow { brightness, speed } => vec![PREFIX_PRO, PART_LOGO, 2, UNSET, brightness, speed],
                LogoLight::Breath { hue, brightness, speed } => {
                    vec![PREFIX_PRO, PART_LOGO, 3, hue, UNSET, brightness, speed]
                }
            }),
        ],
    }
}

fn packet(bytes: &[u8]) -> Packet {
    let mut p = [0u8; 64];
    p[..bytes.len()].copy_from_slice(bytes);
    p
}

fn slot(kind: u8, a: Rgb, b: Option<Rgb>) -> [u8; SLOT] {
    let b = b.unwrap_or(Rgb::BLACK);
    [kind, a.0, a.1, a.2, b.0, b.1, b.2]
}

fn slots(part: u8, items: impl Iterator<Item = [u8; SLOT]>) -> Packet {
    let mut bytes = vec![PREFIX_PRO, part];
    items.for_each(|s| bytes.extend_from_slice(&s));
    packet(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::*;

    const ORANGE: Rgb = Rgb(0xff, 0x80, 0x00);

    fn custom() -> Lighting {
        Lighting::default()
    }

    #[test]
    fn packets_are_64_bytes_and_custom_has_four_in_order() {
        let p = encode_pro(&custom());
        assert_eq!(p.len(), 4);
        let kinds: Vec<_> = p.iter().map(|x| (x[0], x[1])).collect();
        assert_eq!(kinds, [(5, 2), (5, 1), (5, 0), (5, 3)]);
    }

    #[test]
    fn custom_knob_static_and_gradient() {
        let mut l = custom();
        l.knobs[0] = KnobLight::Static { color: ORANGE };
        l.knobs[3] = KnobLight::VolumeGradient {
            from: Rgb(0, 0, 0),
            to: Rgb(255, 255, 255),
        };
        let p = &encode_pro(&l)[0];
        assert_eq!(&p[2..9], &[1, 0xff, 0x80, 0, 0, 0, 0]);
        assert_eq!(&p[2 + 3 * 7..2 + 4 * 7], &[2, 0, 0, 0, 0xff, 0xff, 0xff]);
        assert!(p[2 + 5 * 7..].iter().all(|&b| b == 0));
    }

    #[test]
    fn custom_slider_labels() {
        let mut l = custom();
        l.slider_labels[1] = ORANGE;
        let p = &encode_pro(&l)[1];
        assert_eq!(&p[2..9], &[1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(&p[9..16], &[1, 0xff, 0x80, 0, 0, 0, 0]);
    }

    #[test]
    fn custom_slider_static_and_volume_gradient() {
        let mut l = custom();
        l.sliders[0] = SliderLight::Static { color: ORANGE };
        l.sliders[1] = SliderLight::VolumeGradient {
            from: ORANGE,
            to: Rgb(1, 2, 3),
        };
        let p = &encode_pro(&l)[2];
        assert_eq!(&p[2..9], &[1, 0xff, 0x80, 0, 0xff, 0x80, 0]);
        assert_eq!(&p[9..16], &[3, 0xff, 0x80, 0, 1, 2, 3]);
    }

    #[test]
    fn logo_forms() {
        let mut l = custom();
        l.logo = LogoLight::Static { color: ORANGE };
        assert_eq!(&encode_pro(&l)[3][..6], &[5, 3, 1, 0xff, 0x80, 0]);
        l.logo = LogoLight::Rainbow {
            brightness: 200,
            speed: 4,
        };
        assert_eq!(&encode_pro(&l)[3][..6], &[5, 3, 2, 0xff, 200, 4]);
        l.logo = LogoLight::Breath {
            hue: 9,
            brightness: 100,
            speed: 2,
        };
        assert_eq!(&encode_pro(&l)[3][..7], &[5, 3, 3, 9, 0xff, 100, 2]);
    }

    #[test]
    fn all_color_bytes() {
        let l = Lighting {
            mode: LightingMode::AllColor,
            all_color: ORANGE,
            ..custom()
        };
        let p = encode_pro(&l);
        assert_eq!(p.len(), 1);
        assert_eq!(&p[0][..7], &[5, 4, 2, 0xff, 0x80, 0, 0]);
    }

    #[test]
    fn all_rainbow_bytes() {
        let mut l = Lighting {
            mode: LightingMode::AllRainbow,
            ..custom()
        };
        l.rainbow = Rainbow {
            phase_shift: 3,
            brightness: 200,
            speed: 5,
            reverse: true,
            vertical: false,
        };
        assert_eq!(&encode_pro(&l)[0][..8], &[5, 4, 1, 3, 0xff, 200, 5, 1]);
        l.rainbow.vertical = true;
        assert_eq!(encode_pro(&l)[0][2], 2);
    }

    #[test]
    fn all_wave_bytes() {
        let mut l = Lighting {
            mode: LightingMode::AllWave,
            ..custom()
        };
        l.wave = Wave {
            hue: 10,
            brightness: 200,
            speed: 5,
            reverse: false,
            bounce: true,
        };
        assert_eq!(&encode_pro(&l)[0][..10], &[5, 4, 3, 10, 0xff, 200, 5, 0, 1, 0]);
    }

    #[test]
    fn all_breath_bytes() {
        let mut l = Lighting {
            mode: LightingMode::AllBreath,
            ..custom()
        };
        l.breath = Breath {
            hue: 10,
            brightness: 200,
            speed: 5,
        };
        assert_eq!(&encode_pro(&l)[0][..8], &[5, 4, 4, 10, 0xff, 200, 5, 0]);
    }
}
