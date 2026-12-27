mod alloc;
mod crypto;
mod error;
mod extra_key;
mod freshness;
mod key_store;
mod memory;
mod pin;
mod session;
mod storage;
mod user_protect;
mod vault;

pub use alloc::ZeroizingAlloc;
pub use crypto::{fill_random, KdfParams};
pub use error::AegisError;
pub use extra_key::{tidy_code, ExtraKey, CODE_LEN};
pub use freshness::VaultFiles;
pub use pin::{PinKey, PinLock};
pub use session::{
    missing_extra_key, shares_password, Backup, ExtraKeyJob, ExtraKeySwitch, MasterChange, Opened, Session,
    Unconfirmed, VaultInfo,
};
pub use storage::{automatic_backup, destroy_vault};
pub use vault::{Entry, Vault};

#[cfg(all(test, windows))]
mod ram_probe;
