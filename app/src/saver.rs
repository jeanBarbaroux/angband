//! Sauvegarde de la config : au plus une écriture par seconde, et rien de perdu à la fermeture.

use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

use angband_core::config::{store, Config};
use crossbeam_channel::{Receiver, RecvTimeoutError, Sender};

enum Msg {
    Save(Box<Config>),
    Flush(Sender<()>),
}

#[derive(Clone)]
pub struct Saver {
    tx: Sender<Msg>,
}

impl Saver {
    pub fn start(path: PathBuf, delay: Duration) -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        thread::Builder::new()
            .name("angband-save".into())
            .spawn(move || run(rx, path, delay))
            .expect("thread de sauvegarde");
        Self { tx }
    }

    pub fn save(&self, cfg: Config) {
        let _ = self.tx.send(Msg::Save(Box::new(cfg)));
    }

    /// Écrit tout de suite ce qui attend, et ne rend la main qu'ensuite.
    pub fn flush(&self) {
        let (done, wait) = crossbeam_channel::bounded(1);
        if self.tx.send(Msg::Flush(done)).is_ok() {
            let _ = wait.recv_timeout(Duration::from_secs(3));
        }
    }
}

fn run(rx: Receiver<Msg>, path: PathBuf, delay: Duration) {
    let write = |cfg: &mut Option<Box<Config>>| {
        if let Some(cfg) = cfg.take() {
            if let Err(e) = store::save(&path, &cfg) {
                tracing::error!("{e}");
            }
        }
    };
    let mut pending: Option<Box<Config>> = None;
    let mut due = Instant::now();
    loop {
        let msg = if pending.is_some() {
            rx.recv_deadline(due)
        } else {
            rx.recv().map_err(|_| RecvTimeoutError::Disconnected)
        };
        match msg {
            Ok(Msg::Save(cfg)) => {
                if pending.is_none() {
                    due = Instant::now() + delay;
                }
                pending = Some(cfg);
            }
            Ok(Msg::Flush(done)) => {
                write(&mut pending);
                let _ = done.send(());
            }
            Err(RecvTimeoutError::Timeout) => write(&mut pending),
            Err(RecvTimeoutError::Disconnected) => {
                write(&mut pending);
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flush_writes_the_last_config_immediately() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let saver = Saver::start(path.clone(), Duration::from_secs(3600));
        let mut cfg = Config::default();
        for port in [1, 2, 3] {
            cfg.settings.obs.port = port;
            saver.save(cfg.clone());
        }
        assert!(!path.exists());
        saver.flush();
        assert_eq!(store::load(&path).unwrap(), Some(cfg));
    }

    #[test]
    fn saves_after_the_delay() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let saver = Saver::start(path.clone(), Duration::from_millis(20));
        saver.save(Config::default());
        let limit = Instant::now() + Duration::from_secs(5);
        while !path.exists() {
            assert!(Instant::now() < limit);
            thread::sleep(Duration::from_millis(5));
        }
    }
}
