//! Cœur d'Angband : configuration, import, calculs et moteur d'actions.

pub mod backend;
pub mod config;
pub mod control;
pub mod engine;
pub mod govee;
pub mod govee_import;
pub mod keyboard;
pub mod legacy;
pub mod lighting_pro;
pub mod sound;

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_set() {
        assert!(!version().is_empty());
    }
}
