//! Geöffneter Tresor: hält den abgeleiteten Schlüssel, damit Speichern ohne erneute
//! Argon2-Ableitung auskommt. Das Master-Passwort selbst wird nicht gespeichert.
//!
//! Jeder Weg zu einer [`Session`] prüft den Stand der Datei ([`freshness`]): Ältere Dateien öffnet nur
//! die bewusste Wiederherstellung über [`Backup`].

use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::{
    crypto::{self, KdfParams, SecretKey, KEY_LEN, SALT_LEN, TAG_LEN},
    error::AegisError,
    extra_key::{ExtraKey, KeyTag},
    freshness::{self, Stamp, VaultFiles, Verdict},
    key_store::{self, KeyState, Stored},
    storage,
    vault::{Header, Vault, MAX_HEADER_LEN},
};

/// Größer ist keine Tresordatei. Gilt beim Lesen, damit eine riesige Datei nicht ganz im Speicher landet, und
/// ebenso beim Schreiben, damit Aegis nichts speichert, was es danach nicht mehr öffnet.
const MAX_FILE_LEN: u64 = 64 * 1024 * 1024;

/// Kein `Debug`, damit der Schlüssel nicht versehentlich in Logs landet.
pub struct Session {
    files: VaultFiles,
    header: Header,
    key: SecretKey,
    vault: Vault,
    /// Der letzte Stand ist auf diesem PC gemerkt.
    remembered: bool,
    /// Eingetippte Zusatznummer, bis [`Session::settle`] sie auf diesem PC speichert. Danach liegt sie
    /// nicht mehr im Speicher.
    typed: Option<ExtraKey>,
}

/// Ergebnis des Öffnens mit dem richtigen Schlüssel.
pub enum Opened {
    Ready(Session),
    /// Dieser PC hat keinen gemerkten Stand: Der Nutzer muss bestätigen, dass die Datei die richtige ist.
    Unknown(Unconfirmed),
}

/// Was der Nutzer sieht, bevor er eine Datei bestätigt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultInfo {
    /// Unix-Sekunden; `None` bei Dateien bis v0.3.6.
    pub saved_at: Option<u64>,
    pub entries: usize,
}

/// Entschlüsselter Inhalt einer Tresordatei, noch ohne Prüfung des Stands.
struct Loaded {
    header: Header,
    key: SecretKey,
    vault: Vault,
}

impl Loaded {
    fn read(path: &Path, key_for: impl FnOnce(&Header) -> Result<SecretKey, AegisError>) -> Result<Loaded, AegisError> {
        let data = read_limited(path)?;
        let header = Header::parse(&data)?;
        let key = key_for(&header)?;
        let (head, content) = data.split_at(header.len());
        let plaintext = Zeroizing::new(crypto::open(&key, &header.nonce, head, content)?);
        let vault = serde_json::from_slice(&plaintext)?;
        Ok(Loaded { header, key, vault })
    }

    fn with_master(path: &Path, master: &[u8], numbers: Numbers) -> Result<Loaded, AegisError> {
        Self::read(path, |header| numbers.derive(master, header))
    }

    /// Liest den Tresor dieses PCs. Hat er eine Zusatznummer, zählt eine Datei ohne sie nicht: Sonst ließe
    /// sich der Schutz mit einer Datei aus der Zeit davor umgehen.
    fn current(files: &VaultFiles, master: &[u8], numbers: Numbers) -> Result<Loaded, AegisError> {
        Self::read(&files.vault, |header| {
            if header.tag.is_none() && key_store::active(&files.key).is_some() {
                return Err(AegisError::ExtraKeyExpected);
            }
            numbers.derive(master, header)
        })
    }

    fn info(&self) -> VaultInfo {
        info(&self.vault)
    }
}

/// Woher die Zusatznummer einer Datei kommt: vom eingetippten Notfallcode oder von diesem PC.
#[derive(Clone, Copy)]
struct Numbers<'a> {
    files: &'a VaultFiles,
    typed: Option<&'a ExtraKey>,
}

impl<'a> Numbers<'a> {
    fn stored(files: &'a VaultFiles) -> Self {
        Numbers { files, typed: None }
    }

    /// Die Nummer zu dieser Datei; `None`, wenn sie keine braucht. Fehlt sie oder passt der Code nicht zur
    /// Datei, steht das vor jeder Prüfung des Passworts fest und ist deshalb kein Fehlversuch.
    fn find(&self, header: &Header) -> Result<Option<ExtraKey>, AegisError> {
        let Some(tag) = header.tag else { return Ok(None) };
        let typed = self.typed.filter(|key| key.tag() == tag).cloned();
        match typed.or_else(|| key_store::find(&self.files.key, tag)) {
            Some(key) => Ok(Some(key)),
            None if self.typed.is_some() => Err(AegisError::OtherCode { start: tag.start() }),
            None => Err(AegisError::ExtraKeyMissing { start: tag.start() }),
        }
    }

    fn derive(&self, master: &[u8], header: &Header) -> Result<SecretKey, AegisError> {
        let number = self.find(header)?;
        crypto::derive_key(master, number.as_ref().map(ExtraKey::number), &header.salt, &header.params)
    }
}

/// Liest höchstens ein Byte über die Grenze hinaus, auch wenn die Datei währenddessen wächst.
fn read_limited(path: &Path) -> Result<Vec<u8>, AegisError> {
    let mut data = Vec::new();
    fs::File::open(path)?.take(MAX_FILE_LEN + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX_FILE_LEN {
        return Err(AegisError::TooLarge);
    }
    Ok(data)
}

fn info(vault: &Vault) -> VaultInfo {
    VaultInfo { saved_at: vault.stamp.as_ref().map(|s| s.saved_at), entries: vault.entries.len() }
}

impl Session {
    /// Legt einen neuen, leeren Tresor ohne Zusatznummer an. Eine vorhandene Datei wird nie überschrieben.
    pub fn create(files: &VaultFiles, master: &[u8], params: &KdfParams) -> Result<Session, AegisError> {
        let header = Header::fresh(params, None)?;
        let key = crypto::derive_key(master, None, &header.salt, &header.params)?;
        let vault = Vault { entries: Vec::new(), pin: None, stamp: Some(Stamp::first()?) };
        storage::create_new(&files.vault, &encrypt(&key, &header, &vault)?)?;
        // Eine übrig gebliebene Nummer gehört zu einem früheren Tresor. Mit ihr würde der neue abgelehnt.
        if let Err(e) = key_store::save(&files.key, &[]) {
            let _ = fs::remove_file(&files.vault); // der eigentliche Fehler geht an den Aufrufer
            return Err(e);
        }
        let mut session = Session { files: files.clone(), header, key, vault, remembered: false, typed: None };
        session.remember();
        Ok(session)
    }

    /// Öffnet einen Tresor. Die Parameter im Kopf werden vor der Ableitung geprüft.
    pub fn open(files: &VaultFiles, master: &[u8]) -> Result<Opened, AegisError> {
        Self::open_with_code(files, master, None)
    }

    /// Wie [`Session::open`]. Fehlt diesem PC die Zusatznummer des Tresors, muss `code` sie liefern; nach dem
    /// Öffnen ist sie hier gespeichert.
    pub fn open_with_code(files: &VaultFiles, master: &[u8], code: Option<&ExtraKey>) -> Result<Opened, AegisError> {
        let numbers = Numbers { files, typed: code };
        let backup = storage::backup_path(&files.vault);
        let loaded = match Loaded::current(files, master, numbers) {
            // Falsches Passwort und kaputte Datei sehen hier gleich aus. Öffnet das Passwort das
            // Backup, ist es richtig und die Datei beschädigt.
            Err(AegisError::Crypto) if Loaded::with_master(&backup, master, numbers).is_ok() => {
                return Err(AegisError::Damaged)
            }
            result => result?,
        };
        Self::admit(files, loaded, code.cloned())
    }

    /// Öffnet den Tresor mit einem bereits bekannten Schlüssel (PIN-Entsperren).
    pub(crate) fn open_with_key(files: &VaultFiles, key: SecretKey) -> Result<Opened, AegisError> {
        Self::admit(files, Loaded::read(&files.vault, move |_| Ok(key))?, None)
    }

    /// Lässt nur Dateien durch, die nicht älter sind als der gemerkte Stand.
    fn admit(files: &VaultFiles, loaded: Loaded, typed: Option<ExtraKey>) -> Result<Opened, AegisError> {
        let known = freshness::recall(&files.state);
        let stamp = loaded.vault.stamp.as_ref();
        match freshness::check(stamp, known.as_ref()) {
            Verdict::Older => {
                return Err(AegisError::Outdated {
                    file: stamp.map(|s| s.saved_at),
                    known: known.map_or(0, |k| k.saved_at),
                })
            }
            Verdict::OtherVault => return Err(AegisError::OtherVault),
            Verdict::Accepted | Verdict::Unknown => {}
        }
        let up_to_date = known.is_some() && stamp == known.as_ref();
        let Loaded { header, key, vault } = loaded;
        let mut session = Session { files: files.clone(), header, key, vault, remembered: up_to_date, typed };
        if known.is_none() {
            return Ok(Opened::Unknown(Unconfirmed(session)));
        }
        if !up_to_date {
            session.remember();
        }
        session.clean_up();
        Ok(Opened::Ready(session))
    }

    /// Bringt einen Wechsel der Zusatznummer zu Ende, den ein Absturz unterbrochen hat, und entfernt Reste
    /// eines Absturzes beim Speichern. Nur für einen Tresor, der offen und angenommen ist. Bleibt etwas
    /// liegen, folgt der nächste Versuch beim nächsten Öffnen; beim Wechsel von Master-Passwort oder
    /// Zusatznummer wird eine Kopie des Tresors gemeldet.
    fn clean_up(&mut self) {
        if key_store::load(&self.files.key).iter().any(|stored| stored.state == KeyState::Switching) {
            self.replace_foreign_copies();
        }
        self.settle();
        let _ = storage::remove_temp_files(&self.files.vault);
    }

    /// Lässt auf diesem PC nur die Zusatznummer übrig, die der Tresor wirklich hat. Scheitert das, bleibt es
    /// beim bisherigen Inhalt; das nächste Öffnen versucht es wieder.
    fn settle(&mut self) {
        let typed = self.typed.take();
        let stored = key_store::load(&self.files.key);
        let wanted = match self.header.tag {
            None => Vec::new(),
            Some(tag) => {
                let mut known = typed.iter().chain(stored.iter().map(|s| &s.key));
                // Nicht zu finden (die Datei wurde bei offenem Tresor gelöscht): nichts verschlimmern.
                let Some(key) = known.find(|key| key.tag() == tag) else { return };
                vec![Stored::new(key, KeyState::Active)]
            }
        };
        let settled = match (&stored[..], &wanted[..]) {
            ([], []) => true,
            ([now], [wanted]) => now.state == wanted.state && now.key.same(&wanted.key),
            _ => false,
        };
        if settled || key_store::save(&self.files.key, &wanted).is_ok() {
            // Hilfsdateien eines Absturzes können eine frühere Nummer enthalten. Vorher nicht löschen: Sonst
            // wäre womöglich die letzte Kopie der jetzigen weg.
            let _ = storage::remove_temp_files(&self.files.key);
        }
    }

    /// Ersetzt Sicherungen neben dem Tresor, die zu einer anderen oder zu keiner Zusatznummer gehören.
    fn replace_foreign_copies(&self) {
        let foreign = |path: &Path| read_header(path).is_some_and(|header| header.tag != self.header.tag);
        let backup = storage::backup_path(&self.files.vault);
        let replace = || storage::replace(&backup, &read_limited(&self.files.vault)?);
        if foreign(&backup) && replace().is_err() {
            storage::removed(&backup);
        }
        let replaced = storage::replaced_path(&self.files.vault);
        if foreign(&replaced) {
            storage::removed(&replaced);
        }
    }

    /// Die ersten vier Zeichen des Notfallcodes, wenn der Tresor eine Zusatznummer hat.
    pub fn extra_key_start(&self) -> Option<String> {
        self.header.tag.map(|tag| tag.start())
    }

    /// `false`: Der Tresor hat eine Zusatznummer, aber sie ist auf diesem PC nicht gespeichert.
    pub fn is_extra_key_stored(&self) -> bool {
        self.header.tag.is_none_or(|tag| key_store::find(&self.files.key, tag).is_some())
    }

    /// Kopie der nötigen Angaben, um die Zusatznummer im Hintergrund zu ändern oder anzuzeigen.
    pub fn extra_key_job(&self) -> ExtraKeyJob {
        ExtraKeyJob {
            files: self.files.clone(),
            header: self.header.clone(),
            key: self.key.clone(),
            pin: self.vault.pin.clone().map(Zeroizing::new),
        }
    }

    /// Merkt sich den Stand der gerade geschriebenen oder angenommenen Datei. Scheitert das, bleibt der
    /// Tresor benutzbar; [`Session::is_remembered`] sagt der Oberfläche, dass sie warnen muss.
    fn remember(&mut self) {
        let stamp = self.vault.stamp.as_ref();
        self.remembered = stamp.is_some_and(|s| freshness::remember(&self.files.state, s).is_ok());
    }

    /// `false`: Eine ältere Datei würde gerade nicht zuverlässig erkannt.
    pub fn is_remembered(&self) -> bool {
        self.remembered
    }

    /// Kopie von Pfaden und Schlüssel, um im Hintergrund eine [`PinLock`](crate::PinLock) zu bauen.
    pub fn pin_key(&self) -> crate::PinKey {
        crate::PinKey::new(self.files.clone(), self.key.clone())
    }

    pub fn vault(&self) -> &Vault {
        &self.vault
    }

    pub fn path(&self) -> &Path {
        &self.files.vault
    }

    /// Stand für das nächste Speichern. Hat ein anderes Fenster inzwischen gespeichert, würde dieses
    /// dessen Änderungen mit einem älteren Inhalt überschreiben: dann ein Fehler.
    fn next_stamp(&self) -> Result<Stamp, AegisError> {
        let current = self.vault.stamp.as_ref();
        match freshness::check(current, freshness::recall(&self.files.state).as_ref()) {
            Verdict::Older | Verdict::OtherVault => Err(AegisError::ChangedElsewhere),
            Verdict::Accepted | Verdict::Unknown => current.map_or_else(Stamp::first, |s| Ok(s.next())),
        }
    }

    /// Speichert `candidate` mit neuer Nonce und übernimmt es erst nach erfolgreichem Schreiben.
    pub fn commit(&mut self, mut candidate: Vault) -> Result<(), AegisError> {
        candidate.stamp = Some(self.next_stamp()?);
        let header = self.header.renewed()?;
        storage::write_atomic(&self.files.vault, &encrypt(&self.key, &header, &candidate)?)?;
        self.header = header;
        self.vault = candidate;
        self.remember();
        Ok(())
    }

    /// Prüft, ob `master` das Master-Passwort dieses Tresors ist. Langsam (Argon2).
    pub fn check_master(&self, master: &[u8]) -> Result<(), AegisError> {
        check_master(&self.files, &self.header, &self.key, master)
    }

    /// Prüft, ob `pin` die PIN dieses Tresors ist.
    pub fn check_pin(&self, pin: &[u8]) -> Result<(), AegisError> {
        check_pin(pin, |pin| has_pin(&self.vault, pin))
    }

    /// Wechselt das Master-Passwort. `current` muss zum gehaltenen Schlüssel passen.
    /// Danach wird auch das Backup ersetzt und jede Hilfsdatei eines Absturzes gelöscht, damit keine Kopie
    /// mit dem alten Passwort bleibt.
    /// Ist die Tresordatei geschrieben, gilt der Wechsel als erfolgt; ein Problem mit dem Backup
    /// wird als `MasterChange::BackupNotRemoved` gemeldet, nicht als Fehler.
    pub fn change_master(
        &mut self,
        current: &[u8],
        new: &[u8],
        params: &KdfParams,
    ) -> Result<MasterChange, AegisError> {
        self.check_master(current)?;
        let mut candidate = self.vault.clone();
        candidate.stamp = Some(self.next_stamp()?);
        let header = Header::fresh(params, self.header.tag)?;
        let key = Numbers::stored(&self.files).derive(new, &header)?;
        let data = encrypt(&key, &header, &candidate)?;
        // Ohne Backup-Kopie schreiben: die bisherige Datei hat das alte Passwort und soll nicht
        // als neues `.bak` liegen bleiben.
        storage::replace(&self.files.vault, &data)?;
        self.header = header;
        self.key = key;
        self.vault = candidate;
        self.remember();
        Ok(self.replace_copies(&data))
    }

    /// Ersetzt alte Sicherungen neben dem Tresor durch `data`. Klappt das nicht, lieber gar keine Sicherung
    /// als eine mit dem alten Passwort oder ohne die Zusatznummer.
    fn replace_copies(&self, data: &[u8]) -> MasterChange {
        let backup = storage::backup_path(&self.files.vault);
        let replaced = storage::replaced_path(&self.files.vault);
        let backup_done = storage::replace(&backup, data).is_ok() || storage::removed(&backup);
        let replaced_done = storage::removed(&replaced);
        let temp_files_done = storage::remove_temp_files(&self.files.vault);
        match (backup_done, replaced_done, temp_files_done) {
            (true, true, Ok(())) => MasterChange::Complete,
            (false, _, _) => MasterChange::BackupNotRemoved(backup),
            (_, false, _) => MasterChange::BackupNotRemoved(replaced),
            (_, _, Err(left)) => MasterChange::BackupNotRemoved(left),
        }
    }

    /// Schaltet die Zusatznummer ein oder aus oder wechselt sie, wie mit [`ExtraKeyJob`] vorbereitet. Für
    /// eine neue Nummer muss `typed` der ganze Notfallcode sein: Erst dann hat der Nutzer ihn sicher.
    ///
    /// Bei jedem Fehler bleibt alles beim Alten. Auch ein Absturz sperrt niemanden aus: Bis zum Schluss
    /// liegen beide Nummern auf diesem PC, und das nächste Öffnen räumt auf ([`key_store`]).
    pub fn switch_extra_key(&mut self, switch: &ExtraKeySwitch, typed: &str) -> Result<MasterChange, AegisError> {
        if switch.replaces != self.header.salt {
            return Err(AegisError::WrongPassword); // mit dem früheren Master-Passwort vorbereitet
        }
        if let Some(new) = &switch.number {
            if !ExtraKey::from_code(typed)?.same(new) {
                return Err(AegisError::CodeTypo);
            }
        }
        let mut candidate = self.vault.clone();
        candidate.stamp = Some(self.next_stamp()?);
        let header = switch.header.renewed()?;
        let data = encrypt(&switch.key, &header, &candidate)?;

        let (vault, store) = (&self.files.vault, &self.files.key);
        let before = (read_limited(vault)?, key_store::load(store));
        let during = numbers_while_switching(&before.1, self.header.tag, switch.number.as_ref());
        let written = key_store::save(store, &during)
            .and_then(|()| storage::replace(vault, &data))
            .and_then(|()| Loaded::read(vault, |_| Ok(switch.key.clone())).map(drop));
        if let Err(e) = written {
            // Erst die Datei zurück, dann die Nummern: So passt immer eine der Nummern zur Datei.
            let unchanged = read_limited(vault).is_ok_and(|now| now == before.0);
            if unchanged || storage::replace(vault, &before.0).is_ok() {
                let _ = key_store::save(store, &before.1);
            }
            return Err(e);
        }
        self.header = header;
        self.key = switch.key.clone();
        self.vault = candidate;
        self.remember();
        let outcome = self.replace_copies(&data);
        self.settle();
        Ok(outcome)
    }
}

/// Was während eines Wechsels in `vault-key.dat` steht. Der Tresor muss sich damit in beiden Fassungen
/// öffnen, der bisherigen mit der Kennung `current` und der mit der Nummer `new`.
fn numbers_while_switching(stored: &[Stored], current: Option<KeyTag>, new: Option<&ExtraKey>) -> Vec<Stored> {
    let mut during: Vec<Stored> = stored.iter().filter(|s| Some(s.key.tag()) == current).cloned().collect();
    match new {
        Some(new) => during.push(Stored::new(new, KeyState::Switching)),
        // Ausschalten: Die neue Datei hat keine Nummer und würde neben einer aktiven abgelehnt.
        None => during.iter_mut().for_each(|s| s.state = KeyState::Switching),
    }
    during
}

fn check_master(files: &VaultFiles, header: &Header, key: &SecretKey, master: &[u8]) -> Result<(), AegisError> {
    let derived = Numbers::stored(files).derive(master, header)?;
    bool::from(derived[..].ct_eq(&key[..])).then_some(()).ok_or(AegisError::WrongPassword)
}

/// Bereitet Änderungen an der Zusatznummer vor. Langsam (Argon2), daher im Hintergrund aufrufen. Kein
/// `Debug`, damit der Schlüssel nicht in Logs landet.
pub struct ExtraKeyJob {
    files: VaultFiles,
    header: Header,
    key: SecretKey,
    pin: Option<Zeroizing<String>>,
}

impl ExtraKeyJob {
    /// Neue Zusatznummer, auch wenn der Tresor schon eine hat. Geschrieben wird noch nichts.
    pub fn turn_on(self, master: &[u8], params: &KdfParams) -> Result<ExtraKeySwitch, AegisError> {
        self.check(master)?;
        let mut number = ExtraKey::random()?;
        while Some(number.tag()) == self.header.tag {
            number = ExtraKey::random()?; // die Kennungen müssen den alten vom neuen Code unterscheiden
        }
        let code = number.code()?;
        let header = Header::fresh(params, Some(number.tag()))?;
        let key = crypto::derive_key(master, Some(number.number()), &header.salt, &header.params)?;
        Ok(ExtraKeySwitch { header, key, replaces: self.header.salt, number: Some(number), code: Some(code) })
    }

    /// Zurück zu einem Tresor ohne Zusatznummer. Geschrieben wird noch nichts.
    pub fn turn_off(self, master: &[u8], params: &KdfParams) -> Result<ExtraKeySwitch, AegisError> {
        self.check(master)?;
        let header = Header::fresh(params, None)?;
        let key = crypto::derive_key(master, None, &header.salt, &header.params)?;
        Ok(ExtraKeySwitch { header, key, replaces: self.header.salt, number: None, code: None })
    }

    /// Der Notfallcode der jetzigen Zusatznummer. Verlangt Master-Passwort und PIN.
    pub fn show_code(self, master: &[u8], pin: &[u8]) -> Result<Zeroizing<String>, AegisError> {
        self.check(master)?;
        let known = self.pin.as_ref();
        check_pin(pin, |pin| known.is_some_and(|known| known.as_bytes().ct_eq(pin).into()))?;
        match Numbers::stored(&self.files).find(&self.header)? {
            Some(number) => number.code(),
            None => Err(AegisError::Format), // die Oberfläche bietet das nur mit Zusatznummer an
        }
    }

    fn check(&self, master: &[u8]) -> Result<(), AegisError> {
        check_master(&self.files, &self.header, &self.key, master)
    }
}

/// Vorbereitete Änderung für [`Session::switch_extra_key`].
pub struct ExtraKeySwitch {
    header: Header,
    key: SecretKey,
    /// Salz des Tresors, für den das vorbereitet ist. Es wechselt mit dem Master-Passwort.
    replaces: [u8; SALT_LEN],
    /// `None`: ausschalten.
    number: Option<ExtraKey>,
    code: Option<Zeroizing<String>>,
}

impl ExtraKeySwitch {
    /// Der neue Notfallcode, 32 Zeichen ohne Leerzeichen. Beim Ausschalten gibt es keinen.
    pub fn code(&self) -> Option<&str> {
        self.code.as_ref().map(|code| code.as_str())
    }
}

/// Entschlüsselter Tresor, dessen Stand dieser PC nicht kennt. Erst [`Unconfirmed::confirm`] öffnet ihn.
pub struct Unconfirmed(Session);

impl Unconfirmed {
    pub fn info(&self) -> VaultInfo {
        info(&self.0.vault)
    }

    /// Dateien bis v0.3.6 haben keinen Stand. Mit ihnen startet jeder Nutzer einmal nach dem Update;
    /// eine vergessene PIN darf ihn dabei nicht aussperren.
    pub fn needs_pin(&self) -> bool {
        self.0.vault.stamp.is_some() && self.0.vault.pin.is_some()
    }

    pub fn check_pin(&self, pin: &[u8]) -> Result<(), AegisError> {
        if self.needs_pin() {
            check_pin(pin, |pin| has_pin(&self.0.vault, pin))
        } else {
            Ok(())
        }
    }

    /// Öffnet den Tresor und merkt sich seinen Stand. Eine Datei ohne Stand bekommt dabei einen; lässt
    /// sie sich nicht schreiben, öffnet sich der Tresor trotzdem ([`Session::is_remembered`]).
    pub fn confirm(self, pin: &[u8]) -> Result<Session, AegisError> {
        self.check_pin(pin)?;
        let mut session = self.0;
        // Ein anderes Fenster kann inzwischen einen neueren Stand gemerkt haben.
        session.next_stamp()?;
        if session.vault.stamp.is_some() {
            session.remember();
        } else {
            let _ = session.commit(session.vault.clone());
        }
        session.clean_up();
        Ok(session)
    }
}

/// Geprüftes Backup, noch nicht übernommen. Der einzige Weg, eine ältere Datei anzunehmen.
pub struct Backup {
    files: VaultFiles,
    content: Loaded,
    /// Hat der Tresor hier eine andere Zusatznummer als das Backup (oder das Backup keine), wird mit der
    /// hiesigen gespeichert: Kopf und Schlüssel dafür.
    own: Option<(Header, SecretKey)>,
    typed: Option<ExtraKey>,
}

impl Backup {
    /// Liest `source` und prüft Master-Passwort und PIN; geschrieben wird noch nichts. Es gilt die PIN
    /// aus dem Backup oder die aktuelle. Ein Backup aus der Zeit vor den PINs hat keine zum Prüfen.
    pub fn open(files: &VaultFiles, source: &Path, master: &[u8], pin: &[u8]) -> Result<Backup, AegisError> {
        Self::open_with_code(files, source, master, pin, None)
    }

    /// Wie [`Backup::open`]. Fehlt diesem PC die Zusatznummer des Backups, muss `code` sie liefern.
    pub fn open_with_code(
        files: &VaultFiles,
        source: &Path,
        master: &[u8],
        pin: &[u8],
        code: Option<&ExtraKey>,
    ) -> Result<Backup, AegisError> {
        let numbers = Numbers { files, typed: code };
        let content = match Loaded::with_master(source, master, numbers) {
            // Wie in `Session::open`: Öffnet das Passwort den Tresor oder seine Sicherung, ist es richtig. Nur
            // wenn der Versuch auch am Tresor zählt; sonst ließe sich dessen Passwort hier nebenbei raten.
            Err(AegisError::Crypto) if shares_password(files, source) && opens_vault(files, master, numbers) => {
                return Err(AegisError::BackupDamaged)
            }
            result => result?,
        };
        if content.vault.pin.is_some() {
            check_pin(pin, |pin| has_pin(&content.vault, pin) || has_pin_now(files, master, numbers, pin))?;
        }
        let own = match number_here(files).filter(|number| Some(number.tag()) != content.header.tag) {
            None => None,
            Some(number) => {
                let header = Header::fresh(&content.header.params, Some(number.tag()))?;
                let key = crypto::derive_key(master, Some(number.number()), &header.salt, &header.params)?;
                Some((header, key))
            }
        };
        Ok(Backup { files: files.clone(), content, own, typed: code.cloned() })
    }

    pub fn info(&self) -> VaultInfo {
        self.content.info()
    }

    /// Ist die Zusatznummer nach dem Wiederherstellen aus? So ist es, wenn die des Tresors auf diesem PC fehlt
    /// und das Backup keine hat.
    pub fn turns_extra_key_off(&self) -> bool {
        let current = read_header(&self.files.vault).and_then(|header| header.tag);
        current.is_some() && self.own.is_none() && self.content.header.tag.is_none()
    }

    /// Ersetzt den Tresor durch das Backup. Die bisherige Datei bleibt als `vault.aegis.old` liegen. Hat der
    /// Tresor hier eine Zusatznummer, behält er sie; sonst gilt die des Backups.
    pub fn restore(self) -> Result<Session, AegisError> {
        let Backup { files, content: Loaded { header, key, mut vault }, own, typed } = self;
        let known = freshness::recall(&files.state);
        // Fehlt der gemerkte Stand, zeigt noch die ersetzte Datei, wie weit der Tresor schon war. Lesbar
        // ist sie hier nur mit demselben Schlüssel; sonst bleibt es beim Stand des Backups.
        let same_key = |h: &Header| (h.salt == header.salt).then(|| key.clone()).ok_or(AegisError::Crypto);
        let replaced = Loaded::read(&files.vault, same_key).ok().and_then(|l| l.vault.stamp.clone());
        vault.stamp = Some(Stamp::restored(vault.stamp.as_ref(), known.as_ref(), replaced.as_ref())?);
        let (header, key) = own.unwrap_or((header, key));
        let header = header.renewed()?;
        let typed = typed.filter(|number| Some(number.tag()) == header.tag);
        if let Some(dir) = files.vault.parent() {
            fs::create_dir_all(dir)?;
        }
        // Zuerst die Nummer sichern, damit sie nach einem Absturz da ist. Geht das nicht, öffnet sich der
        // Tresor trotzdem; beim nächsten Mal ist dann wieder der Notfallcode nötig.
        if let Some(number) = &typed {
            let mut stored = key_store::load(&files.key);
            stored.retain(|s| s.key.tag() != number.tag());
            stored.push(Stored::new(number, KeyState::Switching));
            let _ = key_store::save(&files.key, &stored);
        }
        storage::replace_restored(&files.vault, &encrypt(&key, &header, &vault)?)?;
        let mut session = Session { files, header, key, vault, remembered: false, typed };
        session.remember();
        session.settle();
        Ok(session)
    }
}

fn check_pin(pin: &[u8], matches: impl FnOnce(&[u8]) -> bool) -> Result<(), AegisError> {
    if pin.is_empty() {
        return Err(AegisError::PinMissing);
    }
    matches(pin).then_some(()).ok_or(AegisError::WrongPin)
}

fn has_pin(vault: &Vault, pin: &[u8]) -> bool {
    vault.pin.as_ref().is_some_and(|p| p.as_bytes().ct_eq(pin).into())
}

/// Ist `pin` die PIN des jetzigen Tresors? Er zählt nur, wenn er selbst nicht veraltet ist.
fn has_pin_now(files: &VaultFiles, master: &[u8], numbers: Numbers, pin: &[u8]) -> bool {
    let known = freshness::recall(&files.state);
    Loaded::current(files, master, numbers).is_ok_and(|current| {
        freshness::check(current.vault.stamp.as_ref(), known.as_ref()) == Verdict::Accepted
            && has_pin(&current.vault, pin)
    })
}

/// Die Zusatznummer, die der Tresor auf diesem PC hat. Lief gerade ein Wechsel, entscheidet die Datei.
fn number_here(files: &VaultFiles) -> Option<ExtraKey> {
    let tag = read_header(&files.vault).and_then(|header| header.tag);
    tag.and_then(|tag| key_store::find(&files.key, tag)).or_else(|| key_store::active(&files.key))
}

/// Braucht `path` eine Zusatznummer, die diesem PC fehlt? Dann die ersten vier Zeichen ihres Notfallcodes.
pub fn missing_extra_key(files: &VaultFiles, path: &Path) -> Option<String> {
    let tag = read_header(path)?.tag?;
    key_store::find(&files.key, tag).is_none().then(|| tag.start())
}

/// Der Kopf einer Tresordatei; `None`, wenn sie nicht lesbar ist oder keiner ist.
fn read_header(path: &Path) -> Option<Header> {
    let mut head = Vec::with_capacity(MAX_HEADER_LEN);
    fs::File::open(path).ok()?.take(MAX_HEADER_LEN as u64).read_to_end(&mut head).ok()?;
    Header::parse(&head).ok()
}

/// Öffnet `master` den Tresor oder seine Sicherung? Der Stand zählt hier nicht. Langsam (Argon2).
fn opens_vault(files: &VaultFiles, master: &[u8], numbers: Numbers) -> bool {
    [&files.vault, &storage::backup_path(&files.vault)]
        .iter()
        .any(|path| Loaded::with_master(path, master, numbers).is_ok())
}

/// Hat `source` dasselbe Master-Passwort wie der Tresor oder seine Sicherung (gleiches Salz)? Dann ist
/// ein Versuch damit auch ein Versuch am Tresor und muss dort mitzählen.
pub fn shares_password(files: &VaultFiles, source: &Path) -> bool {
    let salt = |path: &Path| read_header(path).map(|header| header.salt);
    let source = salt(source);
    source.is_some() && (source == salt(&files.vault) || source == salt(&storage::backup_path(&files.vault)))
}

/// Ergebnis eines erfolgreichen Wechsels von Master-Passwort oder Zusatznummer.
#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MasterChange {
    Complete,
    /// Der Wechsel gilt, aber unter diesem Pfad liegt noch eine Kopie mit dem alten Schlüssel.
    BackupNotRemoved(PathBuf),
}

fn encrypt(key: &[u8; KEY_LEN], header: &Header, vault: &Vault) -> Result<Vec<u8>, AegisError> {
    let encoded = header.encode();
    let plaintext = Zeroizing::new(serde_json::to_vec(vault)?);
    let len = encoded.len() + plaintext.len() + TAG_LEN;
    if len as u64 > MAX_FILE_LEN {
        return Err(AegisError::VaultFull);
    }
    let content = crypto::seal(key, &header.nonce, &encoded, &plaintext)?;
    let mut file = encoded;
    file.extend_from_slice(&content);
    debug_assert_eq!(file.len(), len);
    Ok(file)
}

#[cfg(test)]
mod extra_key_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        crypto::{derive_key, seal},
        storage::{
            backup_path, replaced_path,
            tests::{crash_while_saving, temp_files},
        },
        vault::{Entry, Header},
    };
    use std::fs;

    fn fast() -> KdfParams {
        KdfParams { m_cost: 8, t_cost: 1, p_cost: 1 }
    }

    /// Öffnet einen Tresor, dessen Stand bekannt ist.
    fn open(files: &VaultFiles, master: &[u8]) -> Result<Session, AegisError> {
        match Session::open(files, master)? {
            Opened::Ready(s) => Ok(s),
            Opened::Unknown(_) => panic!("Stand unbekannt"),
        }
    }

    /// Passt das Passwort zur Datei? Der Stand zählt hier nicht.
    fn opens(path: &Path, master: &[u8]) -> bool {
        opens_with(path, master, None)
    }

    fn opens_with(path: &Path, master: &[u8], number: Option<&ExtraKey>) -> bool {
        let nowhere = VaultFiles { vault: PathBuf::new(), state: PathBuf::new(), key: PathBuf::new() };
        Loaded::with_master(path, master, Numbers { files: &nowhere, typed: number }).is_ok()
    }

    /// Inhalt einer Datei ohne Zusatznummer.
    fn plain(path: &Path, master: &[u8]) -> Loaded {
        Loaded::read(path, |h| derive_key(master, None, &h.salt, &h.params)).unwrap()
    }

    fn entry(title: &str) -> Entry {
        Entry {
            title: title.into(),
            username: "fabian".into(),
            password: "geheim".into(),
            notes: String::new(),
            favorite: false,
        }
    }

    fn with_entry(title: &str) -> Vault {
        // `Vault` hat ein Drop (ZeroizeOnDrop), daher kein `..Default::default()`.
        Vault { entries: vec![entry(title)], pin: None, stamp: None }
    }

    #[test]
    fn create_then_open_roundtrip() {
        let files = temp_files("s_roundtrip");
        let path = files.vault.clone();
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        s.commit(with_entry("GitHub")).unwrap();
        drop(s);
        let s = open(&files, b"master").unwrap();
        assert_eq!(s.vault().entries[0].title, "GitHub");
        assert_eq!(s.path(), path.as_path());
    }

    #[test]
    fn empty_vault_roundtrip() {
        let files = temp_files("s_empty");
        drop(Session::create(&files, b"master", &fast()).unwrap());
        assert!(open(&files, b"master").unwrap().vault().entries.is_empty());
    }

    #[test]
    fn create_refuses_existing_file() {
        let files = temp_files("s_exists");
        let path = files.vault.clone();
        fs::write(&path, b"x").unwrap();
        assert!(matches!(Session::create(&files, b"master", &fast()), Err(AegisError::AlreadyExists)));
        assert_eq!(fs::read(&path).unwrap(), b"x");
    }

    /// Tresor, dessen Datei nach dem nächsten Speichern genau `len` Bytes groß wäre.
    fn vault_of_file_len(s: &Session, len: u64) -> Vault {
        let mut vault = with_entry("Groß");
        vault.stamp = Some(s.next_stamp().unwrap());
        let rest = encrypt(&s.key, &s.header, &vault).unwrap().len() as u64;
        vault.entries[0].notes = "n".repeat((len - rest) as usize);
        vault
    }

    #[test]
    fn vault_that_would_not_open_again_is_not_saved() {
        let files = temp_files("s_full");
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        s.commit(with_entry("A")).unwrap();
        let before = fs::read(&files.vault).unwrap();
        assert!(matches!(s.commit(vault_of_file_len(&s, MAX_FILE_LEN + 1)), Err(AegisError::VaultFull)));
        assert_eq!(s.vault().entries[0].title, "A");
        assert_eq!(fs::read(&files.vault).unwrap(), before, "die Datei bleibt, wie sie ist");
        s.commit(with_entry("B")).unwrap();
        assert_eq!(open(&files, b"master").unwrap().vault().entries[0].title, "B");
    }

    #[test]
    fn files_are_read_up_to_the_limit() {
        let path = temp_files("s_limit").vault;
        let file = fs::File::create(&path).unwrap();
        file.set_len(MAX_FILE_LEN).unwrap();
        assert_eq!(read_limited(&path).unwrap().len() as u64, MAX_FILE_LEN);
        file.set_len(MAX_FILE_LEN + 1).unwrap();
        assert!(matches!(read_limited(&path), Err(AegisError::TooLarge)));
    }

    /// Verlängert die Datei auf ein Byte über der Grenze; der Anfang bleibt ein gültiger Tresor.
    fn grow_past_limit(path: &Path) {
        fs::OpenOptions::new().write(true).open(path).unwrap().set_len(MAX_FILE_LEN + 1).unwrap();
    }

    #[test]
    fn too_large_file_is_refused_with_password_and_pin() {
        let files = temp_files("s_large");
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        let lock = s.pin_key().wrap(b"482915", &fast()).unwrap();
        s.commit(with_entry("A")).unwrap();
        s.commit(with_entry("B")).unwrap(); // jetzt gibt es eine Sicherung, die das Passwort öffnet
        drop(s);
        grow_past_limit(&files.vault);
        assert!(matches!(Session::open(&files, b"master"), Err(AegisError::TooLarge)));
        assert!(matches!(Session::open(&files, b"falsch"), Err(AegisError::TooLarge)));
        assert!(matches!(lock.unlock(b"482915"), Err(AegisError::TooLarge)));
    }

    #[test]
    fn too_large_backup_is_refused() {
        let (files, old) = two_saves("r_large");
        let source = files.vault.with_file_name("kopie.aegis");
        fs::write(&source, old).unwrap();
        grow_past_limit(&source);
        assert!(matches!(Backup::open(&files, &source, b"master", b"482915"), Err(AegisError::TooLarge)));
    }

    #[test]
    fn wrong_password_fails() {
        let files = temp_files("s_wrong");
        drop(Session::create(&files, b"master", &fast()).unwrap());
        assert!(matches!(open(&files, b"falsch"), Err(AegisError::Crypto)));
    }

    /// Sonst würde ein richtiges Passwort als Fehlversuch zählen, nur weil die Datei kaputt ist.
    #[test]
    fn right_password_on_damaged_file_is_reported_as_damage() {
        let files = temp_files("s_damaged");
        let path = files.vault.clone();
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        s.commit(with_entry("A")).unwrap();
        s.commit(with_entry("B")).unwrap();
        drop(s);
        let mut data = fs::read(&path).unwrap();
        data[20] ^= 0x01; // Salz im Dateikopf
        fs::write(&path, &data).unwrap();
        assert!(matches!(open(&files, b"master"), Err(AegisError::Damaged)));
        assert!(matches!(open(&files, b"falsch"), Err(AegisError::Crypto)));
    }

    #[test]
    fn tampered_file_fails() {
        let files = temp_files("s_tamper");
        let path = files.vault.clone();
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        s.commit(with_entry("A")).unwrap();
        drop(s);
        fs::remove_file(backup_path(&path)).unwrap();
        let mut data = fs::read(&path).unwrap();
        let last = data.len() - 1;
        data[last] ^= 0x01;
        fs::write(&path, &data).unwrap();
        assert!(matches!(open(&files, b"master"), Err(AegisError::Crypto)));
    }

    #[test]
    fn commit_keeps_salt_changes_nonce() {
        let files = temp_files("s_nonce");
        let path = files.vault.clone();
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        let before = fs::read(&path).unwrap();
        s.commit(with_entry("A")).unwrap();
        let after = fs::read(&path).unwrap();
        assert_eq!(before[17..33], after[17..33]);
        assert_ne!(before[33..57], after[33..57]);
    }

    #[test]
    fn failed_commit_keeps_old_vault() {
        let files = temp_files("s_fail");
        let path = files.vault.clone();
        let dir = path.parent().unwrap().to_path_buf();
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert!(s.commit(with_entry("A")).is_err());
        assert!(s.vault().entries.is_empty());
    }

    #[test]
    fn change_master_with_wrong_current_fails() {
        let files = temp_files("s_cm_wrong");
        let path = files.vault.clone();
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        let before = fs::read(&path).unwrap();
        assert!(matches!(s.change_master(b"falsch", b"neues-passwort", &fast()), Err(AegisError::WrongPassword)));
        assert_eq!(fs::read(&path).unwrap(), before);
    }

    #[test]
    fn change_master_switches_password_for_file_and_backup() {
        let files = temp_files("s_cm");
        let path = files.vault.clone();
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        s.commit(with_entry("A")).unwrap();
        assert_eq!(s.change_master(b"master", b"neues-passwort", &fast()).unwrap(), MasterChange::Complete);
        // Weiter speichern funktioniert mit dem neuen Schlüssel.
        s.commit(with_entry("B")).unwrap();
        drop(s);
        for p in [path.clone(), backup_path(&path)] {
            assert!(!opens(&p, b"master"), "{}", p.display());
            assert!(opens(&p, b"neues-passwort"), "{}", p.display());
        }
        assert_eq!(open(&files, b"neues-passwort").unwrap().vault().entries[0].title, "B");
    }

    #[test]
    fn change_master_succeeds_when_backup_cannot_be_removed() {
        let files = temp_files("s_cm_locked_bak");
        let path = files.vault.clone();
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        // Ein Verzeichnis an Stelle des Backups lässt sich weder ersetzen noch per remove_file löschen.
        fs::create_dir(backup_path(&path)).unwrap();
        let outcome = s.change_master(b"master", b"neues-passwort", &fast()).unwrap();
        assert_eq!(outcome, MasterChange::BackupNotRemoved(backup_path(&path)));
        drop(s);
        assert!(open(&files, b"neues-passwort").is_ok());
    }

    #[test]
    fn change_master_leaves_no_copy_with_old_password() {
        let files = temp_files("s_cm_copies");
        let path = files.vault.clone();
        let dir = path.parent().unwrap().to_path_buf();
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        s.commit(with_entry("A")).unwrap();
        s.commit(with_entry("B")).unwrap();
        assert_eq!(s.change_master(b"master", b"neues-passwort", &fast()).unwrap(), MasterChange::Complete);
        drop(s);
        for e in fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            assert!(!opens(&p, b"master"), "alte Kopie: {}", p.display());
        }
    }

    /// Der PC ging beim Speichern aus: Die Hilfsdatei hat noch das alte Master-Passwort.
    #[test]
    fn change_master_removes_copies_left_by_a_crash() {
        let files = temp_files("s_cm_crash");
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        s.commit(with_entry("A")).unwrap();
        let data = fs::read(&files.vault).unwrap();
        let left = [crash_while_saving(&files.vault, &data), crash_while_saving(&backup_path(&files.vault), &data)];
        assert!(left.iter().all(|p| opens(p, b"master")));
        assert_eq!(s.change_master(b"master", b"neues-passwort", &fast()).unwrap(), MasterChange::Complete);
        assert!(left.iter().all(|p| !p.exists()));
        assert!(opens(&files.vault, b"neues-passwort") && opens(&backup_path(&files.vault), b"neues-passwort"));
    }

    #[test]
    fn change_master_reports_a_copy_it_cannot_remove() {
        let files = temp_files("s_cm_stuck");
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        let stuck = files.vault.with_file_name("vault.aegis.0011223344556677.tmp");
        fs::create_dir(&stuck).unwrap(); // lässt sich nicht als Datei löschen
        let outcome = s.change_master(b"master", b"neues-passwort", &fast()).unwrap();
        assert_eq!(outcome, MasterChange::BackupNotRemoved(stuck));
        assert!(opens(&files.vault, b"neues-passwort"));
    }

    /// Lässt sich das Backup nicht ersetzen, verschwinden die übrigen Kopien trotzdem.
    #[test]
    fn change_master_removes_the_other_copies_when_one_stays() {
        let files = temp_files("s_cm_others");
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        let data = fs::read(&files.vault).unwrap();
        fs::create_dir(backup_path(&files.vault)).unwrap();
        fs::write(replaced_path(&files.vault), &data).unwrap();
        let left = crash_while_saving(&files.vault, &data);
        let outcome = s.change_master(b"master", b"neues-passwort", &fast()).unwrap();
        assert_eq!(outcome, MasterChange::BackupNotRemoved(backup_path(&files.vault)));
        assert!(!replaced_path(&files.vault).exists() && !left.exists());
    }

    #[test]
    fn opening_removes_copies_left_by_a_crash() {
        let (files, old) = two_saves("s_open_crash");
        let backup = fs::read(backup_path(&files.vault)).unwrap();
        let vault = fs::read(&files.vault).unwrap();
        fs::write(replaced_path(&files.vault), &old).unwrap();

        let left = crash_while_saving(&files.vault, &vault);
        let s = open(&files, b"master").unwrap();
        assert!(!left.exists(), "Master-Passwort");

        let lock = s.pin_key().wrap(b"482915", &fast()).unwrap();
        let left = crash_while_saving(&files.vault, &vault);
        assert!(lock.unlock(b"482915").is_ok());
        assert!(!left.exists(), "PIN");

        assert_eq!(fs::read(&files.vault).unwrap(), vault);
        assert_eq!(fs::read(backup_path(&files.vault)).unwrap(), backup);
        assert_eq!(fs::read(replaced_path(&files.vault)).unwrap(), old);
    }

    /// Solange der Tresor nicht aufgeht, kann die Hilfsdatei die letzte brauchbare Kopie sein.
    #[test]
    fn copies_stay_until_the_vault_itself_opens() {
        let (files, old) = two_saves("s_keep_copy");
        let good = fs::read(&files.vault).unwrap();
        let left = crash_while_saving(&files.vault, &good);

        assert!(Session::open(&files, b"falsch").is_err());
        assert!(left.exists(), "falsches Passwort");

        fs::write(&files.vault, &good[..good.len() - 1]).unwrap();
        assert!(matches!(Session::open(&files, b"master"), Err(AegisError::Damaged)));
        assert!(left.exists(), "beschädigter Tresor");

        fs::remove_file(&files.vault).unwrap();
        assert!(Session::open(&files, b"master").is_err());
        assert!(left.exists(), "fehlender Tresor");

        fs::write(&files.vault, &old).unwrap();
        assert!(matches!(Session::open(&files, b"master"), Err(AegisError::Outdated { .. })));
        assert!(left.exists(), "älterer Tresor");

        fs::write(&files.vault, &good).unwrap();
        fs::remove_file(&files.state).unwrap();
        let Opened::Unknown(u) = Session::open(&files, b"master").unwrap() else { panic!("ohne Rückfrage") };
        assert!(left.exists(), "noch nicht bestätigt");
        u.confirm(b"482915").unwrap();
        assert!(!left.exists(), "bestätigt");
    }

    /// Schreibt `json` verschlüsselt mit dem Passwort „master“ als Tresordatei.
    fn write_sealed(files: &VaultFiles, json: &[u8]) {
        let header = Header { params: fast(), salt: [7; 16], nonce: [9; 24], tag: None };
        let encoded = header.encode();
        let key = derive_key(b"master", None, &header.salt, &header.params).unwrap();
        let mut file = encoded.clone();
        file.extend_from_slice(&seal(&key, &header.nonce, &encoded, json).unwrap());
        fs::write(&files.vault, file).unwrap();
    }

    /// serde_json zitiert unpassende Werte im Fehlertext; der steht sonst in der Oberfläche.
    #[test]
    fn unreadable_content_is_not_quoted_in_the_error() {
        let files = temp_files("s_quote");
        for json in [r#"{"entries":"geheim"}"#, r#"{"entries":[{"title":"Bank","favorite":"geheim"}]}"#] {
            write_sealed(&files, json.as_bytes());
            let Err(e) = Session::open(&files, b"master") else { panic!("nicht lesbar") };
            assert!(matches!(e, AegisError::Json));
            assert!(!format!("{e} {e:?}").contains("geheim"), "{e} {e:?}");
            assert!(std::error::Error::source(&e).is_none(), "auch nicht über die Ursache");
        }
    }

    #[test]
    fn opens_v1_file_written_like_v0_0_8() {
        let files = temp_files("s_v1");
        write_sealed(&files, &serde_json::to_vec(&with_entry("Alt")).unwrap());
        // Der Stand ist unbekannt: Nach der Bestätigung ist alles da und die Datei bekommt einen Stand.
        let Opened::Unknown(unknown) = Session::open(&files, b"master").unwrap() else { panic!("ohne Rückfrage") };
        assert_eq!(unknown.info(), VaultInfo { saved_at: None, entries: 1 });
        assert_eq!(unknown.confirm(b"").unwrap().vault().entries[0].title, "Alt");
        let s = open(&files, b"master").unwrap();
        assert_eq!(s.vault().entries[0].title, "Alt");
        assert!(s.is_remembered());
    }

    fn stamp(files: &VaultFiles) -> Stamp {
        freshness::recall(&files.state).expect("Stand gemerkt")
    }

    /// Tresor mit PIN und den Einträgen A, dann B. Gibt den Inhalt der Datei mit A zurück.
    fn two_saves(name: &str) -> (VaultFiles, Vec<u8>) {
        let files = temp_files(name);
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        s.commit(with_pin("A", "482915")).unwrap();
        let old = fs::read(&files.vault).unwrap();
        s.commit(with_pin("B", "482915")).unwrap();
        (files, old)
    }

    fn with_pin(title: &str, pin: &str) -> Vault {
        Vault { entries: vec![entry(title)], pin: Some(pin.into()), stamp: None }
    }

    /// Macht aus der Datei eine, wie v0.3.6 sie schreibt.
    fn strip_stamp(path: &Path) {
        let mut l = plain(path, b"master");
        l.vault.stamp = None;
        fs::write(path, encrypt(&l.key, &l.header, &l.vault).unwrap()).unwrap();
    }

    #[test]
    fn every_save_raises_the_number() {
        let files = temp_files("f_count");
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        let first = stamp(&files);
        s.commit(with_entry("A")).unwrap();
        let _ = s.change_master(b"master", b"neues-passwort", &fast()).unwrap();
        s.commit(with_entry("B")).unwrap();
        assert_eq!((first.number, stamp(&files).number), (1, 4));
        assert_eq!(first.id, stamp(&files).id);
        assert_eq!(s.vault().stamp.as_ref(), Some(&stamp(&files)));
        assert!(s.is_remembered());
    }

    #[test]
    fn older_file_is_refused_and_nothing_changes() {
        let (files, old) = two_saves("f_old");
        let known = stamp(&files);
        fs::write(&files.vault, &old).unwrap();
        for _ in 0..2 {
            assert!(matches!(Session::open(&files, b"master"), Err(AegisError::Outdated { file: Some(_), .. })));
        }
        assert_eq!(fs::read(&files.vault).unwrap(), old);
        assert_eq!(stamp(&files), known);
    }

    #[test]
    fn automatic_backup_put_in_place_is_refused() {
        let (files, _) = two_saves("f_bak");
        fs::copy(backup_path(&files.vault), &files.vault).unwrap();
        assert!(matches!(Session::open(&files, b"master"), Err(AegisError::Outdated { .. })));
    }

    /// Eine Datei aus der Zeit vor der Zählung ist älter als jede gezählte.
    #[test]
    fn file_without_number_is_refused_once_a_number_is_known() {
        let (files, old) = two_saves("f_plain");
        fs::write(&files.vault, &old).unwrap();
        strip_stamp(&files.vault);
        assert!(matches!(Session::open(&files, b"master"), Err(AegisError::Outdated { file: None, .. })));
    }

    #[test]
    fn older_file_with_former_password_is_refused() {
        let files = temp_files("f_former");
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        s.commit(with_entry("A")).unwrap();
        let old = fs::read(&files.vault).unwrap();
        let _ = s.change_master(b"master", b"neues-passwort", &fast()).unwrap();
        fs::write(&files.vault, &old).unwrap();
        assert!(matches!(Session::open(&files, b"master"), Err(AegisError::Outdated { .. })));
    }

    #[test]
    fn file_of_an_earlier_vault_is_refused() {
        let (files, _) = two_saves("f_other");
        let old = fs::read(&files.vault).unwrap();
        storage::destroy_vault(&files).unwrap();
        drop(Session::create(&files, b"master", &fast()).unwrap());
        fs::write(&files.vault, &old).unwrap();
        assert!(matches!(Session::open(&files, b"master"), Err(AegisError::OtherVault)));
    }

    /// Absturz nach dem Schreiben des Tresors, aber vor dem Merken.
    #[test]
    fn crash_before_remembering_does_not_lock_out() {
        let files = temp_files("f_crash");
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        let before = fs::read(&files.state).unwrap();
        s.commit(with_entry("A")).unwrap();
        drop(s);
        fs::write(&files.state, before).unwrap();
        assert_eq!(open(&files, b"master").unwrap().vault().entries[0].title, "A");
        assert_eq!(stamp(&files).number, 2, "beim Öffnen nachgeholt");
    }

    #[test]
    fn missing_or_broken_state_asks_and_needs_the_pin() {
        let (files, _) = two_saves("f_missing");
        for broken in [false, true] {
            if broken {
                fs::write(&files.state, b"kaputt").unwrap();
            } else {
                fs::remove_file(&files.state).unwrap();
            }
            let before = fs::read(&files.vault).unwrap();
            let Opened::Unknown(u) = Session::open(&files, b"master").unwrap() else { panic!("ohne Rückfrage") };
            assert!(u.needs_pin() && u.info().saved_at.is_some());
            assert!(freshness::recall(&files.state).is_none(), "ohne Bestätigung wird nichts gemerkt");
            assert!(matches!(u.check_pin(b""), Err(AegisError::PinMissing)));
            assert!(matches!(u.check_pin(b"111111"), Err(AegisError::WrongPin)));
            assert!(matches!(u.confirm(b"111111"), Err(AegisError::WrongPin)));
            assert!(freshness::recall(&files.state).is_none());
            let Opened::Unknown(u) = Session::open(&files, b"master").unwrap() else { panic!("ohne Rückfrage") };
            assert!(u.confirm(b"482915").unwrap().is_remembered());
            assert_eq!(fs::read(&files.vault).unwrap(), before, "die Datei bleibt, wie sie ist");
            assert!(open(&files, b"master").is_ok());
        }
    }

    /// Erster Start nach dem Update: Eine vergessene PIN darf niemanden aussperren.
    #[test]
    fn first_start_after_the_update_needs_no_pin() {
        let (files, _) = two_saves("f_update");
        strip_stamp(&files.vault);
        fs::remove_file(&files.state).unwrap();
        let Opened::Unknown(u) = Session::open(&files, b"master").unwrap() else { panic!("ohne Rückfrage") };
        assert!(!u.needs_pin());
        let s = u.confirm(b"").unwrap();
        assert_eq!((s.vault().entries[0].title.as_str(), s.vault().pin.as_deref()), ("B", Some("482915")));
        assert!(open(&files, b"master").is_ok());
    }

    #[test]
    fn vault_stays_usable_when_the_state_cannot_be_written() {
        let files = temp_files("f_state_fails");
        fs::create_dir_all(&files.state).unwrap(); // Ordner statt Datei
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        assert!(!s.is_remembered());
        s.commit(with_entry("A")).unwrap();
        assert!(!s.is_remembered());
        let Opened::Unknown(u) = Session::open(&files, b"master").unwrap() else { panic!("ohne Rückfrage") };
        assert_eq!(u.confirm(b"").unwrap().vault().entries[0].title, "A");
    }

    #[test]
    fn pin_does_not_open_an_older_file_either() {
        let files = temp_files("f_pin");
        let mut s = Session::create(&files, b"master", &fast()).unwrap();
        let lock = s.pin_key().wrap(b"482915", &fast()).unwrap();
        s.commit(with_pin("A", "482915")).unwrap();
        let old = fs::read(&files.vault).unwrap();
        s.commit(with_pin("B", "482915")).unwrap();
        fs::write(&files.vault, old).unwrap();
        assert!(matches!(lock.unlock(b"482915"), Err(AegisError::Outdated { .. })));
        fs::remove_file(&files.state).unwrap();
        assert!(matches!(lock.unlock(b"482915"), Err(AegisError::NotRemembered)));
    }

    /// Zwei Fenster: Das zweite darf die Änderung des ersten nicht mit altem Inhalt überschreiben.
    #[test]
    fn second_window_cannot_overwrite_a_newer_save() {
        let (files, _) = two_saves("f_windows");
        let mut first = open(&files, b"master").unwrap();
        let mut second = open(&files, b"master").unwrap();
        first.commit(with_entry("C")).unwrap();
        assert!(matches!(second.commit(with_entry("D")), Err(AegisError::ChangedElsewhere)));
        let changed = second.change_master(b"master", b"neues-passwort", &fast());
        assert!(matches!(changed, Err(AegisError::ChangedElsewhere)));
        assert_eq!(open(&files, b"master").unwrap().vault().entries[0].title, "C");
        first.commit(with_entry("E")).unwrap();
    }

    /// Wird die Datei unter einem offenen Tresor vertauscht, stellt das nächste Speichern sie richtig.
    #[test]
    fn open_vault_heals_a_swapped_file() {
        let (files, old) = two_saves("f_heal");
        let mut s = open(&files, b"master").unwrap();
        fs::write(&files.vault, old).unwrap();
        s.commit(with_entry("C")).unwrap();
        assert_eq!(open(&files, b"master").unwrap().vault().entries[0].title, "C");
    }

    #[test]
    fn restore_needs_password_and_pin() {
        let (files, old) = two_saves("r_auth");
        let source = files.vault.with_file_name("kopie.aegis");
        fs::write(&source, old).unwrap();
        let before = fs::read(&files.vault).unwrap();
        let open = |master: &[u8], pin: &[u8]| Backup::open(&files, &source, master, pin).map(|b| b.info().entries);
        assert!(matches!(open(b"falsch", b"482915"), Err(AegisError::Crypto)));
        assert!(matches!(open(b"master", b""), Err(AegisError::PinMissing)));
        // Auch eine zu kurze oder zu lange PIN, die sonst passt, ist falsch.
        for wrong in [&b"111111"[..], b"48291", b"4829150"] {
            assert!(matches!(open(b"master", wrong), Err(AegisError::WrongPin)));
        }
        assert_eq!(open(b"master", b"482915").unwrap(), 1);
        fs::remove_file(&files.state).unwrap(); // wie auf einem neuen PC
        assert!(matches!(open(b"master", b""), Err(AegisError::PinMissing)));
        assert!(matches!(open(b"master", b"111111"), Err(AegisError::WrongPin)));
        assert_eq!(fs::read(&files.vault).unwrap(), before, "Prüfen ändert nichts");
    }

    #[test]
    fn restored_backup_opens_and_the_replaced_file_is_outdated() {
        let (files, old) = two_saves("r_ok");
        let source = files.vault.with_file_name("kopie.aegis");
        fs::write(&source, &old).unwrap();
        let newest = fs::read(&files.vault).unwrap();
        let bak = fs::read(backup_path(&files.vault)).unwrap();

        let s = Backup::open(&files, &source, b"master", b"482915").unwrap().restore().unwrap();
        assert_eq!(s.vault().entries[0].title, "A");
        assert!(s.is_remembered());
        drop(s);
        assert_eq!(open(&files, b"master").unwrap().vault().entries[0].title, "A");
        assert_eq!(fs::read(&source).unwrap(), old, "das Backup selbst bleibt unverändert");
        assert_eq!(fs::read(replaced_path(&files.vault)).unwrap(), newest, "der ersetzte Stand ist noch da");
        assert_eq!(fs::read(backup_path(&files.vault)).unwrap(), bak);

        for refused in [newest, old] {
            fs::write(&files.vault, refused).unwrap();
            assert!(matches!(Session::open(&files, b"master"), Err(AegisError::Outdated { .. })));
        }
    }

    /// Auch ohne gemerkten Stand darf die ersetzte, höher gezählte Datei nicht zurückkommen.
    #[test]
    fn replaced_file_stays_outdated_even_if_the_state_was_missing() {
        let (files, old) = two_saves("r_nostate");
        let source = files.vault.with_file_name("kopie.aegis");
        fs::write(&source, &old).unwrap();
        fs::remove_file(&files.state).unwrap();
        drop(Backup::open(&files, &source, b"master", b"482915").unwrap().restore().unwrap());
        fs::copy(replaced_path(&files.vault), &files.vault).unwrap();
        assert!(matches!(Session::open(&files, b"master"), Err(AegisError::Outdated { .. })));
    }

    #[test]
    fn damaged_vault_is_restored_from_the_automatic_backup() {
        let (files, _) = two_saves("r_damaged");
        fs::write(&files.vault, b"kaputt").unwrap();
        let source = storage::automatic_backup(&files.vault).unwrap();
        let s = Backup::open(&files, &source, b"master", b"482915").unwrap().restore().unwrap();
        assert_eq!(s.vault().entries[0].title, "A");
        assert!(opens(&source, b"master"), "die Sicherung wird nicht durch die kaputte Datei ersetzt");
    }

    #[test]
    fn backup_moves_to_a_new_pc() {
        let (old_pc, _) = two_saves("r_pc_old");
        let mut new_pc = temp_files("r_pc_new");
        new_pc.vault = new_pc.vault.parent().unwrap().join("Aegis").join("vault.aegis"); // Ordner fehlt noch
        let s = Backup::open(&new_pc, &old_pc.vault, b"master", b"482915").unwrap().restore().unwrap();
        assert_eq!(s.vault().entries[0].title, "B");
        drop(s);
        assert!(open(&new_pc, b"master").is_ok());
        // Und mit dem dort weitergeführten Tresor zurück: Er ist neuer und wird angenommen.
        fs::copy(&new_pc.vault, &old_pc.vault).unwrap();
        assert!(open(&old_pc, b"master").is_ok());
    }

    #[test]
    fn current_pin_works_for_a_backup_with_a_former_pin() {
        let (files, old) = two_saves("r_pin");
        let source = files.vault.with_file_name("kopie.aegis");
        fs::write(&source, old).unwrap();
        open(&files, b"master").unwrap().commit(with_pin("C", "739164")).unwrap();
        for pin in [b"482915", b"739164"] {
            assert!(Backup::open(&files, &source, b"master", pin).is_ok());
        }
        // Eine veraltete Datei an Stelle des Tresors bestätigt keine PIN.
        let bak = fs::read(backup_path(&files.vault)).unwrap();
        open(&files, b"master").unwrap().commit(with_pin("D", "805317")).unwrap();
        fs::copy(&files.vault, &source).unwrap();
        fs::write(&files.vault, bak).unwrap();
        assert!(matches!(Backup::open(&files, &source, b"master", b"482915"), Err(AegisError::WrongPin)));
    }

    #[test]
    fn backup_from_before_pins_and_numbers_can_be_restored() {
        let (files, _) = two_saves("r_ancient");
        let source = files.vault.with_file_name("uralt.aegis");
        let header = Header { params: fast(), salt: [7; 16], nonce: [9; 24], tag: None };
        let key = derive_key(b"alt", None, &header.salt, &header.params).unwrap();
        fs::write(&source, encrypt(&key, &header, &with_entry("Uralt")).unwrap()).unwrap();
        let backup = Backup::open(&files, &source, b"alt", b"").unwrap();
        assert_eq!(backup.info(), VaultInfo { saved_at: None, entries: 1 });
        drop(backup.restore().unwrap());
        assert_eq!(open(&files, b"alt").unwrap().vault().entries[0].title, "Uralt");
    }

    #[test]
    fn failed_restore_keeps_the_vault() {
        let (files, old) = two_saves("r_fail");
        let source = files.vault.with_file_name("kopie.aegis");
        fs::write(&source, old).unwrap();
        let before = (fs::read(&files.vault).unwrap(), fs::read(&files.state).unwrap());
        fs::create_dir(replaced_path(&files.vault)).unwrap(); // bisherige Datei lässt sich nicht aufheben
        assert!(Backup::open(&files, &source, b"master", b"482915").unwrap().restore().is_err());
        assert_eq!((fs::read(&files.vault).unwrap(), fs::read(&files.state).unwrap()), before);
        assert!(open(&files, b"master").is_ok());
    }

    /// Sonst würde das richtige Passwort als Fehlversuch zählen, nur weil das Backup kaputt ist.
    #[test]
    fn right_password_on_a_damaged_backup_is_reported_as_damage() {
        let (files, old) = two_saves("r_broken");
        let source = files.vault.with_file_name("kopie.aegis");
        let open = |source: &Path, master: &[u8]| Backup::open(&files, source, master, b"482915").map(|_| ());
        // Iterationen im Dateikopf, Nonce, Inhalt
        for byte in [9, 40, old.len() - 1] {
            let mut data = old.clone();
            data[byte] ^= 0x02;
            for path in [&source, &backup_path(&files.vault)] {
                fs::write(path, &data).unwrap();
                assert!(matches!(open(path, b"master"), Err(AegisError::BackupDamaged)), "Byte {byte}");
                assert!(matches!(open(path, b"falsch"), Err(AegisError::Crypto)), "Byte {byte}");
            }
        }
        // Ist auch der Tresor kaputt, zeigt die automatische Sicherung, dass das Passwort stimmt.
        fs::write(backup_path(&files.vault), &old).unwrap();
        fs::write(&files.vault, b"kaputt").unwrap();
        assert!(matches!(open(&source, b"master"), Err(AegisError::BackupDamaged)));
        assert!(matches!(open(&source, b"falsch"), Err(AegisError::Crypto)));
    }

    /// Nach dem Import eines fremden Tresors hat die Sicherung daneben noch das frühere Passwort.
    #[test]
    fn password_of_the_vault_is_never_wrong_at_its_automatic_backup() {
        let (files, _) = two_saves("r_import");
        let other = temp_files("r_import_other");
        drop(Session::create(&other, b"anderes", &fast()).unwrap());
        drop(Backup::open(&files, &other.vault, b"anderes", b"").unwrap().restore().unwrap());
        let source = backup_path(&files.vault);
        let open = |master: &[u8]| Backup::open(&files, &source, master, b"482915").map(|_| ());
        assert!(matches!(open(b"anderes"), Err(AegisError::BackupDamaged)));
        assert!(matches!(open(b"falsch"), Err(AegisError::Crypto)));
        assert!(open(b"master").is_ok());
    }

    /// Versuche an einem fremden Backup zählen nicht am Tresor. Sie dürfen deshalb nicht verraten, ob das
    /// Passwort zum Tresor passt.
    #[test]
    fn foreign_backup_does_not_confirm_the_password_of_the_vault() {
        let (files, _) = two_saves("r_oracle");
        let other = temp_files("r_oracle_other");
        drop(Session::create(&other, b"anderes", &fast()).unwrap());
        for master in [&b"master"[..], b"falsch"] {
            assert!(matches!(Backup::open(&files, &other.vault, master, b"482915"), Err(AegisError::Crypto)));
        }
    }

    #[test]
    fn change_master_removes_the_replaced_file() {
        let (files, old) = two_saves("r_change");
        let source = files.vault.with_file_name("kopie.aegis");
        fs::write(&source, old).unwrap();
        let mut s = Backup::open(&files, &source, b"master", b"482915").unwrap().restore().unwrap();
        assert!(replaced_path(&files.vault).exists());
        assert_eq!(s.change_master(b"master", b"neues-passwort", &fast()).unwrap(), MasterChange::Complete);
        assert!(!replaced_path(&files.vault).exists());
    }

    #[test]
    fn guesses_at_copies_of_the_vault_are_recognised() {
        let (files, old) = two_saves("r_shared");
        let source = files.vault.with_file_name("kopie.aegis");
        fs::write(&source, old).unwrap();
        assert!(shares_password(&files, &source));
        fs::write(&files.vault, b"kaputt").unwrap();
        assert!(shares_password(&files, &source), "die Sicherung zählt auch");
        let other = temp_files("r_shared_other");
        drop(Session::create(&other, b"master", &fast()).unwrap());
        assert!(!shares_password(&files, &other.vault));
        assert!(!shares_password(&files, Path::new("gibt-es-nicht")));
        assert!(!shares_password(&files, &files.vault), "keine Tresordatei");
    }

    /// v0.3.6 liest die neuen Dateien weiter: gleiches Format, zusätzliche Felder werden überlesen.
    #[test]
    fn file_format_stays_readable_for_older_versions() {
        #[derive(serde::Deserialize)]
        struct OldEntry {
            title: String,
        }
        #[derive(serde::Deserialize)]
        struct OldVault {
            entries: Vec<OldEntry>,
            pin: Option<String>,
        }
        let (files, _) = two_saves("f_compat");
        let mut session = open(&files, b"master").unwrap();
        let mut vault = session.vault().clone();
        vault.entries[0].favorite = true;
        session.commit(vault).unwrap();
        drop(session);
        assert!(open(&files, b"master").unwrap().vault().entries[0].favorite);
        let data = fs::read(&files.vault).unwrap();
        assert_eq!(&data[..5], b"AEGS\x01");
        let l = plain(&files.vault, b"master");
        let json = crypto::open(&l.key, &l.header.nonce, &data[..57], &data[57..]).unwrap();
        let old: OldVault = serde_json::from_slice(&json).unwrap();
        assert_eq!((old.entries[0].title.as_str(), old.pin.as_deref()), ("B", Some("482915")));
    }
}
