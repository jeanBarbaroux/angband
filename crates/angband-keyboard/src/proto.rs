//! Rapports de 32 octets échangés avec le clavier (VIA, Vial et ajouts d'Angband).

use std::collections::BTreeMap;

pub type Packet = [u8; 32];

pub const REQUEST: u8 = 0x50;
pub const EVENT: u8 = 0x51;
/// Version du protocole Angband comprise ici.
pub const VERSION: u8 = 1;
const UNHANDLED: u8 = 0xFF;
/// Octets utiles dans un bloc de touches ou de macros.
pub const CHUNK: usize = 28;
pub const COLORS_PER_PACKET: usize = 8;

#[derive(Debug, thiserror::Error)]
pub enum WireError {
    #[error("USB : {0}")]
    Usb(String),
    #[error("le clavier ne répond pas")]
    Timeout,
    #[error("commande refusée par le clavier : {0}")]
    Refused(&'static str),
}

pub type WireResult<T> = Result<T, WireError>;

/// Une demande, une réponse.
pub trait Wire {
    fn request(&mut self, packet: Packet) -> WireResult<Packet>;
}

fn packet(bytes: &[u8]) -> Packet {
    let mut p = [0; 32];
    p[..bytes.len()].copy_from_slice(bytes);
    p
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Layer(u8),
    Action { index: u8, pressed: bool },
}

pub fn parse_event(p: &[u8]) -> Option<Event> {
    match p {
        [EVENT, 1, layer, ..] => Some(Event::Layer(*layer)),
        [EVENT, 2, index, pressed, ..] => Some(Event::Action {
            index: *index,
            pressed: *pressed != 0,
        }),
        _ => None,
    }
}

/// Ce que le clavier sait faire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Caps {
    pub layers: u8,
    pub macros: u8,
    pub macro_bytes: u16,
    /// Doubles appuis, combos, remplacements, répétitions.
    pub entries: [u8; 4],
    pub leds: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Firmware {
    Angband(Caps),
    /// Vial sans les ajouts d'Angband.
    Vial,
    /// Firmware ZSA d'origine, ou inconnu.
    Other,
}

pub fn identify(w: &mut impl Wire) -> WireResult<Firmware> {
    let id = w.request(packet(&[0xFE, 0x00]))?;
    let version = u32::from_le_bytes([id[0], id[1], id[2], id[3]]);
    // Le firmware ZSA répond aussi à 0xFE, mais autre chose.
    if !(1..=64).contains(&version) || id[4..12].iter().all(|b| *b == 0) {
        return Ok(Firmware::Other);
    }
    let hello = w.request(packet(&[REQUEST, 0]))?;
    if hello[0] != REQUEST || hello[5..8] != *b"ANG" || hello[2] != VERSION {
        return Ok(Firmware::Vial);
    }
    let entries = w.request(packet(&[0xFE, 0x0D, 0]))?;
    let size = w.request(packet(&[0x0D]))?;
    Ok(Firmware::Angband(Caps {
        layers: hello[3],
        leds: hello[4],
        macros: w.request(packet(&[0x0C]))?[1],
        macro_bytes: u16::from_be_bytes([size[1], size[2]]),
        entries: [entries[0], entries[1], entries[2], entries[3]],
    }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Area {
    Keymap,
    Macros,
}

pub fn read_chunk(w: &mut impl Wire, area: Area, offset: u16, len: usize) -> WireResult<Vec<u8>> {
    let cmd = if area == Area::Keymap { 0x12 } else { 0x0E };
    let [hi, lo] = offset.to_be_bytes();
    let r = w.request(packet(&[cmd, hi, lo, len as u8]))?;
    Ok(r[4..4 + len].to_vec())
}

pub fn write_chunk(w: &mut impl Wire, area: Area, offset: u16, data: &[u8]) -> WireResult<()> {
    let cmd = if area == Area::Keymap { 0x13 } else { 0x0F };
    let [hi, lo] = offset.to_be_bytes();
    let mut p = packet(&[cmd, hi, lo, data.len() as u8]);
    p[4..4 + data.len()].copy_from_slice(data);
    w.request(p).map(|_| ())
}

/// `kind` : 0 double appui, 1 combo, 2 remplacement, 3 répétition.
pub fn read_entry(w: &mut impl Wire, kind: usize, index: u8) -> WireResult<[u8; 10]> {
    let r = w.request(packet(&[0xFE, 0x0D, kind as u8 * 2 + 1, index]))?;
    if r[0] != 0 {
        return Err(WireError::Refused("lecture d'un réglage avancé"));
    }
    Ok(r[1..11].try_into().unwrap())
}

pub fn write_entry(w: &mut impl Wire, kind: usize, index: u8, entry: &[u8; 10]) -> WireResult<()> {
    let mut p = packet(&[0xFE, 0x0D, kind as u8 * 2 + 2, index]);
    p[4..14].copy_from_slice(entry);
    match w.request(p)?[0] {
        0 => Ok(()),
        _ => Err(WireError::Refused("écriture d'un réglage avancé")),
    }
}

/// Taille en octets d'un réglage QMK.
fn setting_size(id: u16) -> usize {
    match id {
        1 | 3 | 5 | 20 | 22 | 23 | 24 | 26 => 1,
        21 => 4,
        _ => 2,
    }
}

pub fn read_settings(w: &mut impl Wire) -> WireResult<BTreeMap<u16, u32>> {
    let mut ids = Vec::new();
    loop {
        let after: u16 = ids.last().copied().unwrap_or(0);
        let [lo, hi] = after.to_le_bytes();
        let r = w.request(packet(&[0xFE, 0x09, lo, hi]))?;
        let page: Vec<u16> = r
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|id| *id != 0xFFFF)
            .filter(|id| *id > after)
            .collect();
        if page.is_empty() {
            break;
        }
        ids.extend(page);
    }
    let mut out = BTreeMap::new();
    for id in ids {
        let [lo, hi] = id.to_le_bytes();
        let r = w.request(packet(&[0xFE, 0x0A, lo, hi]))?;
        if r[0] == 0 {
            let mut v = [0; 4];
            let n = setting_size(id);
            v[..n].copy_from_slice(&r[1..1 + n]);
            out.insert(id, u32::from_le_bytes(v));
        }
    }
    Ok(out)
}

pub fn write_setting(w: &mut impl Wire, id: u16, value: u32) -> WireResult<()> {
    let [lo, hi] = id.to_le_bytes();
    let mut p = packet(&[0xFE, 0x0B, lo, hi]);
    p[4..8].copy_from_slice(&value.to_le_bytes());
    match w.request(p)?[0] {
        0 => Ok(()),
        _ => Err(WireError::Refused("réglage")),
    }
}

/// Effet (deux octets), vitesse, teinte, saturation, luminosité.
pub fn read_light(w: &mut impl Wire) -> WireResult<[u8; 6]> {
    Ok(w.request(packet(&[0x08, 0x41]))?[2..8].try_into().unwrap())
}

pub fn write_light(w: &mut impl Wire, light: [u8; 6]) -> WireResult<()> {
    let mut p = packet(&[0x07, 0x41]);
    p[2..8].copy_from_slice(&light);
    w.request(p)?;
    w.request(packet(&[0x09])).map(|_| ())
}

fn ours(w: &mut impl Wire, bytes: &[u8]) -> WireResult<Packet> {
    let r = w.request(packet(bytes))?;
    if r[0] == UNHANDLED {
        return Err(WireError::Refused("commande Angband"));
    }
    Ok(r)
}

pub fn read_colors(w: &mut impl Wire, layer: u8, leds: usize) -> WireResult<Vec<[u8; 3]>> {
    let mut out = Vec::with_capacity(leds);
    while out.len() < leds {
        let n = (leds - out.len()).min(COLORS_PER_PACKET);
        let r = ours(w, &[REQUEST, 3, layer, out.len() as u8, n as u8])?;
        out.extend(r[5..5 + n * 3].as_chunks::<3>().0.iter().map(|c| [c[0], c[1], c[2]]));
    }
    Ok(out)
}

pub fn write_colors(w: &mut impl Wire, layer: u8, first: usize, colors: &[[u8; 3]]) -> WireResult<()> {
    let mut bytes = vec![REQUEST, 4, layer, first as u8, colors.len() as u8];
    bytes.extend(colors.iter().flatten());
    ours(w, &bytes).map(|_| ())
}

pub fn save_colors(w: &mut impl Wire, layer: u8) -> WireResult<()> {
    ours(w, &[REQUEST, 5, layer]).map(|_| ())
}

pub fn set_layer(w: &mut impl Wire, layer: u8) -> WireResult<()> {
    ours(w, &[REQUEST, 2, layer]).map(|_| ())
}

pub fn set_tint(w: &mut impl Wire, hsv: [u8; 3]) -> WireResult<()> {
    ours(w, &[REQUEST, 6, hsv[0], hsv[1], hsv[2]]).map(|_| ())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lock {
    pub unlocked: bool,
    pub in_progress: bool,
    /// Touches à maintenir (ligne, colonne).
    pub keys: Vec<(u8, u8)>,
}

pub fn lock_status(w: &mut impl Wire) -> WireResult<Lock> {
    let r = w.request(packet(&[0xFE, 0x05]))?;
    Ok(Lock {
        unlocked: r[0] == 1,
        in_progress: r[1] == 1,
        keys: r[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| (c[0], c[1]))
            .take_while(|k| *k != (0xFF, 0xFF))
            .collect(),
    })
}

pub fn unlock_start(w: &mut impl Wire) -> WireResult<()> {
    w.request(packet(&[0xFE, 0x06])).map(|_| ())
}

/// À appeler régulièrement pendant que les touches sont tenues. `true` : déverrouillé.
pub fn unlock_poll(w: &mut impl Wire) -> WireResult<bool> {
    Ok(w.request(packet(&[0xFE, 0x07]))?[0] == 1)
}

pub fn lock(w: &mut impl Wire) -> WireResult<()> {
    w.request(packet(&[0xFE, 0x08])).map(|_| ())
}
