use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use zeroize::Zeroizing;

// Do not propagate parser excerpts, paths or OS keychain diagnostics to IPC.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub enum Error {
    PackageDecryption,
    InvalidConfig,
    UnsupportedVersion,
    FileAccess,
    PublishedSyncFailed,
    Keychain,
}
impl From<std::io::Error> for Error {
    fn from(_: std::io::Error) -> Self {
        Self::FileAccess
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Conversion {
    #[default]
    Inherit,
    Off,
    On,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FailurePolicy {
    #[default]
    Inherit,
    Inline,
    Stop,
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListenerConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub conversion: Conversion,
    #[serde(default)]
    pub failure: FailurePolicy,
    pub name: String,
    pub port: u16,
    pub base_url: String,
}

#[cfg(any(target_os = "macos", target_os = "linux", windows, test))]
pub mod master;
mod migration;
pub(crate) mod sealed;
pub mod storage;
mod transfer;
use crate::atomic_json::{Checkpoint, Error as FileError};
use sealed::Envelope;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub enabled: bool,
    pub name: String,
    pub kind: String,
    pub endpoint: Option<String>,
    pub region: String,
    pub bucket: String,
    pub prefix: String,
    #[serde(rename = "addressingStyle")]
    pub addressing_style: Option<String>,
    #[serde(rename = "signedUrlTtlMinutes")]
    pub ttl: u16,
    #[serde(rename = "onFailure")]
    pub on_failure: String,
    #[serde(default, rename = "retentionDays")]
    pub retention_days: Option<u16>,
    credential_ref: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    pub schema_version: u32,
    pub language: String,
    #[serde(default)]
    pub close_to_tray: bool,
    #[serde(default)]
    pub restore_listeners: bool,
    #[serde(default)]
    pub running_ids: Vec<String>,
    pub max_body_mib: u32,
    pub max_image_mib: u32,
    pub upload_concurrency: u16,
    #[serde(default)]
    pub listeners: Vec<ListenerConfig>,
    pub storage: Option<Profile>,
    #[serde(skip)]
    pub requires_retest: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: 1,
            language: "auto".into(),
            close_to_tray: false,
            restore_listeners: false,
            running_ids: vec![],
            max_body_mib: 32,
            max_image_mib: 10,
            upload_concurrency: 3,
            listeners: vec![],
            storage: None,
            requires_retest: false,
        }
    }
}
impl Settings {
    fn validate(&self) -> Result<(), Error> {
        if self.schema_version != 1 {
            return Err(Error::UnsupportedVersion);
        }
        if !matches!(
            self.language.as_str(),
            "auto" | "zh-cn" | "zh-tw" | "en" | "fr" | "de" | "ja" | "ko"
        ) {
            return Err(Error::InvalidConfig);
        }
        let mut ids = std::collections::HashSet::new();
        let mut ports = std::collections::HashSet::new();
        for listener in &self.listeners {
            if !ports.insert(listener.port)
                || (!listener.id.is_empty() && !ids.insert(&listener.id))
            {
                return Err(Error::InvalidConfig);
            }
            crate::listeners::validate(listener).map_err(|_| Error::InvalidConfig)?;
        }
        for address in self.storage.iter().filter_map(|s| s.endpoint.as_ref()) {
            let url = tauri::Url::parse(address).map_err(|_| Error::InvalidConfig)?;
            if url.scheme() != "https"
                || !url.username().is_empty()
                || url.password().is_some()
                || url.query().is_some()
                || url.fragment().is_some()
            {
                return Err(Error::InvalidConfig);
            }
        }
        Ok(())
    }
}

pub trait Keychain {
    fn with_master<T>(&self, f: impl FnOnce(&[u8]) -> Result<T, Error>) -> Result<T, Error> {
        let key = self.get(MASTER_KEY_ACCOUNT)?;
        f(&key)
    }
    fn legacy(&self, id: &str) -> Result<Option<Zeroizing<Vec<u8>>>, Error> {
        self.get(id).map(Some)
    }
    fn put(&self, id: &str, value: &[u8]) -> Result<(), Error>;
    fn get(&self, id: &str) -> Result<Zeroizing<Vec<u8>>, Error>;
    fn remove(&self, id: &str) -> Result<(), Error>;
}
#[cfg(target_os = "macos")]
pub struct MacKeychain;
#[cfg(feature = "development")]
pub const PROFILE_DIR: &str = ".ai-ImageBridge-dev";
#[cfg(not(feature = "development"))]
pub const PROFILE_DIR: &str = ".ai-ImageBridge";
#[cfg(all(
    any(target_os = "macos", target_os = "linux", windows),
    feature = "development"
))]
const SERVICE: &str = "com.liliangshan.aiimagebridge.dev.storage";
#[cfg(all(
    any(target_os = "macos", target_os = "linux", windows),
    not(feature = "development")
))]
const SERVICE: &str = "com.liliangshan.aiimagebridge.storage";
pub const MASTER_KEY_ACCOUNT: &str = "application-master-key-v1";
#[cfg(target_os = "macos")]
impl Keychain for MacKeychain {
    fn legacy(&self, id: &str) -> Result<Option<Zeroizing<Vec<u8>>>, Error> {
        if id == MASTER_KEY_ACCOUNT {
            return Err(Error::Keychain);
        }
        match security_framework::passwords::get_generic_password(SERVICE, id) {
            Ok(v) => Ok(Some(Zeroizing::new(v))),
            Err(e) if e.code() == -25300 => Ok(None),
            Err(_) => Err(Error::Keychain),
        }
    }
    fn with_master<T>(&self, f: impl FnOnce(&[u8]) -> Result<T, Error>) -> Result<T, Error> {
        master::session()
            .map_err(|_| Error::Keychain)?
            .with_key(f)
            .map_err(|_| Error::Keychain)?
    }
    fn put(&self, id: &str, value: &[u8]) -> Result<(), Error> {
        if id == MASTER_KEY_ACCOUNT {
            return Err(Error::Keychain);
        }
        security_framework::passwords::set_generic_password(SERVICE, id, value)
            .map_err(|_| Error::Keychain)
    }
    fn get(&self, id: &str) -> Result<Zeroizing<Vec<u8>>, Error> {
        if id == MASTER_KEY_ACCOUNT {
            return Err(Error::Keychain);
        }
        security_framework::passwords::get_generic_password(SERVICE, id)
            .map(Zeroizing::new)
            .map_err(|_| Error::Keychain)
    }
    fn remove(&self, id: &str) -> Result<(), Error> {
        if id == MASTER_KEY_ACCOUNT {
            return Err(Error::Keychain);
        }
        security_framework::passwords::delete_generic_password(SERVICE, id)
            .map_err(|_| Error::Keychain)
    }
}

// Only this private payload contains secrets. Never return it from IPC.
#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Payload {
    settings: Settings,
    credentials: Option<Vec<u8>>,
    #[serde(default)]
    approval: Option<[u8; 32]>,
}
// The credential bytes include the provider account identifier and secret.
// Only the authenticated payload contains this fingerprint, never the IPC view.
fn binding(p: &Profile, credentials: &[u8]) -> Result<[u8; 32], Error> {
    use sha2::{Digest, Sha256};
    if credentials.is_empty() {
        return Err(Error::Keychain);
    }
    let revision = p
        .credential_ref
        .as_deref()
        .filter(|s| !s.is_empty())
        .ok_or(Error::Keychain)?;
    let endpoint = p
        .endpoint
        .as_deref()
        .map(tauri::Url::parse)
        .transpose()
        .map_err(|_| Error::InvalidConfig)?;
    let target = serde_json::to_vec(&(
        "upload-consent-v1",
        &p.kind,
        endpoint.as_ref().map(|u| u.as_str()),
        &p.region,
        &p.bucket,
        &p.prefix,
        &p.addressing_style,
        revision,
    ))
    .map_err(|_| Error::InvalidConfig)?;
    let mut digest = Sha256::new();
    digest.update(target);
    digest.update(Sha256::digest(credentials));
    Ok(digest.finalize().into())
}
impl Drop for Payload {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.credentials.zeroize();
    }
}
impl From<FileError> for Error {
    fn from(e: FileError) -> Self {
        match e {
            FileError::PublishedSyncFailed => Self::PublishedSyncFailed,
            FileError::Version => Self::UnsupportedVersion,
            FileError::Invalid => Self::InvalidConfig,
            _ => Self::FileAccess,
        }
    }
}
const CONFIG: &str = "config.json";
pub struct Store<K> {
    dir: PathBuf,
    keys: K,
}
impl<K: Keychain> Store<K> {
    pub fn open(home: &Path, keys: K) -> Result<Self, Error> {
        let dir = home.join(PROFILE_DIR);
        let builder = fs::DirBuilder::new();
        #[cfg(unix)]
        let builder = {
            let mut builder = builder;
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
            builder
        };
        if let Err(e) = builder.create(&dir) {
            if e.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(e.into());
            }
        }
        if !dir.symlink_metadata()?.is_dir() {
            return Err(Error::FileAccess);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        }
        Ok(Self { dir, keys })
    }
    fn checkpoint(&self) -> Checkpoint {
        Checkpoint::new(self.dir.join(CONFIG), 1, Duration::from_secs(3))
    }
    fn snapshot(&self) -> Result<(u64, Payload), Error> {
        let Some(row) = self.checkpoint().read::<Envelope>()? else {
            // Leave legacy data untouched until the migration transaction runs.
            if self.dir.join("config.toml").try_exists()? {
                return Err(Error::UnsupportedVersion);
            }
            return Ok((0, Payload::default()));
        };
        let mut data: Payload = self
            .keys
            .with_master(|k| row.payload.open(k, CONFIG, row.generation))?;
        for rule in &mut data.settings.listeners {
            if rule.id.is_empty() {
                rule.id = format!("legacy-{}", rule.port);
            }
        }
        data.settings.validate()?;
        if let Some(p) = &data.settings.storage {
            p.validate()?;
        }
        if let Some(p) = data.settings.storage.as_mut() {
            if p.enabled
                && data
                    .credentials
                    .as_deref()
                    .and_then(|bytes| binding(p, bytes).ok())
                    .is_none_or(|id| Some(id) != data.approval)
            {
                p.enabled = false;
                data.settings.requires_retest = true;
            }
        }
        Ok((row.generation, data))
    }
    pub fn load(&self) -> Result<Settings, Error> {
        let (_, mut data) = self.snapshot()?;
        Ok(std::mem::take(&mut data.settings))
    }
    pub fn save(&mut self, settings: &Settings) -> Result<(), Error> {
        self.write(settings, None, None)
    }
    pub fn pipeline_snapshot(
        &self,
        restoring: bool,
    ) -> Result<(Settings, Zeroizing<Vec<u8>>), Error> {
        let (_, mut data) = self.snapshot()?;
        if data.settings.requires_retest
            || (restoring && !data.settings.storage.as_ref().is_some_and(|p| p.enabled))
        {
            return Err(Error::InvalidConfig);
        }
        let key = Zeroizing::new(data.credentials.take().ok_or(Error::Keychain)?);
        Ok((std::mem::take(&mut data.settings), key))
    }
    fn write(
        &self,
        settings: &Settings,
        replacement: Option<&[u8]>,
        consent: Option<[u8; 32]>,
    ) -> Result<(), Error> {
        settings.validate()?;
        if let Some(p) = &settings.storage {
            p.validate()?;
        }
        let (generation, previous) = self.snapshot()?;
        if previous.settings.requires_retest && replacement.is_none() {
            return Err(Error::InvalidConfig);
        }
        if consent.is_none()
            && settings.storage.as_ref().is_some_and(|p| p.enabled)
            && previous.settings.storage != settings.storage
        {
            return Err(Error::InvalidConfig);
        }
        let mut prior = previous.settings.storage.clone();
        if let Some(p) = prior.as_mut() {
            p.enabled = false;
        }
        let mut next = settings.storage.clone();
        if let Some(p) = next.as_mut() {
            p.enabled = false;
        }
        let credentials = match replacement {
            Some(bytes) => Some(bytes),
            None if prior == next => previous.credentials.as_deref(),
            None => None,
        };
        if settings.storage.as_ref().is_some_and(|p| p.enabled) && credentials.is_none() {
            return Err(Error::Keychain);
        }
        let approval = if let Some(profile) = settings.storage.as_ref().filter(|p| p.enabled) {
            let id = binding(profile, credentials.ok_or(Error::Keychain)?)?;
            if consent.or(previous.approval) != Some(id) {
                return Err(Error::InvalidConfig);
            }
            Some(id)
        } else if prior == next && replacement.is_none() {
            // Pausing uploads preserves the tested binding, not permission to upload.
            previous.approval
        } else {
            None
        };
        #[derive(Serialize)]
        struct Record<'a> {
            settings: &'a Settings,
            credentials: Option<&'a [u8]>,
            approval: Option<[u8; 32]>,
        }
        let record = Record {
            settings,
            credentials,
            approval,
        };
        let next = generation.checked_add(1).ok_or(Error::InvalidConfig)?;
        let envelope = self
            .keys
            .with_master(|k| Envelope::seal(k, CONFIG, next, &record))?;
        self.checkpoint()
            .update(Some(generation), |_| Ok(envelope))?;
        Ok(())
    }
    pub fn storage_view(&self) -> Result<Option<serde_json::Value>, Error> {
        let (generation, data) = self.snapshot()?;
        Ok(data.settings.storage.as_ref().map(|profile| {
            let mut view = serde_json::json!(profile);
            view.as_object_mut().unwrap().remove("credential_ref");
            view["hasCredentials"] =
                serde_json::json!(data.credentials.is_some() && profile.credential_ref.is_some());
            view["requiresRetest"] = serde_json::json!(data.settings.requires_retest);
            view["revision"] = serde_json::json!(generation.to_string());
            view
        }))
    }
    pub fn reuse_for_test(
        &self,
        target: &Profile,
        revision: &str,
    ) -> Result<Zeroizing<Vec<u8>>, Error> {
        let (generation, mut data) = self.snapshot()?;
        let p = data.settings.storage.as_ref().ok_or(Error::InvalidConfig)?;
        if generation.to_string() != revision
            || data.settings.requires_retest
            || p.credential_ref.is_none()
            || p.kind != target.kind
            || p.endpoint != target.endpoint
            || p.addressing_style != target.addressing_style
            || p.bucket != target.bucket
            || p.region != target.region
            || p.prefix != target.prefix
        {
            return Err(Error::InvalidConfig);
        }
        data.credentials
            .take()
            .map(Zeroizing::new)
            .ok_or(Error::Keychain)
    }
    pub fn clear_credentials(&mut self, revision: &str) -> Result<(), Error> {
        let (generation, mut data) = self.snapshot()?;
        if generation.to_string() != revision {
            return Err(Error::InvalidConfig);
        }
        let p = data.settings.storage.as_mut().ok_or(Error::InvalidConfig)?;
        p.enabled = false;
        p.credential_ref = None;
        if let Some(bytes) = data.credentials.take() {
            drop(Zeroizing::new(bytes));
        }
        data.approval = None;
        let next = generation.checked_add(1).ok_or(Error::InvalidConfig)?;
        let sealed = self
            .keys
            .with_master(|key| Envelope::seal(key, CONFIG, next, &data))?;
        self.checkpoint().update(Some(generation), |_| Ok(sealed))?;
        Ok(())
    }
    pub fn credentials(&self) -> Result<Zeroizing<Vec<u8>>, Error> {
        self.snapshot()?
            .1
            .credentials
            .take()
            .map(Zeroizing::new)
            .ok_or(Error::Keychain)
    }
    pub fn replace_credentials(&mut self, value: Zeroizing<Vec<u8>>) -> Result<(), Error> {
        let mut settings = self.load()?;
        let profile = settings.storage.as_mut().ok_or(Error::InvalidConfig)?;
        profile.credential_ref = Some(uuid::Uuid::new_v4().to_string());
        profile.enabled = false;
        self.write(&settings, Some(&value), None)
    }
}
#[cfg(target_os = "macos")]
impl Store<MacKeychain> {
    pub fn system() -> Result<Self, Error> {
        Self::open(&std::env::home_dir().ok_or(Error::FileAccess)?, MacKeychain)
    }
}

#[cfg(any(windows, target_os = "linux"))]
pub struct SystemVault;
#[cfg(any(windows, target_os = "linux"))]
impl Keychain for SystemVault {
    fn with_master<T>(&self, f: impl FnOnce(&[u8]) -> Result<T, Error>) -> Result<T, Error> {
        master::session()
            .map_err(|_| Error::Keychain)?
            .with_key(f)
            .map_err(|_| Error::Keychain)?
    }
    fn put(&self, _: &str, _: &[u8]) -> Result<(), Error> {
        Err(Error::Keychain)
    }
    fn get(&self, _: &str) -> Result<Zeroizing<Vec<u8>>, Error> {
        Err(Error::Keychain)
    }
    fn remove(&self, _: &str) -> Result<(), Error> {
        Err(Error::Keychain)
    }
}
#[cfg(any(windows, target_os = "linux"))]
impl Store<SystemVault> {
    pub fn system() -> Result<Self, Error> {
        Self::open(&std::env::home_dir().ok_or(Error::FileAccess)?, SystemVault)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, collections::HashMap, rc::Rc};
    #[derive(Default, Clone)]
    struct Fake(Rc<RefCell<HashMap<String, Vec<u8>>>>);
    impl Keychain for Fake {
        fn put(&self, id: &str, v: &[u8]) -> Result<(), Error> {
            self.0.borrow_mut().insert(id.into(), v.to_vec());
            Ok(())
        }
        fn get(&self, id: &str) -> Result<Zeroizing<Vec<u8>>, Error> {
            self.0
                .borrow()
                .get(id)
                .cloned()
                .map(Zeroizing::new)
                .ok_or(Error::Keychain)
        }
        fn remove(&self, id: &str) -> Result<(), Error> {
            self.0.borrow_mut().remove(id);
            Ok(())
        }
    }
    #[test]
    fn encrypted_stage_and_interruption() {
        let home = tempfile::tempdir().unwrap();
        let keys = Fake::default();
        keys.put(MASTER_KEY_ACCOUNT, &[7; 32]).unwrap();
        let mut store = Store::open(home.path(), keys.clone()).unwrap();
        store.save(&Settings::default()).unwrap();
        let original = fs::read(store.dir.join(CONFIG)).unwrap();
        let marker = "synthetic-cloud-secret";
        let sealed = Envelope::seal(
            &[7; 32],
            CONFIG,
            2,
            &serde_json::json!({"credentials":marker}),
        )
        .unwrap();
        let result = store.checkpoint().commit(
            Some(1),
            |_| Ok(sealed),
            |phase, path| {
                let raw = fs::read_to_string(path)?;
                assert!(!raw.contains(marker) && !raw.contains("credentials"));
                if phase == "synced" {
                    return Err(std::io::ErrorKind::Interrupted.into());
                }
                Ok(())
            },
        );
        assert_eq!(result, Err(FileError::Io(std::io::ErrorKind::Interrupted)));
        assert_eq!(fs::read(store.dir.join(CONFIG)).unwrap(), original);
        keys.put(MASTER_KEY_ACCOUNT, &[8; 32]).unwrap();
        assert_eq!(store.save(&Settings::default()), Err(Error::InvalidConfig));
        assert_eq!(fs::read(store.dir.join(CONFIG)).unwrap(), original);
        assert!(!store.dir.join("config.toml").exists());
    }
    #[test]
    fn consent_is_bound_across_restart() {
        let home = tempfile::tempdir().unwrap();
        let keys = Fake::default();
        keys.put(MASTER_KEY_ACCOUNT, &[7; 32]).unwrap();
        let open = || Store::open(home.path(), keys.clone()).unwrap();
        let fixture = include_str!("../docs/DEVELOPMENT.md")
            .split("```toml")
            .nth(1)
            .unwrap()
            .split("```")
            .next()
            .unwrap();
        for case in [
            "unchanged",
            "provider",
            "endpoint",
            "region",
            "bucket",
            "prefix",
            "style",
            "revision",
            "account",
            "secret",
            "missing",
            "revoked",
        ] {
            let mut settings: Settings = toml::from_str(fixture).unwrap();
            let p = settings.storage.as_mut().unwrap();
            p.enabled = true;
            let mut creds = Some(br#"{"access_key":"alpha","secret_key":"one"}"#.to_vec());
            let mut approval = Some(binding(p, creds.as_ref().unwrap()).unwrap());
            match case {
                "provider" => {
                    p.kind = "aws-s3".into();
                    p.endpoint = None;
                    p.addressing_style = None;
                }
                "endpoint" => p.endpoint = Some("https://other.invalid".into()),
                "region" => p.region = "us-west-2".into(),
                "bucket" => p.bucket = "other".into(),
                "prefix" => p.prefix = "other/".into(),
                "style" => p.addressing_style = Some("path-style".into()),
                "revision" => p.credential_ref = Some("changed".into()),
                "account" => creds = Some(br#"{"access_key":"beta","secret_key":"one"}"#.to_vec()),
                "secret" => creds = Some(br#"{"access_key":"alpha","secret_key":"two"}"#.to_vec()),
                "missing" => approval = None,
                "revoked" => creds = None,
                _ => {}
            }
            let data = Payload {
                settings,
                credentials: creds,
                approval,
            };
            let cp = open().checkpoint();
            let generation = cp.read::<Envelope>().unwrap().map_or(0, |r| r.generation);
            let sealed = Envelope::seal(&[7; 32], CONFIG, generation + 1, &data).unwrap();
            cp.update(Some(generation), |_| Ok(sealed)).unwrap();
            let cfg = open().load().unwrap();
            assert_eq!(cfg.requires_retest, case != "unchanged", "{case}");
            assert_eq!(
                open().pipeline_snapshot(true).is_ok(),
                case == "unchanged",
                "{case}"
            );
        }
    }
    #[test]
    fn restart_and_rotate() {
        let home = tempfile::tempdir().unwrap();
        let keys = Fake::default();
        keys.put(MASTER_KEY_ACCOUNT, &[7; 32]).unwrap();
        let mut s = Store::open(home.path(), keys.clone()).unwrap();
        let example = include_str!("../docs/DEVELOPMENT.md")
            .split("```toml")
            .nth(1)
            .unwrap()
            .split("```")
            .next()
            .unwrap();
        let mut cfg: Settings = toml::from_str(example).unwrap();
        cfg.language = "ja".into();
        cfg.storage.as_mut().unwrap().credential_ref = None;
        s.save(&cfg).unwrap();
        for secret in ["first-secret", "second-secret"] {
            s.replace_credentials(Zeroizing::new(secret.as_bytes().to_vec()))
                .unwrap();
        }
        drop(s);
        let s = Store::open(home.path(), keys.clone()).unwrap();
        let loaded = s.load().unwrap();
        assert_eq!(loaded.language, "ja");
        assert!(!serde_json::to_string(&loaded.storage)
            .unwrap()
            .contains("second-secret"));
        assert!(!fs::read_to_string(s.dir.join(CONFIG))
            .unwrap()
            .contains("gateway.example"));
        assert_eq!(
            loaded.listeners.iter().map(|l| l.port).collect::<Vec<_>>(),
            [17890, 17891]
        );
        assert_eq!(keys.0.borrow().len(), 1);
        assert_eq!(s.credentials().unwrap().as_slice(), b"second-secret");
        let path = s.dir.join(CONFIG);
        assert!(!fs::read_to_string(&path).unwrap().contains("-secret"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for (p, mode) in [(&s.dir, 0o700), (&path, 0o600)] {
                assert_eq!(p.metadata().unwrap().permissions().mode() & 0o777, mode);
            }
        }
    }
    #[test]
    fn refuse_corrupt_and_future_files() {
        let home = tempfile::tempdir().unwrap();
        let mut s = Store::open(home.path(), Fake::default()).unwrap();
        let path = s.dir.join(CONFIG);
        for bad in [
            "token = 'hidden-secret'\n[".to_owned(),
            toml::to_string(&Settings {
                schema_version: 2,
                ..Default::default()
            })
            .unwrap(),
        ] {
            fs::write(&path, &bad).unwrap();
            let err = s.save(&Settings::default()).unwrap_err();
            assert!(!format!("{err:?}").contains("hidden-secret"));
            assert_eq!(fs::read_to_string(&path).unwrap(), bad);
        }
    }
}
