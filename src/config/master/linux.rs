//! Linux Secret Service. Never replace a missing or locked credential with a file.
use super::{Failure, Secret, Vault};
use base64::{engine::general_purpose::STANDARD, Engine};
use zeroize::Zeroizing;
fn call(buf: &mut [u8; 45], write: bool) -> Result<bool, Failure> {
    unsafe extern "C" {
        fn bridge_secret(
            service: *const libc::c_char,
            buffer: *mut u8,
            write: libc::c_int,
        ) -> libc::c_int;
    }
    let service = std::ffi::CString::new(super::super::SERVICE).map_err(|_| Failure::Invalid)?;
    // The synchronous shim accepts a 44-byte Base64 value and a trailing NUL.
    match unsafe { bridge_secret(service.as_ptr(), buf.as_mut_ptr(), write.into()) } {
        1 => Ok(true),
        0 => Ok(false),
        _ => Err(Failure::Unavailable),
    }
}
impl Vault for super::super::SystemVault {
    fn read(&self) -> Result<Option<Secret>, Failure> {
        let mut buf = Zeroizing::new([0; 45]);
        if !call(&mut buf, false)? {
            return Ok(None);
        }
        let secret = Zeroizing::new(STANDARD.decode(&buf[..44]).map_err(|_| Failure::Invalid)?);
        if secret.len() != 32 {
            return Err(Failure::Invalid);
        }
        Ok(Some(secret))
    }
    fn insert(&self, value: &[u8]) -> Result<bool, Failure> {
        if value.len() != 32 {
            return Err(Failure::Invalid);
        }
        if self.read()?.is_some() {
            return Ok(false);
        }
        let mut buf = Zeroizing::new([0; 45]);
        STANDARD
            .encode_slice(value, &mut buf[..44])
            .map_err(|_| Failure::Invalid)?;
        if !call(&mut buf, true)?
            || !self
                .read()?
                .is_some_and(|stored| stored.as_slice() == value)
        {
            return Err(Failure::Unavailable);
        }
        Ok(true)
    }
}
