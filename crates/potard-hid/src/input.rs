//! Décodage des rapports d'entrée de la PCPanel.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    Analog { index: u8, value: u8 },
    Button { index: u8, pressed: bool },
}

/// `[01, idx, val]` → Analog ; `[02, idx, 1|0]` → Button ; sinon `None`.
pub fn decode(report: &[u8]) -> Option<InputEvent> {
    match *report {
        [1, index, value, ..] => Some(InputEvent::Analog { index, value }),
        [2, index, state, ..] => Some(InputEvent::Button {
            index,
            pressed: state == 1,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_analog() {
        assert_eq!(
            decode(&[1, 6, 200, 0, 0]),
            Some(InputEvent::Analog { index: 6, value: 200 })
        );
    }

    #[test]
    fn decode_button() {
        assert_eq!(
            decode(&[2, 3, 1]),
            Some(InputEvent::Button {
                index: 3,
                pressed: true
            })
        );
        assert_eq!(
            decode(&[2, 3, 0]),
            Some(InputEvent::Button {
                index: 3,
                pressed: false
            })
        );
    }

    #[test]
    fn decode_garbage_is_none() {
        assert_eq!(decode(&[9, 1, 1]), None);
        assert_eq!(decode(&[]), None);
        assert_eq!(decode(&[1, 2]), None);
    }
}
