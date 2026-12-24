use thiserror::Error;

#[derive(Debug, Error)]
pub enum AegisError {
    #[error("Dateifehler: {0}")]
    Io(#[from] std::io::Error),

    /// Ohne den Fehler von serde_json: Dessen Text zitiert Werte aus dem entschlüsselten Tresor.
    #[error("Datenfehler: Der Inhalt ist nicht lesbar")]
    Json,

    #[error("Keine Zufallsquelle verfügbar")]
    Random,

    #[error("Speicherschutz von Windows nicht verfügbar")]
    MemoryProtection,

    #[error("Kontoschutz von Windows nicht verfügbar")]
    UserProtection,

    #[error("Schlüsselableitung fehlgeschlagen")]
    Kdf,

    #[error("Falsches Passwort oder beschädigte Datei")]
    Crypto,

    /// Das Passwort passt zum Backup, aber nicht mehr zur Tresordatei.
    #[error("Das Passwort stimmt, aber die Tresordatei ist beschädigt. Im selben Ordner liegt eine Sicherung (vault.aegis.bak)")]
    Damaged,

    /// Das Passwort passt zum Tresor oder seiner Sicherung, aber das gewählte Backup lässt sich damit nicht öffnen.
    #[error("Das Passwort passt zum Tresor, aber nicht zum Backup. Wahrscheinlich ist die Backup-Datei beschädigt")]
    BackupDamaged,

    #[error("Ungültiges Dateiformat")]
    Format,

    #[error("Die Datei ist größer als 64 MB und kann kein Tresor von Aegis sein")]
    TooLarge,

    /// Eine größere Datei ließe sich danach nicht mehr öffnen ([`AegisError::TooLarge`]).
    #[error("Der Tresor wäre damit größer als 64 MB. Bitte kürze oder lösche etwas, zum Beispiel lange Notizen")]
    VaultFull,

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

    #[error("Bitte auch die PIN eingeben")]
    PinMissing,

    /// Zeiten in Unix-Sekunden; `file` fehlt bei Dateien aus der Zeit vor der Zählung.
    #[error("Diese Tresordatei ist veraltet und wird nicht angenommen")]
    Outdated { file: Option<u64>, known: u64 },

    #[error("Diese Datei gehört zu einem anderen Tresor und wird nicht angenommen")]
    OtherVault,

    /// PIN-Entsperren ohne gemerkten Stand: Erst muss der Nutzer die Datei bestätigen.
    #[error("Der gemerkte Stand des Tresors fehlt")]
    NotRemembered,

    #[error("In einem anderen Aegis-Fenster wurde inzwischen gespeichert. Bitte sperren, neu entsperren und die Änderung wiederholen")]
    ChangedElsewhere,

    /// `start`: die ersten vier Zeichen des Codes, der zu dieser Datei gehört.
    #[error(
        "Auf diesem PC fehlt die Zusatznummer für diese Datei. Bitte den Notfallcode eingeben, der mit {start} beginnt"
    )]
    ExtraKeyMissing { start: String },

    #[error("Der Notfallcode stimmt so nicht. Bitte prüfe ihn auf Vertipper")]
    CodeTypo,

    #[error("Dieser Notfallcode gehört nicht zu dieser Datei. Sie braucht den Code, der mit {start} beginnt")]
    OtherCode { start: String },

    /// Der Tresor auf diesem PC hat eine Zusatznummer, die Datei aber nicht.
    #[error("Diese Tresordatei ist ohne Zusatznummer gespeichert und wird nicht angenommen. Als Backup kannst du sie wiederherstellen")]
    ExtraKeyExpected,

    #[error("Die Zusatznummer lässt sich auf diesem PC nicht geschützt speichern")]
    ExtraKeyNotStored,
}

impl From<serde_json::Error> for AegisError {
    fn from(_: serde_json::Error) -> Self {
        AegisError::Json
    }
}
