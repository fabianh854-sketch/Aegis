//! Notfallschlüssel und Schlüsselwechsel (ohne Dateizugriff, daher testbar).

use aegis_update::{verify_key_change, KeyChange, KeySet};
use minisign::{PublicKey, SecretKey};
use std::{collections::HashSet, io::Cursor};

pub const MIN_WORDS: usize = 6;
pub const MIN_WORD_CHARS: usize = 4;

/// Einheitliche Schreibweise der Notfallwörter: klein, durch genau ein Leerzeichen getrennt.
/// So scheitert der Notfall nicht an Großschreibung oder einem doppelten Leerzeichen.
pub fn normalize_words(input: &str) -> String {
    input.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Regel für neue Notfallwörter; liefert die einheitliche Schreibweise. Erfundene Wörter sind
/// erlaubt, eine Wörterliste gibt es bewusst nicht.
pub fn check_new_words(input: &str, confirm: &str) -> Result<String, String> {
    let words = normalize_words(input);
    let list: Vec<&str> = words.split(' ').filter(|w| !w.is_empty()).collect();
    if list.len() < MIN_WORDS {
        return Err(format!("Es müssen mindestens {MIN_WORDS} Wörter sein, getrennt durch Leerzeichen."));
    }
    if list.iter().any(|w| w.chars().count() < MIN_WORD_CHARS) {
        return Err(format!("Jedes Wort muss mindestens {MIN_WORD_CHARS} Zeichen lang sein."));
    }
    if list.iter().collect::<HashSet<_>>().len() != list.len() {
        return Err("Kein Wort darf doppelt vorkommen.".to_string());
    }
    if words != normalize_words(confirm) {
        return Err("Die beiden Eingaben stimmen nicht überein.".to_string());
    }
    Ok(words)
}

/// Key-ID, wie minisign sie anzeigt (16 Hexzeichen).
pub fn key_id(pk: &PublicKey) -> String {
    pk.keynum().iter().rev().map(|b| format!("{b:02X}")).collect()
}

fn key_id_of(base64: &str) -> Result<String, String> {
    PublicKey::from_base64(base64).map(|pk| key_id(&pk)).map_err(|e| format!("Ungültiger Schlüssel {base64}: {e}"))
}

/// Quelltext von `crates/aegis-update/src/keys.rs`.
pub fn render_keys_source(main: &[&str], serial: u32, recovery: &[&str]) -> Result<String, String> {
    let list = |keys: &[&str]| -> Result<String, String> {
        if keys.is_empty() {
            return Ok("&[]".to_string());
        }
        let mut out = String::from("&[\n");
        for key in keys {
            out.push_str(&format!("    // Key-ID {}\n    \"{key}\",\n", key_id_of(key)?));
        }
        Ok(out + "]")
    };
    Ok(format!(
        "\
//! Vertrauenswürdige Minisign-Public-Keys (Base64). Von `aegis-sign rotate` erzeugt; das Format
//! prüft ein Test in aegis-sign. Ablauf im Notfall: docs/notfall-schluesselwechsel.md

/// Der Hauptschlüssel signiert die Release-Manifeste.
pub const TRUSTED_KEYS: &[&str] = {};

/// Laufende Nummer des Hauptschlüssels. Ein signierter Schlüsselwechsel gilt nur mit höherer Nummer.
pub const MAIN_KEY_SERIAL: u32 = {serial};

/// Notfallschlüssel (nur offline auf dem USB-Stick). Er darf ausschließlich einen Schlüsselwechsel
/// signieren, keine Manifeste.
pub const RECOVERY_KEYS: &[&str] = {};
",
        list(main)?,
        list(recovery)?
    ))
}

/// Ersetzt im README den bisherigen Hauptschlüssel samt Key-ID. Beide müssen genau einmal vorkommen.
pub fn replace_in_readme(readme: &str, old_key: &str, new_key: &str) -> Result<String, String> {
    let (old_id, new_id) = (key_id_of(old_key)?, key_id_of(new_key)?);
    for text in [old_key, old_id.as_str()] {
        let count = readme.matches(text).count();
        if count != 1 {
            return Err(format!("README.md: „{text}“ muss genau einmal vorkommen, gefunden: {count}."));
        }
    }
    Ok(readme.replace(old_key, new_key).replace(&old_id, &new_id))
}

/// Ein fertig signierter Schlüsselwechsel.
#[derive(Debug)]
pub struct SignedChange {
    pub json: Vec<u8>,
    pub signature: String,
}

/// Signiert den Wechsel auf `new_main` mit dem Notfallschlüssel und prüft ihn wie der Updater.
pub fn sign_change(
    recovery_sk: &SecretKey,
    recovery_pk: &PublicKey,
    keys: &KeySet,
    new_main: &str,
) -> Result<SignedChange, String> {
    let serial = keys.serial.checked_add(1).ok_or("Die laufende Nummer ist zu groß.")?;
    let change = KeyChange::new(serial, new_main.to_string());
    let json = serde_json::to_vec(&change).map_err(|e| format!("Schlüsselwechsel serialisieren: {e}"))?;
    let comment = format!("aegis-key-change serial={serial}");
    let signature = minisign::sign(Some(recovery_pk), recovery_sk, Cursor::new(&json), Some(&comment), None)
        .map_err(|e| format!("Signieren fehlgeschlagen: {e}"))?
        .into_string();
    // Prüft gegen die eingebauten Notfallschlüssel; ein fremder Schlüssel fällt hier auf.
    let checked = verify_key_change(&json, &signature, keys.recovery)
        .ok_or("Selbstprüfung fehlgeschlagen: Installierte Versionen würden den Schlüsselwechsel ablehnen.")?;
    if keys.effective(vec![checked]) != [new_main] {
        return Err("Selbstprüfung fehlgeschlagen: Der neue Schlüssel würde nicht gelten.".to_string());
    }
    Ok(SignedChange { json, signature })
}

#[cfg(test)]
mod tests {
    use super::*;
    use aegis_update::{KEY_CHANGE_NAME, KEY_CHANGE_SIGNATURE_NAME, MAIN_KEY_SERIAL, RECOVERY_KEYS, TRUSTED_KEYS};
    use minisign::{KeyAlgorithm, KeyPair};
    use std::{fs, path::Path};

    const MAIN: &str = "RWRYUh8bBHu3Yf4urLMnCQHUtXhixoE04+ywzqGR977xc3XHk8Gj91cG";

    fn repo() -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn pair() -> KeyPair {
        KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap()
    }

    #[test]
    fn words_may_be_invented_but_not_too_few_short_or_repeated() {
        let good = "Flumbatz grönkel Haus  tavirex mondkuchen zzyx";
        assert_eq!(
            check_new_words(good, "flumbatz grönkel haus tavirex mondkuchen zzyx ").unwrap(),
            "flumbatz grönkel haus tavirex mondkuchen zzyx"
        );
        let err = |s: &str| check_new_words(s, s).unwrap_err();
        assert!(err("").contains("mindestens 6"));
        assert!(err("eins zwei drei vier fünf").contains("mindestens 6"));
        assert!(err("eins zwei drei vier fünf ab").contains("4 Zeichen"));
        assert!(err("haus Haus zwei drei vier fünf").contains("doppelt"));
        assert!(check_new_words(good, "etwas ganz anderes").unwrap_err().contains("stimmen nicht"));
    }

    #[test]
    fn key_id_matches_minisign() {
        assert_eq!(key_id_of(MAIN).unwrap(), "61B77B041B1F5258");
        assert!(key_id_of("kaputt").is_err());
    }

    #[test]
    fn change_is_accepted_by_installed_versions() {
        let (recovery, new) = (pair(), pair());
        let rec = recovery.pk.to_base64();
        let keys = KeySet { main: &[MAIN], serial: 3, recovery: &[&rec] };
        let new_pk = new.pk.to_base64();
        let signed = sign_change(&recovery.sk, &recovery.pk, &keys, &new_pk).unwrap();
        let change = verify_key_change(&signed.json, &signed.signature, &[&rec]).unwrap();
        assert_eq!((change.serial, change.main_key), (4, new_pk.clone()));

        // Falscher Stick: Der Schlüssel ist nicht in der App eingetragen.
        let other = pair();
        assert!(sign_change(&other.sk, &other.pk, &keys, &new_pk).unwrap_err().contains("Selbstprüfung"));
    }

    #[test]
    fn readme_replacement_needs_exactly_one_match() {
        let new = pair().pk.to_base64();
        let readme = format!("ID `61B77B041B1F5258`\n{MAIN}\n");
        let out = replace_in_readme(&readme, MAIN, &new).unwrap();
        assert_eq!(out, format!("ID `{}`\n{new}\n", key_id_of(&new).unwrap()));
        assert!(replace_in_readme("leer", MAIN, &new).is_err());
        assert!(replace_in_readme(&format!("{readme}{readme}"), MAIN, &new).is_err());
    }

    /// Der eingecheckte Stand passt zusammen; sonst scheiterte `rotate` erst im Notfall.
    #[test]
    fn repository_key_files_are_consistent() {
        // Git kann unter Windows CRLF auschecken.
        let read = |p: &str| fs::read_to_string(repo().join(p)).unwrap().replace("\r\n", "\n");
        let expected = render_keys_source(TRUSTED_KEYS, MAIN_KEY_SERIAL, RECOVERY_KEYS).unwrap();
        assert_eq!(read("crates/aegis-update/src/keys.rs"), expected, "keys.rs weicht vom erzeugten Format ab");

        let [main] = TRUSTED_KEYS else { panic!("genau ein Hauptschlüssel erwartet") };
        assert!(replace_in_readme(&read("README.md"), main, MAIN).is_ok());
        assert!(RECOVERY_KEYS.iter().all(|k| key_id_of(k).is_ok() && k != main));

        let dir = repo().join("crates/aegis-update/keys");
        let (json, sig) = (dir.join(KEY_CHANGE_NAME), dir.join(KEY_CHANGE_SIGNATURE_NAME));
        if MAIN_KEY_SERIAL == 0 {
            assert!(!json.exists() && !sig.exists(), "Schlüsselwechsel ohne erhöhte MAIN_KEY_SERIAL");
        } else {
            let change = verify_key_change(&fs::read(json).unwrap(), &fs::read_to_string(sig).unwrap(), RECOVERY_KEYS)
                .expect("Schlüsselwechsel ist nicht mit dem Notfallschlüssel signiert");
            assert_eq!((change.serial, change.main_key.as_str()), (MAIN_KEY_SERIAL, *main));
        }
    }
}
