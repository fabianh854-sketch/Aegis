//! Die eingebetteten Programmdateien und ihre Prüfung gegen das signierte Manifest.

use aegis_update::{now, sha256_hex, verify, Version, APP_EXE, TRUSTED_KEYS, UPDATER_EXE};

const APP: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/aegis.exe"));
const UPDATER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/aegis-updater.exe"));
const MANIFEST: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/aegis-manifest.json"));
const SIGNATURE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/aegis-manifest.json.minisig"));

/// Geprüfte Programmdateien, bereit zum Installieren.
#[derive(Clone, Copy)]
pub struct Payload {
    pub version: Version,
    pub app: &'static [u8],
    pub updater: &'static [u8],
}

impl Payload {
    /// Größe in KiB, wie Windows sie unter „Apps“ anzeigt.
    pub fn size_kib(&self) -> u32 {
        ((self.app.len() + self.updater.len()) / 1024) as u32
    }
}

/// Die im Installer eingebetteten Dateien, nach Prüfung von Signatur und Prüfsummen.
pub fn embedded() -> Result<Payload, String> {
    check(APP, UPDATER, MANIFEST, SIGNATURE, TRUSTED_KEYS, now())
}

/// Prüft wie der Updater: Signatur des Manifests gegen die vertrauenswürdigen Schlüssel, dann die
/// SHA-256 beider Dateien. Das Ablaufdatum des Manifests zählt hier nicht: Ein Installer darf
/// auch Wochen nach dem Release noch installieren.
fn check(
    app: &'static [u8],
    updater: &'static [u8],
    manifest: &[u8],
    signature: &[u8],
    keys: &[&str],
    now: u64,
) -> Result<Payload, String> {
    if app.is_empty() || manifest.is_empty() {
        return Err("Dieser Installer enthält keine Programmdateien (Entwicklungs-Build). \
                    Bitte den Installer von der Release-Seite verwenden."
            .into());
    }
    let signature = std::str::from_utf8(signature).map_err(|_| "Signatur ist kein Text".to_string())?;
    let manifest = verify(manifest, signature, keys, now)
        .map_err(|e| format!("Der Installer ist beschädigt oder verändert: {e}"))?;
    for (name, data) in [(APP_EXE, app), (UPDATER_EXE, updater)] {
        let expected = manifest.files.iter().find(|f| f.name == name).map(|f| f.sha256.as_str());
        if expected != Some(sha256_hex(data).as_str()) {
            return Err(format!("Der Installer ist beschädigt oder verändert: Prüfsumme von {name} passt nicht."));
        }
    }
    Ok(Payload { version: manifest.version, app, updater })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn development_build_refuses() {
        let err = check(b"", b"", b"", b"", &["x"], 0).err().unwrap();
        assert!(err.contains("Entwicklungs-Build"), "{err}");
    }

    #[test]
    fn unsigned_payload_refuses() {
        let err = check(b"app", b"upd", b"{}", b"keine Signatur", TRUSTED_KEYS, 0).err().unwrap();
        assert!(err.contains("beschädigt oder verändert"), "{err}");
    }

    #[test]
    fn this_build_has_no_payload_unless_released() {
        // In Tests und in der CI ist AEGIS_PAYLOAD_DIR nicht gesetzt.
        if APP.is_empty() {
            assert!(embedded().is_err());
        }
    }
}
