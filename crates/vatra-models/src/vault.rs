//! CONTRACT: the public functions are changed only by the lead architect. Built in wave 2.
//!
//! Keys of cloud providers in the key store of the system (decision 0011).

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("this is not built yet")]
    NotBuilt,
    #[error("no key is saved for {0}")]
    NoKey(String),
    #[error("the key store of the system cannot be used: {0}")]
    Unavailable(String),
}

/// There is no public way to read a key back. Only the adapters in this crate can, for their host.
#[derive(Debug, Default)]
pub struct Vault {
    _private: (),
}

impl Vault {
    #[must_use]
    pub fn system() -> Self {
        Self::default()
    }

    pub fn save(&self, _provider: &str, _key: &str) -> Result<(), VaultError> {
        Err(VaultError::NotBuilt)
    }

    pub fn has(&self, _provider: &str) -> Result<bool, VaultError> {
        Err(VaultError::NotBuilt)
    }

    pub fn remove(&self, _provider: &str) -> Result<(), VaultError> {
        Err(VaultError::NotBuilt)
    }
}
