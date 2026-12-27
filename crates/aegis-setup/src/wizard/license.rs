//! Texte der Lizenzseite.

pub(super) const LICENSE: &str = include_str!("../../../../LICENSE");
/// Lizenzen der Schriften, die in aegis.exe und im Installer stecken; sie müssen mitgeliefert werden.
pub(super) const FONT_LICENSES: [(&str, &str); 2] = [
    ("Schriften IBM Plex Sans und IBM Plex Mono", include_str!("../../../aegis-app/assets/fonts/OFL-IBMPlex.txt")),
    ("Schrift Source Serif 4", include_str!("../../../aegis-app/assets/fonts/OFL-SourceSerif.txt")),
];

/// Fügt hart umbrochene Absätze (wie in LICENSE) zu fließendem Text zusammen, damit die Karte
/// selbst umbrechen kann. Der zentrierte Titelblock am Anfang bleibt zeilenweise.
pub(super) fn reflow(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .split("\n\n")
        .map(|block| block.trim_matches('\n'))
        .filter(|block| !block.trim().is_empty())
        .map(|block| {
            let centered = block.lines().next().is_some_and(|l| l.len() - l.trim_start().len() >= 10);
            let lines = block.lines().map(str::trim).filter(|l| !l.is_empty());
            if centered {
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
    fn reflow_joins_paragraph_lines_and_keeps_title_block() {
        let text = "            Apache License\n            Version 2.0\n\n   1. Definitions.\n\n   \"License\" shall mean\n   the terms.\n";
        assert_eq!(
            reflow(text),
            vec!["Apache License\nVersion 2.0", "1. Definitions.", "\"License\" shall mean the terms."]
        );
    }

    #[test]
    fn license_reflows_into_paragraphs() {
        let paragraphs = reflow(LICENSE);
        assert!(paragraphs.len() > 20);
        assert!(paragraphs.iter().all(|p| !p.contains("\n\n")));
    }
}
