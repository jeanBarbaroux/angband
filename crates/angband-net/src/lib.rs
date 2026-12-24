//! Intégrations réseau : ampoules Govee (UDP local), OBS et extension Firefox (WebSocket).
//!
//! Chaque service a ses propres threads : le moteur ne fait que déposer des commandes.

pub mod browser;
pub mod govee;
pub mod obs;
