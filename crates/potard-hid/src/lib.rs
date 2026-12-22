//! Protocole USB de la PCPanel Pro.

/// Paquet HID de sortie (sans l'octet de report).
pub type Packet = [u8; 64];

/// Vendor/Product ID de la PCPanel Pro.
pub const PRO_VID: u16 = 0x0483;
pub const PRO_PID: u16 = 0xA3C5;

/// Demande à l'appareil de renvoyer la position de chaque commande.
pub fn init_packet() -> Packet {
    let mut p = [0u8; 64];
    p[0] = 0x01;
    p
}

pub mod device;
pub mod input;

pub use device::DeviceEvent;
pub use input::InputEvent;
pub mod link;

pub use link::PanelLink;
