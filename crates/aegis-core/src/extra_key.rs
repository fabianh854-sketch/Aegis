//! Freiwillige Zusatznummer: 128 Bit Zufall, die zusätzlich zum Master-Passwort in den Schlüssel
//! eingehen. Eine kopierte Tresordatei lässt sich ohne sie auch mit dem Master-Passwort nicht öffnen.
//!
//! Sie liegt getrennt vom Tresor auf diesem PC ([`key_store`](crate::key_store)). Für einen neuen PC
//! schreibt der Nutzer den Notfallcode auf: Kennung, Nummer und Prüfsumme in 32 Zeichen.

use blake2::{digest::consts::U32, Blake2b, Digest};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::{crypto, error::AegisError};

/// Feste Länge: Ein leeres Geheimnis ergäbe bei Argon2 denselben Schlüssel wie gar keins.
pub(crate) const NUMBER_LEN: usize = 16;
pub(crate) const TAG_LEN: usize = 3;

/// Zeichen des Notfallcodes, je 5 Bit (Crockford Base32: ohne I, L, O und U).
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// Kennung (20 Bit), Nummer (128 Bit) und Prüfsumme (12 Bit).
pub const CODE_LEN: usize = 32;
const CODE_BYTES: usize = CODE_LEN * 5 / 8;

/// Trennt die Prüfsumme von allen anderen Verwendungen der Nummer.
const CHECK_PURPOSE: &[u8] = b"aegis-notfallcode-v1";

/// Kennung der Zusatznummer, 20 Bit Zufall. Steht offen im Dateikopf und als die ersten vier Zeichen im
/// Notfallcode, damit klar ist, welcher Code zu einer Datei gehört. Verrät nichts über die Nummer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct KeyTag([u8; TAG_LEN]);

impl KeyTag {
    pub fn parse(bytes: [u8; TAG_LEN]) -> Option<KeyTag> {
        (bytes[0] < 0x10).then_some(KeyTag(bytes))
    }

    pub fn bytes(self) -> [u8; TAG_LEN] {
        self.0
    }

    /// Die ersten vier Zeichen des Notfallcodes.
    pub fn start(self) -> String {
        let bits = u32::from_be_bytes([0, self.0[0], self.0[1], self.0[2]]);
        [15, 10, 5, 0].map(|shift| char::from(ALPHABET[(bits >> shift & 31) as usize])).iter().collect()
    }
}

/// Zusatznummer mit Kennung. Kein `Debug`, damit sie nicht in Logs landet. Die Nummer liegt auf dem Heap:
/// Beim Weiterreichen bleiben so keine Kopien auf dem Stack zurück.
#[derive(Clone)]
pub struct ExtraKey {
    tag: KeyTag,
    number: Box<Zeroizing<[u8; NUMBER_LEN]>>,
}

impl ExtraKey {
    pub(crate) fn random() -> Result<ExtraKey, AegisError> {
        let mut tag: [u8; TAG_LEN] = crypto::random_bytes()?;
        tag[0] &= 0x0F;
        let mut key = ExtraKey::zero(KeyTag(tag));
        crypto::fill_random(&mut key.number[..])?;
        Ok(key)
    }

    fn zero(tag: KeyTag) -> ExtraKey {
        ExtraKey { tag, number: Box::new(Zeroizing::new([0; NUMBER_LEN])) }
    }

    pub(crate) fn from_parts(tag: KeyTag, number: &[u8; NUMBER_LEN]) -> ExtraKey {
        let mut key = ExtraKey::zero(tag);
        key.number.copy_from_slice(number);
        key
    }

    pub(crate) fn tag(&self) -> KeyTag {
        self.tag
    }

    pub(crate) fn number(&self) -> &[u8; NUMBER_LEN] {
        &self.number
    }

    /// Gleiche Kennung und Nummer? Die Laufzeit verrät nicht, wo sich die Nummern unterscheiden.
    pub(crate) fn same(&self, other: &ExtraKey) -> bool {
        self.tag == other.tag && bool::from(self.number[..].ct_eq(&other.number[..]))
    }

    /// Notfallcode zum Aufschreiben, ohne Leerzeichen.
    pub(crate) fn code(&self) -> Result<Zeroizing<String>, AegisError> {
        let mut bytes = Zeroizing::new([0u8; CODE_BYTES]);
        // Halbbytes: 5 Kennung, 32 Nummer, 3 Prüfsumme. Die oberen 4 Bit der Kennung sind immer null.
        let check = self.check()?;
        let halves = self.tag.0.iter().chain(self.number.iter()).flat_map(|b| [b >> 4, b & 15]).skip(1);
        for (i, half) in halves.chain(check).enumerate() {
            bytes[i / 2] |= if i.is_multiple_of(2) { half << 4 } else { half };
        }
        let mut code = Zeroizing::new(String::with_capacity(CODE_LEN));
        for i in 0..CODE_LEN {
            let value = (0..5).fold(0, |v, bit| v << 1 | bit_of(&bytes[..], i * 5 + bit));
            code.push(char::from(ALPHABET[usize::from(value)]));
        }
        Ok(code)
    }

    /// Liest einen eingetippten Notfallcode. Leerzeichen, Striche und Groß- oder Kleinschreibung sind egal,
    /// ebenso O statt 0 und I oder L statt 1. Passt die Prüfsumme nicht, ist es [`AegisError::CodeTypo`].
    pub fn from_code(text: &str) -> Result<ExtraKey, AegisError> {
        let mut bytes = Zeroizing::new([0u8; CODE_BYTES]);
        let mut count = 0;
        for c in text.chars().filter(|&c| !is_separator(c)) {
            let value = code_value(c).filter(|_| count < CODE_LEN).ok_or(AegisError::CodeTypo)?;
            for bit in 0..5 {
                let at = count * 5 + bit;
                bytes[at / 8] |= (value >> (4 - bit) & 1) << (7 - at % 8);
            }
            count += 1;
        }
        if count != CODE_LEN {
            return Err(AegisError::CodeTypo);
        }
        let half = |i: usize| bytes[i / 2] >> (if i.is_multiple_of(2) { 4 } else { 0 }) & 15;
        let mut key = ExtraKey::zero(KeyTag([half(0), half(1) << 4 | half(2), half(3) << 4 | half(4)]));
        for (i, byte) in key.number.iter_mut().enumerate() {
            *byte = half(5 + 2 * i) << 4 | half(6 + 2 * i);
        }
        let typed = [half(37), half(38), half(39)];
        if key.check()? != typed {
            return Err(AegisError::CodeTypo);
        }
        Ok(key)
    }

    /// Prüfsumme aus drei Halbbytes gegen Vertipper.
    fn check(&self) -> Result<[u8; 3], AegisError> {
        crypto::on_own_stack(|| {
            let mut hash = Blake2b::<U32>::new();
            hash.update(CHECK_PURPOSE);
            hash.update(self.tag.0);
            hash.update(&self.number[..]);
            let sum = hash.finalize();
            Ok([sum[0] >> 4, sum[0] & 15, sum[1] >> 4])
        })
    }
}

fn bit_of(bytes: &[u8], at: usize) -> u8 {
    bytes[at / 8] >> (7 - at % 8) & 1
}

fn is_separator(c: char) -> bool {
    c.is_whitespace() || c == '-'
}

fn code_value(c: char) -> Option<u8> {
    let c = match c.to_ascii_uppercase() {
        'O' => '0',
        'I' | 'L' => '1',
        c => c,
    };
    ALPHABET.iter().position(|&a| char::from(a) == c).and_then(|i| u8::try_from(i).ok())
}

/// Was von einer Eingabe zum Notfallcode gehört, in seiner Schreibweise und höchstens [`CODE_LEN`] Zeichen.
/// Alles andere fällt weg.
pub fn tidy_code(text: &str) -> Zeroizing<String> {
    let mut code = Zeroizing::new(String::with_capacity(CODE_LEN));
    for value in text.chars().filter_map(code_value).take(CODE_LEN) {
        code.push(char::from(ALPHABET[usize::from(value)]));
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(tag: [u8; 3], number: [u8; NUMBER_LEN]) -> ExtraKey {
        ExtraKey::from_parts(KeyTag::parse(tag).unwrap(), &number)
    }

    /// Der Code steht bei Nutzern auf Papier und muss in jeder späteren Version gelten.
    #[test]
    fn code_format_is_fixed() {
        let k = key([0x0A, 0xBC, 0xDE], *b"0123456789abcdef");
        assert_eq!(k.code().unwrap().as_str(), "NF6Y60RK4CSM6MV3EE1SC5H66S35CR0J");
        assert!(ExtraKey::from_code("NF6Y60RK4CSM6MV3EE1SC5H66S35CR0J").unwrap().same(&k));
        assert_eq!(k.tag().start(), "NF6Y", "die ersten vier Zeichen sind die Kennung");
    }

    #[test]
    fn random_codes_come_back_unchanged() {
        for _ in 0..200 {
            let k = ExtraKey::random().unwrap();
            let code = k.code().unwrap();
            assert_eq!(code.len(), CODE_LEN);
            assert!(code.bytes().all(|c| ALPHABET.contains(&c)));
            assert!(code.starts_with(&k.tag().start()));
            assert!(ExtraKey::from_code(&code).unwrap().same(&k));
        }
    }

    #[test]
    fn two_random_keys_differ() {
        let (a, b) = (ExtraKey::random().unwrap(), ExtraKey::random().unwrap());
        assert_ne!(a.number(), b.number());
    }

    #[test]
    fn handwriting_is_forgiven() {
        let k = key([0, 0x04, 0x21], [0; NUMBER_LEN]);
        let code = k.code().unwrap();
        assert!(code.starts_with("0111"));
        let sloppy = code.replacen("0111", "oIlL", 1).replace('0', "O").to_lowercase();
        let spaced: String = sloppy.chars().flat_map(|c| [c, ' ', '-']).collect();
        assert!(ExtraKey::from_code(&spaced).unwrap().same(&k));
    }

    #[test]
    fn typos_are_noticed() {
        let code = key([0x0A, 0xBC, 0xDE], *b"0123456789abcdef").code().unwrap();
        let (mut tried, mut missed) = (0, 0);
        for at in 0..CODE_LEN {
            for &c in ALPHABET {
                let mut other = code.as_bytes().to_vec();
                if other[at] == c {
                    continue;
                }
                other[at] = c;
                tried += 1;
                missed += usize::from(ExtraKey::from_code(std::str::from_utf8(&other).unwrap()).is_ok());
            }
            if at + 1 < CODE_LEN && code.as_bytes()[at] != code.as_bytes()[at + 1] {
                let mut other = code.as_bytes().to_vec();
                other.swap(at, at + 1);
                tried += 1;
                missed += usize::from(ExtraKey::from_code(std::str::from_utf8(&other).unwrap()).is_ok());
            }
        }
        // 12 Bit Prüfsumme: im Mittel rutscht einer von 4096 durch.
        assert!(missed <= 3, "{missed} von {tried} Vertippern nicht bemerkt");
    }

    #[test]
    fn anything_else_is_a_typo() {
        let code = key([1, 2, 3], [7; NUMBER_LEN]).code().unwrap().to_string();
        for bad in
            ["", "ABCD", &code[..31], &format!("{code}0"), &code.replace(&code[3..4], "U"), "ä€😀", &"Z".repeat(32)]
        {
            assert!(matches!(ExtraKey::from_code(bad), Err(AegisError::CodeTypo)), "{bad}");
        }
    }

    #[test]
    fn tag_has_twenty_bits() {
        assert!(KeyTag::parse([0x0F, 0xFF, 0xFF]).is_some());
        assert!(KeyTag::parse([0x10, 0, 0]).is_none());
        for _ in 0..50 {
            assert!(KeyTag::parse(ExtraKey::random().unwrap().tag().bytes()).is_some());
        }
    }

    #[test]
    fn tidy_code_keeps_only_what_belongs_to_a_code() {
        assert_eq!(tidy_code(" nf6y-o1Il\nu?ä ").as_str(), "NF6Y0111");
        assert_eq!(tidy_code(&"A".repeat(40)).len(), CODE_LEN);
    }
}
