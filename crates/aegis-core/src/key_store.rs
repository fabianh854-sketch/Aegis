//! Zusatznummer auf diesem PC (`vault-key.dat`), verschlüsselt für das Windows-Konto. Fehlt die Datei oder
//! ist sie nicht lesbar, etwa auf einem neuen PC, hilft nur der Notfallcode.
//!
//! Beim Ein- und Ausschalten und beim Wechsel der Nummer gibt es kurz zwei gültige Zustände. Damit ein
//! Absturz dazwischen niemanden aussperrt, steht dann [`KeyState::Switching`] in der Datei, und die
//! bisherige Nummer bleibt bis zum Schluss erhalten. Welcher Zustand gilt, sagt die Kennung im Dateikopf.
//!
//! Windows schützt nicht die Nummern selbst, sondern einen frischen Zufallsschlüssel, mit dem sie
//! verschlüsselt sind: Der Kontoschutz von Windows lässt Kopien seiner Eingabe im Arbeitsspeicher liegen, die
//! Aegis nicht löschen kann. So steht dort nie eine Nummer, und der Schlüssel nützt nur zusammen mit der Datei.

use std::{fs, path::Path};

use zeroize::Zeroizing;

use crate::{
    crypto::{self, KEY_LEN, NONCE_LEN},
    error::AegisError,
    extra_key::{ExtraKey, KeyTag, NUMBER_LEN, TAG_LEN},
    storage,
    user_protect::{self, Purpose},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum KeyState {
    /// Der Tresor hat diese Nummer. Eine Tresordatei ohne Zusatznummer wird nicht angenommen.
    Active,
    /// Ein Wechsel ist im Gang oder wurde unterbrochen.
    Switching,
}

/// Datei: VERSION(1) | NONCE(24) | LÄNGE(2, LE) | von Windows geschützter Schlüssel | verschlüsselte Nummern.
/// Die Version ist als Associated Data mit gesichert.
const VERSION: u8 = 1;
const PREFIX_LEN: usize = 1 + NONCE_LEN + 2;
/// Je Nummer ZUSTAND(1) | KENNUNG(3) | NUMMER(16).
const ITEM_LEN: usize = 1 + TAG_LEN + NUMBER_LEN;
/// Bisherige und neue Nummer.
const MAX_ITEMS: usize = 2;

/// Nummer in der Datei, mit ihrem Zustand.
#[derive(Clone)]
pub(crate) struct Stored {
    pub key: ExtraKey,
    pub state: KeyState,
}

impl Stored {
    pub fn new(key: &ExtraKey, state: KeyState) -> Stored {
        Stored { key: key.clone(), state }
    }

    fn read(item: &[u8]) -> Option<Stored> {
        let state = match item.first()? {
            1 => KeyState::Active,
            2 => KeyState::Switching,
            _ => return None,
        };
        let (tag, number) = item[1..].split_at_checked(TAG_LEN)?;
        let tag = KeyTag::parse(tag.try_into().ok()?)?;
        Some(Stored { key: ExtraKey::from_parts(tag, number.try_into().ok()?), state })
    }

    fn write(&self, out: &mut Vec<u8>) {
        out.push(match self.state {
            KeyState::Active => 1,
            KeyState::Switching => 2,
        });
        out.extend(self.key.tag().bytes());
        out.extend(self.key.number());
    }
}

/// Verschlüsselt `items` für das Windows-Konto.
fn protect(items: &[u8]) -> Result<Vec<u8>, AegisError> {
    let mut key = crypto::empty_key();
    crypto::fill_random(&mut key[..])?;
    let nonce = crypto::random_bytes::<NONCE_LEN>()?;
    let sealed_key = user_protect::protect(&key[..], Purpose::ExtraKey)?;
    let sealed = crypto::on_own_stack(|| crypto::seal(&key, &nonce, &[VERSION], items))?;
    let len = u16::try_from(sealed_key.len()).map_err(|_| AegisError::UserProtection)?;
    Ok([&[VERSION][..], &nonce, &len.to_le_bytes(), &sealed_key, &sealed].concat())
}

/// Hebt [`protect`] auf. `None`, wenn die Datei beschädigt ist oder zu einem anderen Konto gehört.
fn unprotect(file: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let (prefix, rest) = file.split_at_checked(PREFIX_LEN)?;
    let (version, nonce) = (prefix[0], prefix[1..=NONCE_LEN].try_into().ok()?);
    let len = u16::from_le_bytes([prefix[PREFIX_LEN - 2], prefix[PREFIX_LEN - 1]]);
    let (sealed_key, sealed) = rest.split_at_checked(usize::from(len))?;
    if version != VERSION {
        return None;
    }
    let key = user_protect::unprotect(sealed_key, Purpose::ExtraKey).ok()?;
    let key: &[u8; KEY_LEN] = key[..].try_into().ok()?;
    crypto::on_own_stack(|| crypto::open(key, nonce, &[version], sealed)).ok().map(Zeroizing::new)
}

/// Liest die Nummern. Eine beschädigte Datei zählt wie eine fehlende.
pub(crate) fn load(path: &Path) -> Vec<Stored> {
    let read = || {
        let data = unprotect(&fs::read(path).ok()?)?;
        let (items, rest) = data.as_chunks::<ITEM_LEN>();
        if !rest.is_empty() || items.len() > MAX_ITEMS {
            return None;
        }
        items.iter().map(|item| Stored::read(item)).collect()
    };
    read().unwrap_or_default()
}

/// Die Nummer mit dieser Kennung.
pub(crate) fn find(path: &Path, tag: KeyTag) -> Option<ExtraKey> {
    load(path).into_iter().map(|stored| stored.key).find(|key| key.tag() == tag)
}

/// Hat der Tresor auf diesem PC eine Nummer, ohne dass gerade ein Wechsel läuft?
pub(crate) fn active(path: &Path) -> Option<ExtraKey> {
    load(path).into_iter().find(|stored| stored.state == KeyState::Active).map(|stored| stored.key)
}

/// Ersetzt den Inhalt der Datei und liest ihn zur Kontrolle zurück. Ohne Nummern wird sie gelöscht.
pub(crate) fn save(path: &Path, items: &[Stored]) -> Result<(), AegisError> {
    if items.is_empty() {
        return storage::destroy_file(path);
    }
    let mut data = Zeroizing::new(Vec::with_capacity(items.len() * ITEM_LEN));
    items.iter().for_each(|item| item.write(&mut data));
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    storage::replace(path, &protect(&data)?)?;
    let stored = load(path);
    let same = |(a, b): (&Stored, &Stored)| a.state == b.state && a.key.same(&b.key);
    if stored.len() != items.len() || !stored.iter().zip(items).all(same) {
        return Err(AegisError::ExtraKeyNotStored);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{KeyState::*, *};
    use crate::storage::tests::temp_dir;

    fn states(path: &Path) -> Vec<(KeyTag, KeyState)> {
        load(path).iter().map(|k| (k.key.tag(), k.state)).collect()
    }

    #[test]
    fn numbers_come_back_with_their_state() {
        let path = temp_dir("keys").join("neu").join("vault-key.dat");
        assert!(load(&path).is_empty());
        let (old, new) = (ExtraKey::random().unwrap(), ExtraKey::random().unwrap());
        save(&path, &[Stored::new(&old, Active), Stored::new(&new, Switching)]).unwrap();
        assert_eq!(states(&path), [(old.tag(), Active), (new.tag(), Switching)]);
        assert!(find(&path, new.tag()).unwrap().same(&new));
        assert!(find(&path, KeyTag::parse([0; 3]).unwrap()).is_none());
        save(&path, &[]).unwrap();
        assert!(!path.exists(), "ohne Nummer gibt es keine Datei");
        save(&path, &[]).unwrap();
    }

    #[test]
    fn damaged_file_counts_as_missing() {
        let path = temp_dir("keys_bad").join("vault-key.dat");
        let item = |state: u8, tag: u8| {
            let mut item = vec![state, tag, 0, 0];
            item.extend([9; NUMBER_LEN]);
            item
        };
        let good = item(1, 1);
        let bad = [
            vec![],
            b"kaputt".to_vec(),
            item(3, 1),
            item(1, 0x10),
            [item(1, 1), item(1, 2), item(1, 3)].concat(),
            good[..good.len() - 1].to_vec(),
        ];
        for (i, data) in bad.iter().enumerate() {
            fs::write(&path, protect(data).unwrap()).unwrap();
            assert!(load(&path).is_empty(), "Fall {i}");
        }
        let file = protect(&good).unwrap();
        fs::write(&path, &file).unwrap();
        assert_eq!(load(&path).len(), 1, "Gegenprobe");
        for at in 0..file.len() {
            let mut changed = file.clone();
            changed[at] ^= 1;
            fs::write(&path, changed).unwrap();
            // Windows übergeht einzelne Bytes seines Kopfs. Eine falsche Nummer darf trotzdem nie herauskommen.
            assert!(load(&path).iter().all(|k| k.key.number() == &[9; NUMBER_LEN]), "Byte {at} verändert");
            fs::write(&path, &file[..at]).unwrap();
            assert!(load(&path).is_empty(), "nach {at} Bytes abgeschnitten");
        }
        fs::write(&path, "nicht von Windows geschützt").unwrap();
        assert!(load(&path).is_empty());
    }

    /// Was Windows zu sehen bekommt, bleibt im Arbeitsspeicher liegen. Die Nummer darf es nicht sein.
    #[test]
    fn windows_never_gets_the_number() {
        let path = temp_dir("keys_wrapped").join("vault-key.dat");
        let number = ExtraKey::random().unwrap();
        let mut keys = Vec::new();
        for _ in 0..2 {
            save(&path, &[Stored::new(&number, Active)]).unwrap();
            let file = fs::read(&path).unwrap();
            let len = usize::from(u16::from_le_bytes([file[PREFIX_LEN - 2], file[PREFIX_LEN - 1]]));
            let given = user_protect::unprotect(&file[PREFIX_LEN..PREFIX_LEN + len], Purpose::ExtraKey).unwrap();
            assert_eq!(given.len(), KEY_LEN);
            for part in number.number().windows(4) {
                assert!(!given.windows(4).any(|w| w == part) && !file.windows(4).any(|w| w == part));
            }
            keys.push(given);
        }
        assert_ne!(keys[0], keys[1], "jedes Speichern nimmt einen neuen Schlüssel");
    }
}
