//! Where the API key is kept. The key never goes into an error message, so the
//! errors of the underlying store are replaced by fixed text.

use keyring::{Entry, Error};

const SERVICE: &str = "dev.aurion.desktop";
const USER: &str = "groq-api-key";
const MAX_KEY_CHARS: usize = 200;

/// Holds the one API key. The error strings are shown to the user.
pub trait SecretStore: Send + Sync {
    /// `Ok(None)` when no key is saved.
    fn get(&self) -> Result<Option<String>, String>;
    /// Saves the key, replacing any earlier one.
    fn set(&self, key: &str) -> Result<(), String>;
    /// Deleting a missing key is `Ok`.
    fn delete(&self) -> Result<(), String>;
}

/// The key in Windows Credential Manager.
pub struct CredentialStore;

impl CredentialStore {
    fn entry() -> Result<Entry, Error> {
        Entry::new(SERVICE, USER)
    }
}

impl SecretStore for CredentialStore {
    fn get(&self) -> Result<Option<String>, String> {
        match Self::entry().and_then(|entry| entry.get_password()) {
            Ok(key) => Ok(Some(key)),
            Err(Error::NoEntry) => Ok(None),
            Err(_) => Err("I couldn't read the API key from Windows Credential Manager.".into()),
        }
    }

    fn set(&self, key: &str) -> Result<(), String> {
        Self::entry()
            .and_then(|entry| entry.set_password(key))
            .map_err(|_| "I couldn't save the API key in Windows Credential Manager.".into())
    }

    fn delete(&self) -> Result<(), String> {
        match Self::entry().and_then(|entry| entry.delete_credential()) {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(_) => Err("I couldn't delete the API key from Windows Credential Manager.".into()),
        }
    }
}

/// Trims a pasted key and checks that it could be one: 1 to 200 printable
/// ASCII characters with no spaces. The error does not repeat the input.
pub fn clean_key(raw: &str) -> Result<String, String> {
    let key = raw.trim();
    if key.is_empty() || key.len() > MAX_KEY_CHARS || !key.bytes().all(|b| b.is_ascii_graphic()) {
        return Err("That doesn't look like an API key. Paste it again without spaces.".into());
    }
    Ok(key.to_string())
}
