//! Entsperren per PIN innerhalb einer laufenden App.
//!
//! Der Tresorschlüssel wird mit einem aus der PIN abgeleiteten Schlüssel verschlüsselt
//! („Key-Wrapping“) und nur im Arbeitsspeicher gehalten. Beim Sperren bleibt so kein
//! Klartext-Schlüssel und kein Eintrag im Speicher. Nach einem Neustart gibt es keine
//! [`PinLock`] mehr: dann ist wieder das Master-Passwort nötig.

use std::path::Path;

use zeroize::Zeroizing;

use crate::{
    crypto::{self, KdfParams, SecretKey, KEY_LEN, NONCE_LEN, SALT_LEN},
    error::AegisError,
    freshness::VaultFiles,
    memory,
    session::{Opened, Session},
};

/// Bindet den Chiffretext an seinen Zweck, damit er nicht mit Tresordaten verwechselt wird.
const AAD: &[u8] = b"aegis-pin-wrap-v1";

/// Kopie von Pfad und Schlüssel einer offenen [`Session`], die in einen Hintergrund-Thread
/// wandern darf. Kein `Debug`, damit der Schlüssel nicht in Logs landet.
pub struct PinKey {
    files: VaultFiles,
    key: SecretKey,
}

impl PinKey {
    pub(crate) fn new(files: VaultFiles, key: SecretKey) -> Self {
        Self { files, key }
    }

    /// Verschlüsselt den Tresorschlüssel mit der PIN. Langsam (Argon2), daher im Hintergrund aufrufen.
    pub fn wrap(self, pin: &[u8], params: &KdfParams) -> Result<PinLock, AegisError> {
        let salt = crypto::random_bytes::<SALT_LEN>()?;
        let nonce = crypto::random_bytes::<NONCE_LEN>()?;
        let pin_key = crypto::derive_key(pin, None, &salt, params)?;
        // 32 Byte Schlüssel + 16 Byte Prüfwert: ein Vielfaches der Blockgröße des Speicherschutzes.
        let mut wrapped = crypto::seal(&pin_key, &nonce, AAD, &self.key[..])?;
        memory::protect(&mut wrapped)?;
        Ok(PinLock { files: self.files, params: params.clone(), salt, nonce, wrapped })
    }
}

/// Gesperrter Zustand: enthält nur den verschlüsselten Schlüssel, keine Geheimnisse im Klartext.
#[derive(Clone)]
pub struct PinLock {
    files: VaultFiles,
    params: KdfParams,
    salt: [u8; SALT_LEN],
    nonce: [u8; NONCE_LEN],
    /// Mit der PIN verschlüsselt und zusätzlich durch Windows geschützt ([`memory`]): Sonst ließen sich
    /// mit einer Kopie des Programmspeichers alle PINs ohne Wartezeit durchprobieren.
    wrapped: Vec<u8>,
}

impl PinLock {
    pub fn path(&self) -> &Path {
        &self.files.vault
    }

    /// Entschlüsselt den Tresorschlüssel mit der PIN und liest den Tresor neu von der Platte.
    /// Eine veraltete Datei wird auch hier abgelehnt.
    /// Eine falsche PIN ergibt [`AegisError::WrongPin`]; andere Fehler (z. B. Datei inzwischen
    /// mit anderem Master-Passwort gespeichert) kommen unverändert zurück.
    pub fn unlock(&self, pin: &[u8]) -> Result<Session, AegisError> {
        let pin_key = crypto::derive_key(pin, None, &self.salt, &self.params)?;
        let mut wrapped = self.wrapped.clone();
        memory::unprotect(&mut wrapped)?;
        let plain =
            Zeroizing::new(crypto::open(&pin_key, &self.nonce, AAD, &wrapped).map_err(|_| AegisError::WrongPin)?);
        if plain.len() != KEY_LEN {
            return Err(AegisError::Format);
        }
        let mut key = crypto::empty_key();
        key.copy_from_slice(&plain);
        match Session::open_with_key(&self.files, key)? {
            Opened::Ready(session) => Ok(session),
            Opened::Unknown(_) => Err(AegisError::NotRemembered),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{storage::tests::temp_files, vault::Entry, Vault};

    fn fast() -> KdfParams {
        KdfParams { m_cost: 8, t_cost: 1, p_cost: 1 }
    }

    fn vault_with(title: &str) -> Vault {
        let entry = Entry {
            title: title.into(),
            username: String::new(),
            password: String::new(),
            notes: String::new(),
            favorite: false,
        };
        Vault { entries: vec![entry], pin: Some("482915".into()), stamp: None }
    }

    #[test]
    fn right_pin_reopens_current_file() {
        let files = temp_files("pin_ok");
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        let lock = s.pin_key().wrap(b"482915", &fast()).unwrap();
        // Nach dem Wrap gespeicherte Änderungen sind beim Entsperren da: gelesen wird die Datei.
        s.commit(vault_with("GitHub")).unwrap();
        drop(s);
        let s = lock.unlock(b"482915").unwrap();
        assert_eq!(s.vault().entries[0].title, "GitHub");
        assert_eq!(s.vault().pin.as_deref(), Some("482915"));
        assert_eq!(lock.path(), files.vault.as_path());
    }

    #[test]
    fn wrong_pin_is_wrong_pin() {
        let files = temp_files("pin_wrong");
        let s = Session::create(&files, b"master", &fast()).unwrap();
        let lock = s.pin_key().wrap(b"482915", &fast()).unwrap();
        assert!(matches!(lock.unlock(b"000000"), Err(AegisError::WrongPin)));
        // Ein Fehlversuch macht die Sperre nicht unbrauchbar.
        assert!(lock.unlock(b"482915").is_ok());
    }

    #[test]
    fn stale_lock_after_master_change_fails_without_wrong_pin() {
        let files = temp_files("pin_stale");
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        let lock = s.pin_key().wrap(b"482915", &fast()).unwrap();
        let _ = s.change_master(b"master", b"neues-passwort", &fast()).unwrap();
        drop(s);
        assert!(matches!(lock.unlock(b"482915"), Err(AegisError::Crypto)));
    }

    #[test]
    fn same_pin_gives_different_ciphertext() {
        let files = temp_files("pin_salt");
        let s = Session::create(&files, b"master", &fast()).unwrap();
        let a = s.pin_key().wrap(b"482915", &fast()).unwrap();
        let b = s.pin_key().wrap(b"482915", &fast()).unwrap();
        assert_ne!(a.wrapped, b.wrapped);
    }

    /// Wer den Speicher der App kopiert, soll PINs nicht außerhalb durchprobieren können.
    #[test]
    fn resting_lock_does_not_open_with_the_pin_key_alone() {
        let files = temp_files("pin_rest");
        let s = Session::create(&files, b"master", &fast()).unwrap();
        let lock = s.pin_key().wrap(b"482915", &fast()).unwrap();
        let pin_key = crypto::derive_key(b"482915", None, &lock.salt, &fast()).unwrap();
        assert!(crypto::open(&pin_key, &lock.nonce, AAD, &lock.wrapped).is_err());
        assert!(lock.clone().unlock(b"482915").is_ok());
    }

    #[test]
    fn old_vault_json_without_pin_still_loads() {
        let v: Vault = serde_json::from_str(r#"{"entries":[]}"#).unwrap();
        assert!(v.pin.is_none());
        // Ohne PIN wird das Feld nicht geschrieben: ältere Versionen lesen die Datei weiter.
        assert_eq!(serde_json::to_string(&v).unwrap(), r#"{"entries":[]}"#);
    }
}
