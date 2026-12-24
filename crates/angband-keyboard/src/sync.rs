//! Lecture complète du clavier, puis écriture des seules différences.

use crate::image::{Image, LAYER_BYTES};
use crate::proto::{self, Area, Caps, Wire, WireResult, CHUNK, COLORS_PER_PACKET};

pub fn read(w: &mut impl Wire, caps: &Caps) -> WireResult<Image> {
    let mut entries: [Vec<[u8; 10]>; 4] = Default::default();
    for (kind, rows) in entries.iter_mut().enumerate() {
        for i in 0..caps.entries[kind] {
            rows.push(proto::read_entry(w, kind, i)?);
        }
    }
    let mut colors = Vec::new();
    for layer in 0..caps.layers {
        colors.push(proto::read_colors(w, layer, usize::from(caps.leds))?);
    }
    Ok(Image {
        keymap: read_area(w, Area::Keymap, usize::from(caps.layers) * LAYER_BYTES)?,
        colors,
        entries,
        macros: read_area(w, Area::Macros, usize::from(caps.macro_bytes))?,
        settings: proto::read_settings(w)?,
        light: proto::read_light(w)?,
    })
}

fn read_area(w: &mut impl Wire, area: Area, size: usize) -> WireResult<Vec<u8>> {
    let mut out = Vec::with_capacity(size);
    while out.len() < size {
        let n = (size - out.len()).min(CHUNK);
        out.extend(proto::read_chunk(w, area, out.len() as u16, n)?);
    }
    Ok(out)
}

/// Écrit dans le clavier ce qui diffère. `now` suit chaque écriture réussie : après une erreur, il
/// décrit toujours le vrai contenu. Renvoie `false` si les macros attendent un déverrouillage.
pub fn write(w: &mut impl Wire, now: &mut Image, wanted: &Image) -> WireResult<bool> {
    write_area(w, Area::Keymap, &mut now.keymap, &wanted.keymap)?;
    for (kind, (have, want)) in now.entries.iter_mut().zip(&wanted.entries).enumerate() {
        for (i, (h, e)) in have.iter_mut().zip(want).enumerate() {
            if h != e {
                proto::write_entry(w, kind, i as u8, e)?;
                *h = *e;
            }
        }
    }
    for (id, value) in &wanted.settings {
        if now.settings.get(id) != Some(value) {
            proto::write_setting(w, *id, *value)?;
            now.settings.insert(*id, *value);
        }
    }
    for (layer, (have, want)) in now.colors.iter_mut().zip(&wanted.colors).enumerate() {
        if have == want {
            continue;
        }
        for first in (0..want.len()).step_by(COLORS_PER_PACKET) {
            let span = first..(first + COLORS_PER_PACKET).min(want.len());
            if have[span.clone()] != want[span.clone()] {
                proto::write_colors(w, layer as u8, first, &want[span])?;
            }
        }
        proto::save_colors(w, layer as u8)?;
        have.clone_from(want);
    }
    if now.light != wanted.light {
        proto::write_light(w, wanted.light)?;
        now.light = wanted.light;
    }
    if now.macros == wanted.macros {
        return Ok(true);
    }
    if !proto::lock_status(w)?.unlocked {
        return Ok(false);
    }
    write_area(w, Area::Macros, &mut now.macros, &wanted.macros)?;
    proto::lock(w)?;
    Ok(true)
}

fn write_area(w: &mut impl Wire, area: Area, now: &mut [u8], wanted: &[u8]) -> WireResult<()> {
    for (i, (have, want)) in now.chunks_mut(CHUNK).zip(wanted.chunks(CHUNK)).enumerate() {
        if have != want {
            proto::write_chunk(w, area, (i * CHUNK) as u16, want)?;
            have.copy_from_slice(want);
        }
    }
    Ok(())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::image::tests::{sample, CAPS};
    use crate::image::{image_of, profile_of};
    use crate::proto::{identify, Firmware, Packet, WireError};

    /// Clavier simulé : reproduit les réponses du firmware, d'après le code de Vial et d'Angband.
    pub struct Fake {
        keymap: Vec<u8>,
        macros: Vec<u8>,
        entries: [Vec<[u8; 10]>; 4],
        colors: Vec<Vec<[u8; 3]>>,
        saved: Vec<Vec<[u8; 3]>>,
        settings: Vec<(u16, usize, u32)>,
        light: [u8; 6],
        pub unlocked: bool,
        pub writes: usize,
        /// Tombe en panne après ce nombre de demandes.
        fail_after: Option<usize>,
    }

    impl Fake {
        pub fn new() -> Self {
            let colors = vec![vec![[0; 3]; 72]; 16];
            Self {
                keymap: vec![0; 16 * LAYER_BYTES],
                macros: vec![0; 4096],
                entries: std::array::from_fn(|_| vec![[0; 10]; 32]),
                saved: colors.clone(),
                colors,
                // Plus de 16 réglages : la liste tient sur deux pages.
                settings: (1..=27)
                    .filter(|i| *i != 8)
                    .map(|i| {
                        (
                            i,
                            [2, 1, 4][usize::from(matches!(i, 1 | 3 | 5 | 20 | 22 | 23 | 24 | 26))
                                + 2 * usize::from(i == 21)],
                            9,
                        )
                    })
                    .collect(),
                light: [2, 0, 1, 2, 3, 4],
                unlocked: false,
                writes: 0,
                fail_after: None,
            }
        }
    }

    impl Wire for Fake {
        fn request(&mut self, mut p: Packet) -> WireResult<Packet> {
            if let Some(n) = &mut self.fail_after {
                if *n == 0 {
                    return Err(WireError::Timeout);
                }
                *n -= 1;
            }
            let at = usize::from(u16::from_be_bytes([p[1], p[2]]));
            let len = usize::from(p[3]);
            match (p[0], p[1]) {
                (0x0C, _) => p[1] = 32,
                (0x0D, _) => p[1..3].copy_from_slice(&4096u16.to_be_bytes()),
                (0x12, _) => p[4..4 + len].copy_from_slice(&self.keymap[at..at + len]),
                (0x0E, _) => p[4..4 + len].copy_from_slice(&self.macros[at..at + len]),
                (0x13, _) => {
                    self.writes += 1;
                    self.keymap[at..at + len].copy_from_slice(&p[4..4 + len]);
                }
                (0x0F, _) => {
                    self.writes += 1;
                    if self.unlocked {
                        self.macros[at..at + len].copy_from_slice(&p[4..4 + len]);
                    }
                }
                (0x08, 0x41) => p[2..8].copy_from_slice(&self.light),
                (0x07, 0x41) => {
                    self.writes += 1;
                    self.light.copy_from_slice(&p[2..8]);
                }
                (0x09, _) => {}
                (0xFE, 0x00) => {
                    p = [0; 32];
                    p[0] = 6;
                    p[4..12].copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
                }
                (0xFE, 0x05) => {
                    p = [0xFF; 32];
                    p[..6].copy_from_slice(&[u8::from(self.unlocked), 0, 0, 2, 0, 4]);
                }
                (0xFE, 0x08) => self.unlocked = false,
                (0xFE, 0x09) => {
                    let after = u16::from_le_bytes([p[2], p[3]]);
                    p = [0xFF; 32];
                    let ids = self.settings.iter().map(|s| s.0).filter(|i| *i > after);
                    for (slot, id) in p.as_chunks_mut::<2>().0.iter_mut().zip(ids) {
                        slot.copy_from_slice(&id.to_le_bytes());
                    }
                }
                (0xFE, 0x0A | 0x0B) => {
                    let id = u16::from_le_bytes([p[2], p[3]]);
                    let (_, size, value) = self.settings.iter_mut().find(|s| s.0 == id).unwrap();
                    if p[1] == 0x0A {
                        p[1..1 + *size].copy_from_slice(&value.to_le_bytes()[..*size]);
                    } else {
                        self.writes += 1;
                        *value = u32::from_le_bytes([p[4], p[5], p[6], p[7]]);
                    }
                    p[0] = 0;
                }
                (0xFE, 0x0D) if p[2] == 0 => {
                    p = [0; 32];
                    p[..4].copy_from_slice(&[32; 4]);
                }
                (0xFE, 0x0D) => {
                    let e = &mut self.entries[usize::from(p[2] - 1) / 2][usize::from(p[3])];
                    if p[2] % 2 == 1 {
                        p[1..11].copy_from_slice(e);
                    } else {
                        self.writes += 1;
                        e.copy_from_slice(&p[4..14]);
                    }
                    p[0] = 0;
                }
                (0x50, 0) => p[2..8].copy_from_slice(&[1, 16, 72, b'A', b'N', b'G']),
                (0x50, 3 | 4) => {
                    let (first, n) = (usize::from(p[3]), usize::from(p[4]));
                    let leds = &mut self.colors[usize::from(p[2])][first..first + n];
                    if p[1] == 3 {
                        p[5..5 + n * 3].copy_from_slice(leds.as_flattened());
                    } else {
                        self.writes += 1;
                        leds.as_flattened_mut().copy_from_slice(&p[5..5 + n * 3]);
                    }
                }
                (0x50, 5) => {
                    let l = usize::from(p[2]);
                    self.saved[l] = self.colors[l].clone();
                }
                _ => p[0] = 0xFF,
            }
            Ok(p)
        }
    }

    #[test]
    fn identifies_the_firmware() {
        assert_eq!(identify(&mut Fake::new()).unwrap(), Firmware::Angband(CAPS));
        /// Réponses fixes selon le premier octet.
        struct Fixed(fn(Packet) -> Packet);
        impl Wire for Fixed {
            fn request(&mut self, p: Packet) -> WireResult<Packet> {
                Ok((self.0)(p))
            }
        }
        // ZSA : 0xFE demande la version de son propre protocole.
        let mut zsa = Fixed(|_| {
            let mut r = [0; 32];
            r[..3].copy_from_slice(&[0xFE, 6, 0xFE]);
            r
        });
        assert_eq!(identify(&mut zsa).unwrap(), Firmware::Other);
        let mut vial = Fixed(|p| {
            let mut r = [0; 32];
            if p[0] == 0xFE {
                r[0] = 6;
                r[4..12].fill(9);
            } else {
                r[0] = 0xFF;
            }
            r
        });
        assert_eq!(identify(&mut vial).unwrap(), Firmware::Vial);
    }

    #[test]
    fn writes_a_profile_then_only_differences() {
        let mut k = Fake::new();
        k.unlocked = true;
        let mut now = read(&mut k, &CAPS).unwrap();
        let mut p = sample();
        let wanted = image_of(&p, &CAPS, &now).unwrap();
        assert!(write(&mut k, &mut now, &wanted).unwrap());
        assert_eq!(now, wanted);
        let back = read(&mut k, &CAPS).unwrap();
        assert_eq!(back, wanted);
        assert_eq!(k.saved, k.colors, "couleurs gardées en mémoire");
        assert!(!k.unlocked, "reverrouillé après les macros");
        assert_eq!(profile_of(&back).layers, sample().layers);

        k.writes = 0;
        assert!(write(&mut k, &mut now, &wanted).unwrap());
        assert_eq!(k.writes, 0);
        p.layers[0].keys[10] = 6;
        let wanted = image_of(&p, &CAPS, &now).unwrap();
        write(&mut k, &mut now, &wanted).unwrap();
        assert_eq!(k.writes, 1);
    }

    #[test]
    fn locked_macros_wait_but_the_rest_is_written() {
        let mut k = Fake::new();
        let mut now = read(&mut k, &CAPS).unwrap();
        let wanted = image_of(&sample(), &CAPS, &now).unwrap();
        assert!(!write(&mut k, &mut now, &wanted).unwrap());
        assert_eq!(now.keymap, wanted.keymap);
        assert_ne!(now.macros, wanted.macros);
        k.unlocked = true;
        assert!(write(&mut k, &mut now, &wanted).unwrap());
        assert_eq!(read(&mut k, &CAPS).unwrap(), wanted);
    }

    #[test]
    fn an_interrupted_write_can_resume() {
        let mut k = Fake::new();
        k.unlocked = true;
        let mut now = read(&mut k, &CAPS).unwrap();
        let wanted = image_of(&sample(), &CAPS, &now).unwrap();
        for n in [0, 3, 20, 50] {
            k.fail_after = Some(n);
            assert!(write(&mut k, &mut now, &wanted).is_err());
        }
        k.fail_after = None;
        assert!(write(&mut k, &mut now, &wanted).unwrap());
        assert_eq!(read(&mut k, &CAPS).unwrap(), wanted);
    }
}
