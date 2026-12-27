//! Schlüsselwechsel im Notfall: Der Notfallschlüssel bestätigt einmalig einen neuen Hauptschlüssel.
//!
//! Die Bestätigung läuft nicht ab und liegt jedem späteren Release bei. So finden auch Nutzer zum
//! neuen Schlüssel, die erst Monate später aktualisieren. Manifeste gelten dagegen nur 7 Tage; wäre
//! nur das Notfall-Update selbst mit dem Notfallschlüssel signiert, müsste er jede Woche heran.

use minisign_verify::{PublicKey, Signature};
use serde::{Deserialize, Serialize};

/// Fester Wert in [`KeyChange::purpose`]; trennt die Datei von allem anderen Signierten.
const KEY_CHANGE_PURPOSE: &str = "aegis-key-change";

/// Der signierte Inhalt von `aegis-key.json`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct KeyChange {
    pub schema: u32,
    pub purpose: String,
    /// Laufende Nummer des neuen Hauptschlüssels, siehe `MAIN_KEY_SERIAL`.
    pub serial: u32,
    /// Neuer Hauptschlüssel (Minisign-Public-Key, Base64). Er ersetzt den bisherigen.
    pub main_key: String,
}

impl KeyChange {
    pub fn new(serial: u32, main_key: String) -> Self {
        Self { schema: 1, purpose: KEY_CHANGE_PURPOSE.into(), serial, main_key }
    }
}

/// Prüft die Signatur gegen die Notfallschlüssel und den Inhalt. `None`: ungültig.
pub fn verify_key_change(json: &[u8], sig: &str, recovery_keys: &[&str]) -> Option<KeyChange> {
    let signature = Signature::decode(sig).ok()?;
    let signed = recovery_keys
        .iter()
        .any(|key| PublicKey::from_base64(key).and_then(|pk| pk.verify(json, &signature, false)).is_ok());
    if !signed {
        return None;
    }
    let change: KeyChange = serde_json::from_slice(json).ok()?;
    let valid = change.schema == 1
        && change.purpose == KEY_CHANGE_PURPOSE
        && change.serial > 0
        && PublicKey::from_base64(&change.main_key).is_ok();
    valid.then_some(change)
}

/// Die eingebauten Schlüssel einer Version.
#[derive(Debug, Clone, Copy)]
pub struct KeySet<'a> {
    pub main: &'a [&'a str],
    pub serial: u32,
    pub recovery: &'a [&'a str],
}

impl KeySet<'static> {
    /// Schlüssel aus `keys.rs`.
    pub const BUILT_IN: Self =
        Self { main: crate::TRUSTED_KEYS, serial: crate::MAIN_KEY_SERIAL, recovery: crate::RECOVERY_KEYS };
}

impl KeySet<'_> {
    /// Schlüssel, die nach den gefundenen Wechseln Manifeste signieren dürfen. Es gilt der Wechsel mit
    /// der höchsten Nummer über der eingebauten; der bisherige Hauptschlüssel zählt dann nicht mehr.
    /// Alte Wechsel lassen sich damit nicht erneut einspielen.
    pub fn effective(&self, changes: Vec<KeyChange>) -> Vec<String> {
        match changes.into_iter().filter(|c| c.serial > self.serial).max_by_key(|c| c.serial) {
            Some(change) => vec![change.main_key],
            None => self.main.iter().map(|k| k.to_string()).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use minisign::{KeyAlgorithm, KeyPair};
    use std::io::Cursor;

    fn pair() -> KeyPair {
        KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap()
    }

    fn sign(kp: &KeyPair, data: &[u8]) -> String {
        minisign::sign(Some(&kp.pk), &kp.sk, Cursor::new(data), None, None).unwrap().to_string()
    }

    #[test]
    fn valid_change_verifies_only_with_the_recovery_key() {
        let (recovery, main, new) = (pair(), pair(), pair());
        let change = KeyChange::new(1, new.pk.to_base64());
        let json = serde_json::to_vec(&change).unwrap();
        let rec = recovery.pk.to_base64();
        assert_eq!(verify_key_change(&json, &sign(&recovery, &json), &[&rec]), Some(change));
        // Der Hauptschlüssel (womöglich gestohlen) darf keinen Wechsel bestätigen, der neue auch nicht.
        assert_eq!(verify_key_change(&json, &sign(&main, &json), &[&rec]), None);
        assert_eq!(verify_key_change(&json, &sign(&new, &json), &[&rec]), None);
        // Ohne eingetragenen Notfallschlüssel gilt nichts.
        assert_eq!(verify_key_change(&json, &sign(&recovery, &json), &[]), None);
        // Nachträglich verändert.
        let sig = sign(&recovery, &json);
        let mut tampered = json.clone();
        tampered.push(b' ');
        assert_eq!(verify_key_change(&tampered, &sig, &[&rec]), None);
        assert_eq!(verify_key_change(&json, "keine Signatur", &[&rec]), None);
    }

    /// Wie beim Manifest: altes Verfahren ohne Vorab-Hash, erzeugt mit `minisign -S -l`.
    #[test]
    fn legacy_signature_without_prehash_rejected() {
        let pk = "RWQb+rpr13GquWTTEWBajhOoRnxfkMO0fjnQdfaRCx3r/90tuD29xEDg";
        let sig = concat!(
            "untrusted comment: signature from minisign secret key\n",
            "RWQb+rpr13GquQa25zkz2WnzIAn7eLUA2hev4165mRZy7oMfssVK7gIIKLcSQbfqbM+0oOIqqBoR0GAtq07rnRjSLU7kL0qCpA8=\n",
            "trusted comment: alt\n",
            "N7229in4NM3GAiIAKCTxc5nBTzLmdHIogt22SBHhZkDzFS74qqOl7jF0E1+aZ5QJt3e4x8PhtW4b7GfO/if+Dw==\n",
        );
        let json = serde_json::to_vec(&KeyChange::new(1, pk.into())).unwrap();
        // Gegenprobe: Die Signatur ist echt und scheitert nur am alten Verfahren.
        let key = PublicKey::from_base64(pk).unwrap();
        assert!(key.verify(&json, &Signature::decode(sig).unwrap(), true).is_ok());
        assert_eq!(verify_key_change(&json, sig, &[pk]), None);
    }

    #[test]
    fn signed_but_malformed_changes_are_rejected() {
        let recovery = pair();
        let rec = recovery.pk.to_base64();
        let good = serde_json::to_value(KeyChange::new(1, pair().pk.to_base64())).unwrap();
        let cases = [
            ("schema", 2.into()),
            ("purpose", "etwas anderes".into()),
            ("serial", 0.into()),
            ("main_key", "kein Schlüssel".into()),
            ("extra", true.into()),
        ];
        for (field, value) in cases {
            let mut bad = good.clone();
            bad[field] = value;
            let json = serde_json::to_vec(&bad).unwrap();
            assert_eq!(verify_key_change(&json, &sign(&recovery, &json), &[&rec]), None, "{field}");
        }
    }

    #[test]
    fn highest_serial_above_the_built_in_one_wins() {
        let keys = KeySet { main: &["alt"], serial: 1, recovery: &[] };
        let change = |serial, key: &str| KeyChange::new(serial, key.into());
        assert_eq!(keys.effective(vec![]), ["alt"]);
        // Gleiche oder kleinere Nummer: altes Schreiben, wird nicht erneut angewendet.
        assert_eq!(keys.effective(vec![change(1, "x"), change(0, "y")]), ["alt"]);
        assert_eq!(keys.effective(vec![change(2, "zwei"), change(3, "drei"), change(1, "eins")]), ["drei"]);
    }
}
