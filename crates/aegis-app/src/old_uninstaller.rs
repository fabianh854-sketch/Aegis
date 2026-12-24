//! Erkennt die alte Deinstallation aus den Installern v0.3.3 bis v0.3.6.
//!
//! Sie löscht `%LOCALAPPDATA%\Aegis` samt Zusatznummer auch dann, wenn der Tresor bleiben soll. Der Updater
//! ersetzt `uninstall.exe` nicht: Wer seitdem nur aktualisiert hat, hat sie noch. Erst ein neuer Installer
//! tauscht sie aus.

use std::{fs, path::Path};

use aegis_update::{sha256_hex, UNINSTALLER, UNINSTALL_KEY};

/// Größe und SHA-256 der vier Installer. `uninstall.exe` ist eine genaue Kopie davon und nennt ihre Version nicht.
const OLD_INSTALLERS: [(u64, &str); 4] = [
    (14_454_272, "cfc8ae83ef657c1a3ab12dbe2879f87b45b99c5075c9be9fcb1b32a7e665c956"), // v0.3.3
    (14_484_480, "3f673c115f3a7a3f5e0d806b5989081ead33fbca83e376ad3e750df550d2bf62"), // v0.3.4
    (14_592_000, "1fcaf24dc42a1fd978be55086c1b911690f86acfaa70d0423ea4d36ad5907e2c"), // v0.3.5
    (14_592_000, "dc18d0258221e78ea72f203d5b69f9b514c9dfadd8eff73fceedca6dba7f4725"), // v0.3.6
];

/// Startet Windows unter „Apps“ noch eine der alten Deinstallationen? Es zählt der dort eingetragene Ordner,
/// auch wenn dieses Aegis aus einem anderen läuft: Beide benutzen denselben Tresor.
pub fn is_installed() -> bool {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let dir = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(UNINSTALL_KEY)
        .and_then(|key| key.get_value::<String, _>("InstallLocation"));
    dir.is_ok_and(|dir| is_one_of(&Path::new(&dir).join(UNINSTALLER), &OLD_INSTALLERS))
}

/// Vergleicht erst die Größe: Ganz gelesen wird die Datei nur, wenn sie passt.
fn is_one_of(file: &Path, known: &[(u64, &str)]) -> bool {
    let Ok(size) = fs::metadata(file).map(|m| m.len()) else { return false };
    known.iter().any(|(len, _)| *len == size)
        && fs::read(file).is_ok_and(|data| {
            let hash = sha256_hex(&data);
            known.iter().any(|(_, known)| *known == hash)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_exact_copy_counts_as_old() {
        let dir = std::env::temp_dir().join(format!("aegis-app-uninstaller-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join(UNINSTALLER);
        let hash = sha256_hex(b"alt");
        let known = [(3, hash.as_str())];
        assert!(!is_one_of(&file, &known), "ohne Installer gibt es keine Deinstallation");
        for (content, old) in [("alt", true), ("neu", false), ("alt und neu", false), ("", false)] {
            fs::write(&file, content).unwrap();
            assert_eq!(is_one_of(&file, &known), old, "{content:?}");
        }
    }
}
