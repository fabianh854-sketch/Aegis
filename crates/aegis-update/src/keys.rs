//! Vertrauenswürdige Minisign-Public-Keys (Base64). Von `aegis-sign rotate` erzeugt; das Format
//! prüft ein Test in aegis-sign. Ablauf im Notfall: docs/notfall-schluesselwechsel.md

/// Der Hauptschlüssel signiert die Release-Manifeste.
pub const TRUSTED_KEYS: &[&str] = &[
    // Key-ID 61B77B041B1F5258
    "RWRYUh8bBHu3Yf4urLMnCQHUtXhixoE04+ywzqGR977xc3XHk8Gj91cG",
];

/// Laufende Nummer des Hauptschlüssels. Ein signierter Schlüsselwechsel gilt nur mit höherer Nummer.
pub const MAIN_KEY_SERIAL: u32 = 0;

/// Notfallschlüssel (nur offline auf dem USB-Stick). Er darf ausschließlich einen Schlüsselwechsel
/// signieren, keine Manifeste.
pub const RECOVERY_KEYS: &[&str] = &[
    // Key-ID 2AAD9EBC7E321FAB
    "RWSrHzJ+vJ6tKnENE8JJ7Wa0NKPCB+qEA3wbUpVeHYAwHEXL6AKvYYog",
];
