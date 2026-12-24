//! Zusatznummer: Ein- und Ausschalten, Wechsel, Öffnen, Wiederherstellen und Abstürze dazwischen.

use super::{
    key_store::KeyState::{Active, Switching},
    *,
};
use crate::{
    storage::{
        backup_path, replaced_path,
        tests::{crash_while_saving, temp_files},
    },
    vault::Entry,
};

const MASTER: &[u8] = b"master";
const PIN: &[u8] = b"482915";

fn fast() -> KdfParams {
    KdfParams { m_cost: 8, t_cost: 1, p_cost: 1 }
}

fn vault(title: &str) -> Vault {
    let mut entry = Entry::default();
    entry.title = title.into();
    Vault { entries: vec![entry], pin: Some("482915".into()), stamp: None }
}

/// Tresor ohne Zusatznummer mit dem Eintrag B, in der Sicherung steht A.
fn plain(name: &str) -> (VaultFiles, Session) {
    let files = temp_files(name);
    let mut s = Session::create(&files, MASTER, &fast()).unwrap();
    s.commit(vault("A")).unwrap();
    s.commit(vault("B")).unwrap();
    (files, s)
}

/// Schaltet ein oder wechselt und gibt den Notfallcode zurück.
fn turn_on(s: &mut Session) -> String {
    let switch = s.extra_key_job().turn_on(MASTER, &fast()).unwrap();
    let code = switch.code().unwrap().to_string();
    assert_eq!(s.switch_extra_key(&switch, &code).unwrap(), MasterChange::Complete);
    code
}

fn turn_off(s: &mut Session) {
    let switch = s.extra_key_job().turn_off(MASTER, &fast()).unwrap();
    assert!(switch.code().is_none());
    assert_eq!(s.switch_extra_key(&switch, "").unwrap(), MasterChange::Complete);
}

/// Tresor mit Zusatznummer, geschlossen, samt Notfallcode.
fn protected(name: &str) -> (VaultFiles, String) {
    let (files, mut s) = plain(name);
    let code = turn_on(&mut s);
    (files, code)
}

fn ready(opened: Result<Opened, AegisError>) -> Session {
    match opened.unwrap() {
        Opened::Ready(s) => s,
        Opened::Unknown(_) => panic!("Stand unbekannt"),
    }
}

fn title(s: &Session) -> &str {
    &s.vault().entries[0].title
}

fn stored(files: &VaultFiles) -> Vec<(String, KeyState)> {
    key_store::load(&files.key).iter().map(|s| (s.key.tag().start(), s.state)).collect()
}

fn version(path: &Path) -> u8 {
    fs::read(path).unwrap()[4]
}

fn key(code: &str) -> ExtraKey {
    ExtraKey::from_code(code).unwrap()
}

#[test]
fn switched_on_vault_opens_with_the_password_alone_on_this_pc() {
    let (files, mut s) = plain("x_on");
    assert_eq!((s.extra_key_start(), stored(&files).len()), (None, 0));
    let code = turn_on(&mut s);
    assert_eq!(s.extra_key_start().as_deref(), Some(&code[..4]));
    assert!(s.is_extra_key_stored() && s.is_remembered());
    assert_eq!(stored(&files), [(code[..4].to_string(), Active)]);
    s.commit(vault("C")).unwrap(); // Speichern geht mit dem neuen Schlüssel weiter
    drop(s);
    assert_eq!(version(&files.vault), 2);
    let s = ready(Session::open(&files, MASTER));
    assert_eq!(title(&s), "C");
    assert!(matches!(Session::open(&files, b"falsch"), Err(AegisError::Crypto)));
}

/// Der eigentliche Zweck: Eine kopierte Datei nützt auch mit dem Master-Passwort nichts.
#[test]
fn copy_does_not_open_with_the_password_alone() {
    let (files, code) = protected("x_copy");
    let thief = temp_files("x_copy_thief");
    fs::copy(&files.vault, &thief.vault).unwrap();
    let missing = Session::open(&thief, MASTER);
    assert!(matches!(missing, Err(AegisError::ExtraKeyMissing { start }) if start == code[..4]));
    // Auch nicht, wenn jemand den Schlüssel ohne Nummer ableitet, als gäbe es sie nicht.
    let without = Loaded::read(&thief.vault, |h| crypto::derive_key(MASTER, None, &h.salt, &h.params));
    assert!(matches!(without, Err(AegisError::Crypto)));
    // Oder mit einer anderen Nummer unter derselben Kennung.
    let guess = ExtraKey::from_parts(key(&code).tag(), &[0; 16]);
    assert!(matches!(Session::open_with_code(&thief, MASTER, Some(&guess)), Err(AegisError::Crypto)));
}

#[test]
fn no_copy_without_the_number_stays_behind() {
    let (files, mut s) = plain("x_copies");
    fs::copy(&files.vault, replaced_path(&files.vault)).unwrap();
    turn_on(&mut s);
    assert_eq!(version(&backup_path(&files.vault)), 2);
    assert!(!replaced_path(&files.vault).exists());
}

#[test]
fn copy_that_cannot_be_removed_is_reported() {
    let (files, mut s) = plain("x_stuck");
    fs::remove_file(backup_path(&files.vault)).unwrap();
    fs::create_dir(backup_path(&files.vault)).unwrap();
    let switch = s.extra_key_job().turn_on(MASTER, &fast()).unwrap();
    let outcome = s.switch_extra_key(&switch, switch.code().unwrap()).unwrap();
    assert_eq!(outcome, MasterChange::BackupNotRemoved(backup_path(&files.vault)));
    assert!(matches!(stored(&files)[..], [(_, Active)]));
}

#[test]
fn code_must_be_typed_completely_before_anything_changes() {
    let (files, mut s) = plain("x_typed");
    let before = (fs::read(&files.vault).unwrap(), fs::read(&files.state).unwrap());
    let switch = s.extra_key_job().turn_on(MASTER, &fast()).unwrap();
    let other = s.extra_key_job().turn_on(MASTER, &fast()).unwrap();
    let code = switch.code().unwrap();
    for typed in ["", &code[..4], &code[..31], other.code().unwrap()] {
        assert!(matches!(s.switch_extra_key(&switch, typed), Err(AegisError::CodeTypo)));
    }
    assert_eq!((fs::read(&files.vault).unwrap(), fs::read(&files.state).unwrap()), before);
    assert!(!files.key.exists() && s.extra_key_start().is_none());
    let grouped: Vec<String> = code.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).to_lowercase()).collect();
    assert!(s.switch_extra_key(&switch, &grouped.join(" ")).is_ok());
}

#[test]
fn every_change_needs_the_master_password() {
    let (files, _) = protected("x_auth");
    let s = ready(Session::open(&files, MASTER));
    let wrong = |e: Option<AegisError>| matches!(e, Some(AegisError::WrongPassword));
    assert!(wrong(s.extra_key_job().turn_on(b"falsch", &fast()).err()));
    assert!(wrong(s.extra_key_job().turn_off(b"falsch", &fast()).err()));
    assert!(wrong(s.extra_key_job().show_code(b"falsch", PIN).err()));
}

#[test]
fn code_is_shown_again_with_password_and_pin() {
    let (files, code) = protected("x_show");
    let s = ready(Session::open(&files, MASTER));
    assert!(matches!(s.extra_key_job().show_code(MASTER, b""), Err(AegisError::PinMissing)));
    assert!(matches!(s.extra_key_job().show_code(MASTER, b"111111"), Err(AegisError::WrongPin)));
    assert_eq!(s.extra_key_job().show_code(MASTER, PIN).unwrap().as_str(), code);
}

#[test]
fn renewed_number_replaces_the_old_one_everywhere() {
    let (files, old_code) = protected("x_renew");
    let old_file = fs::read(&files.vault).unwrap();
    let mut s = ready(Session::open(&files, MASTER));
    let new_code = turn_on(&mut s);
    drop(s);
    assert_ne!(old_code[..4], new_code[..4], "die Kennung unterscheidet die Zettel");
    assert_eq!(stored(&files), [(new_code[..4].to_string(), Active)]);
    assert_eq!(title(&ready(Session::open(&files, MASTER))), "B");
    for path in [files.vault.clone(), backup_path(&files.vault)] {
        assert_eq!(read_header(&path).unwrap().tag.unwrap().start(), new_code[..4]);
    }
    // Eine alte Kopie braucht den alten Code; der neue passt nicht.
    let copy = files.vault.with_file_name("kopie.aegis");
    fs::write(&copy, old_file).unwrap();
    let open = |code: Option<&str>| Backup::open_with_code(&files, &copy, MASTER, PIN, code.map(key).as_ref()).err();
    assert!(matches!(open(None), Some(AegisError::ExtraKeyMissing { start }) if start == old_code[..4]));
    assert!(matches!(open(Some(&new_code)), Some(AegisError::OtherCode { start }) if start == old_code[..4]));
    assert!(open(Some(&old_code)).is_none());
}

#[test]
fn switched_off_vault_is_a_plain_vault_again() {
    let (files, _) = protected("x_off");
    let mut s = ready(Session::open(&files, MASTER));
    turn_off(&mut s);
    assert_eq!(s.extra_key_start(), None);
    drop(s);
    assert!(!files.key.exists(), "die Nummer ist gelöscht");
    assert_eq!((version(&files.vault), version(&backup_path(&files.vault))), (1, 1));
    assert_eq!(title(&ready(Session::open(&files, MASTER))), "B");
}

/// Eine Vorbereitung gilt nur einmal. Auch ohne diese Sperre bekäme jede Datei eine eigene Nonce, etwa bei
/// einem zweiten Versuch nach einem Schreibfehler.
#[test]
fn switching_twice_with_one_preparation_never_reuses_a_nonce() {
    let (files, mut s) = plain("x_nonce");
    let mut switch = s.extra_key_job().turn_on(MASTER, &fast()).unwrap();
    let code = switch.code().unwrap().to_string();
    let _ = s.switch_extra_key(&switch, &code).unwrap();
    let first = read_header(&files.vault).unwrap().nonce;
    assert!(matches!(s.switch_extra_key(&switch, &code), Err(AegisError::WrongPassword)));
    assert_eq!(read_header(&files.vault).unwrap().nonce, first, "nichts geschrieben");

    switch.replaces = s.header.salt;
    let _ = s.switch_extra_key(&switch, &code).unwrap();
    assert_ne!(read_header(&files.vault).unwrap().nonce, first);
}

#[test]
fn master_password_changes_keep_the_number() {
    let (files, code) = protected("x_master");
    let mut s = ready(Session::open(&files, MASTER));
    assert!(matches!(s.change_master(b"falsch", b"neu", &fast()), Err(AegisError::WrongPassword)));
    assert_eq!(s.change_master(MASTER, b"neues-passwort", &fast()).unwrap(), MasterChange::Complete);
    s.check_master(b"neues-passwort").unwrap();
    drop(s);
    assert!(matches!(Session::open(&files, MASTER), Err(AegisError::Crypto)));
    let s = ready(Session::open(&files, b"neues-passwort"));
    assert_eq!(s.extra_key_start().as_deref(), Some(&code[..4]), "der Notfallcode bleibt derselbe");
}

#[test]
fn pin_unlock_works_with_the_number_and_without_its_file() {
    let (files, _) = protected("x_pin");
    let s = ready(Session::open(&files, MASTER));
    let lock = s.pin_key().wrap(PIN, &fast()).unwrap();
    drop(s);
    assert_eq!(title(&lock.unlock(PIN).unwrap()), "B");
    fs::remove_file(&files.key).unwrap();
    let s = lock.unlock(PIN).unwrap();
    assert!(!s.is_extra_key_stored());
    assert!(matches!(s.check_master(MASTER), Err(AegisError::ExtraKeyMissing { .. })));
}

/// Fehlt die Nummer oder ist ihre Datei kaputt (z. B. nach einem Zurücksetzen des Windows-Passworts), ist
/// das nie ein falsches Master-Passwort: Sonst könnte das Löschen nach 5 Fehlversuchen zuschlagen.
#[test]
fn lost_number_asks_for_the_code_and_is_stored_again() {
    let (files, code) = protected("x_lost");
    for broken in [false, true] {
        if broken {
            fs::write(&files.key, "kaputt").unwrap();
        } else {
            fs::remove_file(&files.key).unwrap();
        }
        assert_eq!(missing_extra_key(&files, &files.vault).as_deref(), Some(&code[..4]));
        for master in [MASTER, b"falsch"] {
            assert!(matches!(Session::open(&files, master), Err(AegisError::ExtraKeyMissing { .. })));
        }
        let other = ExtraKey::random().unwrap();
        let refused = Session::open_with_code(&files, b"falsch", Some(&other));
        assert!(matches!(refused, Err(AegisError::OtherCode { start }) if start == code[..4]));
        // Der richtige Code mit falschem Passwort ist ein Fehlversuch und speichert die Nummer nicht.
        let wrong = Session::open_with_code(&files, b"falsch", Some(&key(&code)));
        assert!(matches!(wrong, Err(AegisError::Crypto)) && stored(&files).is_empty());
        let s = ready(Session::open_with_code(&files, MASTER, Some(&key(&code))));
        assert!(s.is_extra_key_stored() && s.typed.is_none());
        assert_eq!(missing_extra_key(&files, &files.vault), None);
        drop(ready(Session::open(&files, MASTER)));
    }
}

#[test]
fn vault_opens_even_if_the_number_cannot_be_stored() {
    let (files, code) = protected("x_nostore");
    fs::remove_file(&files.key).unwrap();
    fs::create_dir(&files.key).unwrap();
    let s = ready(Session::open_with_code(&files, MASTER, Some(&key(&code))));
    assert!(!s.is_extra_key_stored());
    // Ohne sicheren Platz für die neue Nummer wird nichts umgestellt.
    let before = fs::read(&files.vault).unwrap();
    assert!(matches!(s.extra_key_job().turn_on(MASTER, &fast()), Err(AegisError::ExtraKeyMissing { .. })));
    drop(s);
    let (files, mut s) = plain("x_nostore_on");
    fs::create_dir(&files.key).unwrap();
    let plain = fs::read(&files.vault).unwrap();
    let switch = s.extra_key_job().turn_on(MASTER, &fast()).unwrap();
    assert!(s.switch_extra_key(&switch, switch.code().unwrap()).is_err());
    assert_eq!(fs::read(&files.vault).unwrap(), plain);
    s.commit(vault("C")).unwrap();
    assert_eq!(version(&files.vault), 1);
    assert_eq!(before[4], 2);
}

#[test]
fn new_pc_needs_password_pin_and_code() {
    let (old_pc, code) = protected("x_pc_old");
    let new_pc = temp_files("x_pc_new");
    let open = |pin: &[u8], code: Option<&ExtraKey>| Backup::open_with_code(&new_pc, &old_pc.vault, MASTER, pin, code);
    assert_eq!(missing_extra_key(&new_pc, &old_pc.vault).as_deref(), Some(&code[..4]));
    assert!(matches!(open(PIN, None).err(), Some(AegisError::ExtraKeyMissing { .. })));
    let number = key(&code);
    assert!(matches!(open(b"", Some(&number)).err(), Some(AegisError::PinMissing)));
    assert!(matches!(open(b"111111", Some(&number)).err(), Some(AegisError::WrongPin)));
    let checked = open(PIN, Some(&number)).unwrap();
    assert!(!new_pc.key.exists(), "Prüfen speichert nichts");
    let s = checked.restore().unwrap();
    assert!(s.is_extra_key_stored() && s.typed.is_none());
    drop(s);
    assert_eq!(title(&ready(Session::open(&new_pc, MASTER))), "B");
    assert_eq!(stored(&new_pc), [(code[..4].to_string(), Active)]);
}

/// Von Hand kopierter Tresorordner: erst der Code, dann die Rückfrage zum Stand, dann ist die Nummer da.
#[test]
fn hand_copied_vault_stores_the_number_after_the_confirmation() {
    let (old_pc, code) = protected("x_hand_old");
    let new_pc = temp_files("x_hand_new");
    fs::copy(&old_pc.vault, &new_pc.vault).unwrap();
    let opened = Session::open_with_code(&new_pc, MASTER, Some(&key(&code))).unwrap();
    let Opened::Unknown(unknown) = opened else { panic!("ohne Rückfrage") };
    assert!(stored(&new_pc).is_empty());
    assert!(unknown.confirm(PIN).unwrap().is_extra_key_stored());
    drop(ready(Session::open(&new_pc, MASTER)));
}

/// Sonst ließe sich der Schutz mit einer Datei aus der Zeit davor umgehen, auch ohne gemerkten Stand.
#[test]
fn file_without_number_is_refused_but_can_be_restored() {
    let (files, mut s) = plain("x_down");
    let old = fs::read(&files.vault).unwrap();
    let code = turn_on(&mut s);
    drop(s);
    let protected_file = fs::read(&files.vault).unwrap();
    fs::remove_file(&files.state).unwrap();
    fs::write(&files.vault, &old).unwrap();
    assert!(matches!(Session::open(&files, MASTER), Err(AegisError::ExtraKeyExpected)));
    assert_eq!(stored(&files), [(code[..4].to_string(), Active)], "die Nummer bleibt");

    let copy = files.vault.with_file_name("kopie.aegis");
    fs::write(&copy, &old).unwrap();
    fs::write(&files.vault, protected_file).unwrap();
    let s = Backup::open(&files, &copy, MASTER, PIN).unwrap().restore().unwrap();
    assert_eq!(s.extra_key_start().as_deref(), Some(&code[..4]), "die Wiederherstellung schreibt mit Nummer");
    drop(s);
    assert_eq!(version(&files.vault), 2);
    assert_eq!(title(&ready(Session::open(&files, MASTER))), "B");
    assert_eq!(fs::read(&copy).unwrap(), old);
}

#[test]
fn backup_with_a_former_number_is_restored_with_the_current_one() {
    let (files, old_code) = protected("x_former");
    let copy = files.vault.with_file_name("kopie.aegis");
    fs::copy(&files.vault, &copy).unwrap();
    let mut s = ready(Session::open(&files, MASTER));
    s.commit(vault("C")).unwrap();
    let new_code = turn_on(&mut s);
    drop(s);
    let backup = Backup::open_with_code(&files, &copy, MASTER, PIN, Some(&key(&old_code))).unwrap();
    drop(backup.restore().unwrap());
    let s = ready(Session::open(&files, MASTER));
    assert_eq!((title(&s), s.extra_key_start().as_deref()), ("B", Some(&new_code[..4])));
    assert_eq!(stored(&files), [(new_code[..4].to_string(), Active)]);
}

#[test]
fn plain_backup_stays_plain_on_a_pc_without_number() {
    let (old_pc, s) = plain("x_plain_old");
    drop(s);
    let new_pc = temp_files("x_plain_new");
    let s = Backup::open(&new_pc, &old_pc.vault, MASTER, PIN).unwrap().restore().unwrap();
    assert_eq!(s.extra_key_start(), None);
    assert!(!new_pc.key.exists());
}

#[test]
fn new_vault_after_a_deleted_one_ignores_the_old_number() {
    let (files, _) = protected("x_new");
    fs::remove_file(&files.vault).unwrap();
    fs::remove_file(&files.state).unwrap();
    drop(Session::create(&files, b"anderes", &fast()).unwrap());
    assert!(!files.key.exists());
    drop(ready(Session::open(&files, b"anderes")));
}

#[test]
fn existing_vault_keeps_its_number_when_creating_fails() {
    let (files, code) = protected("x_exists");
    assert!(matches!(Session::create(&files, b"anderes", &fast()), Err(AegisError::AlreadyExists)));
    assert_eq!(stored(&files), [(code[..4].to_string(), Active)]);
}

#[test]
fn right_password_on_damaged_file_is_still_reported_as_damage() {
    let (files, _) = protected("x_damaged");
    let mut data = fs::read(&files.vault).unwrap();
    data[20] ^= 1; // Salz
    fs::write(&files.vault, data).unwrap();
    assert!(matches!(Session::open(&files, MASTER), Err(AegisError::Damaged)));
    assert!(matches!(Session::open(&files, b"falsch"), Err(AegisError::Crypto)));
}

/// Der ganze Kopf ist mitgeschützt, auch Version und Kennung.
#[test]
fn changed_header_never_opens() {
    let (files, code) = protected("x_header");
    let good = fs::read(&files.vault).unwrap();
    let number = key(&code);
    for at in 0..60 {
        for bit in [1, 0x80] {
            let mut data = good.clone();
            data[at] ^= bit;
            let path = files.vault.with_file_name("geaendert.aegis");
            fs::write(&path, data).unwrap();
            // Parameter außerhalb der Grenzen fallen schon vorher auf; riesige innerhalb wären nur langsam.
            if (5..17).contains(&at) {
                let checked =
                    Loaded::read(&path, |h| crypto::derive_key(MASTER, Some(number.number()), &h.salt, &fast()));
                assert!(checked.is_err(), "Byte {at}");
                continue;
            }
            let numbers = Numbers { files: &files, typed: Some(&number) };
            assert!(Loaded::with_master(&path, MASTER, numbers).is_err(), "Byte {at}");
        }
    }
}

/// Die Dateien, wie sie nach einem Absturz an jeder Stelle eines Wechsels liegen können.
struct Crash {
    files: VaultFiles,
    before: [Option<Vec<u8>>; 4],
    after: [Option<Vec<u8>>; 4],
    during: Vec<Stored>,
}

impl Crash {
    fn paths(files: &VaultFiles) -> [PathBuf; 4] {
        [files.vault.clone(), files.state.clone(), backup_path(&files.vault), replaced_path(&files.vault)]
    }

    fn read(files: &VaultFiles) -> [Option<Vec<u8>>; 4] {
        Self::paths(files).map(|path| fs::read(path).ok())
    }

    /// `change` ist der Wechsel; `during` steht dabei in `vault-key.dat`.
    fn new(files: &VaultFiles, change: impl FnOnce()) -> Crash {
        fs::copy(&files.vault, replaced_path(&files.vault)).unwrap(); // von einer Wiederherstellung davor
        let (before, old) = (Self::read(files), key_store::load(&files.key));
        change();
        let (after, new) = (Self::read(files), key_store::load(&files.key));
        let tag = Header::parse(before[0].as_ref().unwrap()).unwrap().tag;
        let during = numbers_while_switching(&old, tag, new.first().map(|s| &s.key));
        Crash { files: files.clone(), before, after, during }
    }

    /// Reihenfolge des Schreibens: Tresor, Stand, `.bak`, `.old`. `done` davon sind schon geschrieben.
    fn after_step(&self, done: usize) {
        key_store::save(&self.files.key, &self.during).unwrap();
        for (i, path) in Self::paths(&self.files).iter().enumerate() {
            match if i < done { &self.after[i] } else { &self.before[i] } {
                Some(data) => fs::write(path, data).unwrap(),
                None => drop(fs::remove_file(path)),
            }
        }
    }

    /// Öffnet nach jedem möglichen Absturz ganz normal und prüft, dass danach alles aufgeräumt ist.
    fn check(&self) {
        for done in 0..=4 {
            self.after_step(done);
            let expected = if done == 0 { &self.before[0] } else { &self.after[0] };
            let tag = Header::parse(expected.as_ref().unwrap()).unwrap().tag;
            let s = ready(Session::open(&self.files, MASTER));
            assert_eq!((title(&s), s.header.tag), ("B", tag), "Schritt {done}");
            drop(s);
            let wanted: Vec<_> = tag.iter().map(|tag| (tag.start(), Active)).collect();
            assert_eq!(stored(&self.files), wanted, "Schritt {done}");
            for copy in [backup_path(&self.files.vault), replaced_path(&self.files.vault)] {
                if let Some(header) = read_header(&copy) {
                    assert_eq!(header.tag, tag, "Schritt {done}: {}", copy.display());
                }
            }
            assert!(backup_path(&self.files.vault).exists(), "Schritt {done}");
            drop(ready(Session::open(&self.files, MASTER)));
        }
    }
}

#[test]
fn crash_while_switching_on_locks_nobody_out() {
    let (files, mut s) = plain("c_on");
    Crash::new(&files, || _ = turn_on(&mut s)).check();
}

#[test]
fn crash_while_renewing_locks_nobody_out() {
    let (files, _) = protected("c_renew");
    let mut s = ready(Session::open(&files, MASTER));
    Crash::new(&files, || _ = turn_on(&mut s)).check();
}

#[test]
fn crash_while_switching_off_locks_nobody_out() {
    let (files, _) = protected("c_off");
    let mut s = ready(Session::open(&files, MASTER));
    Crash::new(&files, || turn_off(&mut s)).check();
}

/// Absturz beim Wiederherstellen auf einem neuen PC: Die Nummer ist schon da, bevor die Datei sie braucht.
#[test]
fn crash_while_restoring_with_a_code_locks_nobody_out() {
    let (old_pc, code) = protected("c_restore_old");
    let (new_pc, s) = plain("c_restore_new");
    drop(s);
    key_store::save(&new_pc.key, &[Stored::new(&key(&code), Switching)]).unwrap();
    assert_eq!(title(&ready(Session::open(&new_pc, MASTER))), "B", "vor dem Schreiben gilt noch der bisherige Tresor");
    assert!(stored(&new_pc).is_empty());
    key_store::save(&new_pc.key, &[Stored::new(&key(&code), Switching)]).unwrap();
    fs::copy(&old_pc.vault, &new_pc.vault).unwrap();
    fs::copy(&old_pc.state, &new_pc.state).unwrap();
    drop(ready(Session::open(&new_pc, MASTER)));
    assert_eq!(stored(&new_pc), [(code[..4].to_string(), Active)]);
}

/// Lässt sich der Tresor nicht schreiben, bleibt alles beim Alten.
#[test]
fn failed_write_rolls_everything_back() {
    let mut files = temp_files("x_fail");
    let mut s = Session::create(&files, MASTER, &fast()).unwrap();
    // So lang, dass die Datei selbst noch geht, der längere Name der Temp-Datei daneben aber nicht.
    let long = files.vault.with_file_name("v".repeat(240));
    fs::rename(&files.vault, &long).unwrap();
    files.vault = long;
    s.files = files.clone();
    let before = fs::read(&files.vault).unwrap();
    let switch = s.extra_key_job().turn_on(MASTER, &fast()).unwrap();
    assert!(matches!(s.switch_extra_key(&switch, switch.code().unwrap()), Err(AegisError::Io(_))));
    assert_eq!(fs::read(&files.vault).unwrap(), before);
    assert!(!files.key.exists() && s.extra_key_start().is_none());
    drop(s);
    drop(ready(Session::open(&files, MASTER)));
}

/// Sonst käme mit dem vorbereiteten Schlüssel das alte Master-Passwort zurück, ohne dass es jemand merkt.
#[test]
fn switch_prepared_before_a_new_master_password_is_refused() {
    let (files, mut s) = plain("x_stale");
    let switch = s.extra_key_job().turn_on(MASTER, &fast()).unwrap();
    assert_eq!(s.change_master(MASTER, b"neues Passwort", &fast()).unwrap(), MasterChange::Complete);
    let result = s.switch_extra_key(&switch, switch.code().unwrap());
    assert!(matches!(result, Err(AegisError::WrongPassword)));
    assert!(!files.key.exists() && s.extra_key_start().is_none());
    drop(s);
    drop(ready(Session::open(&files, b"neues Passwort")));
}

#[test]
fn guesses_at_copies_with_the_number_count_for_the_vault() {
    let (files, _) = protected("x_shared");
    let copy = files.vault.with_file_name("kopie.aegis");
    fs::copy(&files.vault, &copy).unwrap();
    assert!(shares_password(&files, &copy));
}

/// Sonst bliebe nach einem Absturz eine Kopie liegen, die allein mit dem Master-Passwort aufgeht.
#[test]
fn copy_that_cannot_be_replaced_after_a_crash_is_removed() {
    let mut files = temp_files("x_foreign");
    let mut s = Session::create(&files, MASTER, &fast()).unwrap();
    // So lang, dass der Tresor sich noch schreiben lässt, der längere Name der Temp-Datei für `.bak` aber nicht.
    // Angelegt wird er vorher: Das geht unter Windows nur mit höchstens 260 Zeichen im ganzen Pfad.
    let long = files.vault.with_file_name("v".repeat(231));
    fs::rename(&files.vault, &long).unwrap();
    files.vault = long;
    s.files = files.clone();
    s.commit(vault("A")).unwrap();
    let plain = fs::read(&files.vault).unwrap();
    let code = turn_on(&mut s);
    drop(s);
    let backup = backup_path(&files.vault);
    fs::write(&backup, plain).unwrap();
    key_store::save(&files.key, &[Stored::new(&key(&code), Switching)]).unwrap();
    drop(ready(Session::open(&files, MASTER)));
    assert!(!backup.exists(), "Sicherung ohne Zusatznummer liegt noch da");
    assert_eq!(stored(&files), [(code[..4].to_string(), Active)]);
}

/// Ohne Notfallcode ist ein Backup ohne Nummer der einzige Weg zurück. Dass sie danach aus ist, muss der
/// Nutzer aber vorher wissen.
#[test]
fn backup_says_when_the_number_is_lost_by_restoring() {
    let (files, mut s) = plain("x_lose");
    let copy = files.vault.with_file_name("kopie.aegis");
    fs::copy(&files.vault, &copy).unwrap();
    assert!(!Backup::open(&files, &copy, MASTER, PIN).unwrap().turns_extra_key_off(), "der Tresor hat keine");
    turn_on(&mut s);
    drop(s);
    assert!(!Backup::open(&files, &copy, MASTER, PIN).unwrap().turns_extra_key_off(), "die Nummer bleibt");
    fs::write(&files.key, "kaputt").unwrap();
    let backup = Backup::open(&files, &copy, MASTER, PIN).unwrap();
    assert!(backup.turns_extra_key_off());
    assert_eq!(backup.restore().unwrap().extra_key_start(), None);
}

/// Der PC ging früher einmal beim Speichern aus. Die Hilfsdateien von damals öffnen sich noch ohne die neue
/// Nummer oder enthalten die alte.
#[test]
fn every_switch_removes_files_left_by_a_crash() {
    let (files, mut s) = plain("x_left");
    for step in 0..3 {
        let data = fs::read(&files.vault).unwrap();
        let mut left = vec![
            crash_while_saving(&files.vault, &data),
            crash_while_saving(&backup_path(&files.vault), &data),
            crash_while_saving(&files.key, b"halb"),
        ];
        if let Ok(numbers) = fs::read(&files.key) {
            left.push(crash_while_saving(&files.key, &numbers));
        }
        match step {
            0 | 1 => drop(turn_on(&mut s)),
            _ => turn_off(&mut s),
        }
        assert!(left.iter().all(|path| !path.exists()), "Schritt {step}");
    }
}

#[test]
fn copy_left_by_a_crash_is_reported_after_a_switch() {
    let (files, mut s) = plain("x_stuck");
    let stuck = files.vault.with_file_name("vault.aegis.0011223344556677.tmp");
    fs::create_dir(&stuck).unwrap(); // lässt sich nicht als Datei löschen
    let switch = s.extra_key_job().turn_on(MASTER, &fast()).unwrap();
    let outcome = s.switch_extra_key(&switch, switch.code().unwrap()).unwrap();
    assert_eq!(outcome, MasterChange::BackupNotRemoved(stuck));
    assert_eq!(version(&files.vault), 2);
}

/// Hilfsdateien von `vault-key.dat` verschwinden beim Öffnen, aber erst, wenn die Nummer sicher gespeichert
/// ist: Bis dahin könnten sie die letzte Kopie sein.
#[test]
fn opening_removes_old_numbers_only_when_the_right_one_is_stored() {
    let (files, code) = protected("x_left_open");
    let numbers = fs::read(&files.key).unwrap();
    let lock = ready(Session::open(&files, MASTER)).pin_key().wrap(PIN, &fast()).unwrap();
    let left = crash_while_saving(&files.key, &numbers);
    fs::remove_file(&files.key).unwrap();
    drop(lock.unlock(PIN).unwrap());
    assert!(left.exists(), "die Nummer ist sonst nirgends");
    drop(ready(Session::open_with_code(&files, MASTER, Some(&key(&code)))));
    assert!(!left.exists() && files.key.exists());
    let left = crash_while_saving(&files.key, &numbers);
    drop(ready(Session::open(&files, MASTER)));
    assert!(!left.exists());
}

/// Wie ohne Zusatznummer: Das richtige Passwort an einem beschädigten Backup ist kein Fehlversuch.
#[test]
fn right_password_on_a_damaged_backup_is_no_wrong_guess() {
    let (files, code) = protected("x_bak_damaged");
    let copy = files.vault.with_file_name("kopie.aegis");
    let mut data = fs::read(&files.vault).unwrap();
    *data.last_mut().unwrap() ^= 1;
    fs::write(&copy, data).unwrap();
    let open = |master: &[u8], code: Option<&ExtraKey>| {
        Backup::open_with_code(&files, &copy, master, PIN, code).map(drop).unwrap_err()
    };
    assert!(matches!(open(MASTER, None), AegisError::BackupDamaged));
    assert!(matches!(open(b"falsch", None), AegisError::Crypto));
    // Auch wenn nur der eingetippte Notfallcode die Nummer liefert.
    fs::remove_file(&files.key).unwrap();
    assert!(matches!(open(MASTER, Some(&key(&code))), AegisError::BackupDamaged));
    assert!(matches!(open(b"falsch", Some(&key(&code))), AegisError::Crypto));
}
