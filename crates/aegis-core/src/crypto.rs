use argon2::{Algorithm, Argon2, Params, Version};
use blake2::{digest::consts::U64, Blake2b, Digest};
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    XChaCha20Poly1305,
};
use zeroize::Zeroizing;

use crate::{error::AegisError, extra_key::NUMBER_LEN};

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
/// Eingabe zurück, also auch von Passwörtern und Nummern; auf dem Stack der Oberfläche blieben sie liegen.
pub fn on_own_stack<T: Send>(job: impl FnOnce() -> Result<T, AegisError> + Send) -> Result<T, AegisError> {
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().spawn_scoped(scope, job)?;
        thread.join().unwrap_or(Err(AegisError::Kdf))
    })
}

/// Abgeleiteter Schlüssel. Liegt auf dem Heap: Beim Weiterreichen bleiben so keine Kopien auf dem Stack zurück.
pub type SecretKey = Box<Zeroizing<[u8; KEY_LEN]>>;

pub fn empty_key() -> SecretKey {
    Box::new(Zeroizing::new([0; KEY_LEN]))
}

/// Leitet den Schlüssel aus `master` ab. `number` ist die Zusatznummer: Sie geht als geheimer Zusatz
/// (Parameter K aus RFC 9106) ein. Ohne sie ist das Ergebnis dasselbe wie in Versionen vor der Zusatznummer.
pub fn derive_key(
    master: &[u8],
    number: Option<&[u8; NUMBER_LEN]>,
    salt: &[u8],
    params: &KdfParams,
) -> Result<SecretKey, AegisError> {
    let p = Params::new(params.m_cost, params.t_cost, params.p_cost, Some(KEY_LEN)).map_err(|_| AegisError::Kdf)?;
    on_own_stack(|| {
        let argon = match number {
            None => Argon2::new(Algorithm::Argon2id, Version::V0x13, p),
            Some(number) => {
                Argon2::new_with_secret(number, Algorithm::Argon2id, Version::V0x13, p).map_err(|_| AegisError::Kdf)?
            }
        };
        let mut key = empty_key();
        argon.hash_password_into(master, salt, &mut key[..]).map_err(|_| AegisError::Kdf)?;
        Ok(key)
    })
}

pub fn seal(key: &[u8; KEY_LEN], nonce: &[u8; NONCE_LEN], aad: &[u8], plaintext: &[u8]) -> Result<Vec<u8>, AegisError> {
    let cipher = XChaCha20Poly1305::new(key.into());
    cipher.encrypt(nonce.into(), Payload { msg: plaintext, aad }).map_err(|_| AegisError::Crypto)
}

pub fn open(
    key: &[u8; KEY_LEN],
    nonce: &[u8; NONCE_LEN],
    aad: &[u8],
    ciphertext: &[u8],
) -> Result<Vec<u8>, AegisError> {
    let cipher = XChaCha20Poly1305::new(key.into());
    cipher.decrypt(nonce.into(), Payload { msg: ciphertext, aad }).map_err(|_| AegisError::Crypto)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAST: KdfParams = KdfParams { m_cost: 8, t_cost: 1, p_cost: 1 };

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

    /// Vergleichswerte aus der Referenz-Bibliothek von Argon2 (über argon2-cffi).
    #[test]
    fn number_enters_the_key_like_in_the_reference() {
        let derive = |number| hex(&derive_key(b"master", number, &[7; SALT_LEN], &FAST).unwrap()[..]);
        assert_eq!(derive(None), "a1c029e2158dbd49c771cc8cea8837baac4320ac5c5dfc27e6044bde95cc1f62");
        let number = b"0123456789abcdef";
        assert_eq!(derive(Some(number)), "7e37083f23001b5f2f32fa5e085b751628bab812350b29ad09ba0d5456421854");
    }

    /// Vergleichswert aus dem Entwurf der IRTF zu XChaCha20 (draft-irtf-cfrg-xchacha, A.3.1).
    #[test]
    fn sealed_data_matches_the_reference() {
        let key = std::array::from_fn(|i| 0x80 + i as u8);
        let nonce = std::array::from_fn(|i| 0x40 + i as u8);
        let aad = [0x50, 0x51, 0x52, 0x53, 0xc0, 0xc1, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7];
        let text = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, \
                     sunscreen would be it.";
        let sealed = seal(&key, &nonce, &aad, text).unwrap();
        assert_eq!(
            hex(&sealed),
            "bd6d179d3e83d43b9576579493c0e939572a1700252bfaccbed2902c21396cbb731c7f1b0b4aa6440bf3a82f4eda7e39ae64c670\
             8c54c216cb96b72e1213b4522f8c9ba40db5d945b11b69b982c1bb9e3f3fac2bc369488f76b2383565d3fff921f9664c97637da9\
             768812f615c68b13b52ec0875924c1c7987947deafd8780acf49"
        );
        assert_eq!(open(&key, &nonce, &aad, &sealed).unwrap(), text);
        let changed_last = sealed[..sealed.len() - 1].iter().copied().chain([0]).collect::<Vec<_>>();
        assert!(open(&key, &nonce, &aad, &changed_last).is_err());
    }
}
