//! Prüft, dass zu jeder ausgelieferten Crate der Lizenztext beiliegt, und schreibt `texts/crates.txt` neu:
//!
//! ```powershell
//! $env:AEGIS_WRITE_LICENSES = 1; cargo test -p aegis-licenses; Remove-Item Env:AEGIS_WRITE_LICENSES
//! ```

use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

use aegis_licenses::RULE;

const TARGET: &str = "x86_64-pc-windows-msvc";
/// Alles, was ausgeliefert wird. `aegis-sign` bleibt beim Maintainer.
const SHIPPED: [&str; 3] = ["aegis-app", "aegis-updater", "aegis-setup"];

const INTRO: &str = "Lizenzen der Rust-Crates in Aegis.
Erzeugt von crates/aegis-licenses/tests/shipped.rs, nicht von Hand ändern.
Steht eine Crate unter mehreren Lizenzen zur Wahl, steht hier eine davon, möglichst MIT.
";

fn cargo(args: &[&str]) -> String {
    let out = Command::new(env::var_os("CARGO").expect("CARGO"))
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("cargo startet");
    assert!(out.status.success(), "cargo {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).expect("UTF-8")
}

/// Name und Version aller fremden Crates, die in die Programme gelinkt werden. Makros laufen nur beim Bauen.
fn shipped() -> BTreeSet<(String, String)> {
    let mut found = BTreeSet::new();
    for package in SHIPPED {
        let edges = "normal,no-proc-macro";
        let tree = cargo(&[
            "tree", "--locked", "-p", package, "--target", TARGET, "-e", edges, "--prefix", "none", "-f", "{p}",
        ]);
        for line in tree.lines().filter(|l| !l.is_empty() && !l.starts_with("aegis-")) {
            let mut words = line.split(' ');
            let (name, version) = (words.next().expect("Name"), words.next().expect("Version"));
            found.insert((name.to_owned(), version.trim_start_matches('v').to_owned()));
        }
    }
    found
}

/// Ordner und Lizenzangabe aller Crates.
fn packages() -> BTreeMap<(String, String), (PathBuf, String)> {
    let json = cargo(&["metadata", "--locked", "--format-version", "1", "--filter-platform", TARGET]);
    let json: serde_json::Value = serde_json::from_str(&json).expect("JSON");
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
    let packages = json["packages"].as_array().expect("packages").iter().map(|p| {
        let dir = Path::new(p["manifest_path"].as_str().expect("manifest_path")).parent().expect("Ordner").to_owned();
        ((text(&p["name"]), text(&p["version"])), (dir, text(&p["license"])))
    });
    packages.collect()
}

/// Ohne Zeilenenden von Windows und Leerraum am Rand, damit gleiche Texte zusammenfallen.
fn read(path: &Path) -> String {
    let text = String::from_utf8_lossy(&fs::read(path).expect("lesbar")).replace("\r\n", "\n");
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().map(str::trim_end).collect();
    lines.join("\n").trim_matches('\n').to_owned()
}

/// Fremder Code, den Crates übernommen haben: Crates, Lizenz und Text in `tests/embedded`. Die Crates sagen das nur in
/// Kommentaren. Hat ihr Urheber einen Vermerk mit Jahr übernommen, meldet ihn `copied_code_comes_with_its_license`.
const EMBEDDED: [(&[&str], &str, &str); 4] = [
    (&["accesskit", "accesskit_consumer", "accesskit_windows"], "BSD-3-Clause", "chromium.txt"),
    (&["read-fonts", "vello_common", "vello_cpu"], "BSD-3-Clause", "skia.txt"),
    (&["read-fonts", "skrifa"], "FTL", "freetype.txt"),
    (&["serde_json"], "MIT", "lexical.txt"),
];

/// Ordner mit fremdem Code, der nicht in der Windows-Version steckt.
const NOT_SHIPPED: [&str; 1] = ["xdg_desktop_portal"];

/// Alle Dateien unter `src`, auch in Unterordnern.
fn sources(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut open = vec![dir.join("src")];
    while let Some(dir) = open.pop() {
        for path in fs::read_dir(dir).into_iter().flatten().map(|entry| entry.expect("Eintrag").path()) {
            match path.is_dir() {
                true if NOT_SHIPPED.iter().any(|skip| path.ends_with(skip)) => {}
                true => open.push(path),
                false => files.push(path),
            }
        }
    }
    files.sort();
    files
}

/// Ist das eine Datei mit einem Lizenztext oder Vermerk?
fn is_license(path: &Path) -> bool {
    let name = path.file_name().expect("Name").to_string_lossy().to_uppercase();
    let known = ["LICENSE", "LICENCE", "COPYING", "UNLICENSE", "COPYRIGHT", "NOTICE"];
    !name.ends_with(".RS") && known.iter().any(|k| name.starts_with(k))
}

/// Lizenztexte im Ordner einer Crate. Darf man wählen, genügt eine, am liebsten MIT; Vermerke bleiben immer dabei.
fn texts(dir: &Path, license: &str) -> Vec<String> {
    let mut files: Vec<(String, PathBuf)> = fs::read_dir(dir)
        .expect("Ordner der Crate")
        .map(|entry| entry.expect("Eintrag").path())
        .filter(|path| path.is_file() && is_license(path))
        .map(|path| (path.file_name().expect("Name").to_string_lossy().to_uppercase(), path))
        .collect();
    files.sort();
    let choice = !license.contains(" AND ");
    let picked = ["MIT", "APACHE"].into_iter().find(|k| files.iter().any(|(name, _)| name.contains(k)));
    if let (true, Some(kind)) = (choice, picked) {
        files.retain(|(name, _)| name.contains(kind) || name.starts_with("COPYRIGHT") || name.starts_with("NOTICE"));
    }
    let mut texts: Vec<String> = Vec::new();
    for (_, path) in files {
        let text = read(&path);
        if !texts.contains(&text) {
            texts.push(text);
        }
    }
    texts
}

fn generated() -> String {
    let packages = packages();
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut names: BTreeMap<(String, String), BTreeSet<String>> = BTreeMap::new();
    let mut by_crate: BTreeMap<String, (String, Vec<String>)> = BTreeMap::new();
    for key in shipped() {
        let (dir, license) = &packages[&key];
        let mut found = texts(dir, license);
        if found.is_empty() {
            // Manche Crates legen keine Datei bei. Dann kommt der Text aus ihrem Repository (`tests/missing`),
            // oder der allgemeine der Apache-Lizenz, wenn man sie wählen darf.
            let copied = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/missing").join(format!("{}.txt", key.0));
            let apache =
                license.contains("Apache-2.0") && (!license.contains(" AND ") || key.0 == "epaint_default_fonts");
            assert!(copied.exists() || apache, "{} {} ({license}) hat keinen Lizenztext: {copied:?}", key.0, key.1);
            found.push(if copied.exists() { read(&copied) } else { read(&repo.join("LICENSE")) });
        }
        // Übernommener Code bringt eigene Lizenzen mit, als Datei neben dem Code oder über `EMBEDDED`.
        found.extend(sources(dir).iter().filter(|path| is_license(path)).map(|path| read(path)));
        let mut license = license.clone();
        for (_, kind, file) in EMBEDDED.iter().filter(|(crates, ..)| crates.contains(&key.0.as_str())) {
            found.push(read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/embedded").join(file)));
            if !license.contains(kind) {
                license += &format!(", Teile {kind}");
            }
        }
        // Mehrere Versionen derselben Crate stehen nur einmal in der Liste.
        let entry = by_crate.entry(key.0).or_insert_with(|| (license, Vec::new()));
        for text in found {
            if !entry.1.contains(&text) {
                entry.1.push(text);
            }
        }
    }
    for (name, (license, texts)) in by_crate {
        let license = license.replace(" OR ", " oder ").replace('/', " oder ").replace(" AND ", " und ");
        names.entry((license, texts.join("\n\n\n"))).or_default().insert(name);
    }
    let mut out = INTRO.to_owned();
    for ((license, text), names) in names {
        let names: Vec<String> = names.into_iter().collect();
        out += &format!("\n{RULE}\n{} · {license}\n{RULE}\n\n{text}\n", names.join(", "));
    }
    out
}

#[test]
fn every_shipped_crate_comes_with_its_license() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("texts/crates.txt");
    let expected = generated();
    if env::var_os("AEGIS_WRITE_LICENSES").is_some() {
        fs::write(&path, &expected).expect("schreibbar");
    }
    let current = fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
    let differs = current.lines().zip(expected.lines()).find(|(a, b)| a != b);
    assert!(
        current == expected,
        "Bausteine oder ihre Lizenzen haben sich geändert. texts/crates.txt neu erzeugen, siehe Anfang dieser Datei. \
         Erster Unterschied (bisher, neu): {differs:?}"
    );
}

/// Namen in einem Vermerk oder Text, ohne Jahre, Satzzeichen und Füllwörter.
fn plain(text: &str) -> String {
    let text = text.to_lowercase().replace("all rights reserved", "");
    text.split(|c: char| !c.is_alphabetic()).filter(|word| !["the", "c"].contains(word)).collect()
}

/// Wer in einem Kommentar der Form „Copyright 2018 …“ steht.
fn holder(line: &str) -> Option<String> {
    let lower = line.to_lowercase();
    let (_, notice) =
        lower.split_once("copyright").filter(|(_, rest)| !rest.starts_with(|c: char| c == '_' || c.is_alphabetic()))?;
    let year = |part: &str| part.len() == 4 && (part.starts_with("19") || part.starts_with("20"));
    let dated = notice.split(|c: char| !c.is_ascii_digit()).any(year);
    // In Anführungszeichen stehen Testdaten.
    (dated && !line.contains('"')).then(|| plain(notice.split(" see the ").next().unwrap_or(notice)))
}

/// Manche Crates haben Code von anderen übernommen. Deren Vermerk steht dann nur im Quelltext.
#[test]
fn copied_code_comes_with_its_license() {
    // Vermerke, zu denen kein weiterer Text nötig ist.
    let known = [
        // Die Urheber der Crate selbst, ihr Text liegt bei.
        "AccessKit Authors",
        "Color Authors",
        "Fearless_SIMD Authors",
        "Kurbo Authors",
        "Peniko Authors",
        "Raw Resource Handle Authors",
        "Uuid Project Developers",
        "Vello Authors and the Parley Authors",
        "isis lovecruft, Henry de Valence",
        // Nur Beschreibungen für Entwickler, sie landen nicht im Programm.
        "Guillaume Gomez",
        "W3C (MIT, ERCIM, Keio, Beihang)",
        "World Wide Web Consortium, (Massachusetts Institute of",
        "World Wide Web Consortium, (Massachusetts Institute of Technology, European",
        // Eine Testschrift.
        "Copyright Google LLC",
        // JPEG in `image`, ist bei uns abgeschaltet.
        "Thomas G. Lane, Guido Vollbeding",
    ]
    .map(plain);
    let shipped_texts = plain(&generated());
    let packages = packages();
    let mut missing = BTreeSet::new();
    for key in shipped() {
        for path in sources(&packages[&key].0).iter().filter(|path| path.extension().is_some_and(|e| e == "rs")) {
            for line in read(path).lines() {
                if let Some(holder) = holder(line).filter(|h| !known.contains(h) && !shipped_texts.contains(h)) {
                    missing.insert(format!("{}: {holder} ({})", key.0, path.display()));
                }
            }
        }
    }
    assert!(missing.is_empty(), "Lizenz in EMBEDDED ergänzen oder hier als geklärt eintragen: {missing:#?}");
}

/// Die Texte zu den Schriften von egui sind Kopien aus dessen Crate.
#[test]
fn fonts_of_egui_come_with_their_licenses() {
    let packages = packages();
    let (_, (dir, _)) = packages.iter().find(|((name, _), _)| name == "epaint_default_fonts").expect("egui-Schriften");
    for (ours, theirs) in [
        ("font-hack.txt", "Hack-Regular.txt"),
        ("font-ubuntu.txt", "UFL.txt"),
        ("font-emoji-icon.txt", "emoji-icon-font-mit-license.txt"),
    ] {
        let ours = Path::new(env!("CARGO_MANIFEST_DIR")).join("texts").join(ours);
        assert_eq!(read(&ours), read(&dir.join("fonts").join(theirs)), "{theirs}");
    }
}
