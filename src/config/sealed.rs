//! Authenticated storage envelopes. Only sealed values reach the checkpoint writer.
use super::Error;
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::{
    aead, hkdf,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Envelope {
    nonce: String,
    ciphertext: String,
}

fn derive(master: &[u8], purpose: &str) -> Result<aead::LessSafeKey, Error> {
    if master.len() != 32 {
        return Err(Error::Keychain);
    }
    let salt = hkdf::Salt::new(hkdf::HKDF_SHA256, b"ai-image-bridge/v1");
    let prk = salt.extract(master);
    let mut key = Zeroizing::new([0u8; 32]);
    prk.expand(&[purpose.as_bytes()], hkdf::HKDF_SHA256)
        .and_then(|okm| okm.fill(&mut key[..]))
        .map_err(|_| Error::Keychain)?;
    let unbound =
        aead::UnboundKey::new(&aead::AES_256_GCM, &key[..]).map_err(|_| Error::Keychain)?;
    Ok(aead::LessSafeKey::new(unbound))
}
fn aad(purpose: &str, generation: u64) -> aead::Aad<Vec<u8>> {
    aead::Aad::from(format!("ai-image-bridge:{purpose}:v1:{generation}").into_bytes())
}
impl Envelope {
    pub(crate) fn seal(
        master: &[u8],
        purpose: &str,
        generation: u64,
        value: &impl Serialize,
    ) -> Result<Self, Error> {
        let mut nonce = [0; 12];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| Error::Keychain)?;
        let mut bytes =
            Zeroizing::new(serde_json::to_vec(value).map_err(|_| Error::InvalidConfig)?);
        derive(master, purpose)?
            .seal_in_place_append_tag(
                aead::Nonce::assume_unique_for_key(nonce),
                aad(purpose, generation),
                &mut *bytes,
            )
            .map_err(|_| Error::Keychain)?;
        Ok(Self {
            nonce: STANDARD.encode(nonce),
            ciphertext: STANDARD.encode(&*bytes),
        })
    }
    pub(crate) fn open<T: serde::de::DeserializeOwned>(
        &self,
        master: &[u8],
        purpose: &str,
        generation: u64,
    ) -> Result<T, Error> {
        let nonce = STANDARD
            .decode(&self.nonce)
            .map_err(|_| Error::InvalidConfig)?;
        let nonce =
            aead::Nonce::try_assume_unique_for_key(&nonce).map_err(|_| Error::InvalidConfig)?;
        let mut bytes = Zeroizing::new(
            STANDARD
                .decode(&self.ciphertext)
                .map_err(|_| Error::InvalidConfig)?,
        );
        let plain = derive(master, purpose)?
            .open_in_place(nonce, aad(purpose, generation), &mut bytes)
            .map_err(|_| Error::InvalidConfig)?;
        serde_json::from_slice(plain).map_err(|_| Error::InvalidConfig)
    }
}

#[test]
fn authenticated_context_and_random_nonces() {
    let key = [3; 32];
    let mut a = Envelope::seal(&key, "config.json", 1, &42u64).unwrap();
    let b = Envelope::seal(&key, "config.json", 1, &42u64).unwrap();
    assert_ne!(a.nonce, b.nonce);
    assert_eq!(a.open::<u64>(&key, "config.json", 1), Ok(42));
    assert!(a.open::<u64>(&[4; 32], "config.json", 1).is_err());
    assert!(a.open::<u64>(&key, "images.json", 1).is_err());
    assert!(a.open::<u64>(&key, "config.json", 2).is_err());
    let mut bytes = STANDARD.decode(a.ciphertext).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    a.ciphertext = STANDARD.encode(bytes);
    assert!(a.open::<u64>(&key, "config.json", 1).is_err());
}
