mod alloc;
mod crypto;
mod error;
mod memory;
mod pin;
mod session;
mod storage;
mod vault;

pub use crypto::KdfParams;
pub use error::AegisError;
pub use pin::{PinKey, PinLock};
pub use session::{MasterChange, Session};
pub use storage::destroy_vault;
pub use vault::{Entry, Vault};
pub use alloc::ZeroizingAlloc;
