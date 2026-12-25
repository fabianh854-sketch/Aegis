//! Erneuert eine alte `uninstall.exe` nach der Prüfung auf Updates.
//!
//! Die alte löscht die Zusatznummer des Tresors auch dann, wenn er bleiben soll. Ersetzt wird nur sie, einmal,
//! durch den signierten Installer der installierten Version. Fehlt `uninstall.exe` (Zip) oder ist es eine
//! andere Datei, bleibt alles, wie es ist, und es wird nichts geladen.

use std::{fs, path::Path};

use aegis_update::{
    instance::{self, Claim, Role},
    setup_name, sha256_hex, verify_setup, Decision, UpdateError, Version, UNINSTALLER,
};

use crate::{
    fetch::{Fetch, Size},
    github::{is_allowed_url, Checked},
    install::io_err,
};

/// `true`: ersetzt. `is_old` erkennt die alte Datei.
///
/// Nur wenn ein gültiges, nicht abgelaufenes Manifest bestätigt, dass `installed` die neueste Version ist:
/// Steht noch ein Update aus, kommt es zuerst. Bei jedem Fehler bleibt die alte Datei, und die nächste Prüfung
/// versucht es wieder; bis dahin warnt Aegis.
pub fn renew(
    fetch: &dyn Fetch,
    target: &Path,
    checked: &Checked,
    installed: Version,
    is_old: &dyn Fn(&Path) -> bool,
) -> Result<bool, UpdateError> {
    let current = target.join(UNINSTALLER);
    if checked.decision != Decision::UpToDate || !is_old(&current) {
        return Ok(false);
    }
    // Zwei Prüfungen zugleich laden sonst doppelt und schreiben in dieselbe Datei.
    let Claim::Mine(_lock) = instance::claim(&target.join(format!("{UNINSTALLER}.lock")), Role::Update) else {
        return Ok(false);
    };
    let data = download(fetch, checked, installed)?;

    let new = target.join(format!("{UNINSTALLER}.new"));
    let result = (|| {
        fs::write(&new, &data).map_err(|e| io_err(&format!("{UNINSTALLER} speichern"), e))?;
        let written = fs::read(&new).map_err(|e| io_err(&format!("{UNINSTALLER} lesen"), e))?;
        if sha256_hex(&written) != sha256_hex(&data) {
            return Err(UpdateError::Hash(UNINSTALLER.into()));
        }
        // Während des Ladens kann ein Installer sie schon ersetzt oder die Deinstallation sie gelöscht haben.
        if !is_old(&current) {
            return Ok(false);
        }
        fs::rename(&new, &current).map_err(|e| io_err(&format!("{UNINSTALLER} einsetzen"), e))?;
        Ok(true)
    })();
    if !matches!(result, Ok(true)) {
        let _ = fs::remove_file(&new); // bestes Bemühen; der nächste Versuch überschreibt den Rest
    }
    result
}

/// Lädt den Installer der installierten Version und prüft seine Signatur, bevor er auf die Platte kommt.
fn download(fetch: &dyn Fetch, checked: &Checked, installed: Version) -> Result<Vec<u8>, UpdateError> {
    let release = checked.releases.iter().find(|r| r.tag == installed).ok_or(UpdateError::WrongVersion)?;
    let get = |name: &str, size| {
        let url = release.assets.get(name).filter(|url| is_allowed_url(url));
        fetch.get(url.ok_or_else(|| UpdateError::BadFormat(format!("{name} fehlt im Release")))?, size)
    };
    let name = setup_name(installed);
    let sig =
        String::from_utf8(get(&format!("{name}.minisig"), Size::Small)?).map_err(|_| UpdateError::BadSignature)?;
    let data = get(&name, Size::Large)?;
    let keys: Vec<&str> = checked.keys.iter().map(String::as_str).collect();
    verify_setup(&data, &sig, &keys, installed)?;
    Ok(data)
}

/// Unter Windows, denn anderswo gibt es die Sperre nicht.
#[cfg(all(test, windows))]
mod tests {
    use std::path::PathBuf;

    use aegis_update::{setup_comment, KeySet};
    use serde_json::json;

    use super::*;
    use crate::{github::check_releases, testutil::*};

    const OLD: &[u8] = b"alte Deinstallation";
    const SETUP: &[u8] = b"neuer Installer";
    const INSTALLED: &str = "0.4.6";

    fn is_old(file: &Path) -> bool {
        fs::read(file).is_ok_and(|data| data == OLD)
    }

    struct Setup {
        fetch: FakeFetch,
        key: Key,
        target: PathBuf,
    }

    impl Setup {
        /// Installiert ist die neueste Version, mit alter Deinstallation.
        fn new(name: &str) -> Self {
            let mut setup = Self { fetch: FakeFetch::default(), key: Key::new(), target: temp_dir(name) };
            fs::write(setup.target.join(UNINSTALLER), OLD).unwrap();
            let sig = setup.key.sign_as(SETUP, &setup_comment(v(INSTALLED)));
            setup.publish_setup(SETUP, &sig);
            setup
        }

        fn publish_setup(&mut self, data: &[u8], sig: &str) {
            let tag = format!("v{INSTALLED}");
            let mut entry = publish(&mut self.fetch, &self.key, &tag);
            let name = setup_name(v(INSTALLED));
            for (name, data) in [(name.clone(), data), (format!("{name}.minisig"), sig.as_bytes())] {
                let url = asset_url(&tag, &name);
                self.fetch.files.insert(url.clone(), data.to_vec());
                entry["assets"].as_array_mut().unwrap().push(json!({ "name": name, "browser_download_url": url }));
            }
            set_releases(&mut self.fetch, vec![entry]);
        }

        fn checked(&self, installed: &str, now: u64) -> Checked {
            let main = self.key.public();
            let keys = KeySet { main: &[&main], serial: 0, recovery: &[] };
            check_releases(&self.fetch, v(installed), &keys, now).unwrap()
        }

        fn renew(&self) -> Result<bool, UpdateError> {
            renew(&self.fetch, &self.target, &self.checked(INSTALLED, NOW), v(INSTALLED), &is_old)
        }

        fn assert_only(&self, content: &[u8]) {
            assert_eq!(fs::read(self.target.join(UNINSTALLER)).unwrap(), content);
            assert_eq!(fs::read_dir(&self.target).unwrap().count(), 1, "keine Reste");
        }
    }

    #[test]
    fn old_uninstaller_is_replaced_once_by_the_signed_setup() {
        let s = Setup::new("renew");
        assert_eq!(s.renew(), Ok(true));
        s.assert_only(SETUP);
        let fetch = CountingFetch::new(&s.fetch);
        assert_eq!(renew(&fetch, &s.target, &s.checked(INSTALLED, NOW), v(INSTALLED), &is_old), Ok(false));
        assert!(fetch.requested(&setup_name(v(INSTALLED))).is_empty(), "nur einmal laden");
        s.assert_only(SETUP);
    }

    #[test]
    fn nothing_is_added_where_no_installer_was_used() {
        let s = Setup::new("renew-zip");
        fs::remove_file(s.target.join(UNINSTALLER)).unwrap();
        assert_eq!(s.renew(), Ok(false));
        assert_eq!(fs::read_dir(&s.target).unwrap().count(), 0);
    }

    #[test]
    fn only_a_confirmed_newest_version_renews() {
        let s = Setup::new("renew-decision");
        let expired = test_manifest(INSTALLED).expires_at + 1;
        for checked in [s.checked("0.4.5", NOW), s.checked(INSTALLED, expired)] {
            assert_eq!(renew(&s.fetch, &s.target, &checked, v(INSTALLED), &is_old), Ok(false));
        }
        // Ein selbst gebautes, neueres Aegis: Das Release dazu gibt es nicht.
        let newer = v("0.5.0");
        let result = renew(&s.fetch, &s.target, &s.checked("0.5.0", NOW), newer, &is_old);
        assert_eq!(result, Err(UpdateError::WrongVersion));
        s.assert_only(OLD);
    }

    #[test]
    fn forged_or_older_setup_is_never_written() {
        let mut s = Setup::new("renew-forged");
        let comment = setup_comment(v(INSTALLED));
        let good = s.key.sign_as(SETUP, &comment);
        let older = s.key.sign_as(SETUP, &setup_comment(v("0.3.6")));
        let foreign = Key::new().sign_as(SETUP, &comment);
        for (data, sig, problem) in [
            (&b"manipuliert"[..], &good, UpdateError::BadSignature),
            (SETUP, &foreign, UpdateError::BadSignature),
            (SETUP, &older, UpdateError::WrongVersion),
        ] {
            s.publish_setup(data, sig);
            assert_eq!(s.renew(), Err(problem));
            s.assert_only(OLD);
        }
        // Ohne Signatur oder ohne Netz bleibt es auch bei der alten.
        s.fetch.files.retain(|url, _| !url.ends_with("-setup.exe.minisig"));
        assert!(matches!(s.renew(), Err(UpdateError::Network(_))));
        s.assert_only(OLD);
    }

    #[test]
    fn a_change_during_the_download_is_respected() {
        struct Meanwhile<'a>(&'a FakeFetch, &'a Path);
        impl Fetch for Meanwhile<'_> {
            fn get(&self, url: &str, size: Size) -> Result<Vec<u8>, UpdateError> {
                fs::write(self.1.join(UNINSTALLER), b"vom Installer").unwrap();
                self.0.get(url, size)
            }
        }
        let s = Setup::new("renew-meanwhile");
        let checked = s.checked(INSTALLED, NOW);
        assert_eq!(renew(&Meanwhile(&s.fetch, &s.target), &s.target, &checked, v(INSTALLED), &is_old), Ok(false));
        s.assert_only(b"vom Installer");
    }

    #[test]
    fn a_running_uninstaller_and_a_second_check_stop_it() {
        use std::os::windows::fs::OpenOptionsExt;
        let s = Setup::new("renew-busy");
        // Lesbar, aber nicht ersetzbar, wie eine laufende .exe.
        let running = fs::OpenOptions::new().read(true).share_mode(1).open(s.target.join(UNINSTALLER)).unwrap();
        assert!(matches!(s.renew(), Err(UpdateError::Io(_))));
        drop(running);
        s.assert_only(OLD);

        let lock = instance::claim(&s.target.join(format!("{UNINSTALLER}.lock")), Role::Update);
        assert_eq!(s.renew(), Ok(false));
        drop(lock);
        assert_eq!(s.renew(), Ok(true));
        s.assert_only(SETUP);
    }
}
