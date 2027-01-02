//! CONTRACT: the public functions are changed only by the lead architect.
//!
//! Keys of cloud providers in the key store of the system (decision 0011): the Keychain on macOS,
//! the Credential Manager on Windows, a secret service (GNOME Keyring, `KWallet`) on Linux. A Linux
//! machine without a secret service gets an error. Keys are never written to a file.

use std::fmt;

#[derive(Debug, thiserror::Error)]
pub enum VaultError {
    #[error("keys cannot be saved for {0}")]
    UnknownProvider(String),
    #[error("this text is not a key")]
    BadKey,
    #[error("no key is saved for {0}")]
    NoKey(String),
    #[error("the key store of the system cannot be used: {0}")]
    Unavailable(String),
}

/// The providers a key can be saved for, each with the only host its key may go to.
const PROVIDERS: [(&str, &str); 4] = [
    ("anthropic", "api.anthropic.com"),
    ("openai", "api.openai.com"),
    ("google", "generativelanguage.googleapis.com"),
    ("opencode", "opencode.ai"),
];
const SERVICE: &str = "stayput";
const MAX_KEY: usize = 512;

/// Keys of servers may be long signed tokens.
const MAX_SERVER_KEY: usize = 4096;
/// Shorter ones could not be cut out of the server's words without cutting ordinary words too.
const MIN_SERVER_KEY: usize = 8;

/// A key on its way to a request or into the sandbox of its server. It cannot be printed.
#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Secret(hidden)")
    }
}

#[derive(Default)]
enum Store {
    #[default]
    System,
    #[cfg(test)]
    Memory(std::cell::RefCell<std::collections::HashMap<String, String>>),
}

/// Which key of which MCP server.
#[derive(Clone, Copy, Debug)]
pub struct ServerKey<'a> {
    pub server: &'a str,
    /// The variable in which the server gets it.
    pub variable: &'a str,
    /// Everything the person added the server with, as a digest. A key saved for one program is never
    /// given to another one of the same name.
    pub program: &'a str,
}

impl ServerKey<'_> {
    /// No provider has a colon in its name, so the two kinds of keys never meet.
    fn account(&self) -> String {
        format!("mcp:{}:{}", self.server, self.variable)
    }
}

/// There is no public way to read the key of a provider back. Only the adapters in this crate can, for
/// their host. The key of an MCP server can be read, for the program it was saved for.
#[derive(Default)]
pub struct Vault {
    store: Store,
}

impl fmt::Debug for Vault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Vault")
    }
}

impl Vault {
    #[must_use]
    pub fn system() -> Self {
        Self::default()
    }

    /// Tests never reach the real key store; it could show a prompt and hold real keys.
    #[cfg(test)]
    pub(crate) fn memory() -> Self {
        Self { store: Store::Memory(std::cell::RefCell::default()) }
    }

    pub fn save(&self, provider: &str, key: &str) -> Result<(), VaultError> {
        let host = host_of(provider)?;
        let key = sound(key, 1..=MAX_KEY)?;
        // The host is stored with the key, so a key saved for one host is never read for another.
        self.write(provider, &format!("{host}\n{key}"))
    }

    pub fn has(&self, provider: &str) -> Result<bool, VaultError> {
        host_of(provider)?;
        Ok(self.read(provider)?.is_some())
    }

    pub fn remove(&self, provider: &str) -> Result<(), VaultError> {
        host_of(provider)?;
        self.delete(provider)
    }

    pub fn save_for_server(&self, place: ServerKey<'_>, key: &str) -> Result<(), VaultError> {
        let key = sound(key, MIN_SERVER_KEY..=MAX_SERVER_KEY)?;
        self.write(&place.account(), &format!("{}\n{key}", place.program))
    }

    /// [`VaultError::NoKey`] also when the key was saved for another program.
    pub fn for_server(&self, place: ServerKey<'_>) -> Result<Secret, VaultError> {
        let missing = || VaultError::NoKey(place.variable.to_owned());
        let record = self.read(&place.account())?.ok_or_else(missing)?;
        let (program, key) = record.split_once('\n').ok_or_else(missing)?;
        if program == place.program { Ok(Secret(key.to_owned())) } else { Err(missing()) }
    }

    pub fn remove_for_server(&self, place: ServerKey<'_>) -> Result<(), VaultError> {
        self.delete(&place.account())
    }

    fn delete(&self, provider: &str) -> Result<(), VaultError> {
        match &self.store {
            Store::System => system_entry(provider)?.delete_credential().map_err(|error| describe(provider, &error)),
            #[cfg(test)]
            Store::Memory(map) => {
                map.borrow_mut().remove(provider).map(drop).ok_or_else(|| VaultError::NoKey(provider.to_owned()))
            }
        }
    }

    pub(crate) fn key_for(&self, provider: &str, host: &str) -> Result<Secret, VaultError> {
        let missing = || VaultError::NoKey(provider.to_owned());
        let record = self.read(provider)?.ok_or_else(missing)?;
        let (bound, key) = record.split_once('\n').ok_or_else(missing)?;
        if bound != host || host_of(provider)? != host {
            return Err(VaultError::Unavailable(format!("the key for {provider} may not be sent to this host")));
        }
        Ok(Secret(key.to_owned()))
    }

    fn write(&self, provider: &str, record: &str) -> Result<(), VaultError> {
        match &self.store {
            Store::System => system_entry(provider)?.set_password(record).map_err(|error| describe(provider, &error)),
            #[cfg(test)]
            Store::Memory(map) => {
                map.borrow_mut().insert(provider.to_owned(), record.to_owned());
                Ok(())
            }
        }
    }

    fn read(&self, provider: &str) -> Result<Option<String>, VaultError> {
        match &self.store {
            Store::System => match system_entry(provider)?.get_password() {
                Ok(record) => Ok(Some(record)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(error) => Err(describe(provider, &error)),
            },
            #[cfg(test)]
            Store::Memory(map) => Ok(map.borrow().get(provider).cloned()),
        }
    }
}

fn sound(key: &str, length: std::ops::RangeInclusive<usize>) -> Result<&str, VaultError> {
    let key = key.trim();
    let graphic = key.bytes().all(|byte| byte.is_ascii_graphic());
    if graphic && length.contains(&key.len()) { Ok(key) } else { Err(VaultError::BadKey) }
}

fn host_of(provider: &str) -> Result<&'static str, VaultError> {
    PROVIDERS
        .iter()
        .find(|(name, _)| *name == provider)
        .map(|(_, host)| *host)
        .ok_or_else(|| VaultError::UnknownProvider(provider.to_owned()))
}

#[cfg(not(test))]
fn system_entry(provider: &str) -> Result<keyring::Entry, VaultError> {
    keyring::Entry::new(SERVICE, provider).map_err(|error| describe(provider, &error))
}

/// In test builds of this crate the real key store does not exist.
#[cfg(test)]
fn system_entry(provider: &str) -> Result<keyring::Entry, VaultError> {
    let _ = (SERVICE, provider, keyring::Entry::new);
    Err(VaultError::Unavailable("tests do not use the key store of the system".to_owned()))
}

/// Fixed texts only: some errors of the key store carry the stored bytes.
fn describe(provider: &str, error: &keyring::Error) -> VaultError {
    let message = match error {
        keyring::Error::NoEntry => return VaultError::NoKey(provider.to_owned()),
        keyring::Error::NoStorageAccess(_) => "it is locked or access was refused; unlock it and try again",
        keyring::Error::BadEncoding(_) => "the saved entry is damaged; remove it and save the key again",
        _ if cfg!(all(unix, not(target_os = "macos"))) => {
            "no secret service is running; start GNOME Keyring or KWallet. Stayput never saves a key to a file"
        }
        _ => "it did not answer as expected",
    };
    VaultError::Unavailable(message.to_owned())
}

#[cfg(test)]
#[path = "tests/vault.rs"]
mod tests;
