//! Erkennt zurückgespielte ältere Tresordateien.
//!
//! Jedes Speichern gibt dem Tresor eine höhere Nummer ([`Stamp`]). Sie steht verschlüsselt im Tresor,
//! lässt sich ohne das Master-Passwort also weder lesen noch ändern. Eine alte Datei bringt aber auch
//! ihre alte Nummer mit. Deshalb merkt sich dieser PC die letzte Nummer getrennt vom Tresor.
//!
//! Grenzen: Wer den gemerkten Stand löschen kann, bekommt statt der Ablehnung nur eine Rückfrage.
//! Wer Tresor *und* gemerkten Stand gemeinsam auf einen alten Stand zurücksetzt (z. B. über eine
//! Sicherung der ganzen Festplatte), wird nicht erkannt.

use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use serde::{Deserialize, Serialize};

use crate::{
    crypto,
    error::AegisError,
    storage,
    user_protect::{self, Purpose},
};

/// Der Tresor und die Orte, an denen dieser PC sich dessen letzten Stand und die Zusatznummer merkt. Sie
/// gehören in einen anderen Ordner als der Tresor: Ein zurückkopierter Tresorordner soll den Stand nicht
/// mitbringen und eine Kopie davon die Nummer nicht enthalten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultFiles {
    pub vault: PathBuf,
    pub state: PathBuf,
    /// Hier liegt die freiwillige Zusatznummer ([`key_store`](crate::key_store)), falls es eine gibt.
    pub key: PathBuf,
}

impl VaultFiles {
    /// Kennt dieser PC schon einen Stand? Ein beschädigter zählt wie ein fehlender.
    pub fn is_known(&self) -> bool {
        recall(&self.state).is_some()
    }
}

/// Stand eines Tresors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Stamp {
    /// Zufällige Kennung aus dem Anlegen: unterscheidet einen neuen Tresor von einem früheren.
    pub id: [u8; 16],
    /// Steigt mit jedem Speichern.
    pub number: u64,
    /// Unix-Sekunden. Nur zur Anzeige; entscheidend ist `number`, denn die Uhr lässt sich verstellen.
    pub saved_at: u64,
}

impl Stamp {
    pub fn first() -> Result<Stamp, AegisError> {
        Ok(Stamp { id: crypto::random_bytes()?, number: 1, saved_at: now() })
    }

    pub fn next(&self) -> Stamp {
        Stamp { id: self.id, number: self.number.saturating_add(1), saved_at: now() }
    }

    /// Stand eines wiederhergestellten Backups: höher als der gemerkte Stand und als die ersetzte Datei.
    /// So gelten danach beide, Backup und ersetzte Datei, als veraltet.
    pub fn restored(
        backup: Option<&Stamp>,
        known: Option<&Stamp>,
        replaced: Option<&Stamp>,
    ) -> Result<Stamp, AegisError> {
        let seen = [backup, known, replaced];
        let Some(id) = seen.iter().flatten().next().map(|s| s.id) else { return Stamp::first() };
        let highest = seen.into_iter().flatten().filter(|s| s.id == id).max_by_key(|s| s.number);
        highest.map_or_else(Stamp::first, |s| Ok(s.next()))
    }
}

/// Vergleich einer Tresordatei mit dem gemerkten Stand.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// So neu wie gemerkt oder neuer (z. B. Absturz zwischen Speichern und Merken).
    Accepted,
    /// Dieser PC hat keinen lesbaren Stand: Nur der Nutzer kann beurteilen, ob die Datei passt.
    Unknown,
    Older,
    OtherVault,
}

pub(crate) fn check(file: Option<&Stamp>, known: Option<&Stamp>) -> Verdict {
    match (file, known) {
        (_, None) => Verdict::Unknown,
        // Seit dem ersten Merken hat jede gespeicherte Datei einen Stand. Ohne ist sie von davor.
        (None, Some(_)) => Verdict::Older,
        (Some(f), Some(k)) if f.id != k.id => Verdict::OtherVault,
        (Some(f), Some(k)) if f.number < k.number => Verdict::Older,
        _ => Verdict::Accepted,
    }
}

/// Liest den gemerkten Stand. Fehlt er oder ist er nicht lesbar, gibt es keinen.
pub(crate) fn recall(path: &Path) -> Option<Stamp> {
    let data = user_protect::unprotect(&fs::read(path).ok()?, Purpose::VaultState).ok()?;
    serde_json::from_slice(&data).ok()
}

/// Merkt sich `stamp`. Immer erst aufrufen, wenn die Tresordatei geschrieben ist: Bricht der PC
/// dazwischen ab, ist die Datei neuer als gemerkt und wird angenommen. Andersherum wäre sie gesperrt.
pub(crate) fn remember(path: &Path, stamp: &Stamp) -> Result<(), AegisError> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    storage::replace(path, &user_protect::protect(&serde_json::to_vec(stamp)?, Purpose::VaultState)?)
}

fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::tests::temp_dir;

    fn stamp(id: u8, number: u64) -> Stamp {
        Stamp { id: [id; 16], number, saved_at: 0 }
    }

    #[test]
    fn only_the_number_and_the_vault_decide() {
        let known = stamp(1, 57);
        assert_eq!(check(Some(&stamp(1, 57)), Some(&known)), Verdict::Accepted);
        assert_eq!(check(Some(&stamp(1, 58)), Some(&known)), Verdict::Accepted);
        assert_eq!(check(Some(&stamp(1, 56)), Some(&known)), Verdict::Older);
        assert_eq!(check(Some(&stamp(2, 99)), Some(&known)), Verdict::OtherVault);
        assert_eq!(check(None, Some(&known)), Verdict::Older);
        assert_eq!(check(Some(&stamp(1, 57)), None), Verdict::Unknown);
        assert_eq!(check(None, None), Verdict::Unknown);
    }

    #[test]
    fn restored_backup_outranks_everything_known() {
        let next = |b: Option<Stamp>, k: Option<Stamp>| Stamp::restored(b.as_ref(), k.as_ref(), None).unwrap();
        let r = next(Some(stamp(1, 5)), Some(stamp(1, 57)));
        assert_eq!((r.id, r.number), ([1; 16], 58));
        let r = next(Some(stamp(1, 60)), Some(stamp(1, 57)));
        assert_eq!((r.id, r.number), ([1; 16], 61));
        let r = next(Some(stamp(2, 5)), Some(stamp(1, 57)));
        assert_eq!((r.id, r.number), ([2; 16], 6), "anderer Tresor behält seine Zählung");
        let r = next(None, Some(stamp(1, 57)));
        assert_eq!((r.id, r.number), ([1; 16], 58));
        assert_eq!(next(None, None).number, 1);
        // Ohne gemerkten Stand zählt die ersetzte Datei, wenn sie zum selben Tresor gehört.
        let replaced = |id| Stamp::restored(Some(&stamp(1, 5)), None, Some(&stamp(id, 57))).unwrap().number;
        assert_eq!((replaced(1), replaced(2)), (58, 6));
    }

    #[test]
    fn remembers_and_recalls() {
        let path = temp_dir("state").join("neu").join("state.dat");
        assert_eq!(recall(&path), None);
        remember(&path, &stamp(1, 5)).unwrap();
        remember(&path, &stamp(1, 6)).unwrap();
        assert_eq!(recall(&path), Some(stamp(1, 6)));
        fs::write(&path, b"kaputt").unwrap();
        assert_eq!(recall(&path), None);
    }
}
