//! Lumière qui suit le son : du niveau sonore à la luminosité et à la couleur, sans à-coup.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::config::Rgb;
use crate::govee::Look;

/// En dessous, le PC est considéré comme silencieux.
const PC_SILENCE: f32 = -60.0;
/// Son du PC, en secondes, à partir duquel il passe devant le micro : un simple « ding » ne suffit pas.
const PC_TAKES: f32 = 1.0;
/// Silence du PC, en secondes, après lequel le micro prend le relais.
const PC_KEEPS: f32 = 5.0;
/// Écart, en décibels, entre la lumière la plus basse et la plus haute : il se resserre sur ce qui
/// joue, pour qu'une musique au volume régulier fasse bouger la lumière elle aussi.
const RANGE_MAX: f32 = 24.0;
const RANGE_MIN: f32 = 6.0;
/// Un son plus faible que ce niveau n'amène jamais la lumière à son maximum.
const LOUDEST_MIN: f32 = -35.0;
/// Le bruit de fond d'une pièce ne dépasse pas ce niveau ; au-delà, c'est un son à suivre.
const ROOM_MAX: f32 = -45.0;
/// Un trou dans les mesures (veille du PC) ne fait pas sauter la lumière.
const MAX_STEP: f32 = 0.2;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum SoundSource {
    /// Le son du PC, ou celui de la pièce quand le PC est silencieux.
    #[default]
    Auto,
    Pc,
    Room,
}

/// Comment une ampoule suit le son.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct SoundLook {
    pub source: SoundSource,
    pub calm: Rgb,
    pub loud: Rgb,
    /// Luminosité dans le silence, puis au plus fort.
    pub min: u8,
    pub max: u8,
    /// 0 : très lent ; 100 : vif.
    pub speed: u8,
}

impl Default for SoundLook {
    fn default() -> Self {
        Self {
            source: SoundSource::Auto,
            calm: Rgb(255, 122, 40),
            loud: Rgb(214, 72, 150),
            min: 15,
            max: 90,
            speed: 50,
        }
    }
}

/// Crêtes mesurées, de 0 à 1 ; `None` quand la source n'est pas écoutée.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Levels {
    pub pc: Option<f32>,
    pub room: Option<f32>,
}

/// Ce qu'il faut écouter en ce moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Listen {
    pub pc: bool,
    pub room: bool,
}

/// Fraction du chemin parcourue en `dt` vers une valeur, avec cette constante de temps.
fn toward(dt: f32, tau: f32) -> f32 {
    1.0 - (-dt / tau).exp()
}

/// Situe un niveau, de 0 à 1, entre le plus faible et le plus fort de ce qui vient de jouer.
#[derive(Clone, Copy, Debug)]
struct Gauge {
    /// Niveau à peine lissé.
    db: f32,
    softest: f32,
    loudest: f32,
    /// Bruit de fond ; suivi seulement pour le micro.
    background: Option<f32>,
    value: f32,
}

impl Gauge {
    fn new(background: Option<f32>) -> Self {
        Self {
            db: PC_SILENCE,
            softest: -20.0 - RANGE_MAX,
            loudest: -20.0,
            background,
            value: 0.0,
        }
    }

    fn hear(&mut self, db: f32, dt: f32) {
        let db = db.max(PC_SILENCE);
        self.db += (db - self.db) * toward(dt, 0.05);
        // Chaque borne suit vite un niveau qui la dépasse, puis revient lentement vers l'autre.
        self.loudest = if self.db > self.loudest {
            self.loudest + (self.db - self.loudest) * toward(dt, 0.3)
        } else {
            (self.loudest - dt).max(LOUDEST_MIN)
        };
        self.softest = if self.db < self.softest {
            self.softest + (self.db - self.softest) * toward(dt, 0.3)
        } else {
            self.softest + 3.0 * dt
        }
        .max(self.loudest - RANGE_MAX)
        .min(self.loudest - RANGE_MIN);
        let mut low = self.softest;
        if let Some(b) = &mut self.background {
            *b = if db < *b {
                *b + (db - *b) * toward(dt, 0.5)
            } else {
                (*b + 0.3 * dt).min(ROOM_MAX)
            };
            low = low.max(*b + 6.0).min(self.loudest - RANGE_MIN);
        }
        // Au carré : les crêtes ressortent, le reste laisse la lumière redescendre.
        self.value = ((self.db - low) / (self.loudest - low)).clamp(0.0, 1.0).powi(2);
    }
}

/// Oreille commune à toutes les ampoules : niveau de chaque source et choix automatique.
#[derive(Clone, Copy, Debug)]
pub struct Hearing {
    pc: Gauge,
    room: Gauge,
    /// Secondes de son du PC en réserve : il en faut pour prendre la main, elles s'usent en silence.
    pc_time: f32,
    pc_leads: bool,
}

impl Default for Hearing {
    fn default() -> Self {
        Self {
            pc: Gauge::new(None),
            room: Gauge::new(Some(ROOM_MAX)),
            // Le micro ne s'ouvre pas si le PC joue déjà.
            pc_time: PC_TAKES,
            pc_leads: true,
        }
    }
}

impl Hearing {
    pub fn hear(&mut self, levels: Levels, dt: Duration) {
        let dt = dt.as_secs_f32().min(MAX_STEP);
        let db = |peak: f32| 20.0 * peak.max(1e-5).log10();
        // Une sortie audio absente vaut un PC silencieux.
        let pc = db(levels.pc.unwrap_or(0.0));
        self.pc.hear(pc, dt);
        self.pc_time = if pc > PC_SILENCE {
            (self.pc_time + dt).min(PC_KEEPS)
        } else {
            (self.pc_time - dt).max(0.0)
        };
        if self.pc_time >= PC_TAKES {
            self.pc_leads = true;
        } else if self.pc_time == 0.0 {
            self.pc_leads = false;
        }
        match levels.room {
            Some(peak) => self.room.hear(db(peak), dt),
            None => self.room.value = 0.0,
        }
    }

    fn value(&self, source: SoundSource) -> f32 {
        match source {
            SoundSource::Pc => self.pc.value,
            SoundSource::Auto if self.pc_leads => self.pc.value,
            SoundSource::Room | SoundSource::Auto => self.room.value,
        }
    }

    /// Le micro n'est demandé que s'il sert vraiment.
    pub fn needs(&self, source: SoundSource) -> Listen {
        Listen {
            pc: source != SoundSource::Room,
            room: source == SoundSource::Room || (source == SoundSource::Auto && !self.pc_leads),
        }
    }
}

/// Second lissage, bref : il arrondit les départs sans cacher le rythme.
const ROUND: f32 = 0.1;

/// Deux lissages à la suite : la lumière part et arrive en douceur.
#[derive(Clone, Copy, Debug, Default)]
struct Ease(f32, f32);

impl Ease {
    fn step(&mut self, target: f32, rise: f32, fall: f32, dt: f32) -> f32 {
        let tau = if target > self.0 { rise } else { fall };
        self.0 += (target - self.0) * toward(dt, tau);
        self.1 += (self.0 - self.1) * toward(dt, ROUND);
        self.1
    }
}

/// Une ampoule qui suit le son.
#[derive(Clone, Debug)]
pub struct Follower {
    look: SoundLook,
    light: Ease,
    tint: Ease,
}

impl Follower {
    pub fn new(look: SoundLook) -> Self {
        Self {
            look,
            light: Ease::default(),
            tint: Ease::default(),
        }
    }

    pub fn source(&self) -> SoundSource {
        self.look.source
    }

    /// Lumière au silence, point de départ de l'ampoule.
    pub fn rest(&self) -> Look {
        self.at(0.0, 0.0)
    }

    pub fn step(&mut self, hearing: &Hearing, dt: Duration) -> Look {
        let dt = dt.as_secs_f32().min(MAX_STEP);
        let target = hearing.value(self.look.source);
        let speed = f32::from(self.look.speed.min(100)) / 100.0;
        // De 0,5 s à 0,05 s pour monter, de 1,6 s à 0,16 s pour descendre.
        let rise = 0.5 * 0.1f32.powf(speed);
        let fall = 1.6 * 0.1f32.powf(speed);
        let light = self.light.step(target, rise, fall, dt);
        // La couleur dérive plus lentement que la luminosité.
        let tint = self.tint.step(target, rise * 2.0, fall * 2.0, dt);
        self.at(light, tint)
    }

    fn at(&self, light: f32, tint: f32) -> Look {
        let mix = |a: u8, b: u8, t: f32| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
        let l = &self.look;
        // Jamais 0 : une ampoule qui suit le son reste allumée.
        let min = l.min.clamp(1, 100);
        let max = l.max.clamp(min, 100);
        Look {
            brightness: Some(mix(min, max, light)),
            color: Some(Rgb(
                mix(l.calm.0, l.loud.0, tint),
                mix(l.calm.1, l.loud.1, tint),
                mix(l.calm.2, l.loud.2, tint),
            )),
            ..Look::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: Duration = Duration::from_millis(50);

    fn amp(db: f32) -> f32 {
        10f32.powf(db / 20.0)
    }

    fn pc(db: f32) -> Levels {
        Levels {
            pc: Some(amp(db)),
            room: None,
        }
    }

    fn room(db: f32) -> Levels {
        Levels {
            pc: Some(0.0),
            room: Some(amp(db)),
        }
    }

    /// Fait entendre `levels` pendant `secs` et rend les luminosités successives.
    fn play(h: &mut Hearing, f: &mut Follower, secs: f32, levels: Levels) -> Vec<u8> {
        (0..(secs / DT.as_secs_f32()).round() as usize)
            .map(|_| {
                h.hear(levels, DT);
                f.step(h, DT).brightness.unwrap()
            })
            .collect()
    }

    fn pair(source: SoundSource) -> (Hearing, Follower) {
        let look = SoundLook {
            source,
            ..SoundLook::default()
        };
        (Hearing::default(), Follower::new(look))
    }

    /// Écart moyen entre la lumière la plus basse et la plus haute, par tranche de trois secondes.
    fn swing(got: &[u8]) -> f32 {
        let parts: Vec<f32> = got
            .chunks(60)
            .filter(|c| c.len() == 60)
            .map(|c| f32::from(c.iter().max().unwrap() - c.iter().min().unwrap()))
            .collect();
        parts.iter().sum::<f32>() / parts.len() as f32
    }

    #[test]
    fn a_sudden_loud_sound_rises_fast_but_without_a_jump() {
        let (mut h, mut f) = pair(SoundSource::Pc);
        play(&mut h, &mut f, 5.0, pc(-100.0));
        let got = play(&mut h, &mut f, 3.0, pc(-6.0));
        assert!(got.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] <= 15), "{got:?}");
        assert!(got[19] >= 70, "trop lent : {got:?}");
    }

    #[test]
    fn a_steady_beat_is_visible_without_strobing() {
        let (mut h, mut f) = pair(SoundSource::Pc);
        let mut got = Vec::new();
        // 120 battements par minute : 100 ms de son fort, 400 ms de creux.
        for _ in 0..40 {
            got.extend(play(&mut h, &mut f, 0.1, pc(-3.0)));
            got.extend(play(&mut h, &mut f, 0.4, pc(-13.0)));
        }
        let s = swing(&got[got.len() / 2..]);
        assert!((12.0..=50.0).contains(&s), "écart de {s}");
    }

    /// Dix secondes mesurées sur le PC de Jean, pendant lesquelles la première version restait figée.
    #[test]
    fn real_sound_moves_the_light() {
        const REAL: [i8; 200] = [
            -19, -19, -21, -21, -21, -24, -20, -20, -21, -31, -28, -23, -22, -22, -24, -23, -23, -26, -29, -20, -20,
            -20, -20, -20, -25, -20, -20, -23, -19, -19, -19, -20, -19, -19, -22, -22, -23, -43, -21, -21, -24, -29,
            -23, -22, -22, -24, -24, -20, -20, -21, -23, -22, -22, -23, -24, -24, -21, -21, -31, -18, -18, -21, -28,
            -28, -35, -20, -20, -22, -22, -25, -44, -21, -21, -23, -32, -23, -23, -39, -44, -23, -22, -22, -28, -25,
            -25, -27, -43, -44, -44, -46, -47, -48, -47, -47, -51, -28, -27, -20, -20, -18, -18, -20, -20, -20, -21,
            -34, -19, -19, -20, -22, -22, -22, -23, -22, -22, -18, -18, -21, -21, -25, -40, -19, -19, -21, -22, -22,
            -34, -24, -24, -24, -19, -19, -19, -22, -33, -18, -18, -22, -27, -24, -24, -38, -34, -34, -18, -18, -18,
            -36, -20, -20, -22, -19, -19, -20, -24, -27, -27, -27, -31, -28, -26, -26, -26, -24, -24, -29, -29, -37,
            -54, -58, -56, -56, -57, -67, -80, -100, -100, -100, -100, -100, -100, -100, -100, -100, -100, -56, -23,
            -19, -19, -37, -39, -26, -25, -24, -24, -24, -25, -21, -21, -21,
        ];
        let (mut h, mut f) = pair(SoundSource::Pc);
        let got: Vec<u8> = REAL
            .iter()
            .flat_map(|db| play(&mut h, &mut f, 0.05, pc(f32::from(*db))))
            .collect();
        assert!(swing(&got[60..]) >= 25.0, "{got:?}");
    }

    #[test]
    fn volume_setting_does_not_change_the_result() {
        for db in [-6.0, -30.0] {
            let (mut h, mut f) = pair(SoundSource::Pc);
            play(&mut h, &mut f, 120.0, pc(db));
            assert!(f.step(&h, DT).brightness.unwrap() >= 60, "à {db} dB");
        }
    }

    #[test]
    fn room_noise_is_ignored_but_a_voice_is_followed() {
        let (mut h, mut f) = pair(SoundSource::Room);
        let quiet = play(&mut h, &mut f, 60.0, room(-52.0));
        assert_eq!(*quiet.last().unwrap(), 15);
        let voice = play(&mut h, &mut f, 5.0, room(-25.0));
        assert!(*voice.last().unwrap() > 50, "{voice:?}");
    }

    #[test]
    fn auto_uses_the_microphone_only_while_the_pc_is_silent() {
        let (mut h, mut f) = pair(SoundSource::Auto);
        let mic = |h: &Hearing| h.needs(SoundSource::Auto).room;
        play(&mut h, &mut f, 10.0, pc(-10.0));
        assert!(!mic(&h));
        play(&mut h, &mut f, 4.0, pc(-100.0));
        assert!(!mic(&h), "un blanc entre deux morceaux n'ouvre pas le micro");
        play(&mut h, &mut f, 1.5, pc(-100.0));
        assert!(mic(&h));
        play(&mut h, &mut f, 0.3, pc(-10.0));
        assert!(mic(&h), "une notification ne prend pas la main");
        play(&mut h, &mut f, 1.0, pc(-10.0));
        assert!(!mic(&h));
    }

    #[test]
    fn a_source_never_opens_the_other_one() {
        let h = Hearing::default();
        assert_eq!(h.needs(SoundSource::Pc), Listen { pc: true, room: false });
        assert_eq!(h.needs(SoundSource::Room), Listen { pc: false, room: true });
    }

    #[test]
    fn color_goes_from_calm_to_loud() {
        let (mut h, mut f) = pair(SoundSource::Pc);
        let d = SoundLook::default();
        assert_eq!(f.rest().color, Some(d.calm));
        play(&mut h, &mut f, 60.0, pc(-6.0));
        assert_eq!(f.step(&h, DT).color, Some(d.loud));
    }

    #[test]
    fn reversed_or_zero_limits_stay_lit() {
        let f = Follower::new(SoundLook {
            min: 0,
            max: 0,
            ..SoundLook::default()
        });
        assert_eq!(f.rest().brightness, Some(1));
    }
}
