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

/// Legt `path` neu an. Existiert die Datei schon, wird nichts geschrieben (`AlreadyExists`).
pub(crate) fn create_new(path: &Path, data: &[u8]) -> Result<(), AegisError> {
    let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(AegisError::AlreadyExists),
        Err(e) => return Err(e.into()),
    };
    let result = file.write_all(data).and_then(|()| file.sync_all());
    if let Err(e) = result {
        drop(file);
        let _ = fs::remove_file(path); // halbe Datei nicht liegen lassen
        return Err(e.into());
    }
    Ok(())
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
    }

    #[test]
    fn create_new_writes_fresh_file() {
        let path = temp_dir("createfresh").join("vault.aegis");
        create_new(&path, b"neu").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"neu");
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
        let left = |dir: &Path| {
            let names = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
            let mut names: Vec<_> = names.collect();
            names.sort();
            names
        };
        assert_eq!(left(dir), ["settings.json", "vault.aegis.txt"]);
        assert_eq!(left(other), ["vault-state.dat"]);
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
