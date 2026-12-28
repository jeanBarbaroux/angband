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
/// Écart, en décibels, entre la lumière la plus basse et la plus haute.
const RANGE: f32 = 24.0;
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
            min: 25,
            max: 70,
            speed: 30,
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

/// Ramène un niveau entre 0 et 1, quel que soit le réglage du volume.
#[derive(Clone, Copy, Debug)]
struct Gauge {
    loudest: f32,
    /// Bruit de fond ; suivi seulement pour le micro.
    background: Option<f32>,
    value: f32,
}

impl Gauge {
    fn new(background: Option<f32>) -> Self {
        Self {
            loudest: -20.0,
            background,
            value: 0.0,
        }
    }

    fn hear(&mut self, db: f32, dt: f32) {
        // Le maximum monte en deux secondes et s'oublie en quelques minutes.
        self.loudest = if db > self.loudest {
            self.loudest + (db - self.loudest) * toward(dt, 2.0)
        } else {
            (self.loudest - 0.2 * dt).max(LOUDEST_MIN)
        };
        let mut low = self.loudest - RANGE;
        if let Some(b) = &mut self.background {
            *b = if db < *b {
                *b + (db - *b) * toward(dt, 0.5)
            } else {
                (*b + 0.3 * dt).min(ROOM_MAX)
            };
            low = low.max(*b + 6.0);
        }
        self.value = ((db - low) / (self.loudest - low).max(10.0)).clamp(0.0, 1.0);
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

/// Deux lissages à la suite : la lumière part et arrive en douceur.
#[derive(Clone, Copy, Debug, Default)]
struct Ease(f32, f32);

impl Ease {
    fn step(&mut self, target: f32, rise: f32, fall: f32, dt: f32) -> f32 {
        let tau = if target > self.0 { rise } else { fall };
        self.0 += (target - self.0) * toward(dt, tau);
        self.1 += (self.0 - self.1) * toward(dt, tau);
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
        // De 2 s à 0,25 s pour monter, de 5 s à 0,8 s pour descendre.
        let rise = 2.0 * 0.125f32.powf(speed);
        let fall = 5.0 * 0.16f32.powf(speed);
        let light = self.light.step(target, rise, fall, dt);
        // La couleur dérive plus lentement que la luminosité.
        let tint = self.tint.step(target, rise * 3.0, fall * 3.0, dt);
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
        (0..(secs / DT.as_secs_f32()) as usize)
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

    #[test]
    fn a_sudden_loud_sound_rises_without_a_jump() {
        let (mut h, mut f) = pair(SoundSource::Pc);
        let got = play(&mut h, &mut f, 8.0, pc(-6.0));
        assert!(got.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] <= 3), "{got:?}");
        assert!(got[4] <= 30, "départ trop vif : {got:?}");
        assert_eq!(*got.last().unwrap(), 70);
    }

    #[test]
    fn a_short_ding_barely_shows() {
        let (mut h, mut f) = pair(SoundSource::Pc);
        play(&mut h, &mut f, 0.2, pc(-6.0));
        let after = play(&mut h, &mut f, 3.0, pc(-100.0));
        assert!(after.iter().all(|b| *b < 35), "{after:?}");
    }

    #[test]
    fn a_fast_beat_does_not_strobe() {
        let (mut h, mut f) = pair(SoundSource::Pc);
        let mut got = Vec::new();
        // 120 battements par minute : 100 ms de son fort, 400 ms de creux.
        for _ in 0..40 {
            got.extend(play(&mut h, &mut f, 0.1, pc(-3.0)));
            got.extend(play(&mut h, &mut f, 0.4, pc(-25.0)));
        }
        let settled = &got[got.len() / 2..];
        let (low, high) = (settled.iter().min().unwrap(), settled.iter().max().unwrap());
        assert!(high - low <= 6, "de {low} à {high}");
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
        assert_eq!(*quiet.last().unwrap(), 25);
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
