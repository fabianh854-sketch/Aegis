//! Speicherschutz von Windows (`CryptProtectMemory`) für Daten, die lange im Arbeitsspeicher liegen.
//!
//! Der Schlüssel dafür liegt bei Windows, nicht im Programm: Eine Kopie des Programmspeichers
//! (Absturzbericht, Auslagerungsdatei) reicht so nicht, um die Daten zu lesen. Gegen Schadsoftware,
//! die im laufenden Aegis Code ausführt, hilft das nicht.

use crate::error::AegisError;

/// Länge der Daten muss ein Vielfaches davon sein (`CRYPTPROTECTMEMORY_BLOCK_SIZE`).
#[cfg(any(windows, test))]
const BLOCK: usize = 16;

/// Verschlüsselt `data` an Ort und Stelle. Nur dieser Prozess kann das wieder aufheben.
#[cfg(windows)]
pub(crate) fn protect(data: &mut [u8]) -> Result<(), AegisError> {
    use windows_sys::Win32::Security::Cryptography::{CryptProtectMemory, CRYPTPROTECTMEMORY_SAME_PROCESS};
    let len = checked_len(data)?;
    // SAFETY: `data` ist für die ganze Länge les- und schreibbar, `len` ist seine Länge.
    let ok = unsafe { CryptProtectMemory(data.as_mut_ptr().cast(), len, CRYPTPROTECTMEMORY_SAME_PROCESS) };
    (ok != 0).then_some(()).ok_or(AegisError::MemoryProtection)
}

/// Hebt [`protect`] wieder auf.
#[cfg(windows)]
pub(crate) fn unprotect(data: &mut [u8]) -> Result<(), AegisError> {
    use windows_sys::Win32::Security::Cryptography::{CryptUnprotectMemory, CRYPTPROTECTMEMORY_SAME_PROCESS};
    let len = checked_len(data)?;
    // SAFETY: wie bei `protect`.
    let ok = unsafe { CryptUnprotectMemory(data.as_mut_ptr().cast(), len, CRYPTPROTECTMEMORY_SAME_PROCESS) };
    (ok != 0).then_some(()).ok_or(AegisError::MemoryProtection)
}

#[cfg(windows)]
fn checked_len(data: &[u8]) -> Result<u32, AegisError> {
    if !data.len().is_multiple_of(BLOCK) {
        return Err(AegisError::MemoryProtection);
    }
    u32::try_from(data.len()).map_err(|_| AegisError::MemoryProtection)
}

/// Aegis läuft nur unter Windows; anderswo (Entwicklung) gibt es diesen Schutz nicht.
#[cfg(not(windows))]
pub(crate) fn protect(_data: &mut [u8]) -> Result<(), AegisError> {
    Ok(())
}

#[cfg(not(windows))]
pub(crate) fn unprotect(_data: &mut [u8]) -> Result<(), AegisError> {
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn protect_hides_and_unprotect_restores() {
        let mut data = [7u8; 3 * BLOCK];
        protect(&mut data).unwrap();
        assert_ne!(data, [7u8; 3 * BLOCK]);
        unprotect(&mut data).unwrap();
        assert_eq!(data, [7u8; 3 * BLOCK]);
    }

    #[test]
    fn partial_blocks_are_refused() {
        assert!(matches!(protect(&mut [0u8; BLOCK + 1]), Err(AegisError::MemoryProtection)));
    }
}
