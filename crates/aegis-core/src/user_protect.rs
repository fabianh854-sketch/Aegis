//! Verschlüsselung für das angemeldete Windows-Konto (DPAPI). Für den gemerkten Stand des Tresors
//! ([`freshness`](crate::freshness)): Andere Konten und andere PCs können ihn weder lesen noch fälschen.
//! Gegen Schadsoftware, die mit den Rechten des Nutzers läuft, hilft das nicht.

use crate::error::AegisError;

/// Bindet die Daten an ihren Zweck.
#[cfg(windows)]
const PURPOSE: &[u8] = b"aegis-vault-state-v1";

#[cfg(windows)]
pub(crate) fn protect(data: &[u8]) -> Result<Vec<u8>, AegisError> {
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN};
    let (input, purpose) = (blob(data)?, blob(PURPOSE)?);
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
    take(ok, out)
}

/// Hebt [`protect`] auf. Veränderte Daten oder Daten eines anderen Kontos ergeben einen Fehler.
#[cfg(windows)]
pub(crate) fn unprotect(data: &[u8]) -> Result<Vec<u8>, AegisError> {
    use windows_sys::Win32::Security::Cryptography::{CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN};
    let (input, purpose) = (blob(data)?, blob(PURPOSE)?);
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

/// Übernimmt die Ausgabe von Windows in einen eigenen Puffer und gibt sie frei.
#[cfg(windows)]
fn take(ok: i32, out: Blob) -> Result<Vec<u8>, AegisError> {
    if ok == 0 || out.pbData.is_null() {
        return Err(AegisError::UserProtection);
    }
    // SAFETY: Nach Erfolg zeigt `out` auf `cbData` lesbare Bytes, die mit `LocalFree` freizugeben sind.
    // Danach wird der Zeiger nicht mehr benutzt.
    unsafe {
        let data = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        windows_sys::Win32::Foundation::LocalFree(out.pbData.cast());
        Ok(data)
    }
}

/// Aegis läuft nur unter Windows; anderswo (Entwicklung) gibt es diesen Schutz nicht.
#[cfg(not(windows))]
pub(crate) fn protect(data: &[u8]) -> Result<Vec<u8>, AegisError> {
    Ok(data.to_vec())
}

#[cfg(not(windows))]
pub(crate) fn unprotect(data: &[u8]) -> Result<Vec<u8>, AegisError> {
    Ok(data.to_vec())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_hidden_content() {
        let sealed = protect(b"stand 57").unwrap();
        assert!(!sealed.windows(5).any(|w| w == b"stand"));
        assert_eq!(unprotect(&sealed).unwrap(), b"stand 57");
    }

    #[test]
    fn changed_or_foreign_data_is_refused() {
        let mut sealed = protect(b"stand 57").unwrap();
        let last = sealed.len() - 1;
        sealed[last] ^= 1;
        assert!(unprotect(&sealed).is_err());
        assert!(unprotect(b"").is_err());
        assert!(unprotect(b"{\"number\":1}").is_err());
    }
}
