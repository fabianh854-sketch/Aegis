//! Deinstallation im Programmordner: die alte erkennen und einen Installer als Ersatz prüfen.
//!
//! `uninstall.exe` ist eine genaue Kopie des Installers. Die aus v0.3.3 bis v0.3.6 löscht `%LOCALAPPDATA%\Aegis`
//! samt Zusatznummer auch dann, wenn der Tresor bleiben soll. Weil ein Update nur `aegis.exe` und
//! `aegis-updater.exe` ersetzt, hätte sie sonst jeder noch, der seitdem nur aktualisiert hat.

use std::{fs, path::Path};

use minisign_verify::{PublicKey, Signature};

use crate::{
    manifest::{sha256_hex, UpdateError},
    version::Version,
};

/// Größe und SHA-256 der vier Installer; in der Datei selbst steht ihre Version nicht auslesbar.
const OUTDATED: [(u64, &str); 4] = [
    (14_454_272, "cfc8ae83ef657c1a3ab12dbe2879f87b45b99c5075c9be9fcb1b32a7e665c956"), // v0.3.3
    (14_484_480, "3f673c115f3a7a3f5e0d806b5989081ead33fbca83e376ad3e750df550d2bf62"), // v0.3.4
    (14_592_000, "1fcaf24dc42a1fd978be55086c1b911690f86acfaa70d0423ea4d36ad5907e2c"), // v0.3.5
    (14_592_000, "dc18d0258221e78ea72f203d5b69f9b514c9dfadd8eff73fceedca6dba7f4725"), // v0.3.6
];

/// Ist das eine der alten Deinstallationen? Eine fehlende oder unlesbare Datei zählt nicht dazu.
pub fn is_outdated_uninstaller(file: &Path) -> bool {
    is_one_of(file, &OUTDATED)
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

/// Dateiname des Installers in einem Release.
pub fn setup_name(version: Version) -> String {
    format!("aegis-v{version}-setup.exe")
}

/// Signierter Kommentar zum Installer. Er nennt den Dateinamen und damit die Version.
pub fn setup_comment(version: Version) -> String {
    format!("aegis-setup file={}", setup_name(version))
}

/// Prüft einen Installer gegen `keys`. Der Kommentar muss `version` nennen: Sonst ließe sich ein älterer,
/// ebenfalls echter Installer unterschieben.
pub fn verify_setup(data: &[u8], sig: &str, keys: &[&str], version: Version) -> Result<(), UpdateError> {
    let signature = Signature::decode(sig).map_err(|_| UpdateError::BadSignature)?;
    let signed =
        keys.iter().any(|key| PublicKey::from_base64(key).and_then(|pk| pk.verify(data, &signature, false)).is_ok());
    if !signed {
        return Err(UpdateError::BadSignature);
    }
    if signature.trusted_comment() != setup_comment(version) {
        return Err(UpdateError::WrongVersion);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use minisign::{KeyAlgorithm, KeyPair};

    use super::*;

    #[test]
    fn only_an_exact_copy_counts_as_outdated() {
        let dir = std::env::temp_dir().join(format!("aegis-update-uninstaller-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("uninstall.exe");
        let hash = sha256_hex(b"alt");
        let known = [(3, hash.as_str())];
        assert!(!is_one_of(&file, &known), "ohne Installer gibt es keine Deinstallation");
        for (content, old) in [("alt", true), ("neu", false), ("alt und neu", false), ("", false)] {
            fs::write(&file, content).unwrap();
            assert_eq!(is_one_of(&file, &known), old, "{content:?}");
        }
        assert!(!is_outdated_uninstaller(&file));
    }

    #[test]
    fn setup_needs_a_trusted_signature_that_names_its_version() {
        let (main, other) = (
            KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap(),
            KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap(),
        );
        let sign = |kp: &KeyPair, comment: &str| {
            minisign::sign(Some(&kp.pk), &kp.sk, Cursor::new(b"installer"), Some(comment), None).unwrap().to_string()
        };
        let key = main.pk.to_base64();
        let version: Version = "0.4.6".parse().unwrap();
        let sig = sign(&main, "aegis-setup file=aegis-v0.4.6-setup.exe");
        let check = |data: &[u8], sig: &str| verify_setup(data, sig, &[&key], version);

        assert_eq!(check(b"installer", &sig), Ok(()));
        assert_eq!(check(b"installeR", &sig), Err(UpdateError::BadSignature));
        assert_eq!(check(b"installer", "keine Signatur"), Err(UpdateError::BadSignature));
        assert_eq!(verify_setup(b"installer", &sig, &[], version), Err(UpdateError::BadSignature));
        let foreign = sign(&other, "aegis-setup file=aegis-v0.4.6-setup.exe");
        assert_eq!(check(b"installer", &foreign), Err(UpdateError::BadSignature));
        // Echt signiert, aber älter oder etwas anderes, z. B. ein Manifest.
        for comment in ["aegis-setup file=aegis-v0.3.6-setup.exe", "aegis-v0.4.6-setup.exe", ""] {
            assert_eq!(check(b"installer", &sign(&main, comment)), Err(UpdateError::WrongVersion), "{comment:?}");
        }
        // Der Kommentar gehört zur Signatur und lässt sich nicht nachträglich ändern.
        let old = sign(&main, "aegis-setup file=aegis-v0.3.6-setup.exe");
        assert_eq!(check(b"installer", &old.replace("0.3.6", "0.4.6")), Err(UpdateError::BadSignature));
    }
}
