//! User-scoped, non-roaming generic credential. No provider secrets here.
use super::{Failure, Secret, Vault};
use windows_sys::Win32::{Foundation::ERROR_NOT_FOUND, Security::Credentials::*};
use zeroize::{Zeroize, Zeroizing};
struct Item(Vec<u16>);
impl Item {
    fn new(name: &str) -> Self {
        Self(name.encode_utf16().chain([0]).collect())
    }
    fn application() -> Self {
        Self::new(&format!(
            "{}:{}",
            super::super::SERVICE,
            super::super::MASTER_KEY_ACCOUNT
        ))
    }
}
impl Vault for super::super::SystemVault {
    fn read(&self) -> Result<Option<Secret>, Failure> {
        Item::application().read()
    }
    fn insert(&self, value: &[u8]) -> Result<bool, Failure> {
        Item::application().insert(value)
    }
}
impl Vault for Item {
    fn read(&self) -> Result<Option<Secret>, Failure> {
        let mut ptr = std::ptr::null_mut();
        // The target is NUL terminated. A successful call transfers one allocation.
        if unsafe { CredReadW(self.0.as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) } == 0 {
            return if std::io::Error::last_os_error().raw_os_error() == Some(ERROR_NOT_FOUND as i32)
            {
                Ok(None)
            } else {
                Err(Failure::Unavailable)
            };
        }
        if ptr.is_null() {
            return Err(Failure::Invalid);
        }
        // Copy only a 32-byte blob and wipe its temporary buffer before CredFree.
        unsafe {
            let row = &*ptr;
            let result = if row.CredentialBlobSize != 32 || row.CredentialBlob.is_null() {
                Err(Failure::Invalid)
            } else {
                let bytes = std::slice::from_raw_parts_mut(row.CredentialBlob, 32);
                let key = Zeroizing::new(bytes.to_vec());
                bytes.zeroize();
                Ok(Some(key))
            };
            CredFree(ptr.cast());
            result
        }
    }
    fn insert(&self, value: &[u8]) -> Result<bool, Failure> {
        if value.len() != 32 {
            return Err(Failure::Invalid);
        }
        if self.read()?.is_some() {
            return Ok(false);
        }
        let mut bytes = Zeroizing::new(value.to_vec());
        let mut name = self.0.clone();
        let row = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: name.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            CredentialBlobSize: 32,
            CredentialBlob: bytes.as_mut_ptr(),
            ..Default::default()
        };
        // Both backing buffers remain live for the synchronous Win32 call.
        if unsafe { CredWriteW(&row, 0) } == 0 {
            return Err(Failure::Unavailable);
        }
        if !self.read()?.is_some_and(|key| key.as_slice() == value) {
            return Err(Failure::Unavailable);
        }
        Ok(true)
    }
}
#[test]
#[ignore = "requires a disposable Windows user profile"]
fn isolated_credential_lifecycle() {
    let item = Item::new(&format!("ai-image-bridge.test.{}", uuid::Uuid::new_v4()));
    assert!(item.read().unwrap().is_none());
    let home = tempfile::tempdir().unwrap();
    let first = super::Master::load(home.path(), &item).unwrap();
    let second = super::Master::load(home.path(), &item).unwrap();
    assert!(first
        .with_key(|key| second.with_key(|again| key == again).unwrap())
        .unwrap());
    assert!(!item.insert(&[1; 32]).unwrap());
    std::fs::write(home.path().join("config.json"), b"protected").unwrap();
    // Remove only the random test target, never the application target.
    assert_ne!(
        unsafe { CredDeleteW(item.0.as_ptr(), CRED_TYPE_GENERIC, 0) },
        0
    );
    assert!(matches!(
        super::Master::load(home.path(), &item),
        Err(Failure::Missing)
    ));
}
