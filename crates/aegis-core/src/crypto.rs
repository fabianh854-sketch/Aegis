use argon2::{Algorithm, Argon2, Params, Version};
use blake2::{digest::consts::U64, Blake2b, Digest};
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    Key, XChaCha20Poly1305, XNonce,
};
use zeroize::Zeroizing;

use crate::error::AegisError;

pub const SALT_LEN: usize = 16;
pub const NONCE_LEN: usize = 24;
pub const KEY_LEN: usize = 32;
/// So viel hängt [`seal`] an: der Prüfwert von Poly1305.
pub const TAG_LEN: usize = 16;

/// So viel Zufall holt [`fill_random`] jedes Mal von Windows, weit mehr, als dessen Generator auf Vorrat hält.
const SEED_LEN: usize = 1024;

#[derive(Debug, Clone)]
pub struct KdfParams {
    pub m_cost: u32, // Speicher in KiB
    pub t_cost: u32, // Iterationen
    pub p_cost: u32, // Parallelität
}

impl Default for KdfParams {
    fn default() -> Self {
        Self { m_cost: 64 * 1024, t_cost: 3, p_cost: 1 }
    }
}

pub fn random_bytes<const N: usize>() -> Result<[u8; N], AegisError> {
    let mut buf = [0u8; N];
    fill_random(&mut buf)?;
    Ok(buf)
}

/// Füllt `buf` mit Zufall vom Betriebssystem.
///
/// Der Generator von Windows hält einen Vorrat im Arbeitsspeicher und löscht ausgegebene Bytes dort nicht
/// immer. Deshalb wird seine Ausgabe nie selbst zum Geheimnis: Aus einem viel größeren Stück entsteht `buf` über
/// Blake2b. Was vom Vorrat übrig bleibt, reicht nicht, um es nachzurechnen.
pub fn fill_random(buf: &mut [u8]) -> Result<(), AegisError> {
    on_own_stack(|| {
        let system = |seed: &mut [u8]| getrandom::getrandom(seed).map_err(|_| AegisError::Random);
        derive_random(system, buf)
    })
}

fn derive_random(source: impl FnOnce(&mut [u8]) -> Result<(), AegisError>, buf: &mut [u8]) -> Result<(), AegisError> {
    let mut seed = Zeroizing::new([0u8; SEED_LEN]);
    source(&mut seed[..])?;
    for (i, part) in (0u64..).zip(buf.chunks_mut(64)) {
        let hash = Blake2b::<U64>::new().chain_update(&seed[..]).chain_update(i.to_le_bytes()).finalize();
        part.copy_from_slice(&hash[..part.len()]);
    }
    Ok(())
}

/// Rechnet auf einem eigenen Stack, den Windows danach freigibt. Hash-Funktionen lassen dort Kopien ihrer
/// Eingabe zurück; auf dem Stack der Oberfläche blieben sie liegen.
pub fn on_own_stack<T: Send>(job: impl FnOnce() -> Result<T, AegisError> + Send) -> Result<T, AegisError> {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().spawn_scoped(scope, job)?;
        thread.join().unwrap_or(Err(AegisError::Kdf))
    })
}

pub fn derive_key(master: &[u8], salt: &[u8], params: &KdfParams) -> Result<Zeroizing<[u8; KEY_LEN]>, AegisError> {
    let p = Params::new(params.m_cost, params.t_cost, params.p_cost, Some(KEY_LEN)).map_err(|_| AegisError::Kdf)?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, p);

    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    argon.hash_password_into(master, salt, &mut key[..]).map_err(|_| AegisError::Kdf)?;
    Ok(key)
}

pub fn seal(key: &[u8; KEY_LEN], nonce: &[u8; NONCE_LEN], aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, AegisError> {
    let cipher = XChaCha20Poly1305::new(Key::from_slice(key));
    cipher.encrypt(XNonce::from_slice(nonce), Payload { msg: plaintext, aad }).map_err(|_| AegisError::Crypto)
}

pub fn open(
    key: &[u8; KEY_LEN],
    nonce: &[u8; NONCE_LEN],
    aad: &[u8],
    ciphertext: &[u8],
) -> Result<Vec<u8>, AegisError> {
    let cipher = XChaCha20Poly1305::new(Key::from_slice(key));
    cipher.decrypt(XNonce::from_slice(nonce), Payload { msg: ciphertext, aad }).map_err(|_| AegisError::Crypto)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    /// Vergleichswerte von Pythons hashlib.
    #[test]
    fn random_is_derived_from_a_large_seed() {
        let mut buf = [0u8; 70];
        let source = |seed: &mut [u8]| {
            assert_eq!(seed.len(), SEED_LEN);
            (0u8..=255).cycle().zip(seed).for_each(|(n, byte)| *byte = n);
            Ok(())
        };
        derive_random(source, &mut buf).unwrap();
        assert_eq!(hex(&buf), "8fe126f6d235b7869db0230e3cc587db018cdace3f342696492fa5bf54475a18eb7cebc7284040f55f215d4f83be8ad0327effcfab2ff50a6f09fc049f4bd2cdb8237ee05026");
    }

    #[test]
    fn random_differs_every_time_and_fails_without_a_source() {
        assert_ne!(random_bytes::<16>().unwrap(), random_bytes::<16>().unwrap());
        assert!(derive_random(|_| Err(AegisError::Random), &mut [0; 16]).is_err());
    }
}
