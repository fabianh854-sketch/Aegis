//! Schreibt Manifest und Signatur so, dass nie ein halbes oder gemischtes Paar entsteht.

use aegis_update::{write_atomic, MANIFEST_NAME, SIGNATURE_NAME};
use std::{
    fs,
    io::{self, ErrorKind},
    path::Path,
};

/// Ersetzt Manifest und Signatur in `out`. Eine sichtbare Signatur gehört immer zum Manifest daneben.
///
/// Zwei Dateien lassen sich nicht in einem Schritt ersetzen. Deshalb verschwindet zuerst die alte
/// Signatur, und die neue kommt zuletzt. Bricht der Rechner dazwischen ab, fehlt sie, und jeder
/// Prüfer lehnt das Manifest ab.
pub fn write_signed(out: &Path, json: &[u8], sig: &str) -> Result<(), String> {
    // Erst beide vollständig daneben ablegen: Eine volle Platte lässt das alte Paar unberührt.
    let staged = out.join(format!(".aegis-sign-{}", std::process::id()));
    let result = write_atomic(&staged.join(MANIFEST_NAME), json)
        .and_then(|()| write_atomic(&staged.join(SIGNATURE_NAME), sig.as_bytes()))
        .and_then(|()| swap_in(&staged, out));
    let _ = fs::remove_dir_all(&staged); // Aufräumen; der eigentliche Fehler geht an den Aufrufer
    result.map_err(|e| format!("Manifest und Signatur in {} schreiben: {e}", out.display()))
}

fn swap_in(staged: &Path, out: &Path) -> io::Result<()> {
    let signature = out.join(SIGNATURE_NAME);
    let old = match fs::read(&signature) {
        Ok(old) => Some(old),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    if old.is_some() {
        fs::remove_file(&signature)?;
    }
    if let Err(e) = fs::rename(staged.join(MANIFEST_NAME), out.join(MANIFEST_NAME)) {
        // Das alte Manifest liegt noch da, also gehört auch seine Signatur wieder dazu.
        if let Some(old) = old {
            let _ = write_atomic(&signature, &old); // misslingt auch das, fehlt sie nur
        }
        return Err(e);
    }
    fs::rename(staged.join(SIGNATURE_NAME), signature)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aegis-sign-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> =
            fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn writes_and_replaces_the_pair_without_leftovers() {
        let dir = test_dir("paar");
        for (json, sig) in [("erstes Manifest", "erste Signatur"), ("neu", "neue Signatur")] {
            write_signed(&dir, json.as_bytes(), sig).unwrap();
            assert_eq!(fs::read_to_string(dir.join(MANIFEST_NAME)).unwrap(), json);
            assert_eq!(fs::read_to_string(dir.join(SIGNATURE_NAME)).unwrap(), sig);
            assert_eq!(names(&dir), [MANIFEST_NAME, SIGNATURE_NAME]);
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Ein Ordner an der Stelle einer Zieldatei lässt sich nicht ersetzen, so wie eine gesperrte Datei.
    #[test]
    fn unwritable_signature_leaves_the_manifest_alone() {
        let dir = test_dir("signatur-gesperrt");
        fs::create_dir_all(dir.join(SIGNATURE_NAME)).unwrap();
        fs::write(dir.join(MANIFEST_NAME), "alt").unwrap();
        write_signed(&dir, b"neu", "neue Signatur").unwrap_err();
        assert_eq!(fs::read_to_string(dir.join(MANIFEST_NAME)).unwrap(), "alt");
        assert_eq!(names(&dir), [MANIFEST_NAME, SIGNATURE_NAME]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unwritable_manifest_keeps_the_old_signature() {
        let dir = test_dir("manifest-gesperrt");
        fs::create_dir_all(dir.join(MANIFEST_NAME)).unwrap();
        fs::write(dir.join(SIGNATURE_NAME), "alte Signatur").unwrap();
        write_signed(&dir, b"neu", "neue Signatur").unwrap_err();
        assert_eq!(fs::read_to_string(dir.join(SIGNATURE_NAME)).unwrap(), "alte Signatur");
        assert_eq!(names(&dir), [MANIFEST_NAME, SIGNATURE_NAME]);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// Liest während des Schreibens mit. Was hier nie zu sehen ist, bleibt auch nach einem Absturz nicht liegen.
    #[test]
    fn a_visible_signature_always_belongs_to_the_manifest() {
        let dir = test_dir("mitlesen");
        let content = |n: u32| n.to_string().repeat(2000);
        write_signed(&dir, content(0).as_bytes(), &content(0)).unwrap();
        std::thread::scope(|s| {
            let writer = s.spawn(|| {
                for n in 1..=300 {
                    // Unter Windows kann das Mitlesen ein Ersetzen verhindern; das Paar muss trotzdem stimmen.
                    let _ = write_signed(&dir, content(n).as_bytes(), &content(n));
                }
            });
            let read = |name: &str| fs::read_to_string(dir.join(name)).ok();
            while !writer.is_finished() {
                let (before, manifest, after) = (read(SIGNATURE_NAME), read(MANIFEST_NAME), read(SIGNATURE_NAME));
                // Nur wenn die Signatur gleich blieb, lagen beide Dateien gleichzeitig da.
                if before.is_some() && before == after && manifest.is_some() {
                    assert!(manifest == before, "Signatur und Manifest passen nicht zusammen");
                }
            }
        });
        write_signed(&dir, b"Ende", "Ende").unwrap();
        assert_eq!(names(&dir), [MANIFEST_NAME, SIGNATURE_NAME]);
        fs::remove_dir_all(&dir).unwrap();
    }
}
