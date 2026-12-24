use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

use crate::{crypto, error::AegisError, freshness::VaultFiles};

/// `vault.aegis` → `vault.aegis.bak`
pub(crate) fn backup_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".bak");
    PathBuf::from(name)
}

/// `vault.aegis` → `vault.aegis.old`: die Datei, die eine Wiederherstellung ersetzt hat.
pub(crate) fn replaced_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".old");
    PathBuf::from(name)
}

/// Die automatische Sicherung neben dem Tresor, falls es eine gibt.
pub fn automatic_backup(vault: &Path) -> Option<PathBuf> {
    Some(backup_path(vault)).filter(|p| p.is_file())
}

/// Schreibt `data` in eine neue Datei mit zufälligem Namen neben `path` und sichert sie auf Platte.
fn write_temp(path: &Path, data: &[u8]) -> Result<PathBuf, AegisError> {
    let tag: [u8; 8] = crypto::random_bytes()?;
    let hex: String = tag.iter().map(|b| format!("{b:02x}")).collect();
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".{hex}.tmp"));
    let tmp = PathBuf::from(name);

    let result = (|| -> io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(data)?;
        file.sync_all()
    })();
    match result {
        Ok(()) => Ok(tmp),
        Err(e) => {
            let _ = fs::remove_file(&tmp); // Aufräumen; der eigentliche Fehler geht an den Aufrufer
            Err(e.into())
        }
    }
}

/// Schreibt atomar: neue Temp-Datei, alte Datei als `.bak` sichern, dann Temp-Datei umbenennen.
/// Bei einem Absturz bleibt entweder die alte oder die neue Datei. Jeder Fehler bricht ab.
pub(crate) fn write_atomic(path: &Path, data: &[u8]) -> Result<(), AegisError> {
    write_with(path, data, Some(&backup_path(path)))
}

/// Wie `write_atomic`, aber ohne Backup der bisherigen Datei.
pub(crate) fn replace(path: &Path, data: &[u8]) -> Result<(), AegisError> {
    write_with(path, data, None)
}

/// Für die Wiederherstellung: legt die bisherige Datei unter [`replaced_path`] ab. Die automatische
/// Sicherung bleibt, wie sie ist; sie kann die letzte gute Kopie sein.
pub(crate) fn replace_restored(path: &Path, data: &[u8]) -> Result<(), AegisError> {
    write_with(path, data, Some(&replaced_path(path)))
}

fn write_with(path: &Path, data: &[u8], keep_as: Option<&Path>) -> Result<(), AegisError> {
    let tmp = write_temp(path, data)?;
    let result = (|| -> io::Result<()> {
        if let Some(keep_as) = keep_as.filter(|_| path.exists()) {
            fs::copy(path, keep_as)?;
        }
        fs::rename(&tmp, path) // unter Windows wird die Zieldatei ersetzt
    })();
    if let Err(e) = result {
        let _ = fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}

/// Legt `path` neu an. Existiert die Datei schon, bleibt sie unberührt (`AlreadyExists`).
/// Unter ihrem Namen erscheint sie erst, wenn sie vollständig auf der Platte ist.
pub(crate) fn create_new(path: &Path, data: &[u8]) -> Result<(), AegisError> {
    let tmp = write_temp(path, data)?;
    rename_new(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp); // Aufräumen; der eigentliche Fehler geht an den Aufrufer
        match e.kind() {
            io::ErrorKind::AlreadyExists => AegisError::AlreadyExists,
            _ => e.into(),
        }
    })
}

/// Benennt `from` in einem Schritt um, aber nur, wenn es `to` noch nicht gibt. `fs::rename` würde eine
/// vorhandene Datei ersetzen, und vorher nachzusehen ließe eine Lücke.
#[cfg(windows)]
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};

    let wide = |path: &Path| path.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (from, to) = (wide(from), wide(to));
    // SAFETY: Beide Zeiger zeigen auf nullterminierte Puffer, die den Aufruf überleben, und werden nur gelesen.
    // Ohne MOVEFILE_REPLACE_EXISTING schlägt der Aufruf fehl, wenn es das Ziel schon gibt.
    let ok = unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Nur für Tests außerhalb von Windows: Ein zweiter Name entsteht nur, wenn er noch frei ist.
#[cfg(not(windows))]
fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    fs::hard_link(from, to)?;
    fs::remove_file(from)
}

/// Macht den Tresor unbrauchbar und löscht ihn: Datei, Backup, ersetzte Datei, liegen gebliebene Temp-Dateien
/// und die Zusatznummer auf diesem PC.
/// Versucht immer alle Dateien und meldet danach den ersten Fehler. Kopien an anderen Orten bleiben,
/// und auf SSDs kann der Datenträger überschriebene Blöcke noch eine Weile behalten.
pub fn destroy_vault(files: &VaultFiles) -> Result<(), AegisError> {
    let (path, key) = (&files.vault, &files.key);
    let mut targets = vec![path.clone(), backup_path(path), replaced_path(path), key.clone()];
    let mut result = Ok(());
    for path in [path, key] {
        match temp_files(path) {
            Ok(files) => targets.extend(files),
            // Der Ordner für die Zusatznummer entsteht erst, wenn dort etwas gespeichert wird.
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => result = Err(e.into()),
        }
    }
    for file in targets {
        result = result.and(destroy_file(&file));
    }
    result
}

/// `vault.aegis.<hex>.tmp` neben `path`: Reste, falls das Speichern einmal abgebrochen wurde.
fn temp_files(path: &Path) -> io::Result<Vec<PathBuf>> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else { return Ok(Vec::new()) };
    let prefix = format!("{}.", name.to_string_lossy());
    let mut found = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(&prefix) && name.ends_with(".tmp") {
            found.push(entry.path());
        }
    }
    Ok(found)
}

/// Löscht Hilfsdateien, die ein Absturz beim Speichern von Tresor, Backup oder Zusatznummer hinterlassen hat.
/// Sie enthalten den ganzen Tresor, womöglich mit einem früheren Master-Passwort, oder eine frühere Nummer.
/// Erst aufrufen, wenn `path` selbst geöffnet oder geschrieben ist: Bis dahin können sie die letzte brauchbare
/// Kopie sein.
/// Der Fehler nennt die erste Datei, die liegen bleibt.
pub(crate) fn remove_temp_files(path: &Path) -> Result<(), PathBuf> {
    let Ok(files) = temp_files(path) else {
        return Err(path.with_file_name(format!("{}.*.tmp", path.file_name().unwrap_or_default().to_string_lossy())));
    };
    let mut result = Ok(());
    for file in files.into_iter().filter(|file| is_from_write_temp(path, file)) {
        result = result.and(if removed(&file) { Ok(()) } else { Err(file) });
    }
    result
}

/// Trägt `file` einen Namen, den [`write_temp`] für Tresor oder Backup vergibt? Andere Dateien neben dem
/// Tresor können dem Nutzer gehören oder gerade in Arbeit sein (Zähler für Fehlversuche).
fn is_from_write_temp(vault: &Path, file: &Path) -> bool {
    let tag_after = |path: &Path| {
        let name = file.file_name()?.to_str()?;
        name.strip_prefix(path.file_name()?.to_str()?)?.strip_prefix('.')?.strip_suffix(".tmp")
    };
    [vault, &backup_path(vault)]
        .into_iter()
        .filter_map(tag_after)
        .any(|tag| tag.len() == 16 && tag.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Löscht die Datei; `true`, wenn sie danach weg ist.
pub(crate) fn removed(path: &Path) -> bool {
    match fs::remove_file(path) {
        Ok(()) => true,
        Err(e) => e.kind() == io::ErrorKind::NotFound,
    }
}

/// Überschreibt die Datei mit Zufallswerten und löscht sie. Fehlt sie, ist nichts zu tun.
pub(crate) fn destroy_file(path: &Path) -> Result<(), AegisError> {
    let overwritten = overwrite(path);
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        // Gelöscht zählt auch dann, wenn das Überschreiben vorher nicht ging.
        Ok(()) => Ok(()),
        // Nicht löschbar, aber überschrieben: Der Inhalt ist trotzdem weg, die Datei bleibt aber liegen.
        Err(e) => overwritten.and(Err(e.into())),
    }
}

fn overwrite(path: &Path) -> Result<(), AegisError> {
    let mut file = OpenOptions::new().write(true).open(path)?;
    let mut left = file.metadata()?.len();
    while left > 0 {
        let block: [u8; 4096] = crypto::random_bytes()?;
        let n = left.min(block.len() as u64);
        file.write_all(&block[..n as usize])?;
        left -= n;
    }
    file.sync_all()?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Eigenes, leeres Verzeichnis je Test, damit parallele Läufe sich nicht stören.
    pub(crate) fn temp_dir(name: &str) -> PathBuf {
        let tag: [u8; 8] = crate::crypto::random_bytes().unwrap();
        let hex: String = tag.iter().map(|b| format!("{b:02x}")).collect();
        let dir = std::env::temp_dir().join(format!("aegis_{name}_{hex}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Tresor und gemerkter Stand in getrennten, leeren Ordnern.
    pub(crate) fn temp_files(name: &str) -> crate::VaultFiles {
        let state = temp_dir(&format!("{name}_state"));
        crate::VaultFiles {
            vault: temp_dir(name).join("vault.aegis"),
            state: state.join("vault-state.dat"),
            key: state.join("vault-key.dat"),
        }
    }

    /// Hinterlässt die Hilfsdatei, die nach einem Absturz mitten im Speichern liegen bleibt.
    pub(crate) fn crash_while_saving(path: &Path, data: &[u8]) -> PathBuf {
        write_temp(path, data).unwrap()
    }

    fn names_in(dir: &Path) -> Vec<String> {
        let names = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
        let mut names: Vec<_> = names.collect();
        names.sort();
        names
    }

    #[test]
    fn first_write_creates_no_backup() {
        let path = temp_dir("first").join("vault.aegis");
        write_atomic(&path, b"a").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"a");
        assert!(!backup_path(&path).exists());
    }

    #[test]
    fn second_write_keeps_previous_as_backup() {
        let path = temp_dir("second").join("vault.aegis");
        write_atomic(&path, b"a").unwrap();
        write_atomic(&path, b"b").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"b");
        assert_eq!(std::fs::read(backup_path(&path)).unwrap(), b"a");
        assert_eq!(backup_path(&path).file_name().unwrap(), "vault.aegis.bak");
    }

    #[test]
    fn no_tmp_files_left_behind() {
        let dir = temp_dir("notmp");
        let path = dir.join("vault.aegis");
        write_atomic(&path, b"a").unwrap();
        write_atomic(&path, b"b").unwrap();
        let leftovers = std::fs::read_dir(&dir)
            .unwrap()
            .filter(|e| e.as_ref().unwrap().path().extension().is_some_and(|x| x == "tmp"))
            .count();
        assert_eq!(leftovers, 0);
    }

    #[test]
    fn create_new_refuses_existing() {
        let path = temp_dir("createnew").join("vault.aegis");
        std::fs::write(&path, b"alt").unwrap();
        assert!(matches!(create_new(&path, b"neu"), Err(AegisError::AlreadyExists)));
        assert_eq!(std::fs::read(&path).unwrap(), b"alt");
        assert_eq!(names_in(path.parent().unwrap()), ["vault.aegis"]);
    }

    #[test]
    fn create_new_writes_fresh_file() {
        let path = temp_dir("createfresh").join("vault.aegis");
        create_new(&path, b"neu").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"neu");
        assert_eq!(names_in(path.parent().unwrap()), ["vault.aegis"]);
    }

    /// Wer die Datei sieht, sieht sie ganz. So bleibt auch dann keine halbe Datei, wenn der PC
    /// mittendrin ausgeht.
    #[test]
    fn create_new_never_shows_an_incomplete_file() {
        let path = temp_dir("complete").join("vault.aegis");
        let data = vec![7u8; 32 * 1024 * 1024];
        let first_seen = std::thread::scope(|s| {
            let writer = s.spawn(|| create_new(&path, &data).unwrap());
            loop {
                let finished = writer.is_finished();
                let seen = std::fs::metadata(&path).ok().map(|meta| meta.len());
                if seen.is_some() || finished {
                    break seen;
                }
            }
        });
        assert_eq!(first_seen, Some(data.len() as u64));
    }

    /// Entsteht der Tresor erst, während schon geschrieben wird, bleibt er trotzdem unberührt.
    #[test]
    fn create_new_lets_only_one_of_many_win() {
        let path = temp_dir("race").join("vault.aegis");
        let start = std::sync::Barrier::new(8);
        let results: Vec<_> = std::thread::scope(|s| {
            let create = |n: u8| {
                start.wait();
                (n, create_new(&path, &[n; 100]))
            };
            let threads: Vec<_> = (0..8).map(|n| s.spawn(move || create(n))).collect();
            threads.into_iter().map(|t| t.join().unwrap()).collect()
        });
        let winners: Vec<u8> = results.iter().filter(|(_, r)| r.is_ok()).map(|(n, _)| *n).collect();
        assert_eq!(winners.len(), 1, "{results:?}");
        assert!(results.iter().all(|(_, r)| matches!(r, Ok(()) | Err(AegisError::AlreadyExists))), "{results:?}");
        assert_eq!(std::fs::read(&path).unwrap(), [winners[0]; 100]);
        assert_eq!(names_in(path.parent().unwrap()), ["vault.aegis"]);
    }

    /// Gelöscht wird nur, was `write_temp` selbst anlegt. Auch die Zähler für Fehlversuche haben
    /// Hilfsdateien neben dem Tresor; sie gehören `aegis-update` und können gerade in Arbeit sein.
    #[test]
    fn remove_temp_files_touches_nothing_else() {
        let dir = temp_dir("leftovers");
        let path = dir.join("vault.aegis");
        let keep = [
            "andere.aegis.0011223344556677.tmp",
            "settings.json",
            "vault.aegis",
            "vault.aegis.00112233445566.tmp",
            "vault.aegis.0011223344556677",
            "vault.aegis.0011223344556677.tmp.txt",
            "vault.aegis.bak",
            "vault.aegis.kopie-von-hand.tmp",
            "vault.aegis.old",
            "vault.aegis.tries",
            "vault.aegis.tries.4711-0.tmp",
        ];
        for name in keep {
            std::fs::write(dir.join(name), b"inhalt").unwrap();
        }
        crash_while_saving(&path, b"halb");
        crash_while_saving(&path, b"");
        crash_while_saving(&backup_path(&path), b"halb");
        assert_eq!(remove_temp_files(&path), Ok(()));
        assert_eq!(names_in(&dir), keep);
    }

    #[test]
    fn remove_temp_files_names_what_is_left() {
        let path = temp_dir("leftovers_fail").join("vault.aegis");
        let stuck = path.with_file_name("vault.aegis.0011223344556677.tmp");
        std::fs::create_dir(&stuck).unwrap(); // lässt sich nicht als Datei löschen
        let other = crash_while_saving(&path, b"halb");
        assert_eq!(remove_temp_files(&path), Err(stuck));
        assert!(!other.exists(), "der Rest wird trotzdem gelöscht");
    }

    #[test]
    fn destroy_removes_vault_backup_temp_files_and_extra_key_only() {
        let files = temp_files("destroy");
        let dir = files.vault.parent().unwrap();
        for name in [
            "vault.aegis",
            "vault.aegis.bak",
            "vault.aegis.old",
            "vault.aegis.0011223344556677.tmp",
            "settings.json",
            "vault.aegis.txt",
        ] {
            std::fs::write(dir.join(name), b"inhalt").unwrap();
        }
        let other = files.key.parent().unwrap();
        for name in ["vault-state.dat", "vault-key.dat", "vault-key.dat.0011223344556677.tmp"] {
            std::fs::write(other.join(name), b"inhalt").unwrap();
        }
        destroy_vault(&files).unwrap();
        assert_eq!(names_in(dir), ["settings.json", "vault.aegis.txt"]);
        assert_eq!(names_in(other), ["vault-state.dat"]);
    }

    /// Ein zweiter Name für dieselbe Datei zeigt, was vor dem Löschen hineingeschrieben wurde.
    #[test]
    fn destroy_overwrites_before_deleting() {
        let files = temp_files("overwrite");
        let (dir, path) = (files.vault.parent().unwrap(), files.vault.clone());
        std::fs::write(&path, [7u8; 5000]).unwrap();
        std::fs::hard_link(&path, dir.join("zweiter-name")).unwrap();
        destroy_vault(&files).unwrap();
        let rest = std::fs::read(dir.join("zweiter-name")).unwrap();
        assert_eq!(rest.len(), 5000);
        assert!(!rest.windows(8).any(|w| w == [7u8; 8]), "alter Inhalt ist noch da");
    }

    #[test]
    fn destroy_reports_what_could_not_be_deleted() {
        let files = temp_files("destroy_fail");
        let path = files.vault.clone();
        std::fs::write(&path, b"inhalt").unwrap();
        std::fs::create_dir(backup_path(&path)).unwrap(); // lässt sich nicht als Datei löschen
        assert!(destroy_vault(&files).is_err());
        assert!(!path.exists(), "der Rest wird trotzdem gelöscht");
    }
}
