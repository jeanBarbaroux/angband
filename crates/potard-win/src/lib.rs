//! Intégration Windows (audio, clavier, processus).

pub mod audio;
pub mod backend;
pub mod focus;
pub mod input;
mod policy_config;
pub mod process;
pub mod voicemeeter;
pub use backend::WinBackend;
