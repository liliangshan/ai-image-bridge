//! Process-local master key. The OS store must never update an existing item.
use ring::rand::{SecureRandom, SystemRandom};
use std::{path::Path, sync::RwLock};
use zeroize::Zeroizing;

type Secret = Zeroizing<Vec<u8>>;
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    Unavailable,
    Missing,
    Invalid,
    Closed,
}
trait Vault {
    fn read(&self) -> Result<Option<Secret>, Failure>;
    /// False means a concurrent creator won. Never use an upsert here.
    fn insert(&self, value: &[u8]) -> Result<bool, Failure>;
}
#[cfg(target_os = "macos")]
impl Vault for super::MacKeychain {
    fn read(&self) -> Result<Option<Secret>, Failure> {
        match security_framework::passwords::get_generic_password(
            super::SERVICE,
            super::MASTER_KEY_ACCOUNT,
        ) {
            Ok(v) => Ok(Some(Zeroizing::new(v))),
            Err(e) if e.code() == -25300 => Ok(None), // errSecItemNotFound
            Err(_) => Err(Failure::Unavailable),
        }
    }
    fn insert(&self, value: &[u8]) -> Result<bool, Failure> {
        use security_framework::item::{ItemAddOptions, ItemAddValue, ItemClass};
        let mut item = ItemAddOptions::new(ItemAddValue::Data {
            class: ItemClass::generic_password(),
            data: core_foundation::data::CFData::from_buffer(value),
        });
        item.set_service(super::SERVICE)
            .set_account_name(super::MASTER_KEY_ACCOUNT);
        match item.add() {
            Ok(()) => Ok(true),
            Err(e) if e.code() == -25299 => Ok(false),
            Err(_) => Err(Failure::Unavailable),
        }
    }
}

pub struct Master(RwLock<Option<Secret>>);
impl Master {
    fn load(dir: &Path, vault: &impl Vault) -> Result<Self, Failure> {
        let key = match vault.read()? {
            Some(key) => key,
            None => {
                for name in [
                    "config.json",
                    "images.json",
                    "migration-v1.json",
                    "probes.json",
                    "before-import.json",
                ] {
                    match dir.join(name).symlink_metadata() {
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Ok(_) => return Err(Failure::Missing),
                        Err(_) => return Err(Failure::Unavailable),
                    }
                }
                let mut candidate = Zeroizing::new(vec![0u8; 32]);
                SystemRandom::new()
                    .fill(&mut candidate)
                    .map_err(|_| Failure::Unavailable)?;
                if vault.insert(&candidate)? {
                    candidate
                } else {
                    vault.read()?.ok_or(Failure::Missing)?
                }
            }
        };
        if key.len() != 32 {
            return Err(Failure::Invalid);
        }
        Ok(Self(RwLock::new(Some(key))))
    }
    pub fn with_key<T>(&self, action: impl FnOnce(&[u8]) -> T) -> Result<T, Failure> {
        let guard = self.0.read().map_err(|_| Failure::Unavailable)?;
        Ok(action(guard.as_ref().ok_or(Failure::Closed)?))
    }
    pub fn clear(&self) {
        self.0.write().unwrap_or_else(|e| e.into_inner()).take();
    }
}

#[cfg(target_os = "linux")]
mod linux;
#[cfg(windows)]
mod windows;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
static SESSION: std::sync::OnceLock<Result<Master, Failure>> = std::sync::OnceLock::new();
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub fn session() -> Result<&'static Master, &'static Failure> {
    SESSION
        .get_or_init(|| {
            let store = super::Store::system().map_err(|_| Failure::Unavailable)?;
            // CredWrite is an upsert. Serialize the entire first-read/create sequence.
            #[cfg(any(windows, target_os = "linux"))]
            let _guard = super::Checkpoint::new(
                store.dir.join("master-init"),
                1,
                std::time::Duration::from_secs(5),
            )
            .acquire()
            .map_err(|_| Failure::Unavailable)?;
            Master::load(&store.dir, &store.keys)
        })
        .as_ref()
}
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub fn shutdown() {
    if let Some(Ok(key)) = SESSION.get() {
        key.clear();
    }
}

#[cfg(test)]
mod tests;
