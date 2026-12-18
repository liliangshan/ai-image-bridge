//! Storage-only operations. No model request or headers enter this boundary.
use super::{Error, Keychain, Profile, Store};
use crate::Clock;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::time::{Duration, SystemTime};
use tokio::sync::oneshot;
use zeroize::Zeroizing;

pub mod cos;
pub mod oss;
pub mod s3;

impl Profile {
    pub fn switch_to_aws(&mut self) {
        self.kind = "aws-s3".into();
        self.endpoint = None;
        self.addressing_style = None;
        self.enabled = false;
        self.credential_ref = None;
    }
    pub fn validate(&self) -> Result<(), Error> {
        let bad = Error::InvalidConfig;
        let label = |s: &str| {
            !s.is_empty()
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
        };
        if self.name.trim().is_empty()
            || self.name.len() > 128
            || !label(&self.region)
            || self.region.len() > 63
            || !(3..=63).contains(&self.bucket.len())
            || !self.bucket.split('.').all(label)
            || self.bucket.parse::<std::net::Ipv4Addr>().is_ok()
            || !(10..=1440).contains(&self.ttl)
            || !matches!(self.on_failure.as_str(), "inline" | "stop")
            || self.prefix.len() > 256
            || !self.prefix.strip_suffix('/').is_some_and(|p| {
                p.split('/').all(|s| {
                    !s.is_empty()
                        && !s.starts_with('.')
                        && s.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                })
            })
        {
            return Err(bad);
        }
        if self.kind == "s3-compatible" {
            let url = tauri::Url::parse(self.endpoint.as_deref().unwrap_or_default())
                .map_err(|_| Error::InvalidConfig)?;
            if !matches!(
                self.addressing_style.as_deref(),
                Some("virtual-hosted" | "path-style")
            ) || url.scheme() != "https"
                || url.port() == Some(0)
                || url.query().is_some()
                || url.fragment().is_some()
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return Err(bad);
            }
            return Ok(());
        }
        if self.addressing_style.is_some() || self.endpoint.is_some() {
            return Err(bad);
        }
        match self.kind.as_str() {
            "aws-s3" => Ok(()),
            "tencent-cos"
                if self.bucket.rsplit_once('-').is_some_and(|(name, id)| {
                    label(name) && !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())
                }) =>
            {
                Ok(())
            }
            "aliyun-oss"
                if label(&self.bucket)
                    && self.region.strip_prefix("oss-").is_some_and(label)
                    && !self.region.ends_with("-internal") =>
            {
                Ok(())
            }
            _ => Err(bad),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    Config(Error),
    Invalid,
    Cancelled,
    Timeout,
    Transport,
    Denied,
    Missing,
    Index,
    NotVerified,
}
impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        Self::Config(e)
    }
}
type ResultOf<T> = Result<T, Failure>;
// Adapters are created from storage credentials only, never a relay client.
pub trait Objects: Sync {
    fn upload_version(
        &self,
        key: &str,
        bytes: &[u8],
        mime: &str,
    ) -> impl Future<Output = ResultOf<Option<String>>> + Send {
        async move {
            self.upload(key, bytes, mime).await?;
            Ok(None)
        }
    }
    fn head(&self, _key: &str) -> impl Future<Output = ResultOf<Option<Metadata>>> + Send {
        std::future::ready(Ok(None))
    }

    fn upload(
        &self,
        key: &str,
        bytes: &[u8],
        mime: &str,
    ) -> impl Future<Output = ResultOf<()>> + Send;
    fn sign(&self, key: &str, expiry: SystemTime) -> ResultOf<tauri::Url>;
    fn verify(&self, url: tauri::Url, expected: &[u8])
        -> impl Future<Output = ResultOf<()>> + Send;
    fn verify_digest(
        &self,
        _url: tauri::Url,
        _size: usize,
        _digest: &str,
    ) -> impl Future<Output = ResultOf<()>> + Send {
        std::future::ready(Err(Failure::Transport))
    }
    fn delete(&self, key: &str) -> impl Future<Output = ResultOf<()>> + Send;
}
use std::future::Future;

struct Proof {
    profile: Profile,
    secret: Zeroizing<Vec<u8>>,
    expires: SystemTime,
    saved: Option<[u8; 32]>,
}
#[derive(Default)]
pub struct Verification(Option<Proof>, pub Report, Option<String>);
#[derive(Clone, Copy, Default, serde::Serialize, PartialEq, Eq, Debug)]
pub enum Outcome {
    #[default]
    Skipped,
    Passed,
    Denied,
    Failed,
    Timeout,
    Cancelled,
}
impl Outcome {
    fn from_result<T>(r: &ResultOf<T>) -> Self {
        match r {
            Ok(_) => Self::Passed,
            Err(Failure::Denied) => Self::Denied,
            Err(Failure::Timeout) => Self::Timeout,
            Err(Failure::Cancelled) => Self::Cancelled,
            _ => Self::Failed,
        }
    }
}
#[derive(Default, Clone, serde::Serialize)]
pub struct Report {
    pub put: Outcome,
    pub get: Outcome,
    pub head: Outcome,
    pub delete: Outcome,
    pub retained: bool,
    pub allowed: bool,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct ProbeRecord {
    kind: String,
    region: String,
    bucket: String,
    endpoint: Option<String>,
    key: String,
}
impl<K: Keychain> Store<K> {
    pub fn track_probe(&self, p: &Profile, key: &str, add: bool) -> ResultOf<usize> {
        const NAME: &str = "probes.json";
        let file = super::Checkpoint::new(self.dir.join(NAME), 1, Duration::from_secs(3));
        for _ in 0..8 {
            let (generation, mut rows) =
                match file.read::<super::Envelope>().map_err(|_| Failure::Index)? {
                    Some(row) => (
                        row.generation,
                        self.keys
                            .with_master(|key| row.payload.open(key, NAME, row.generation))?,
                    ),
                    None => (0, Vec::<ProbeRecord>::new()),
                };
            if add {
                rows.push(ProbeRecord {
                    kind: p.kind.clone(),
                    region: p.region.clone(),
                    bucket: p.bucket.clone(),
                    endpoint: p.endpoint.clone(),
                    key: key.into(),
                });
            } else {
                rows.retain(|r| {
                    r.key != key
                        || r.kind != p.kind
                        || r.region != p.region
                        || r.bucket != p.bucket
                        || r.endpoint != p.endpoint
                });
            }
            let next = generation.checked_add(1).ok_or(Failure::Index)?;
            let sealed = self
                .keys
                .with_master(|k| super::Envelope::seal(k, NAME, next, &rows))?;
            match file.update(Some(generation), |_| Ok(sealed)) {
                Ok(_) => return Ok(rows.len()),
                Err(super::FileError::Conflict) => continue,
                Err(_) => return Err(Failure::Index),
            }
        }
        Err(Failure::Index)
    }
}

impl Verification {
    pub fn invalidate(&mut self) {
        self.0 = None;
        self.1 = Report::default();
    }
    pub async fn tracked_test<B: Objects, K: Keychain>(
        &mut self,
        store: &Store<K>,
        profile: Profile,
        secret: Zeroizing<Vec<u8>>,
        build: impl FnOnce(&Profile, &[u8]) -> ResultOf<B>,
        clock: &impl Clock,
        cancel: oneshot::Receiver<()>,
    ) -> ResultOf<()> {
        self.invalidate();
        profile.validate()?;
        let key = format!("{}_probe/{}.png", profile.prefix, uuid::Uuid::new_v4());
        store.track_probe(&profile, &key, true)?;
        self.2 = Some(key.clone());
        let result = self
            .test(profile.clone(), secret, build, clock, cancel)
            .await;
        self.2 = None;
        if !self.1.retained && store.track_probe(&profile, &key, false).is_err() {
            self.invalidate();
            return Err(Failure::Index);
        }
        result
    }
    pub async fn test<B: Objects>(
        &mut self,
        mut profile: Profile,
        secret: Zeroizing<Vec<u8>>,
        build: impl FnOnce(&Profile, &[u8]) -> ResultOf<B>,
        clock: &impl Clock,
        mut cancel: oneshot::Receiver<()>,
    ) -> ResultOf<()> {
        self.invalidate();
        profile.enabled = false;
        profile.credential_ref = None;
        profile.validate()?;
        if secret.is_empty() {
            return Err(Failure::Invalid);
        }
        let client = build(&profile, &secret)?;
        let key = self
            .2
            .take()
            .unwrap_or_else(|| format!("{}_probe/{}.png", profile.prefix, uuid::Uuid::new_v4()));
        let pixel=STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=").map_err(|_|Failure::Invalid)?;
        let report = &mut self.1;
        let probe = async {
            report.retained = true;
            let put = client.upload(&key, &pixel, "image/png").await;
            report.put = Outcome::from_result(&put);
            if matches!(put, Err(Failure::Denied)) {
                report.retained = false;
            }
            put?;
            let get = async {
                let url = client.sign(
                    &key,
                    clock.now() + Duration::from_secs(u64::from(profile.ttl) * 60),
                )?;
                if url.scheme() != "https" {
                    return Err(Failure::Invalid);
                }
                client.verify(url, &pixel).await
            }
            .await;
            report.get = Outcome::from_result(&get);
            let head = client.head(&key).await;
            report.head = match &head {
                Ok(None) => Outcome::Skipped,
                Ok(Some(m)) if m.size.is_some_and(|n| n != pixel.len()) => Outcome::Failed,
                _ => Outcome::from_result(&head),
            };
            get?;
            head?;
            if profile.retention_days.is_some() && report.head == Outcome::Skipped {
                return Err(Failure::NotVerified);
            }
            if report.head == Outcome::Failed {
                return Err(Failure::Invalid);
            }
            Ok(())
        };
        let result = tokio::select! {biased; _=&mut cancel=>Err(Failure::Cancelled),r=tokio::time::timeout(Duration::from_secs(30),probe)=>r.unwrap_or(Err(Failure::Timeout))};
        if result.is_err() {
            let status = Outcome::from_result(&result);
            if report.put == Outcome::Skipped {
                report.put = status
            } else if report.put == Outcome::Passed && report.get == Outcome::Skipped {
                report.get = status
            } else if report.get == Outcome::Passed && report.head == Outcome::Skipped {
                report.head = status
            }
        }
        if report.put == Outcome::Passed {
            let deletion = tokio::time::timeout(Duration::from_secs(3), client.delete(&key))
                .await
                .unwrap_or(Err(Failure::Timeout));
            report.delete = Outcome::from_result(&deletion);
            report.retained = !matches!(deletion, Ok(()) | Err(Failure::Missing));
            if !matches!(cancel.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
                return Err(Failure::Cancelled);
            }
            result?;
            if profile.retention_days.is_some()
                || matches!(deletion, Err(Failure::Timeout | Failure::Cancelled))
            {
                deletion?;
            }
        } else {
            result?;
        }
        report.allowed = true;
        self.0 = Some(Proof {
            profile,
            secret,
            expires: clock.now() + Duration::from_secs(300),
            saved: None,
        });
        Ok(())
    }
    pub fn save<K: Keychain>(&mut self, store: &mut Store<K>, clock: &impl Clock) -> ResultOf<()> {
        let proof = self
            .0
            .as_mut()
            .filter(|p| p.saved.is_none() && clock.now() < p.expires)
            .ok_or(Failure::NotVerified)?;
        let mut cfg = store.load()?;
        let received = cfg
            .storage
            .as_ref()
            .and_then(|p| p.credential_ref.as_deref())
            .is_some_and(|id| id.starts_with("received-"))
            && store
                .credentials()
                .is_ok_and(|old| old.as_slice() == proof.secret.as_slice());
        let prefix = if received { "received-" } else { "" };
        proof.profile.credential_ref = Some(format!("{prefix}{}", uuid::Uuid::new_v4()));
        cfg.storage = Some(proof.profile.clone());
        let fingerprint = super::binding(&proof.profile, &proof.secret)?;
        store.write(&cfg, Some(&proof.secret), None)?;
        proof.saved = Some(fingerprint);
        zeroize::Zeroize::zeroize(&mut *proof.secret);
        Ok(())
    }
    pub fn enable<K: Keychain>(
        &mut self,
        store: &mut Store<K>,
        clock: &impl Clock,
        consent: bool,
    ) -> ResultOf<()> {
        let (_, mut data) = store.snapshot()?;
        if !consent || data.settings.requires_retest {
            return Err(Failure::NotVerified);
        }
        let mut cfg = std::mem::take(&mut data.settings);
        let profile = cfg.storage.as_mut().ok_or(Failure::NotVerified)?;
        let id = super::binding(
            profile,
            data.credentials.as_deref().ok_or(Failure::NotVerified)?,
        )?;
        let tested = self.0.as_ref().is_some_and(|p| {
            p.saved == Some(id) && clock.now() < p.expires && p.profile == *profile
        });
        if !tested && data.approval != Some(id) {
            return Err(Failure::NotVerified);
        }
        profile.enabled = true;
        store.write(&cfg, None, Some(id))?;
        self.invalidate();
        Ok(())
    }
}

async fn check_digest(
    mut response: reqwest::Response,
    size: usize,
    expected: &str,
) -> ResultOf<()> {
    use sha2::{Digest, Sha256};
    use std::fmt::Write;
    let mut hash = Sha256::new();
    let mut left = size;
    while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Transport)? {
        left = left.checked_sub(chunk.len()).ok_or(Failure::Invalid)?;
        hash.update(chunk);
    }
    let mut actual = String::with_capacity(64);
    for b in hash.finalize() {
        write!(actual, "{b:02x}").unwrap();
    }
    if left != 0 || actual != expected {
        return Err(Failure::Invalid);
    }
    Ok(())
}

#[derive(Default)]
pub struct Metadata {
    pub version: Option<String>,
    pub size: Option<usize>,
    pub sha256: Option<String>,
}
fn version(headers: &reqwest::header::HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)?
        .to_str()
        .ok()
        .filter(|s| !s.is_empty() && *s != "null")
        .map(str::to_owned)
}
impl Metadata {
    fn parse(headers: &reqwest::header::HeaderMap, name: &str) -> ResultOf<Self> {
        let size = headers
            .get("content-length")
            .map(|v| {
                v.to_str()
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .ok_or(Failure::Invalid)
            })
            .transpose()?;
        // Only a provider full-object checksum counts. An ETag is opaque.
        let sha256 = if name == "x-amz-version-id"
            && headers
                .get("x-amz-checksum-type")
                .is_none_or(|v| v == "FULL_OBJECT")
        {
            headers
                .get("x-amz-checksum-sha256")
                .map(|val| {
                    let bytes = STANDARD
                        .decode(val.as_bytes())
                        .map_err(|_| Failure::Invalid)?;
                    if bytes.len() != 32 {
                        return Err(Failure::Invalid);
                    }
                    use std::fmt::Write;
                    let mut out = String::with_capacity(64);
                    for b in bytes {
                        write!(out, "{b:02x}").unwrap()
                    }
                    Ok(out)
                })
                .transpose()?
        } else {
            None
        };
        Ok(Self {
            version: version(headers, name),
            size,
            sha256,
        })
    }
    pub(crate) fn matches(&self, size: usize, sha: &str, prior: Option<&str>) -> ResultOf<bool> {
        if self.size.is_some_and(|n| n != size)
            || self.sha256.as_deref().is_some_and(|v| v != sha)
            || prior
                .zip(self.version.as_deref())
                .is_some_and(|(a, b)| a != b)
        {
            return Err(Failure::Invalid);
        }
        Ok(self.size == Some(size)
            && (self.sha256.is_some() || (prior.is_some() && prior == self.version.as_deref())))
    }
}
fn http_failure(status: reqwest::StatusCode) -> Failure {
    match status.as_u16() {
        401 | 403 => Failure::Denied,
        404 => Failure::Missing,
        408 | 504 => Failure::Timeout,
        _ => Failure::Transport,
    }
}
