//! L'extension Firefox est embarquée dans l'exécutable et exportée à la demande en `.xpi`.

use std::io::{Cursor, Write};
use std::path::PathBuf;

use angband_core::config::store::config_path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

macro_rules! files {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../../extension/", $name)) as &[u8])),*]
    };
}

const FILES: &[(&str, &[u8])] = files![
    "manifest.json",
    "sites.js",
    "background.js",
    "content.js",
    "page.js",
    "popup.html",
    "popup.css",
    "popup.js",
    "icons/32.png",
    "icons/128.png",
];

fn archive() -> zip::result::ZipResult<Vec<u8>> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (name, bytes) in FILES {
        zip.start_file(*name, options)?;
        zip.write_all(bytes)?;
    }
    Ok(zip.finish()?.into_inner())
}

/// Écrit `angband-firefox.xpi` à côté de la config et renvoie son chemin.
pub fn export() -> Result<PathBuf, String> {
    let path = config_path().with_file_name("angband-firefox.xpi");
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, archive().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tout fichier cité par l'extension doit être embarqué.
    #[test]
    fn archive_contains_every_referenced_file() {
        let zip = zip::ZipArchive::new(Cursor::new(archive().unwrap())).unwrap();
        let names: Vec<&str> = zip.file_names().collect();
        let sources = [
            include_str!("../../extension/manifest.json"),
            include_str!("../../extension/popup.html"),
        ];
        for word in sources.iter().flat_map(|s| s.split('"')) {
            if [".js", ".html", ".css", ".png"].iter().any(|e| word.ends_with(e)) {
                assert!(names.contains(&word), "{word} absent de l'archive");
            }
        }
    }
}
