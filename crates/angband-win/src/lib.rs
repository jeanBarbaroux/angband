//! Intégration Windows (audio, clavier, processus).

pub mod audio;
pub mod backend;
pub mod focus;
pub mod input;
pub mod layout;
pub mod meter;
mod policy_config;
pub mod process;
pub mod voicemeeter;
pub use backend::WinBackend;
