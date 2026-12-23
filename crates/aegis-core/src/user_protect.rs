//! Verschlüsselung für das angemeldete Windows-Konto (DPAPI). Für den gemerkten Stand des Tresors
//! ([`freshness`](crate::freshness)) und die Zusatznummer ([`key_store`](crate::key_store)): Andere Konten
//! und andere PCs können sie weder lesen noch fälschen.
//! Gegen Schadsoftware, die mit den Rechten des Nutzers läuft, hilft das nicht.

#[cfg(windows)]
use zeroize::Zeroize;
use zeroize::Zeroizing;

use crate::error::AegisError;

/// Bindet die Daten an ihren Zweck: Mit einem anderen lassen sie sich nicht lesen.
#[derive(Clone, Copy)]
pub(crate) enum Purpose {
    VaultState,
    ExtraKey,
}

#[cfg(windows)]
impl Purpose {
    fn text(self) -> &'static [u8] {
        match self {
            Purpose::VaultState => b"aegis-vault-state-v1",
            Purpose::ExtraKey => b"aegis-extra-key-v1",
        }
    }
}

#[cfg(windows)]
pub(crate) fn protect(data: &[u8], purpose: Purpose) -> Result<Vec<u8>, AegisError> {
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN};
    let (input, purpose) = (blob(data)?, blob(purpose.text())?);
    let mut out = empty_blob();
    // SAFETY: `input` und `purpose` zeigen auf Puffer, die den Aufruf überleben, und werden nur gelesen.
    // Die übrigen Zeiger dürfen laut Windows null sein; `out` füllt Windows.
    let ok = unsafe {
        CryptProtectData(
            &input,
            std::ptr::null(),
            &purpose,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    take(ok, out).map(|mut data| std::mem::take(&mut *data))
}

/// Hebt [`protect`] auf. Veränderte Daten oder Daten eines anderen Kontos ergeben einen Fehler.
#[cfg(windows)]
pub(crate) fn unprotect(data: &[u8], purpose: Purpose) -> Result<Zeroizing<Vec<u8>>, AegisError> {
    use windows_sys::Win32::Security::Cryptography::{CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN};
    let (input, purpose) = (blob(data)?, blob(purpose.text())?);
    let mut out = empty_blob();
    // SAFETY: wie bei `protect`.
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            &purpose,
            std::ptr::null(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
    };
    take(ok, out)
}

#[cfg(windows)]
type Blob = windows_sys::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB;

#[cfg(windows)]
fn blob(data: &[u8]) -> Result<Blob, AegisError> {
    let len = u32::try_from(data.len()).map_err(|_| AegisError::UserProtection)?;
    Ok(Blob { cbData: len, pbData: data.as_ptr().cast_mut() })
}

#[cfg(windows)]
fn empty_blob() -> Blob {
    Blob { cbData: 0, pbData: std::ptr::null_mut() }
}

/// Übernimmt die Ausgabe von Windows in einen eigenen Puffer, überschreibt sie und gibt sie frei.
#[cfg(windows)]
fn take(ok: i32, out: Blob) -> Result<Zeroizing<Vec<u8>>, AegisError> {
    if ok == 0 || out.pbData.is_null() {
        return Err(AegisError::UserProtection);
    }
    // SAFETY: Nach Erfolg zeigt `out` auf `cbData` eigene Bytes, die mit `LocalFree` freizugeben sind.
    // Danach wird der Zeiger nicht mehr benutzt.
    unsafe {
        let output = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let data = Zeroizing::new(output.to_vec());
        output.zeroize(); // `LocalFree` ließe den Klartext im Speicher stehen
        windows_sys::Win32::Foundation::LocalFree(out.pbData.cast());
        Ok(data)
    }
}

/// Aegis läuft nur unter Windows; anderswo (Entwicklung) gibt es diesen Schutz nicht.
#[cfg(not(windows))]
pub(crate) fn protect(data: &[u8], _: Purpose) -> Result<Vec<u8>, AegisError> {
    Ok(data.to_vec())
}

#[cfg(not(windows))]
pub(crate) fn unprotect(data: &[u8], _: Purpose) -> Result<Zeroizing<Vec<u8>>, AegisError> {
    Ok(Zeroizing::new(data.to_vec()))
}

#[cfg(all(test, windows))]
mod tests {
    use super::{Purpose::*, *};

    #[test]
    fn roundtrip_and_hidden_content() {
        let sealed = protect(b"stand 57", VaultState).unwrap();
        assert!(!sealed.windows(5).any(|w| w == b"stand"));
        assert_eq!(unprotect(&sealed, VaultState).unwrap()[..], b"stand 57"[..]);
    }

    #[test]
    fn changed_or_foreign_data_is_refused() {
        let mut sealed = protect(b"stand 57", VaultState).unwrap();
        let last = sealed.len() - 1;
        sealed[last] ^= 1;
        assert!(unprotect(&sealed, VaultState).is_err());
        assert!(unprotect(b"", VaultState).is_err());
        assert!(unprotect(b"{\"number\":1}", VaultState).is_err());
    }

    #[test]
    fn data_of_another_purpose_is_refused() {
        assert!(unprotect(&protect(b"stand 57", VaultState).unwrap(), ExtraKey).is_err());
    }
}
