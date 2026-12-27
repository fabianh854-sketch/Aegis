//! Lokales Signierwerkzeug des Maintainers für Manifeste und Installer (wird nie ausgeliefert).
//!
//! `keygen`, `manifest`, `refresh` und für den Notfall `recovery-keygen`, `recovery-check`, `rotate`;
//! siehe `usage()`.

mod build;
mod output;
mod recovery;

use aegis_update::{
    now, write_atomic, KeySet, Manifest, Version, KEY_CHANGE_NAME, KEY_CHANGE_SIGNATURE_NAME, MANIFEST_NAME,
    RECOVERY_KEYS, SIGNATURE_NAME, TRUSTED_KEYS,
};
use minisign::{KeyAlgorithm, KeyPair, PublicKey, SecretKey};
use std::{
    collections::HashMap,
    fs::{self, OpenOptions},
    path::{Path, PathBuf},
    process::ExitCode,
};

fn usage() -> String {
    "Verwendung:\n  \
     aegis-sign keygen --dir <ordner>\n  \
     aegis-sign setup --version X.Y.Z --key <aegis.key> --file <aegis-vX.Y.Z-setup.exe>\n  \
     aegis-sign manifest --version X.Y.Z --key <aegis.key> --app <aegis.exe> \
     --updater <aegis-updater.exe> [--previous <manifest.json> --previous-sig <manifest.json.minisig>] [--security] --out <ordner>\n  \
     aegis-sign refresh --key <aegis.key> --manifest <json> --sig <minisig> --out <ordner>\n  \
     aegis-sign recovery-keygen --dir <ordner auf dem stick>\n  \
     aegis-sign recovery-check --key <notfall.key>\n  \
     aegis-sign rotate --recovery-key <notfall.key> --dir <schlüsselordner> --repo <repository>"
        .to_string()
}

const RECOVERY_KEY_FILE: &str = "notfall.key";
const RECOVERY_PUB_FILE: &str = "notfall.pub";

/// Zerlegt `--name wert`-Paare und Schalter; unbekannte oder doppelte Angaben sind Fehler.
fn parse_flags(
    args: &[String],
    valued: &[&str],
    switches: &[&str],
) -> Result<(HashMap<String, String>, Vec<String>), String> {
    let mut values = HashMap::new();
    let mut on = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let name = arg.strip_prefix("--").ok_or_else(|| format!("Unerwartetes Argument: {arg}"))?;
        if switches.contains(&name) {
            if on.iter().any(|s| s == name) {
                return Err(format!("--{name} ist doppelt angegeben."));
            }
            on.push(name.to_string());
        } else if valued.contains(&name) {
            let value = it.next().ok_or_else(|| format!("--{name} braucht einen Wert."))?;
            if values.insert(name.to_string(), value.clone()).is_some() {
                return Err(format!("--{name} ist doppelt angegeben."));
            }
        } else {
            return Err(format!("Unbekannte Option: --{name}"));
        }
    }
    Ok((values, on))
}

fn required(values: &HashMap<String, String>, name: &str) -> Result<PathBuf, String> {
    values.get(name).map(PathBuf::from).ok_or_else(|| format!("--{name} fehlt."))
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("{} lesen: {e}", path.display()))
}

fn load_secret_key(path: &Path) -> Result<(SecretKey, PublicKey), String> {
    // Fragt das Passwort interaktiv ab.
    let sk = SecretKey::from_file(path, None).map_err(|e| format!("Schlüssel {} laden: {e}", path.display()))?;
    let pk = PublicKey::from_secret_key(&sk).map_err(|e| format!("Public Key ableiten: {e}"))?;
    Ok((sk, pk))
}

/// Signiert, prüft im Speicher gegen `TRUSTED_KEYS` und schreibt erst danach beide Dateien.
fn sign_and_write(manifest: &Manifest, sk: &SecretKey, pk: &PublicKey, out: &Path, at: u64) -> Result<(), String> {
    // Genau diese Bytes werden signiert und geschrieben.
    let json = serde_json::to_vec(manifest).map_err(|e| format!("Manifest serialisieren: {e}"))?;
    let sig = build::sign_bytes(sk, pk, &json, manifest.version)?;
    build::self_check(&json, &sig, TRUSTED_KEYS, at)?;
    output::write_signed(out, &json, &sig)?;
    println!("Geschrieben: {} und {}", out.join(MANIFEST_NAME).display(), out.join(SIGNATURE_NAME).display());
    Ok(())
}

/// Bricht vor der Passwortabfrage ab, wenn nichts verifiziert werden könnte.
fn require_trusted_keys() -> Result<(), String> {
    if TRUSTED_KEYS.is_empty() {
        return Err(build::NO_KEY_MSG.to_string());
    }
    Ok(())
}

const MIN_PASSWORD_CHARS: usize = 12;

/// Regel für das Schlüsselpasswort: nicht leer, mindestens 12 Zeichen (nicht Bytes), Wiederholung gleich.
fn check_new_password(pw: &str, confirm: &str) -> Result<(), String> {
    if pw.is_empty() {
        return Err("Das Passwort darf nicht leer sein.".to_string());
    }
    if pw.chars().count() < MIN_PASSWORD_CHARS {
        return Err(format!("Das Passwort muss mindestens {MIN_PASSWORD_CHARS} Zeichen lang sein."));
    }
    if pw != confirm {
        return Err("Die Passwörter stimmen nicht überein.".to_string());
    }
    Ok(())
}

fn keygen(args: &[String]) -> Result<(), String> {
    let (values, _) = parse_flags(args, &["dir"], &[])?;
    let dir = required(&values, "dir")?;
    let key_path = dir.join("aegis.key");
    let pub_path = dir.join("aegis.pub");
    if key_path.exists() || pub_path.exists() {
        return Err(format!(
            "{} oder {} existiert bereits; es wird nichts überschrieben.",
            key_path.display(),
            pub_path.display()
        ));
    }
    // Passwort vor dem Anlegen der Dateien abfragen und prüfen.
    let password = ask_new_password("Passwort für den Signierschlüssel: ")?;
    let pk = write_keypair(&key_path, &pub_path, password)?;
    eprintln!(
        "Schlüssel gespeichert: {} (verschlüsselt, sicher aufbewahren) und {}.",
        key_path.display(),
        pub_path.display()
    );
    eprintln!("Öffentlicher Schlüssel:");
    println!("{}", pk.to_base64());
    Ok(())
}

fn prompt(text: &str) -> Result<String, String> {
    rpassword::prompt_password(text).map_err(|e| format!("Eingabe lesen: {e}"))
}

fn ask_new_password(text: &str) -> Result<String, String> {
    let password = prompt(text)?;
    let confirm = prompt("Passwort wiederholen: ")?;
    check_new_password(&password, &confirm)?;
    Ok(password)
}

/// Erzeugt ein verschlüsseltes Schlüsselpaar; überschreibt nie etwas und lässt nichts Halbes stehen.
fn write_keypair(key_path: &Path, pub_path: &Path, password: String) -> Result<PublicKey, String> {
    if let Some(dir) = key_path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{} anlegen: {e}", dir.display()))?;
    }
    // create_new: schlägt fehl, falls die Datei inzwischen existiert.
    let open = |p: &Path| {
        OpenOptions::new().write(true).create_new(true).open(p).map_err(|e| format!("{} anlegen: {e}", p.display()))
    };
    let pub_file = open(pub_path)?;
    let key_file = match open(key_path) {
        Ok(f) => f,
        Err(e) => {
            let _ = fs::remove_file(pub_path);
            return Err(e);
        }
    };
    // Immer Ed25519: Den neueren Typ (SLH-DSA, Standard von minisign) lehnen ältere installierte Versionen ab.
    // Das geprüfte Passwort wird ausdrücklich übergeben (keine minisign-Abfrage).
    KeyPair::generate_and_write_encrypted_keypair(KeyAlgorithm::Ed25519, pub_file, key_file, None, Some(password))
        .map(|kp| kp.pk)
        .map_err(|e| {
            // Unvollständige Dateien nicht stehen lassen.
            let _ = fs::remove_file(key_path);
            let _ = fs::remove_file(pub_path);
            format!("Schlüsselerzeugung fehlgeschlagen: {e}")
        })
}

/// Öffnet den Notfallschlüssel mit den abgefragten Wörtern.
fn load_recovery_key(path: &Path) -> Result<(SecretKey, PublicKey), String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{} lesen: {e}", path.display()))?;
    let words = recovery::normalize_words(&prompt("Notfallwörter (Eingabe bleibt unsichtbar): ")?);
    // Ein leeres Passwort hieße für minisign: selbst nachfragen.
    if words.is_empty() {
        return Err("Es wurden keine Wörter eingegeben.".to_string());
    }
    let sk = SecretKey::from_box(text.into(), Some(words))
        .map_err(|_| "Der Notfallschlüssel lässt sich nicht öffnen: falsche Wörter oder beschädigte Datei.")?;
    let pk = PublicKey::from_secret_key(&sk).map_err(|e| format!("Public Key ableiten: {e}"))?;
    Ok((sk, pk))
}

/// Erzeugt den Notfallschlüssel direkt im Zielordner (USB-Stick), geschützt durch mindestens 6 Wörter.
fn recovery_keygen(args: &[String]) -> Result<(), String> {
    let (values, _) = parse_flags(args, &["dir"], &[])?;
    let dir = required(&values, "dir")?;
    let (key_path, pub_path) = (dir.join(RECOVERY_KEY_FILE), dir.join(RECOVERY_PUB_FILE));
    if key_path.exists() || pub_path.exists() {
        return Err(format!("In {} liegt schon ein Notfallschlüssel; es wird nichts überschrieben.", dir.display()));
    }
    let words = prompt("Notfallwörter (Eingabe bleibt unsichtbar): ")?;
    let confirm = prompt("Notfallwörter wiederholen: ")?;
    let words = recovery::check_new_words(&words, &confirm)?;
    let pk = write_keypair(&key_path, &pub_path, words.clone())?;
    // Gleich vom Stick zurücklesen: Ein defekter Stick soll jetzt auffallen, nicht erst im Notfall.
    let readable = SecretKey::from_file(&key_path, Some(words)).and_then(|sk| PublicKey::from_secret_key(&sk));
    if readable.is_ok_and(|back| back == pk) {
        eprintln!("Zur Probe zurückgelesen und geöffnet: in Ordnung.");
    } else {
        return Err(format!("{} lässt sich nicht zurücklesen. Bitte einen anderen Stick nehmen.", key_path.display()));
    }
    eprintln!("Notfallschlüssel gespeichert: {}", key_path.display());
    eprintln!("Öffentlicher Teil (Key-ID {}, darf jeder sehen):", recovery::key_id(&pk));
    println!("{}", pk.to_base64());
    Ok(())
}

/// Probe: Lässt sich der Notfallschlüssel öffnen, und kennt Aegis ihn?
fn recovery_check(args: &[String]) -> Result<(), String> {
    let (values, _) = parse_flags(args, &["key"], &[])?;
    let (_, pk) = load_recovery_key(&required(&values, "key")?)?;
    println!("Der Notfallschlüssel lässt sich öffnen (Key-ID {}).", recovery::key_id(&pk));
    println!("{}", pk.to_base64());
    if RECOVERY_KEYS.contains(&pk.to_base64().as_str()) {
        println!("Er ist in diesem Stand von Aegis eingetragen.");
        Ok(())
    } else {
        Err("Er ist in diesem Stand von Aegis NICHT eingetragen (RECOVERY_KEYS in keys.rs).".to_string())
    }
}

/// Erster freier Name `aegis-alt-<n>` im Ordner.
fn free_old_name(dir: &Path) -> String {
    (1u32..)
        .map(|n| format!("aegis-alt-{n}"))
        .find(|name| !dir.join(format!("{name}.key")).exists() && !dir.join(format!("{name}.pub")).exists())
        .expect("ein freier Name existiert")
}

/// Notfall: neuer Hauptschlüssel, Wechsel mit dem Notfallschlüssel signieren, Quelltext anpassen.
fn rotate(args: &[String]) -> Result<(), String> {
    let (values, _) = parse_flags(args, &["recovery-key", "dir", "repo"], &[])?;
    let recovery_path = required(&values, "recovery-key")?;
    let dir = required(&values, "dir")?;
    let repo = required(&values, "repo")?;
    let keys = KeySet::BUILT_IN;

    // Alles prüfen, bevor etwas geändert wird.
    let [old_main] = keys.main else {
        return Err("In keys.rs muss genau ein Hauptschlüssel stehen.".to_string());
    };
    if keys.recovery.is_empty() {
        return Err("In keys.rs ist kein Notfallschlüssel eingetragen. Ohne ihn erkennen installierte Versionen \
                    keinen neuen Schlüssel an."
            .to_string());
    }
    let keys_path = repo.join("crates/aegis-update/src/keys.rs");
    let readme_path = repo.join("README.md");
    let text = |p: &Path| fs::read_to_string(p).map_err(|e| format!("{} lesen: {e}", p.display()));
    if text(&keys_path)?.replace("\r\n", "\n") != recovery::render_keys_source(keys.main, keys.serial, keys.recovery)? {
        return Err(
            "keys.rs passt nicht zu diesem Signierwerkzeug. Werkzeug aus demselben Stand neu bauen.".to_string()
        );
    }
    let readme = text(&readme_path)?;
    recovery::replace_in_readme(&readme, old_main, old_main)?;

    let (recovery_sk, recovery_pk) = load_recovery_key(&recovery_path)?;
    if !keys.recovery.contains(&recovery_pk.to_base64().as_str()) {
        return Err("Dieser Notfallschlüssel ist nicht in Aegis eingetragen (falscher Stick?).".to_string());
    }
    println!("Notfallschlüssel erkannt. Jetzt bekommt der neue Hauptschlüssel ein Passwort.");
    let password = ask_new_password("Neues Passwort für den neuen Hauptschlüssel: ")?;

    // Den alten Schlüssel nur beiseitelegen: Löschen kommt erst, wenn das Notfall-Update veröffentlicht ist.
    let (key_path, pub_path) = (dir.join("aegis.key"), dir.join("aegis.pub"));
    let old_name = free_old_name(&dir);
    for (path, ext) in [(&key_path, "key"), (&pub_path, "pub")] {
        if path.exists() {
            let target = dir.join(format!("{old_name}.{ext}"));
            fs::rename(path, &target).map_err(|e| format!("{} umbenennen: {e}", path.display()))?;
            println!("Alter Schlüssel beiseitegelegt: {}", target.display());
        }
    }
    let new_main = write_keypair(&key_path, &pub_path, password)?.to_base64();
    let signed = recovery::sign_change(&recovery_sk, &recovery_pk, &keys, &new_main)?;

    // keys.rs zuletzt: Erst damit gilt der Wechsel im Quelltext.
    let change_dir = repo.join("crates/aegis-update/keys");
    let write = |p: PathBuf, data: &[u8]| write_atomic(&p, data).map_err(|e| format!("{} schreiben: {e}", p.display()));
    write(change_dir.join(KEY_CHANGE_NAME), &signed.json)?;
    write(change_dir.join(KEY_CHANGE_SIGNATURE_NAME), signed.signature.as_bytes())?;
    write(readme_path, recovery::replace_in_readme(&readme, old_main, &new_main)?.as_bytes())?;
    write(keys_path, recovery::render_keys_source(&[&new_main], keys.serial + 1, keys.recovery)?.as_bytes())?;
    println!("Neuer Hauptschlüssel: {}", key_path.display());
    println!("{new_main}");
    Ok(())
}

fn manifest(args: &[String]) -> Result<(), String> {
    require_trusted_keys()?;
    let (values, on) =
        parse_flags(args, &["version", "key", "app", "updater", "previous", "previous-sig", "out"], &["security"])?;
    let version: Version =
        values.get("version").ok_or("--version fehlt.")?.parse().map_err(|e| format!("--version: {e}"))?;
    let security = on.iter().any(|s| s == "security");
    let key = required(&values, "key")?;
    let app = read(&required(&values, "app")?)?;
    let updater = read(&required(&values, "updater")?)?;
    let out = required(&values, "out")?;
    let previous: Option<Manifest> = match build::previous_paths(
        values.get("previous").map(String::as_str),
        values.get("previous-sig").map(String::as_str),
    )? {
        Some((json_path, sig_path)) => {
            let json = read(Path::new(json_path))?;
            let sig = String::from_utf8(read(Path::new(sig_path))?)
                .map_err(|_| "Die Signaturdatei des vorherigen Manifests ist kein Text.")?;
            // Nur ein verifiziertes Manifest darf min_secure liefern.
            Some(build::verify_previous(&json, &sig, TRUSTED_KEYS, now())?)
        }
        None => None,
    };
    let at = now();
    let manifest = build::build_manifest(
        version,
        security,
        previous.as_ref(),
        &[("aegis.exe", &app), ("aegis-updater.exe", &updater)],
        at,
    )?;
    let (sk, pk) = load_secret_key(&key)?;
    sign_and_write(&manifest, &sk, &pk, &out, at)
}

fn refresh(args: &[String]) -> Result<(), String> {
    require_trusted_keys()?;
    let (values, _) = parse_flags(args, &["key", "manifest", "sig", "out"], &[])?;
    let key = required(&values, "key")?;
    let old_json = read(&required(&values, "manifest")?)?;
    let old_sig = String::from_utf8(read(&required(&values, "sig")?)?)
        .map_err(|_| "Die Signaturdatei ist kein Text.".to_string())?;
    let out = required(&values, "out")?;
    let at = now();
    // Signatur des alten Manifests muss stimmen; der Ablauf ist hier egal.
    let old = build::self_check(&old_json, &old_sig, TRUSTED_KEYS, at)?;
    let manifest = build::refresh_manifest(&old, at);
    let (sk, pk) = load_secret_key(&key)?;
    sign_and_write(&manifest, &sk, &pk, &out, at)
}

/// Signiert den fertigen Installer; die Signatur liegt danach als `<datei>.minisig` daneben.
fn setup(args: &[String]) -> Result<(), String> {
    require_trusted_keys()?;
    let (values, _) = parse_flags(args, &["version", "key", "file"], &[])?;
    let version: Version =
        values.get("version").ok_or("--version fehlt.")?.parse().map_err(|e| format!("--version: {e}"))?;
    let key = required(&values, "key")?;
    let file = required(&values, "file")?;
    let name = file.file_name().and_then(|n| n.to_str()).ok_or("--file nennt keine Datei.")?;
    // Vor der Passwortabfrage prüfen.
    build::check_setup_name(name, version)?;
    let data = read(&file)?;
    let (sk, pk) = load_secret_key(&key)?;
    let sig = build::sign_setup(&sk, &pk, name, &data, version, TRUSTED_KEYS)?;
    let sig_path = file.with_file_name(format!("{name}.minisig"));
    write_atomic(&sig_path, sig.as_bytes()).map_err(|e| format!("Signatur schreiben: {e}"))?;
    println!("Geschrieben: {}", sig_path.display());
    Ok(())
}

fn run(args: &[String]) -> Result<(), String> {
    match args.split_first() {
        Some((cmd, rest)) if cmd == "keygen" => keygen(rest),
        Some((cmd, rest)) if cmd == "manifest" => manifest(rest),
        Some((cmd, rest)) if cmd == "setup" => setup(rest),
        Some((cmd, rest)) if cmd == "refresh" => refresh(rest),
        Some((cmd, rest)) if cmd == "recovery-keygen" => recovery_keygen(rest),
        Some((cmd, rest)) if cmd == "recovery-check" => recovery_check(rest),
        Some((cmd, rest)) if cmd == "rotate" => rotate(rest),
        _ => Err(usage()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("Fehler: {msg}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn parses_values_and_switches() {
        let (v, on) =
            parse_flags(&s(&["--version", "1.0.0", "--security", "--out", "o"]), &["version", "out"], &["security"])
                .unwrap();
        assert_eq!(v["version"], "1.0.0");
        assert_eq!(v["out"], "o");
        assert_eq!(on, vec!["security"]);
    }

    #[test]
    fn rejects_unknown_duplicate_and_missing_values() {
        assert!(parse_flags(&s(&["--x", "1"]), &["a"], &[]).is_err());
        assert!(parse_flags(&s(&["--a", "1", "--a", "2"]), &["a"], &[]).is_err());
        assert!(parse_flags(&s(&["--a"]), &["a"], &[]).is_err());
        assert!(parse_flags(&s(&["stray"]), &["a"], &[]).is_err());
    }

    #[test]
    fn keygen_never_overwrites_existing_key() {
        let dir = std::env::temp_dir().join(format!("aegis-sign-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("aegis.key"), b"vorhanden").unwrap();
        let err = keygen(&s(&["--dir", dir.to_str().unwrap()])).unwrap_err();
        assert!(err.contains("nichts überschrieben"));
        assert_eq!(fs::read(dir.join("aegis.key")).unwrap(), b"vorhanden");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn setup_with_a_wrong_name_is_rejected_before_the_password() {
        let dir = std::env::temp_dir().join(format!("aegis-sign-setup-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("aegis-v0.3.5-setup.exe");
        fs::write(&file, b"installer").unwrap();
        // Der Schlüssel fehlt; der Name muss also vor dem Öffnen des Schlüssels auffallen.
        let args = ["--version", "0.3.6", "--key", "fehlt.key", "--file", file.to_str().unwrap()];
        let err = setup(&s(&args)).unwrap_err();
        assert!(err.contains("erwartet wird aegis-v0.3.6-setup.exe"), "{err}");
        assert!(!dir.join("aegis-v0.3.5-setup.exe.minisig").exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn password_rules() {
        assert!(check_new_password("", "").unwrap_err().contains("leer"));
        assert!(check_new_password("abcdefghijk", "abcdefghijk").unwrap_err().contains("12 Zeichen"));
        assert!(check_new_password("abcdefghijkl", "abcdefghijkl").is_ok());
        // 12 Umlaute = 24 Bytes, aber nur 12 Zeichen; 11 Umlaute = 22 Bytes, zu kurz.
        assert!(check_new_password("äöüäöüäöüäöü", "äöüäöüäöüäöü").is_ok());
        assert!(check_new_password("äöüäöüäöüäö", "äöüäöüäöüäö").is_err());
        assert!(check_new_password("abcdefghijkl", "abcdefghijkm").unwrap_err().contains("stimmen nicht überein"));
    }

    // Wegwerfschlüssel nur für diese Tests, mit minisign 0.10.0 erzeugt wie Haupt- und Notfallschlüssel.
    const OLD_KEY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/testdata/minisign-0.10.0.key");
    const OLD_PUB: &str = include_str!("../testdata/minisign-0.10.0.pub");
    const OLD_PASSWORD: &str = "erste zweite dritte vierte fünfte sechste";

    /// Der Algorithmus steht am Anfang der Base64-Zeile: „RU“ ist die Ed25519-Signatur, die alle
    /// installierten Versionen verstehen.
    fn assert_signature_for_installed_versions(sig: &str) {
        assert!(sig.lines().nth(1).unwrap().starts_with("RU"), "{sig}");
    }

    #[test]
    fn key_files_from_minisign_0_10_0_still_open_and_sign() {
        let sk = SecretKey::from_file(OLD_KEY, Some(OLD_PASSWORD.to_string())).unwrap();
        let pk = PublicKey::from_secret_key(&sk).unwrap();
        let old_pub = OLD_PUB.lines().nth(1).unwrap();
        assert_eq!(pk.to_base64(), old_pub);

        let version = Version { major: 0, minor: 4, patch: 8 };
        let files: [(&str, &[u8]); 2] = [("aegis.exe", b"app"), ("aegis-updater.exe", b"updater")];
        let manifest = build::build_manifest(version, false, None, &files, now()).unwrap();
        let json = serde_json::to_vec(&manifest).unwrap();
        let sig = build::sign_bytes(&sk, &pk, &json, version).unwrap();
        assert_eq!(build::self_check(&json, &sig, &[old_pub], now()).unwrap(), manifest);
        assert_signature_for_installed_versions(&sig);

        assert!(SecretKey::from_file(OLD_KEY, Some("falsche wörter".to_string())).is_err());
    }

    #[test]
    fn new_keys_are_understood_by_installed_versions() {
        let dir = std::env::temp_dir().join(format!("aegis-sign-keypair-{}", std::process::id()));
        let (key_path, pub_path) = (dir.join("aegis.key"), dir.join("aegis.pub"));
        let pk = write_keypair(&key_path, &pub_path, OLD_PASSWORD.to_string()).unwrap();
        // „RW“ steht für Ed25519; so verlangt es auch release-helpers.ps1.
        assert!(pk.to_base64().starts_with("RW"), "{}", pk.to_base64());
        assert_eq!(fs::read_to_string(&pub_path).unwrap().lines().nth(1).unwrap(), pk.to_base64());

        let sk = SecretKey::from_file(&key_path, Some(OLD_PASSWORD.to_string())).unwrap();
        assert!(PublicKey::from_secret_key(&sk).unwrap() == pk);
        let sig = build::sign_bytes(&sk, &pk, b"daten", Version { major: 0, minor: 4, patch: 8 }).unwrap();
        assert_signature_for_installed_versions(&sig);
        fs::remove_dir_all(&dir).unwrap();
    }
}
