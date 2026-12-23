//! Zusatznummer auf diesem PC (`vault-key.dat`), verschlüsselt für das Windows-Konto. Fehlt die Datei oder
//! ist sie nicht lesbar, etwa auf einem neuen PC, hilft nur der Notfallcode.
//!
//! Beim Ein- und Ausschalten und beim Wechsel der Nummer gibt es kurz zwei gültige Zustände. Damit ein
//! Absturz dazwischen niemanden aussperrt, steht dann [`KeyState::Switching`] in der Datei, und die
//! bisherige Nummer bleibt bis zum Schluss erhalten. Welcher Zustand gilt, sagt die Kennung im Dateikopf.

use std::{fs, path::Path};

use zeroize::Zeroizing;

use crate::{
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

/// Dateiinhalt vor der Verschlüsselung: VERSION(1), dann je Nummer ZUSTAND(1) | KENNUNG(3) | NUMMER(16).
const VERSION: u8 = 1;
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

/// Liest die Nummern. Eine beschädigte Datei zählt wie eine fehlende.
pub(crate) fn load(path: &Path) -> Vec<Stored> {
    let read = || {
        let data = user_protect::unprotect(&fs::read(path).ok()?, Purpose::ExtraKey).ok()?;
        let (items, rest) = data.strip_prefix(&[VERSION])?.as_chunks::<ITEM_LEN>();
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
    let mut data = Zeroizing::new(Vec::with_capacity(1 + items.len() * ITEM_LEN));
    data.push(VERSION);
    items.iter().for_each(|item| item.write(&mut data));
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    storage::replace(path, &user_protect::protect(&data, Purpose::ExtraKey)?)?;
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
        let file = |version: u8, items: &[Vec<u8>]| {
            let mut data = vec![version];
            data.extend(items.concat());
            data
        };
        let good = file(1, &[item(1, 1)]);
        let bad = [
            vec![],
            b"kaputt".to_vec(),
            file(1, &[]),
            file(2, &[item(1, 1)]),
            file(1, &[item(3, 1)]),
            file(1, &[item(1, 0x10)]),
            file(1, &[item(1, 1), item(1, 2), item(1, 3)]),
            good[..good.len() - 1].to_vec(),
        ];
        for (i, data) in bad.iter().enumerate() {
            fs::write(&path, user_protect::protect(data, Purpose::ExtraKey).unwrap_or_default()).unwrap();
            assert!(load(&path).is_empty(), "Fall {i}");
        }
        fs::write(&path, user_protect::protect(&good, Purpose::ExtraKey).unwrap()).unwrap();
        assert_eq!(load(&path).len(), 1, "Gegenprobe");
        fs::write(&path, "nicht von Windows geschützt").unwrap();
        assert!(load(&path).is_empty());
    }
}
