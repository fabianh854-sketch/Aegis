//! Manifest bauen, erneuern, signieren und prüfen, Installer signieren (ohne Dateizugriff, daher testbar).

use aegis_update::{setup_comment, setup_name, sha256_hex, verify, FileEntry, Manifest, Version, VALIDITY_SECS};
use minisign::{PublicKey, SecretKey, SignatureBox};
use std::io::Cursor;

/// Baut das Manifest für eine neue Version.
/// `min_secure` wird bei Sicherheitsupdates die neue Version, sonst vom Vorgänger übernommen.
pub fn build_manifest(
    version: Version,
    security: bool,
    previous: Option<&Manifest>,
    files: &[(&str, &[u8])],
    now: u64,
) -> Result<Manifest, String> {
    if let Some(p) = previous {
        if version <= p.version {
            return Err(format!("Die Version {version} muss größer sein als die vorherige {}.", p.version));
        }
    }
    let min_secure =
        if security { version } else { previous.map_or(Version { major: 0, minor: 0, patch: 0 }, |p| p.min_secure) };
    if min_secure > version {
        return Err(format!("min_secure {min_secure} wäre größer als die Version {version}."));
    }
    Ok(Manifest {
        schema: 1,
        version,
        security,
        min_secure,
        issued_at: now,
        expires_at: now.checked_add(VALIDITY_SECS).ok_or("Zeitstempel zu groß.")?,
        files: files
            .iter()
            .map(|(name, bytes)| FileEntry { name: (*name).to_string(), sha256: sha256_hex(bytes) })
            .collect(),
    })
}

/// Neues Manifest mit unverändertem Inhalt; nur `issued_at`/`expires_at` ändern sich.
pub fn refresh_manifest(old: &Manifest, now: u64) -> Manifest {
    Manifest { issued_at: now, expires_at: now.saturating_add(VALIDITY_SECS), ..old.clone() }
}

/// Signiert genau `data` (prehashed) mit vertrauenswürdigem Kommentar `aegis-manifest v=<version>`.
pub fn sign_bytes(sk: &SecretKey, pk: &PublicKey, data: &[u8], version: Version) -> Result<String, String> {
    sign_with_comment(sk, pk, data, &format!("aegis-manifest v={version}")).map(|sig| sig.into_string())
}

fn sign_with_comment(sk: &SecretKey, pk: &PublicKey, data: &[u8], comment: &str) -> Result<SignatureBox, String> {
    minisign::sign(Some(pk), sk, Cursor::new(data), Some(comment), None)
        .map_err(|e| format!("Signieren fehlgeschlagen: {e}"))
}

/// Fehlermeldung bei leerer Schlüsselliste.
pub const NO_KEY_MSG: &str = "Kein vertrauenswürdiger Schlüssel in crates/aegis-update/src/keys.rs eingetragen.";

/// Prüft Manifest und Signatur wie der Updater. Mit leerer Schlüsselliste schlägt sie fehl.
pub fn self_check(json: &[u8], sig: &str, keys: &[&str], now: u64) -> Result<Manifest, String> {
    if keys.is_empty() {
        return Err(NO_KEY_MSG.to_string());
    }
    verify(json, sig, keys, now).map_err(|e| format!("Selbstprüfung fehlgeschlagen: {e}"))
}

/// Vorheriges Manifest: Signatur gegen dieselbe Schlüsselliste prüfen wie die Selbstprüfung.
pub fn verify_previous(json: &[u8], sig: &str, keys: &[&str], now: u64) -> Result<Manifest, String> {
    self_check(json, sig, keys, now).map_err(|e| format!("Vorheriges Manifest: {e}"))
}

/// `--previous` und `--previous-sig` gehören zusammen.
pub fn previous_paths<'a>(
    manifest: Option<&'a str>,
    sig: Option<&'a str>,
) -> Result<Option<(&'a str, &'a str)>, String> {
    match (manifest, sig) {
        (None, None) => Ok(None),
        (Some(m), Some(s)) => Ok(Some((m, s))),
        (Some(_), None) => {
            Err("--previous braucht auch --previous-sig (die Signatur des vorherigen Manifests).".to_string())
        }
        (None, Some(_)) => Err("--previous-sig ohne --previous angegeben.".to_string()),
    }
}

/// Der Installer heißt immer `aegis-vX.Y.Z-setup.exe`. Der Name kommt in den signierten Kommentar.
pub fn check_setup_name(file_name: &str, version: Version) -> Result<(), String> {
    let expected = setup_name(version);
    if file_name != expected {
        return Err(format!("Der Installer heißt {file_name}, erwartet wird {expected}."));
    }
    Ok(())
}

/// Signiert den Installer und prüft die Signatur gegen `keys`, so wie Nutzer sie mit minisign prüfen.
/// Der Dateiname im Kommentar verrät einen alten Installer, den jemand als neuen ausgibt.
pub fn sign_setup(
    sk: &SecretKey,
    pk: &PublicKey,
    file_name: &str,
    data: &[u8],
    version: Version,
    keys: &[&str],
) -> Result<String, String> {
    if keys.is_empty() {
        return Err(NO_KEY_MSG.to_string());
    }
    check_setup_name(file_name, version)?;
    let sig = sign_with_comment(sk, pk, data, &setup_comment(version))?;
    let trusted = keys.iter().any(|key| {
        PublicKey::from_base64(key)
            .and_then(|pk| minisign::verify(&pk, &sig, Cursor::new(data), true, false, false))
            .is_ok()
    });
    if !trusted {
        return Err("Selbstprüfung fehlgeschlagen: Der Schlüssel steht nicht in TRUSTED_KEYS.".to_string());
    }
    Ok(sig.into_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use minisign::{KeyAlgorithm, KeyPair};

    const NOW: u64 = 1_800_000_000;

    fn v(major: u32, minor: u32, patch: u32) -> Version {
        Version { major, minor, patch }
    }

    fn files() -> Vec<(&'static str, &'static [u8])> {
        vec![("aegis.exe", b"app-bytes"), ("aegis-updater.exe", b"updater-bytes")]
    }

    fn previous() -> Manifest {
        build_manifest(v(0, 2, 0), true, None, &files(), NOW - 1000).unwrap()
    }

    #[test]
    fn security_sets_min_secure_to_version() {
        let m = build_manifest(v(0, 3, 0), true, Some(&previous()), &files(), NOW).unwrap();
        assert_eq!(m.version, v(0, 3, 0));
        assert!(m.security);
        assert_eq!(m.min_secure, v(0, 3, 0));
        assert_eq!(m.schema, 1);
        assert_eq!(m.issued_at, NOW);
        assert_eq!(m.expires_at, NOW + VALIDITY_SECS);
        assert_eq!(m.files[0].name, "aegis.exe");
        assert_eq!(m.files[0].sha256, sha256_hex(b"app-bytes"));
        assert_eq!(m.files[1].sha256, sha256_hex(b"updater-bytes"));
    }

    #[test]
    fn non_security_carries_previous_min_secure() {
        let prev = previous();
        assert_eq!(prev.min_secure, v(0, 2, 0));
        let m = build_manifest(v(0, 2, 1), false, Some(&prev), &files(), NOW).unwrap();
        assert!(!m.security);
        assert_eq!(m.min_secure, v(0, 2, 0));
        let first = build_manifest(v(0, 1, 0), false, None, &files(), NOW).unwrap();
        assert_eq!(first.min_secure, v(0, 0, 0));
    }

    #[test]
    fn version_must_increase() {
        let prev = previous();
        assert!(build_manifest(v(0, 2, 0), false, Some(&prev), &files(), NOW).is_err());
        assert!(build_manifest(v(0, 1, 9), true, Some(&prev), &files(), NOW).is_err());
    }

    #[test]
    fn min_secure_above_version_is_rejected() {
        let mut prev = previous();
        prev.min_secure = v(9, 0, 0);
        assert!(build_manifest(v(0, 3, 0), false, Some(&prev), &files(), NOW).is_err());
    }

    #[test]
    fn refresh_changes_only_times() {
        let old = previous();
        let later = NOW + 3 * 24 * 3600;
        let new = refresh_manifest(&old, later);
        assert_eq!(new.issued_at, later);
        assert_eq!(new.expires_at, later + VALIDITY_SECS);
        let mut expected = old.clone();
        expected.issued_at = later;
        expected.expires_at = later + VALIDITY_SECS;
        assert_eq!(new, expected);
    }

    #[test]
    fn signed_by_tool_verifies() {
        let kp = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let m = build_manifest(v(0, 3, 0), true, None, &files(), NOW).unwrap();
        let json = serde_json::to_vec(&m).unwrap();
        let sig = sign_bytes(&kp.sk, &kp.pk, &json, m.version).unwrap();
        let pk = kp.pk.to_base64();
        assert_eq!(verify(&json, &sig, &[&pk], NOW).unwrap(), m);
        assert_eq!(self_check(&json, &sig, &[&pk], NOW).unwrap(), m);
        assert!(sig.contains("aegis-manifest v=0.3.0"));
        assert!(minisign::SignatureBox::from_string(&sig).unwrap().is_prehashed());
        let mut tampered = json.clone();
        tampered.push(b' ');
        assert!(self_check(&tampered, &sig, &[&pk], NOW).is_err());
    }

    #[test]
    fn self_check_fails_closed_without_keys() {
        let err = self_check(b"{}", "x", &[], NOW).unwrap_err();
        assert!(err.contains("Kein vertrauenswürdiger Schlüssel in crates/aegis-update/src/keys.rs eingetragen"));
    }

    fn signed_previous(m: &Manifest) -> (Vec<u8>, String, String) {
        let kp = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let json = serde_json::to_vec(m).unwrap();
        let sig = sign_bytes(&kp.sk, &kp.pk, &json, m.version).unwrap();
        (json, sig, kp.pk.to_base64())
    }

    #[test]
    fn verified_previous_carries_min_secure() {
        let prev = previous();
        let (json, sig, pk) = signed_previous(&prev);
        let verified = verify_previous(&json, &sig, &[&pk], NOW).unwrap();
        let m = build_manifest(v(0, 2, 1), false, Some(&verified), &files(), NOW).unwrap();
        assert_eq!(m.min_secure, prev.min_secure);
    }

    #[test]
    fn tampered_previous_is_rejected() {
        let (mut json, sig, pk) = signed_previous(&previous());
        json.push(b' ');
        let err = verify_previous(&json, &sig, &[&pk], NOW).unwrap_err();
        assert!(err.contains("Vorheriges Manifest"));
        // Andere Schlüsselliste: ebenfalls abgelehnt.
        let (json, sig, _) = signed_previous(&previous());
        let other = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap().pk.to_base64();
        assert!(verify_previous(&json, &sig, &[&other], NOW).is_err());
    }

    #[test]
    fn previous_requires_signature_argument() {
        assert_eq!(previous_paths(None, None).unwrap(), None);
        assert_eq!(previous_paths(Some("m"), Some("s")).unwrap(), Some(("m", "s")));
        assert!(previous_paths(Some("m"), None).unwrap_err().contains("--previous-sig"));
        assert!(previous_paths(None, Some("s")).unwrap_err().contains("--previous"));
    }

    const SETUP: &str = "aegis-v0.3.6-setup.exe";

    /// Prüft wie `minisign -V`; liefert den vertrauenswürdigen Kommentar.
    fn minisign_check(data: &[u8], sig: &str, pk: &PublicKey) -> Option<String> {
        let sig = minisign::SignatureBox::from_string(sig).unwrap();
        minisign::verify(pk, &sig, Cursor::new(data), true, false, false).ok()?;
        Some(sig.trusted_comment().unwrap())
    }

    #[test]
    fn signed_setup_verifies_and_names_its_version() {
        let kp = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let sig = sign_setup(&kp.sk, &kp.pk, SETUP, b"installer", v(0, 3, 6), &[&kp.pk.to_base64()]).unwrap();
        // Der Dateiname steht im signierten Kommentar: Ein umbenannter alter Installer fällt so auf.
        assert_eq!(minisign_check(b"installer", &sig, &kp.pk).unwrap(), "aegis-setup file=aegis-v0.3.6-setup.exe");
        assert!(minisign_check(b"installer!", &sig, &kp.pk).is_none());
        let other = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        assert!(minisign_check(b"installer", &sig, &other.pk).is_none());
    }

    #[test]
    fn setup_is_not_signed_under_a_wrong_name() {
        let kp = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let pk = kp.pk.to_base64();
        for name in ["aegis-v0.3.5-setup.exe", "aegis-setup.exe", "aegis.exe"] {
            let err = sign_setup(&kp.sk, &kp.pk, name, b"installer", v(0, 3, 6), &[&pk]).unwrap_err();
            assert!(err.contains(SETUP), "{name}: {err}");
        }
    }

    #[test]
    fn setup_signed_with_an_untrusted_key_is_rejected() {
        let kp = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap();
        let other = KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519).unwrap().pk.to_base64();
        let sign = |keys: &[&str]| sign_setup(&kp.sk, &kp.pk, SETUP, b"installer", v(0, 3, 6), keys);
        assert!(sign(&[&other]).unwrap_err().contains("TRUSTED_KEYS"));
        assert_eq!(sign(&[]).unwrap_err(), NO_KEY_MSG);
    }
}
