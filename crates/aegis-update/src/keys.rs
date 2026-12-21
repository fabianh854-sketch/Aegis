//! Vertrauenswürdige Minisign-Public-Keys (Base64, eine Zeile je Schlüssel).

/// Jeder Eintrag darf Release-Manifeste signieren. Ein Wechsel geht nur über ein Release,
/// das mit einem hier bereits eingetragenen Schlüssel signiert ist.
pub const TRUSTED_KEYS: &[&str] = &[
    // Hauptschlüssel, Key-ID 61B77B041B1F5258, erzeugt am 2026-12-21.
    "RWRYUh8bBHu3Yf4urLMnCQHUtXhixoE04+ywzqGR977xc3XHk8Gj91cG",
    // Der alte Schlüssel C4FE01C4EC24E778 (privater Teil verloren) wurde mit v0.3.3 entfernt;
    // v0.3.2 als Vorgänger ist bereits mit dem neuen Schlüssel signiert.
];
