//! Lizenztexte von Aegis und allem, was in den Programmen steckt. App und Installer zeigen sie an, das Zip
//! enthält sie als Dateien.
//!
//! `texts/crates.txt` ist erzeugt; `tests/shipped.rs` prüft, dass nichts fehlt, und schreibt sie neu.

/// Wer im Urhebervermerk steht.
pub const COPYRIGHT: &str = "© 2026 HVX";

/// Lizenz von Aegis selbst.
pub const AEGIS: &str = include_str!("../../../LICENSE");

/// Alle Rust-Crates in aegis.exe, aegis-updater.exe und dem Installer.
const CRATES: &str = include_str!("../texts/crates.txt");
/// Was jedes Rust-Programm unter Windows aus der Standardbibliothek mitbringt. Von Hand aus dem Quellcode der
/// Rust-Version in `rust-toolchain.toml` zusammengestellt.
const RUST: &str = include_str!("../texts/rust.txt");
/// Häufige Wörter für die Prüfung neuer Master-Passwörter (`aegis-app/assets/haeufige-woerter.txt`).
const WORDS: &str = include_str!("../texts/words.txt");

const OFL: &str = "SIL Open Font License 1.1";

/// Schriften: Namen, Lizenz und Text. Die letzten drei bringt egui mit.
const FONTS: [(&str, &str, &str); 5] = [
    ("IBM Plex Mono, IBM Plex Sans", OFL, include_str!("../../aegis-app/assets/fonts/OFL-IBMPlex.txt")),
    ("Source Serif 4", OFL, include_str!("../../aegis-app/assets/fonts/OFL-SourceSerif.txt")),
    ("Emoji Icon Font", "MIT", include_str!("../texts/font-emoji-icon.txt")),
    ("Hack", "MIT und Bitstream Vera", include_str!("../texts/font-hack.txt")),
    ("Ubuntu Light", "Ubuntu Font Licence 1.0", include_str!("../texts/font-ubuntu.txt")),
];

/// Trennt in den Dateien die Abschnitte. Darauf folgen eine Zeile „Namen · Lizenz“, noch einmal der Strich
/// und der Text.
pub const RULE: &str = "================================================================================";

/// Ein Lizenztext und alles, wofür er gilt.
#[derive(Debug, Clone, PartialEq)]
pub struct License {
    pub names: Vec<&'static str>,
    /// Kurzer Name der Lizenz, z. B. „MIT oder Apache-2.0“.
    pub license: &'static str,
    /// Lizenz im Wortlaut.
    pub text: &'static str,
}

/// Die Lizenzen aller fremden Teile von Aegis, jeder Text nur einmal.
pub fn licenses() -> Vec<License> {
    [base(), fonts(), crates()].concat()
}

/// Ein Baustein, der in Aegis steckt.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub name: &'static str,
    pub license: &'static str,
    pub text: &'static str,
}

/// Alle Bausteine, nach Art getrennt; Schriften und Crates nach Namen sortiert.
pub struct Parts {
    /// Rust-Standardbibliothek und Wortliste.
    pub base: Vec<Part>,
    pub fonts: Vec<Part>,
    pub crates: Vec<Part>,
}

impl Parts {
    pub fn load() -> Self {
        let sorted = |licenses| {
            let mut parts = parts(licenses);
            parts.sort_by_key(|p| p.name.to_lowercase());
            parts
        };
        Self { base: parts(base()), fonts: sorted(fonts()), crates: sorted(crates()) }
    }

    pub fn iter(&self) -> impl Iterator<Item = &Part> {
        self.base.iter().chain(&self.fonts).chain(&self.crates)
    }
}

fn base() -> Vec<License> {
    [sections(RUST), sections(WORDS)].concat()
}

fn fonts() -> Vec<License> {
    FONTS.map(|(names, license, text)| License { names: names.split(", ").collect(), license, text }).into()
}

fn crates() -> Vec<License> {
    sections(CRATES)
}

fn parts(licenses: Vec<License>) -> Vec<Part> {
    let each = |l: License| l.names.into_iter().map(move |name| Part { name, license: l.license, text: l.text });
    licenses.into_iter().flat_map(each).collect()
}

/// Liest das Format mit [`RULE`].
fn sections(file: &'static str) -> Vec<License> {
    let mut found = Vec::new();
    let mut pieces = file.split(RULE).map(str::trim).skip(1);
    while let (Some(head), Some(text)) = (pieces.next(), pieces.next()) {
        let (names, license) = head.split_once(" · ").unwrap_or((head, ""));
        found.push(License { names: names.split(", ").collect(), license, text });
    }
    found
}

/// Fügt hart umbrochene Absätze (wie in LICENSE) zu fließendem Text zusammen, damit die Karte
/// selbst umbrechen kann. Der zentrierte Titelblock am Anfang bleibt zeilenweise.
pub fn reflow(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .split("\n\n")
        .map(|block| block.trim_matches('\n'))
        .filter(|block| !block.trim().is_empty())
        .map(|block| {
            let centered = block.lines().next().is_some_and(|l| l.len() - l.trim_start().len() >= 10);
            let lines = block.lines().map(str::trim).filter(|l| !l.is_empty());
            // Vermerke wie „Copyright (c) …“ stehen je in einer eigenen Zeile.
            let notices = block.lines().all(|l| l.trim_start().starts_with("Copyright"));
            if centered || notices {
                lines.collect::<Vec<_>>().join("\n")
            } else {
                lines.collect::<Vec<_>>().join(" ")
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_has_a_name_a_license_and_a_text() {
        let parts = Parts::load();
        assert!(parts.crates.len() > 100, "{}", parts.crates.len());
        assert_eq!(parts.iter().count(), licenses().iter().map(|l| l.names.len()).sum::<usize>());
        for part in parts.iter() {
            assert!(!part.name.is_empty() && !part.license.is_empty(), "{part:?}");
            assert!(part.text.len() > 300, "{}: {}", part.name, part.text);
            assert!(!part.text.contains(RULE), "{}", part.name);
        }
    }

    #[test]
    fn one_text_can_belong_to_several_parts() {
        let file: &'static str = Box::leak(format!("Vorwort\n{RULE}\na, b · MIT\n{RULE}\n\nText\n").into_boxed_str());
        assert_eq!(sections(file), [License { names: vec!["a", "b"], license: "MIT", text: "Text" }]);
        let part = |name| Part { name, license: "MIT", text: "Text" };
        assert_eq!(parts(sections(file)), [part("a"), part("b")]);
    }

    #[test]
    fn reflow_joins_paragraph_lines_and_keeps_title_block() {
        let text = "            Apache License\n            Version 2.0\n\n   1. Definitions.\n\n   \"License\" shall mean\n   the terms.\n";
        assert_eq!(
            reflow(text),
            vec!["Apache License\nVersion 2.0", "1. Definitions.", "\"License\" shall mean the terms."]
        );
        assert_eq!(
            reflow("Copyright (c) 2020 A\r\nCopyright (c) 2021 B"),
            ["Copyright (c) 2020 A\nCopyright (c) 2021 B"]
        );
    }

    #[test]
    fn license_reflows_into_paragraphs() {
        let paragraphs = reflow(AEGIS);
        assert!(paragraphs.len() > 20);
        assert!(paragraphs.iter().all(|p| !p.contains("\n\n")));
    }
}
