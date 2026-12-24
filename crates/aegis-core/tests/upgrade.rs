//! Update von v0.3.6: `fixtures/vault-v0.3.6.bin` hat das echte v0.3.6 geschrieben (nur Testdaten,
//! Master-Passwort `Test-Master-2026!`, PIN 482915). Niemand darf durch das Update seinen Tresor verlieren.

use std::{fs, path::PathBuf};

use aegis_core::{AegisError, Backup, ExtraKey, Opened, Session, VaultFiles, VaultInfo};

const V036: &[u8] = include_bytes!("fixtures/vault-v0.3.6.bin");
const MASTER: &[u8] = b"Test-Master-2026!";

fn files(name: &str) -> VaultFiles {
    let dir: PathBuf = std::env::temp_dir().join(format!("aegis_upgrade_{name}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    VaultFiles {
        vault: dir.join("vault.aegis"),
        state: dir.join("stand").join("vault-state.dat"),
        key: dir.join("stand").join("vault-key.dat"),
    }
}

#[test]
fn vault_of_v0_3_6_opens_after_the_update_with_the_master_password_alone() {
    let files = files("open");
    fs::write(&files.vault, V036).unwrap();
    let Opened::Unknown(unknown) = Session::open(&files, MASTER).unwrap() else { panic!("ohne Rückfrage") };
    assert_eq!(unknown.info(), VaultInfo { saved_at: None, entries: 2 });
    assert!(!unknown.needs_pin());
    let session = unknown.confirm(b"").unwrap();
    assert!(session.is_remembered());
    let entry = &session.vault().entries[1];
    assert_eq!((entry.title.as_str(), entry.password.as_str()), ("Bank", "kein-echtes-passwort"));
    assert_eq!((entry.notes.as_str(), session.vault().pin.as_deref()), ("Zeile 1\n\"ä\"", Some("482915")));
    drop(session);

    let Opened::Ready(session) = Session::open(&files, MASTER).unwrap() else { panic!("fragt ein zweites Mal") };
    assert_eq!(session.vault().entries.len(), 2);
    drop(session);

    // Die Datei von vor dem Update gilt danach als veraltet …
    fs::write(&files.vault, V036).unwrap();
    assert!(matches!(Session::open(&files, MASTER), Err(AegisError::Outdated { file: None, .. })));
    // … lässt sich aber mit Master-Passwort und PIN bewusst zurückholen.
    assert!(matches!(Backup::open(&files, &files.vault, MASTER, b""), Err(AegisError::PinMissing)));
    let session = Backup::open(&files, &files.vault, MASTER, b"482915").unwrap().restore().unwrap();
    assert_eq!(session.vault().entries.len(), 2);
}

/// Tresor mit Zusatznummer, wie v0.4.5 ihn schreibt (nur Testdaten, Passwort und PIN wie oben).
const WITH_EXTRA_KEY: &[u8] = include_bytes!("fixtures/vault-extra-key.bin");
const CODE: &str = "BF8CMVZ6EZE3CY1SCMFW0M97BYGS643Q";

/// Notfallcode auf Papier und Dateiformat 2 müssen in jeder späteren Version zusammen gelten.
#[test]
fn vault_with_extra_key_opens_with_its_written_down_code() {
    let files = files("extra_key");
    let source = files.vault.with_file_name("backup.aegis");
    fs::write(&source, WITH_EXTRA_KEY).unwrap();
    let open = |code: Option<&ExtraKey>| Backup::open_with_code(&files, &source, MASTER, b"482915", code);
    assert!(matches!(open(None), Err(AegisError::ExtraKeyMissing { start }) if start == CODE[..4]));
    let session = open(Some(&ExtraKey::from_code(CODE).unwrap())).unwrap().restore().unwrap();
    assert_eq!(session.vault().entries[0].password, "kein-echtes-passwort");
    drop(session);
    assert!(matches!(Session::open(&files, MASTER), Ok(Opened::Ready(_))), "danach reicht das Master-Passwort");
}
