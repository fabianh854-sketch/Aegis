use std::fmt;

use serde::{Deserialize, Serialize};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::{
    crypto::{self, KdfParams, NONCE_LEN, SALT_LEN},
    error::AegisError,
    extra_key::{KeyTag, TAG_LEN},
    freshness::Stamp,
};

/// Dateiformat 1: MAGIC(4) | VERSION(1) | m(4) | t(4) | p(4) | SALT(16) | NONCE(24) | CIPHERTEXT
/// Dateiformat 2: genauso, vor dem CIPHERTEXT steht noch die KENNUNG(3) der Zusatznummer.
/// Der Header dient als Associated Data, Manipulationen am Header schlagen also fehl.
///
/// Version 2 haben nur Tresore mit Zusatznummer. Alle anderen bleiben bei Version 1 und damit auch für
/// ältere Versionen von Aegis lesbar.
const MAGIC: &[u8; 4] = b"AEGS";
const VERSION_PLAIN: u8 = 1;
const VERSION_EXTRA_KEY: u8 = 2;
const PLAIN_LEN: usize = 4 + 1 + 4 + 4 + 4 + SALT_LEN + NONCE_LEN; // 57
pub(crate) const MAX_HEADER_LEN: usize = PLAIN_LEN + TAG_LEN; // 60

/// Obergrenzen für die Argon2-Parameter aus der Datei. Sie werden vor der Ableitung geprüft,
/// damit eine manipulierte Datei nicht beliebig viel Speicher oder Zeit anfordern kann.
const MAX_M_COST: u32 = 1024 * 1024; // 1 GiB in KiB
const MAX_T_COST: u32 = 16;
const MAX_P_COST: u32 = 16;

#[derive(Default, Clone, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct Vault {
    pub entries: Vec<Entry>,
    /// PIN (6 bis 12 Ziffern) zum Entsperren nach dem Sperren. Liegt nur verschlüsselt im Tresor.
    /// Fehlt in Dateien älterer Versionen; dann wird sie nach dem Entsperren festgelegt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
    /// Stand dieser Datei. Fehlt in Dateien bis v0.3.6; ältere Versionen überlesen ihn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[zeroize(skip)] // kein Geheimnis
    pub(crate) stamp: Option<Stamp>,
}

#[derive(Default, Clone, PartialEq, Eq, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct Entry {
    pub title: String,
    pub username: String,
    pub password: String,
    pub notes: String,
    /// Als Favorit markiert. Fehlt in Dateien bis v0.3.7; ältere Versionen überlesen das Feld.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub favorite: bool,
}

/// Von Hand statt abgeleitet: `{:?}` landet in Fehlermeldungen und Panik-Texten und darf dort nichts aus
/// dem Tresor zeigen.
impl fmt::Debug for Vault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Vault").finish_non_exhaustive()
    }
}

/// Zeigt keinen Inhalt, siehe [`Vault`].
impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Entry").finish_non_exhaustive()
    }
}

/// Unverschlüsselter Dateikopf. Sein serialisierter Inhalt ist die Associated Data.
#[derive(Debug, Clone)]
pub(crate) struct Header {
    pub params: KdfParams,
    pub salt: [u8; SALT_LEN],
    pub nonce: [u8; NONCE_LEN],
    /// Kennung der Zusatznummer, falls der Tresor eine braucht.
    pub tag: Option<KeyTag>,
}

impl Header {
    /// Kopf mit neuem Salz und neuer Nonce.
    pub fn fresh(params: &KdfParams, tag: Option<KeyTag>) -> Result<Header, AegisError> {
        Ok(Header { params: params.clone(), salt: crypto::random_bytes()?, nonce: crypto::random_bytes()?, tag })
    }

    /// Derselbe Kopf mit neuer Nonce, für das nächste Speichern mit demselben Schlüssel.
    pub fn renewed(&self) -> Result<Header, AegisError> {
        Ok(Header { nonce: crypto::random_bytes()?, ..self.clone() })
    }

    /// Länge des Kopfs in der Datei; dahinter beginnt der verschlüsselte Inhalt.
    pub fn len(&self) -> usize {
        if self.tag.is_some() {
            MAX_HEADER_LEN
        } else {
            PLAIN_LEN
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![0u8; PLAIN_LEN];
        out[..4].copy_from_slice(MAGIC);
        out[4] = if self.tag.is_some() { VERSION_EXTRA_KEY } else { VERSION_PLAIN };
        out[5..9].copy_from_slice(&self.params.m_cost.to_le_bytes());
        out[9..13].copy_from_slice(&self.params.t_cost.to_le_bytes());
        out[13..17].copy_from_slice(&self.params.p_cost.to_le_bytes());
        out[17..33].copy_from_slice(&self.salt);
        out[33..57].copy_from_slice(&self.nonce);
        out.extend(self.tag.iter().flat_map(|tag| tag.bytes()));
        out
    }

    /// Liest den Kopf vom Anfang von `data` und prüft Magic, Version und Parametergrenzen.
    pub fn parse(data: &[u8]) -> Result<Header, AegisError> {
        if data.len() < PLAIN_LEN || data[..4] != MAGIC[..] {
            return Err(AegisError::Format);
        }
        let tag = match data[4] {
            VERSION_PLAIN => None,
            VERSION_EXTRA_KEY => {
                let tag = data.get(PLAIN_LEN..MAX_HEADER_LEN).and_then(|b| b.try_into().ok());
                Some(tag.and_then(KeyTag::parse).ok_or(AegisError::Format)?)
            }
            version => return Err(AegisError::UnsupportedVersion(version)),
        };
        let word = |at: usize| u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
        let params = KdfParams { m_cost: word(5), t_cost: word(9), p_cost: word(13) };
        let within = |v: u32, max: u32| (1..=max).contains(&v);
        if !within(params.m_cost, MAX_M_COST)
            || !within(params.t_cost, MAX_T_COST)
            || !within(params.p_cost, MAX_P_COST)
        {
            return Err(AegisError::UnsafeParams);
        }
        let mut salt = [0u8; SALT_LEN];
        salt.copy_from_slice(&data[17..33]);
        let mut nonce = [0u8; NONCE_LEN];
        nonce.copy_from_slice(&data[33..57]);
        Ok(Header { params, salt, nonce, tag })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fast() -> KdfParams {
        KdfParams { m_cost: 8, t_cost: 1, p_cost: 1 }
    }

    fn header_with(m: u32, t: u32, p: u32) -> Vec<u8> {
        let params = KdfParams { m_cost: m, t_cost: t, p_cost: p };
        Header { params, salt: [0; SALT_LEN], nonce: [0; NONCE_LEN], tag: None }.encode()
    }

    #[test]
    fn favorite_is_optional_in_the_file() {
        let old = r#"{"title":"Bank","username":"u","password":"p","notes":"n"}"#;
        let mut entry: Entry = serde_json::from_str(old).unwrap();
        assert!(!entry.favorite);
        assert_eq!(serde_json::to_string(&entry).unwrap(), old, "ohne Favorit bleibt die Datei wie bisher");
        entry.favorite = true;
        let json = serde_json::to_string(&entry).unwrap();
        assert_eq!(serde_json::from_str::<Entry>(&json).unwrap(), entry);
    }

    /// `{:?}` darf nichts aus dem Tresor zeigen, auch nicht verschachtelt in anderen Typen.
    #[test]
    fn debug_output_shows_no_content() {
        let entry = Entry {
            title: "Bank".into(),
            username: "fabian".into(),
            password: "geheim".into(),
            notes: "Notiz".into(),
            favorite: true,
        };
        assert_eq!(format!("{entry:?}"), "Entry { .. }");
        let vault = Vault { entries: vec![entry], pin: Some("482915".into()), stamp: None };
        assert_eq!(format!("{:?}", Some(&vault)), "Some(Vault { .. })");
    }

    #[test]
    fn header_roundtrip() {
        let h = Header { params: fast(), salt: [1; SALT_LEN], nonce: [2; NONCE_LEN], tag: None };
        let p = Header::parse(&h.encode()).unwrap();
        assert_eq!(p.salt, [1; SALT_LEN]);
        assert_eq!(p.nonce, [2; NONCE_LEN]);
        assert_eq!(p.params.m_cost, 8);
    }

    /// Ohne Zusatznummer bleibt der Kopf Byte für Byte wie bisher.
    #[test]
    fn plain_header_has_version_1_and_57_bytes() {
        let h = Header { params: fast(), salt: [1; SALT_LEN], nonce: [2; NONCE_LEN], tag: None };
        let mut expected = b"AEGS\x01\x08\0\0\0\x01\0\0\0\x01\0\0\0".to_vec();
        expected.extend([1; 16]);
        expected.extend([2; 24]);
        assert_eq!((h.encode(), h.len()), (expected, 57));
    }

    #[test]
    fn extra_key_header_ends_with_its_tag() {
        let tag = KeyTag::parse([0x0A, 0xBC, 0xDE]);
        let h = Header { params: fast(), salt: [1; SALT_LEN], nonce: [2; NONCE_LEN], tag };
        let data = h.encode();
        assert_eq!((data.len(), h.len(), data[4], &data[57..]), (60, 60, 2, &[0x0A, 0xBC, 0xDE][..]));
        assert_eq!(Header::parse(&data).unwrap().tag, tag);
        assert!(matches!(Header::parse(&data[..59]), Err(AegisError::Format)), "abgeschnitten");
        let mut foreign = data.clone();
        foreign[57] = 0x1A; // mehr als 20 Bit
        assert!(matches!(Header::parse(&foreign), Err(AegisError::Format)));
        foreign[4] = 3;
        assert!(matches!(Header::parse(&foreign), Err(AegisError::UnsupportedVersion(3))));
    }

    /// Beliebige Dateien dürfen nie zum Absturz führen, und was gelesen wird, ist genau der Kopf der Datei.
    #[test]
    fn random_headers_never_panic() {
        for round in 0..20_000 {
            let mut data: [u8; 64] = crypto::random_bytes().unwrap();
            if round % 4 != 0 {
                data[..17].copy_from_slice(&header_with(8, 1, 1)[..17]);
                data[4] = 1 + (round % 3) as u8;
            }
            let len = round % 65;
            if let Ok(h) = Header::parse(&data[..len]) {
                assert_eq!(h.encode(), data[..h.len()]);
            }
        }
    }

    #[test]
    fn huge_memory_cost_is_rejected() {
        let mut b = header_with(8, 1, 1);
        b[5..9].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(Header::parse(&b), Err(AegisError::UnsafeParams)));
    }

    #[test]
    fn zero_and_large_time_or_parallelism_rejected() {
        for (m, t, p) in [(0, 1, 1), (8, 0, 1), (8, 17, 1), (8, 1, 0), (8, 1, 17), (1_048_577, 1, 1)] {
            assert!(matches!(Header::parse(&header_with(m, t, p)), Err(AegisError::UnsafeParams)), "m={m} t={t} p={p}");
        }
        assert!(Header::parse(&header_with(1_048_576, 16, 16)).is_ok());
    }

    #[test]
    fn short_or_foreign_file_is_format_error() {
        assert!(matches!(Header::parse(b"AEG"), Err(AegisError::Format)));
        assert!(matches!(Header::parse(&[0u8; 80]), Err(AegisError::Format)));
    }
}
