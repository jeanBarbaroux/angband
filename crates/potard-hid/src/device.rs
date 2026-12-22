//! Lien USB avec la PCPanel Pro : scan, ouverture, lecture, écriture, reconnexion.

use std::time::{Duration, Instant};

use crate::input::InputEvent;

/// Délai après l'init pendant lequel les entrées sont la position initiale des commandes.
pub const INITIAL_WINDOW: Duration = Duration::from_millis(500);
/// Intervalle de scan quand l'appareil est absent.
pub const SCAN_INTERVAL: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceEvent {
    Connected { serial: String },
    Input { input: InputEvent, initial: bool },
    Disconnected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkState {
    Disconnected,
    Connected { init_at: Instant },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Observation {
    Opened { serial: String },
    NotFound,
    Report(Vec<u8>),
    IoError,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkAction {
    Emit(DeviceEvent),
    WriteInit,
    WaitThenScan,
}

/// Machine à états du lien, sans matériel.
pub fn step(state: LinkState, obs: Observation, now: Instant) -> (LinkState, Vec<LinkAction>) {
    use LinkAction::*;
    match (state, obs) {
        (_, Observation::Opened { serial }) => (
            LinkState::Connected { init_at: now },
            vec![WriteInit, Emit(DeviceEvent::Connected { serial })],
        ),
        (LinkState::Connected { .. }, Observation::IoError | Observation::NotFound) => (
            LinkState::Disconnected,
            vec![Emit(DeviceEvent::Disconnected), WaitThenScan],
        ),
        (LinkState::Disconnected, Observation::NotFound | Observation::IoError) => {
            (LinkState::Disconnected, vec![WaitThenScan])
        }
        (LinkState::Connected { init_at }, Observation::Report(bytes)) => {
            let actions = crate::input::decode(&bytes)
                .map(|input| {
                    let initial = now.saturating_duration_since(init_at) < INITIAL_WINDOW;
                    Emit(DeviceEvent::Input { input, initial })
                })
                .into_iter()
                .collect();
            (state, actions)
        }
        (s, Observation::Report(_)) => (s, vec![]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use LinkAction::*;

    #[test]
    fn reconnect_state_machine() {
        let t0 = Instant::now();
        let (s, a) = step(LinkState::Disconnected, Observation::NotFound, t0);
        assert_eq!((s, a), (LinkState::Disconnected, vec![WaitThenScan]));

        let (s, a) = step(s, Observation::Opened { serial: "S1".into() }, t0);
        assert_eq!(s, LinkState::Connected { init_at: t0 });
        assert_eq!(a, vec![WriteInit, Emit(DeviceEvent::Connected { serial: "S1".into() })]);

        let (s, a) = step(s, Observation::IoError, t0 + Duration::from_secs(5));
        assert_eq!(
            (s, a),
            (
                LinkState::Disconnected,
                vec![Emit(DeviceEvent::Disconnected), WaitThenScan]
            )
        );

        let t1 = t0 + Duration::from_secs(7);
        let (s, a) = step(s, Observation::Opened { serial: "S1".into() }, t1);
        assert_eq!(s, LinkState::Connected { init_at: t1 });
        assert_eq!(a, vec![WriteInit, Emit(DeviceEvent::Connected { serial: "S1".into() })]);
    }

    #[test]
    fn connected_but_not_found_reports_disconnect() {
        let t0 = Instant::now();
        let s = LinkState::Connected { init_at: t0 };
        let (s, a) = step(s, Observation::NotFound, t0);
        assert_eq!(
            (s, a),
            (
                LinkState::Disconnected,
                vec![Emit(DeviceEvent::Disconnected), WaitThenScan]
            )
        );
    }

    #[test]
    fn initial_window() {
        let t0 = Instant::now();
        let s = LinkState::Connected { init_at: t0 };
        let (_, a) = step(s, Observation::Report(vec![1, 6, 9]), t0 + Duration::from_millis(100));
        assert_eq!(
            a,
            vec![Emit(DeviceEvent::Input {
                input: InputEvent::Analog { index: 6, value: 9 },
                initial: true
            })]
        );
        let (_, a) = step(s, Observation::Report(vec![1, 6, 9]), t0 + Duration::from_millis(600));
        assert_eq!(
            a,
            vec![Emit(DeviceEvent::Input {
                input: InputEvent::Analog { index: 6, value: 9 },
                initial: false
            })]
        );
    }

    #[test]
    fn garbage_report_is_ignored() {
        let t0 = Instant::now();
        let s = LinkState::Connected { init_at: t0 };
        assert_eq!(step(s, Observation::Report(vec![9]), t0), (s, vec![]));
    }
}
