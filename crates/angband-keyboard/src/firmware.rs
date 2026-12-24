//! Le firmware compilé par GitHub, tel qu'il est publié avec le dépôt.

pub const FILE_NAME: &str = "angband-moonlander.bin";
/// Toujours la dernière version : le workflow remplace ce fichier à chaque changement sur `main`.
pub const URL: &str =
    "https://github.com/jeanBarbaroux/angband/releases/download/firmware-moonlander/angband-moonlander.bin";

const FLASH_START: usize = 0x0800_0000;
const FLASH_SIZE: usize = 256 * 1024;

/// Vrai si ces octets sont un programme pour la puce du Moonlander (STM32F303) : le deuxième mot
/// est l'adresse de démarrage, forcément dans la mémoire flash.
pub fn is_image(bin: &[u8]) -> bool {
    let Some(reset) = bin.get(4..8) else { return false };
    let reset = u32::from_le_bytes([reset[0], reset[1], reset[2], reset[3]]) as usize;
    bin.len() <= FLASH_SIZE && (FLASH_START..FLASH_START + FLASH_SIZE).contains(&reset)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(reset: u32) -> Vec<u8> {
        let mut bin = vec![0; 60_000];
        bin[4..8].copy_from_slice(&reset.to_le_bytes());
        bin
    }

    #[test]
    fn accepts_code_that_starts_in_the_flash() {
        assert!(is_image(&image(0x0800_0199)));
    }

    #[test]
    fn refuses_a_web_page_and_an_empty_file() {
        assert!(!is_image(b"<!DOCTYPE html><html><body>Not Found</body></html>"));
        assert!(!is_image(b""));
    }

    #[test]
    fn refuses_what_does_not_fit_in_the_flash() {
        let mut bin = image(0x0800_0199);
        bin.resize(FLASH_SIZE + 1, 0);
        assert!(!is_image(&bin));
    }

    /// Le bouton de l'appli et le workflow qui publie doivent parler du même fichier.
    #[test]
    fn workflow_publishes_the_file_the_app_downloads() {
        let workflow = include_str!("../../../.github/workflows/firmware.yml");
        let (rest, file) = URL.rsplit_once('/').unwrap();
        let (_, tag) = rest.rsplit_once('/').unwrap();
        assert_eq!(file, FILE_NAME);
        assert!(workflow.contains(&format!("TAG: {tag}\n")));
        assert!(workflow.contains(&format!("gh release upload \"$TAG\" {file} --clobber")));
    }
}
