//! État des ampoules et cadence des envois, sans réseau ni horloge réelle.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

use angband_core::config::Rgb;
use angband_core::govee::{GoveeAct, GoveeCommand, GoveeLight, Look};
use angband_core::sound::{Follower, Hearing, Levels, Listen};

use super::protocol::Msg;

/// Au plus une commande par ampoule dans cet intervalle.
const PACE: Duration = Duration::from_millis(50);
/// Interrogation périodique : état à jour, et ampoules muettes repérées.
const POLL: Duration = Duration::from_secs(30);
/// Après ce repos, l'ampoule a pu être éteinte par ailleurs : on la rallume explicitement.
const IDLE: Duration = Duration::from_secs(2);
/// Un état reçu juste après une commande peut dater d'avant elle.
const SETTLE: Duration = Duration::from_secs(3);
/// Une commande sans adresse connue est abandonnée après ce délai.
const STALE: Duration = Duration::from_secs(10);
const IDENTIFY: Duration = Duration::from_secs(6);
const MISSED_POLLS: u32 = 2;
/// Écart entre deux nuances envoyées à une ampoule qui suit le son.
const FRAME: Duration = Duration::from_millis(150);
/// Un changement de couleur plus petit ne se voit pas : inutile de l'envoyer.
const TINT_STEP: u8 = 3;

const PALETTE: [Rgb; 9] = [
    Rgb(255, 0, 0),
    Rgb(0, 255, 0),
    Rgb(0, 0, 255),
    Rgb(255, 200, 0),
    Rgb(255, 0, 255),
    Rgb(0, 255, 255),
    Rgb(255, 90, 0),
    Rgb(130, 0, 255),
    Rgb(255, 255, 255),
];

struct Lamp {
    ip: Option<Ipv4Addr>,
    known: Look,
    pending: Look,
    /// Second envoi de chaque réglage, une fois la file vide.
    repeat: Look,
    next_at: Instant,
    last_command: Option<Instant>,
    /// Interrogations restées sans réponse.
    missed: u32,
    restore: Option<(Instant, Look)>,
    sound: Option<Follower>,
}

impl Lamp {
    fn new(ip: Option<Ipv4Addr>, now: Instant) -> Self {
        Self {
            ip,
            known: Look::default(),
            pending: Look::default(),
            repeat: Look::default(),
            next_at: now,
            last_command: None,
            missed: 0,
            restore: None,
            sound: None,
        }
    }

    fn set(&mut self, look: &Look, now: Instant) {
        if look.on == Some(false) {
            // Le reste de l'état est gardé pour le prochain allumage.
            let off = Look {
                on: Some(false),
                ..Look::default()
            };
            self.known.merge(look);
            self.pending = off;
            self.repeat = Look::default();
        } else {
            let mut look = look.clone();
            let idle = self.last_command.is_none_or(|t| now.duration_since(t) > IDLE);
            if idle || self.known.on != Some(true) {
                look.on = Some(true);
            }
            self.known.merge(&look);
            self.pending.merge(&look);
            // Ne jamais répéter une valeur périmée après la nouvelle.
            if look.on.is_some() {
                self.repeat.on = None;
            }
            if look.brightness.is_some() {
                self.repeat.brightness = None;
            }
            if look.color.is_some() || look.kelvin.is_some() {
                self.repeat.color = None;
                self.repeat.kelvin = None;
            }
        }
        self.last_command = Some(now);
    }

    /// Suit le son en ce moment ; éteinte, elle attend d'être rallumée.
    fn follows(&self) -> bool {
        self.sound.is_some() && self.known.on != Some(false)
    }

    /// Nuance suivante d'une ampoule qui suit le son. N'allume jamais l'ampoule et ne compte pas
    /// comme une commande : l'état annoncé (éteinte par l'appli Govee, par exemple) reste écouté.
    fn follow(&mut self, look: Look) {
        let far = |a: Rgb, b: Rgb| {
            let d = [a.0.abs_diff(b.0), a.1.abs_diff(b.1), a.2.abs_diff(b.2)];
            d.into_iter().any(|d| d >= TINT_STEP)
        };
        let change = Look {
            brightness: look.brightness.filter(|b| self.known.brightness != Some(*b)),
            color: look.color.filter(|c| self.known.color.is_none_or(|k| far(k, *c))),
            ..Look::default()
        };
        self.known.merge(&change);
        self.pending.merge(&change);
        if change.brightness.is_some() {
            self.repeat.brightness = None;
        }
        if change.color.is_some() {
            self.repeat.color = None;
            self.repeat.kelvin = None;
        }
    }

    fn busy(&self) -> bool {
        !self.pending.is_empty() || !self.repeat.is_empty()
    }

    fn next_msg(&mut self) -> Option<Msg> {
        if let Some((msg, sent)) = pop(&mut self.pending) {
            self.repeat.merge(&sent);
            return Some(msg);
        }
        pop(&mut self.repeat).map(|(msg, _)| msg)
    }
}

/// Retire un réglage : allumage, puis couleur, puis luminosité.
fn pop(look: &mut Look) -> Option<(Msg, Look)> {
    let mut sent = Look::default();
    let msg = if let Some(on) = look.on.take() {
        sent.on = Some(on);
        Msg::Turn(on)
    } else if let Some(c) = look.color.take() {
        sent.color = Some(c);
        Msg::Color(c)
    } else if let Some(k) = look.kelvin.take() {
        sent.kelvin = Some(k);
        Msg::Kelvin(k)
    } else {
        let b = look.brightness.take()?;
        sent.brightness = Some(b);
        Msg::Brightness(b)
    };
    Some((msg, sent))
}

pub struct Fleet {
    lamps: BTreeMap<String, Lamp>,
    next_poll: Instant,
    hearing: Hearing,
    last_heard: Instant,
    last_frame: Instant,
}

impl Fleet {
    pub fn new(lights: Vec<GoveeLight>, now: Instant) -> Self {
        let mut f = Self {
            lamps: BTreeMap::new(),
            next_poll: now,
            hearing: Hearing::default(),
            last_heard: now,
            last_frame: now,
        };
        f.set_lights(lights, now);
        f
    }

    /// Remplace la liste en gardant l'état des ampoules déjà suivies.
    pub fn set_lights(&mut self, lights: Vec<GoveeLight>, now: Instant) {
        let mut old = std::mem::take(&mut self.lamps);
        for l in lights {
            let ip: Option<Ipv4Addr> = l.ip.as_deref().and_then(|s| s.parse().ok());
            // Une ampoule importée par IP change d'identifiant quand son adresse MAC est connue.
            let previous = old
                .remove(&l.id)
                .or_else(|| ip.and_then(|ip| old.remove(&format!("ip:{ip}"))));
            let mut lamp = previous.unwrap_or_else(|| {
                // Demander tout de suite l'état d'une nouvelle venue.
                self.next_poll = now;
                Lamp::new(ip, now)
            });
            if lamp.ip != ip {
                lamp.ip = ip;
                lamp.missed = 0;
            }
            self.lamps.insert(l.id, lamp);
        }
    }

    pub fn command(&mut self, cmd: &GoveeCommand, now: Instant) {
        // État inconnu : supposée allumée, pour qu'un premier appui éteigne.
        let any_on = cmd
            .ids
            .iter()
            .filter_map(|id| self.lamps.get(id))
            .any(|l| l.known.on.unwrap_or(true));
        if matches!(cmd.act, GoveeAct::Sound(_)) && self.listening() == Listen::default() {
            // Rien n'était écouté : repartir d'une oreille neuve.
            self.hearing = Hearing::default();
            self.last_heard = now;
        }
        for id in &cmd.ids {
            let Some(lamp) = self.lamps.get_mut(id) else { continue };
            lamp.restore = None;
            let look = match &cmd.act {
                GoveeAct::Set(l) => {
                    lamp.sound = None;
                    l.clone()
                }
                GoveeAct::Power(on) => Look {
                    on: Some(*on),
                    ..Look::default()
                },
                GoveeAct::Toggle => Look {
                    on: Some(!any_on),
                    ..Look::default()
                },
                GoveeAct::Sound(s) => {
                    let f = Follower::new(s.clone());
                    let rest = f.rest();
                    lamp.sound = Some(f);
                    rest
                }
                GoveeAct::Step(delta) => {
                    lamp.sound = None;
                    let from = i16::from(lamp.known.brightness.unwrap_or(50));
                    Look {
                        brightness: Some((from + i16::from(*delta)).clamp(1, 100) as u8),
                        ..Look::default()
                    }
                }
            };
            lamp.set(&look, now);
        }
    }

    /// Ce que les ampoules allumées ont besoin d'entendre.
    pub fn listening(&self) -> Listen {
        self.lamps
            .values()
            .filter(|l| l.follows())
            .filter_map(|l| l.sound.as_ref())
            .map(|s| self.hearing.needs(s.source()))
            .fold(Listen::default(), |a, b| Listen {
                pc: a.pc || b.pc,
                room: a.room || b.room,
            })
    }

    /// Niveau du son, mesuré plusieurs fois par seconde tant que `listening` le demande.
    pub fn hear(&mut self, levels: Levels, now: Instant) {
        self.hearing.hear(levels, now.duration_since(self.last_heard));
        self.last_heard = now;
        let elapsed = now.duration_since(self.last_frame);
        if elapsed < FRAME {
            return;
        }
        self.last_frame = now;
        for lamp in self.lamps.values_mut() {
            // « Identifier » garde la main jusqu'à la fin ; une ampoule introuvable n'accumule rien.
            if !lamp.follows() || lamp.restore.is_some() || lamp.ip.is_none() {
                continue;
            }
            if let Some(look) = lamp.sound.as_mut().map(|s| s.step(&self.hearing, elapsed)) {
                lamp.follow(look);
            }
        }
    }

    pub fn identify(&mut self, now: Instant) {
        for (lamp, color) in self.lamps.values_mut().zip(PALETTE.iter().cycle()) {
            let before = match lamp.restore.take() {
                Some((_, look)) => look,
                None => lamp.known.clone(),
            };
            lamp.set(
                &Look {
                    on: Some(true),
                    brightness: Some(100),
                    color: Some(*color),
                    kelvin: None,
                },
                now,
            );
            lamp.restore = Some((now + IDENTIFY, before));
        }
    }

    pub fn status(&mut self, from: Ipv4Addr, look: Look, now: Instant) {
        for lamp in self.lamps.values_mut().filter(|l| l.ip == Some(from)) {
            lamp.missed = 0;
            if lamp.last_command.is_none_or(|t| now.duration_since(t) > SETTLE) {
                lamp.known.merge(&look);
            }
        }
    }

    /// Une ampoule est introuvable ou ne répond plus.
    pub fn wants_scan(&self) -> bool {
        self.lamps.values().any(|l| l.ip.is_none() || l.missed >= MISSED_POLLS)
    }

    /// Messages à envoyer maintenant.
    pub fn tick(&mut self, now: Instant) -> Vec<(Ipv4Addr, Msg)> {
        let mut out = Vec::new();
        let poll = now >= self.next_poll;
        if poll {
            self.next_poll = now + POLL;
        }
        for lamp in self.lamps.values_mut() {
            if lamp.restore.as_ref().is_some_and(|(at, _)| now >= *at) {
                if let Some((_, look)) = lamp.restore.take() {
                    let off = Look {
                        on: Some(false),
                        ..Look::default()
                    };
                    if look.on == Some(false) && look != off {
                        // Éteinte avant : lui rendre d'abord sa couleur, puis l'éteindre.
                        lamp.set(&Look { on: None, ..look }, now);
                        lamp.restore = Some((now + Duration::from_millis(500), off));
                    } else {
                        lamp.set(&look, now);
                    }
                }
            }
            let Some(ip) = lamp.ip else {
                if lamp.last_command.is_some_and(|t| now.duration_since(t) > STALE) {
                    lamp.pending = Look::default();
                }
                continue;
            };
            if poll {
                lamp.missed += 1;
                out.push((ip, Msg::Status));
            }
            if now >= lamp.next_at {
                if let Some(msg) = lamp.next_msg() {
                    lamp.next_at = now + PACE;
                    out.push((ip, msg));
                }
            }
        }
        out
    }

    /// Prochain instant où `tick` aura quelque chose à faire.
    pub fn next_deadline(&self, now: Instant) -> Instant {
        self.lamps
            .values()
            .flat_map(|l| {
                let send = (l.ip.is_some() && l.busy()).then_some(l.next_at.max(now));
                [send, l.restore.as_ref().map(|(at, _)| *at)]
            })
            .flatten()
            .fold(self.next_poll, Instant::min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use angband_core::sound::{SoundLook, SoundSource};

    const A: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 1);

    fn light(id: &str, ip: Option<&str>) -> GoveeLight {
        GoveeLight {
            id: id.into(),
            name: id.into(),
            ip: ip.map(str::to_owned),
            sku: String::new(),
        }
    }

    fn cmd(act: GoveeAct) -> GoveeCommand {
        GoveeCommand {
            ids: vec!["A".into()],
            act,
        }
    }

    fn bright(b: u8) -> GoveeCommand {
        cmd(GoveeAct::Set(Look {
            brightness: Some(b),
            ..Look::default()
        }))
    }

    /// Avance l'horloge jusqu'à `until`, en suivant les échéances annoncées.
    fn drain(f: &mut Fleet, mut now: Instant, until: Instant) -> Vec<(Instant, Msg)> {
        let mut out = Vec::new();
        while now <= until {
            out.extend(
                f.tick(now)
                    .into_iter()
                    .filter(|(_, m)| *m != Msg::Status)
                    .map(|(_, m)| (now, m)),
            );
            now = f.next_deadline(now).max(now + Duration::from_millis(1));
        }
        out
    }

    fn msgs(v: Vec<(Instant, Msg)>) -> Vec<Msg> {
        v.into_iter().map(|(_, m)| m).collect()
    }

    fn fleet(now: Instant) -> Fleet {
        let mut f = Fleet::new(vec![light("A", Some("10.0.0.1"))], now);
        f.tick(now); // première interrogation
        f.status(
            A,
            Look {
                on: Some(true),
                brightness: Some(40),
                color: Some(Rgb(1, 2, 3)),
                kelvin: None,
            },
            now,
        );
        f
    }

    #[test]
    fn commands_are_paced_and_sent_twice() {
        let t = Instant::now();
        let mut f = fleet(t);
        f.command(&bright(10), t);
        let sent = drain(&mut f, t, t + Duration::from_secs(1));
        assert!(sent.windows(2).all(|w| w[1].0 - w[0].0 >= PACE));
        assert_eq!(
            msgs(sent),
            [
                Msg::Turn(true),
                Msg::Brightness(10),
                Msg::Turn(true),
                Msg::Brightness(10)
            ]
        );
    }

    #[test]
    fn only_the_last_value_of_a_burst_is_sent() {
        let t = Instant::now();
        let mut f = fleet(t);
        f.command(&bright(10), t);
        f.tick(t);
        for b in 11..=60 {
            f.command(&bright(b), t + Duration::from_millis(5));
        }
        let sent = msgs(drain(&mut f, t + Duration::from_millis(5), t + Duration::from_secs(1)));
        assert!(!sent.contains(&Msg::Brightness(30)));
        assert_eq!(sent.last(), Some(&Msg::Brightness(60)));
    }

    #[test]
    fn off_cancels_everything_waiting() {
        let t = Instant::now();
        let mut f = fleet(t);
        f.command(&bright(10), t);
        f.command(&cmd(GoveeAct::Set(Look::from_level(0.0))), t);
        assert_eq!(
            msgs(drain(&mut f, t, t + Duration::from_secs(1))),
            [Msg::Turn(false), Msg::Turn(false)]
        );
    }

    #[test]
    fn toggle_and_step_use_the_known_state() {
        let t = Instant::now();
        let mut f = fleet(t);
        f.command(&cmd(GoveeAct::Step(-15)), t);
        assert!(msgs(drain(&mut f, t, t + Duration::from_secs(1))).contains(&Msg::Brightness(25)));
        let t = t + Duration::from_secs(1);
        f.command(&cmd(GoveeAct::Toggle), t);
        assert_eq!(f.tick(t), [(A, Msg::Turn(false))]);
        f.command(&cmd(GoveeAct::Toggle), t);
        assert!(msgs(drain(&mut f, t, t + Duration::from_secs(1))).ends_with(&[Msg::Turn(true)]));
    }

    #[test]
    fn silent_lamp_asks_for_a_scan_until_it_answers() {
        let t = Instant::now();
        let mut f = fleet(t);
        assert!(!f.wants_scan());
        f.tick(t + POLL);
        f.tick(t + POLL * 2);
        assert!(f.wants_scan());
        f.set_lights(vec![light("A", Some("10.0.0.9"))], t + POLL * 2);
        assert!(!f.wants_scan());
    }

    #[test]
    fn command_waits_for_the_address_but_not_forever() {
        let t = Instant::now();
        let mut f = Fleet::new(vec![light("A", None)], t);
        f.command(&bright(10), t);
        assert!(f.wants_scan());
        assert_eq!(f.tick(t), []);
        f.set_lights(vec![light("A", Some("10.0.0.1"))], t);
        assert!(msgs(drain(&mut f, t, t + Duration::from_secs(1))).contains(&Msg::Brightness(10)));

        let mut f = Fleet::new(vec![light("A", None)], t);
        f.command(&bright(10), t);
        let late = t + STALE + Duration::from_secs(1);
        f.tick(late);
        f.set_lights(vec![light("A", Some("10.0.0.1"))], late);
        assert_eq!(drain(&mut f, late, late + Duration::from_secs(1)), []);
    }

    #[test]
    fn state_survives_the_discovery_of_the_mac_address() {
        let t = Instant::now();
        let mut f = Fleet::new(vec![light("ip:10.0.0.1", Some("10.0.0.1"))], t);
        f.status(
            A,
            Look {
                brightness: Some(77),
                ..Look::default()
            },
            t,
        );
        f.set_lights(vec![light("A", Some("10.0.0.1"))], t);
        assert_eq!(f.lamps["A"].known.brightness, Some(77));
    }

    #[test]
    fn identify_restores_the_previous_state() {
        let t = Instant::now();
        let mut f = fleet(t);
        f.identify(t);
        let sent = msgs(drain(&mut f, t, t + IDENTIFY + Duration::from_secs(2)));
        assert!(sent.contains(&Msg::Color(PALETTE[0])));
        assert_eq!(sent.last(), Some(&Msg::Brightness(40)));
        assert!(sent.contains(&Msg::Color(Rgb(1, 2, 3))));
    }

    #[test]
    fn identify_turns_a_dark_lamp_off_again() {
        let t = Instant::now();
        let mut f = fleet(t);
        f.command(&cmd(GoveeAct::Set(Look::from_level(0.0))), t);
        f.identify(t);
        let sent = msgs(drain(&mut f, t, t + IDENTIFY + Duration::from_secs(3)));
        assert_eq!(sent.last(), Some(&Msg::Turn(false)));
    }

    fn sound(source: SoundSource) -> GoveeCommand {
        cmd(GoveeAct::Sound(SoundLook {
            source,
            ..SoundLook::default()
        }))
    }

    /// Joue un son constant sur le PC pendant `secs` et rend ce qui part vers l'ampoule.
    fn play(f: &mut Fleet, from: Instant, secs: f32, pc: f32) -> (Instant, Vec<Msg>) {
        let mut out = Vec::new();
        let mut now = from;
        while now < from + Duration::from_secs_f32(secs) {
            now += Duration::from_millis(50);
            f.hear(
                Levels {
                    pc: Some(pc),
                    room: None,
                },
                now,
            );
            out.extend(f.tick(now).into_iter().map(|(_, m)| m).filter(|m| *m != Msg::Status));
        }
        (now, out)
    }

    #[test]
    fn sound_moves_the_light_gradually_without_flooding() {
        let t = Instant::now();
        let mut f = fleet(t);
        f.command(&sound(SoundSource::Pc), t);
        let (_, sent) = play(&mut f, t, 10.0, 0.5);
        let levels: Vec<u8> = sent
            .iter()
            .filter_map(|m| match m {
                Msg::Brightness(b) => Some(*b),
                _ => None,
            })
            .collect();
        assert!(levels[0] < 60 && levels.len() >= 5, "{levels:?}");
        assert_eq!(*levels.last().unwrap(), 90);
        assert!(levels.windows(2).all(|w| w[0].abs_diff(w[1]) <= 30), "{levels:?}");
        assert!(sent.len() < 150, "{} messages en 10 s", sent.len());
    }

    #[test]
    fn listens_only_while_a_lit_lamp_follows_the_sound() {
        let t = Instant::now();
        let mut f = fleet(t);
        let pc = Listen { pc: true, room: false };
        assert_eq!(f.listening(), Listen::default());
        f.command(&sound(SoundSource::Pc), t);
        assert_eq!(f.listening(), pc);
        f.command(&cmd(GoveeAct::Power(false)), t);
        assert_eq!(f.listening(), Listen::default());
        f.command(&cmd(GoveeAct::Toggle), t);
        assert_eq!(f.listening(), pc, "rallumée, elle retrouve le son");
        f.command(&bright(10), t);
        assert_eq!(
            f.listening(),
            Listen::default(),
            "un réglage à la main reprend l'ampoule"
        );
    }

    #[test]
    fn a_lamp_turned_off_elsewhere_stays_off() {
        let t = Instant::now();
        let mut f = fleet(t);
        f.command(&sound(SoundSource::Pc), t);
        let (now, _) = play(&mut f, t, 5.0, 0.5);
        f.status(
            A,
            Look {
                on: Some(false),
                ..Look::default()
            },
            now,
        );
        play(&mut f, now, 0.5, 0.5); // fin des envois déjà en file
        let (_, sent) = play(&mut f, now + Duration::from_secs(1), 5.0, 0.5);
        assert_eq!(sent, []);
        assert_eq!(f.listening(), Listen::default());
    }
}
