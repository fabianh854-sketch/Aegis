use thiserror::Error;

#[derive(Debug, Error)]
pub enum AegisError {
    #[error("Dateifehler: {0}")]
    Io(#[from] std::io::Error),

    #[error("Datenfehler: {0}")]
    Json(#[from] serde_json::Error),

    #[error("Keine Zufallsquelle verfügbar")]
    Random,

    #[error("Speicherschutz von Windows nicht verfügbar")]
    MemoryProtection,

    #[error("Schlüsselableitung fehlgeschlagen")]
    Kdf,

    #[error("Falsches Passwort oder beschädigte Datei")]
    Crypto,

    /// Das Passwort passt zum Backup, aber nicht mehr zur Tresordatei.
    #[error("Das Passwort stimmt, aber die Tresordatei ist beschädigt. Im selben Ordner liegt eine Sicherung (vault.aegis.bak)")]
    Damaged,

    #[error("Ungültiges Dateiformat")]
    Format,

    #[error("Nicht unterstützte Format-Version: {0}")]
    UnsupportedVersion(u8),

    #[error("Unsichere oder ungültige Parameter in der Tresordatei")]
    UnsafeParams,

    #[error("Es gibt bereits einen Tresor")]
    AlreadyExists,

    #[error("Aktuelles Passwort ist falsch")]
    WrongPassword,

    #[error("Falsche PIN")]
    WrongPin,
}
