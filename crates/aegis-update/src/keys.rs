//! Vertrauenswürdige Minisign-Public-Keys (Base64, eine Zeile je Schlüssel).

/// Jeder Eintrag darf Release-Manifeste signieren. Ein Wechsel geht nur über ein Release,
/// das mit einem hier bereits eingetragenen Schlüssel signiert ist.
pub const TRUSTED_KEYS: &[&str] = &[
    // Hauptschlüssel, Key-ID 61B77B041B1F5258, erzeugt am 2026-12-21.
    "RWRYUh8bBHu3Yf4urLMnCQHUtXhixoE04+ywzqGR977xc3XHk8Gj91cG",
    // Alter Schlüssel, Key-ID C4FE01C4EC24E778, erzeugt am 2026-11-15; der private Schlüssel
    // ist verloren. Bleibt nur, damit das Manifest von v0.2.1 (Vorgänger von v0.3.2, dem
    // ersten Release mit neuem Schlüssel) noch geprüft werden kann. Im Release danach entfernen.
    "RWR45yTsxAH+xHgzb35rEMu0rj9MgdWjFK9okZwflgA5TPikEYDPXK8M",
];
