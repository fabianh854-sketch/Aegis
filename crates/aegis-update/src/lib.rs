//! Netzwerkfreie Bausteine für sichere Updates: Version, signiertes Manifest, Prüfung.

mod files;
pub mod instance;
mod key_change;
mod keys;
mod manifest;
mod status;
mod uninstaller;
mod version;

pub use files::{
    write_atomic, APP_EXE, KEY_CHANGE_NAME, KEY_CHANGE_SIGNATURE_NAME, MANIFEST_NAME, SIGNATURE_NAME, UNINSTALLER,
    UNINSTALL_KEY, UPDATER_EXE,
};
pub use key_change::{verify_key_change, KeyChange, KeySet};
pub use keys::{MAIN_KEY_SERIAL, RECOVERY_KEYS, TRUSTED_KEYS};
pub use manifest::{
    decide, sha256_hex, verify, Decision, FileEntry, Manifest, UpdateError, REASON_CLOCK, VALIDITY_SECS,
};
pub use status::{
    env_dir, local_dir, now, read_status, roaming_dir, staging_dir, status_path, write_status, UpdateStatus,
};
pub use uninstaller::{is_outdated_uninstaller, setup_comment, setup_name, verify_setup};
pub use version::{installed, Version};
