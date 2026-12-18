//! Authenticated, scoped image mappings. Network calls never hold the JSON writer lock.
use crate::{
    atomic_json::{Checkpoint, Error as FileError, Lock},
    config::{
        sealed::Envelope,
        storage::{Failure, Objects},
        Profile,
    },
    images::Image,
    Clock,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::Url;
use tokio::sync::Semaphore;
use zeroize::Zeroizing;
type Result<T> = std::result::Result<T, Failure>;
const PURPOSE: &str = "images.json";
pub struct Scope {
    id: Vec<u8>,
    prefix: String,
    ttl: Duration,
}
impl Scope {
    pub fn new(p: &Profile, account: &str) -> Result<Self> {
        p.validate()?;
        if account.trim().is_empty() {
            return Err(Failure::Invalid);
        }
        let bytes = serde_json::to_vec(&(
            &p.kind,
            account,
            &p.endpoint,
            &p.region,
            &p.bucket,
            &p.addressing_style,
            &p.prefix,
        ))
        .map_err(|_| Failure::Invalid)?;
        Ok(Self {
            id: Sha256::digest(bytes).to_vec(),
            prefix: p.prefix.clone(),
            ttl: Duration::from_secs(u64::from(p.ttl) * 60),
        })
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Entry {
    #[serde(default)]
    pub(crate) phase: Phase,
    #[serde(default)]
    pub(crate) version: Option<String>,
    pub(crate) scope: String,
    pub(crate) md5: String,
    pub(crate) sha256: String,
    pub(crate) mime: String,
    pub(crate) size: usize,
    pub(crate) object_key: String,
    pub(crate) upload_id: String,
    pub(crate) url: String,
    pub(crate) expires: u64,
    pub(crate) protected_until: u64,
    pub(crate) uploaded_at: u64,
    pub(crate) last_used: u64,
    pub(crate) ttl: u64,
}
#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) enum Phase {
    Pending,
    CleanupNeeded,
    #[default]
    Confirmed,
}

pub(crate) type Rows = BTreeMap<String, Entry>;
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        write!(out, "{b:02x}").unwrap();
    }
    out
}
fn hashes(bytes: &[u8]) -> (String, String) {
    let mut md = md5::Context::new();
    let mut sha = Sha256::new();
    for chunk in bytes.chunks(65536) {
        md.consume(chunk);
        sha.update(chunk);
    }
    (format!("{:x}", md.compute()), hex(&sha.finalize()))
}
fn seconds(t: SystemTime) -> Result<u64> {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .map_err(|_| Failure::Invalid)
}
fn checked(url: Url) -> Result<Url> {
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err(Failure::Invalid);
    }
    Ok(url)
}
struct Index {
    file: Checkpoint,
    dir: PathBuf,
    key: Zeroizing<[u8; 32]>,
}
impl Index {
    fn read(&self) -> Result<(u64, Rows)> {
        let Some(row) = self.file.read::<Envelope>().map_err(|_| Failure::Index)? else {
            return Ok((0, Rows::new()));
        };
        let rows = row
            .payload
            .open(&self.key[..], PURPOSE, row.generation)
            .map_err(|_| Failure::Index)?;
        Ok((row.generation, rows))
    }
    fn change(&self, id: String, item: Option<Entry>) -> Result<()> {
        self.update(|rows| {
            if let Some(value) = &item {
                rows.remove(&format!("{}::{}", value.scope, value.sha256));
                rows.insert(id.clone(), value.clone());
            } else {
                rows.remove(&id);
            }
        })
    }
    fn update(&self, edit: impl Fn(&mut Rows)) -> Result<()> {
        // Retry only an optimistic generation conflict, never an upload or a delete.
        for _ in 0..64 {
            let (generation, mut rows) = self.read()?;
            edit(&mut rows);
            let next = generation.checked_add(1).ok_or(Failure::Index)?;
            let sealed =
                Envelope::seal(&self.key[..], PURPOSE, next, &rows).map_err(|_| Failure::Index)?;
            match self.file.update(Some(generation), |_| Ok(sealed)) {
                Ok(_) => return Ok(()),
                Err(FileError::Conflict) => continue,
                Err(_) => return Err(Failure::Index),
            }
        }
        Err(Failure::Index)
    }
}
impl Entry {
    async fn validate_remote(
        &self,
        store: &impl Objects,
        expiry: SystemTime,
        bytes: Option<&[u8]>,
    ) -> Result<()> {
        if let Some(meta) = store.head(&self.object_key).await? {
            if meta.matches(self.size, &self.sha256, self.version.as_deref())? {
                return Ok(());
            }
        }
        let probe = checked(store.sign(&self.object_key, expiry)?)?;
        match bytes {
            Some(data) => store.verify(probe, data).await,
            None => store.verify_digest(probe, self.size, &self.sha256).await,
        }
    }

    fn owned(&self, scope: &Scope, id: &str) -> bool {
        self.scope == hex(&scope.id)
            && !self.md5.is_empty()
            && uuid::Uuid::parse_str(&self.upload_id).is_ok()
            && self.object_key == format!("{}bridge-{}", scope.prefix, self.upload_id)
            && (id == format!("{}:{}:{}", self.scope, self.md5, self.sha256)
                || id == format!("retained:{}", self.upload_id))
    }
}
#[derive(Serialize)]
pub struct Stats {
    pub objects: usize,
    pub links: usize,
    pub bytes: u64,
}
#[derive(Default, Serialize)]
pub struct Impact {
    pub count: usize,
    pub bytes: u64,
    pub token: String,
    pub removed: usize,
    pub failed: usize,
}
impl Entry {
    fn eligible(&self, scope: &Scope, id: &str, now: u64, age: Duration) -> bool {
        self.phase == Phase::Confirmed
            && self.owned(scope, id)
            && self.protected_until <= now
            && self.expires <= now
            && self.last_used.saturating_add(age.as_secs()) <= now
    }
}
pub struct Cache {
    index: Arc<Index>,
    cold: std::sync::Mutex<std::collections::HashSet<String>>,
    uploads: Semaphore,
    pub(crate) upload_limit: usize,
}
impl Cache {
    pub async fn open(dir: &Path, limit: usize) -> Result<Self> {
        #[cfg(any(target_os = "macos", target_os = "linux", windows))]
        {
            let key = crate::config::master::session()
                .map_err(|_| Failure::Index)?
                .with_key(|bytes| {
                    let mut key = Zeroizing::new([0; 32]);
                    key.copy_from_slice(bytes);
                    key
                })
                .map_err(|_| Failure::Index)?;
            Self::open_with_key(dir, limit, key).await
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
        {
            let _ = (dir, limit);
            Err(Failure::Index)
        }
    }
    pub async fn open_with_key(dir: &Path, limit: usize, key: Zeroizing<[u8; 32]>) -> Result<Self> {
        if limit == 0 || limit > Semaphore::MAX_PERMITS {
            return Err(Failure::Invalid);
        }
        let index = Arc::new(Index {
            file: Checkpoint::new(dir.join(PURPOSE), 1, Duration::from_secs(3)),
            dir: dir.into(),
            key,
        });
        let cache = Self {
            cold: Default::default(),
            index,
            uploads: Semaphore::new(limit),
            upload_limit: limit,
        };
        let cold = cache
            .io(|idx| Ok(idx.read()?.1.into_values().map(|r| r.upload_id).collect()))
            .await?;
        *cache.cold.lock().unwrap() = cold;
        Ok(cache)
    }
    async fn io<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Index) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let index = self.index.clone();
        tokio::task::spawn_blocking(move || f(&index))
            .await
            .map_err(|_| Failure::Index)?
    }
    async fn locked(&self, id: String) -> Result<(Lock, Option<Entry>)> {
        self.io(move |idx| {
            let stripe = Sha256::digest(id.as_bytes())[0];
            let lock = Checkpoint::new(
                idx.dir.join(format!("image-{stripe:02x}")),
                1,
                Duration::from_secs(90),
            )
            .acquire()
            .map_err(|_| Failure::Index)?;
            let mut rows = idx.read()?.1;
            let entry = rows.remove(&id).or_else(|| {
                let mut parts = id.split(':');
                let scope = parts.next()?;
                let sha = parts.nth(1)?;
                rows.remove(&format!("{scope}::{sha}"))
            });
            Ok((lock, entry))
        })
        .await
    }
    // Keep the object lock until a blocking checkpoint finishes, even on cancellation.
    async fn publish(&self, lock: Lock, id: String, row: Entry) -> Result<Lock> {
        self.io(move |idx| {
            idx.change(id, Some(row))?;
            Ok(lock)
        })
        .await
    }
    pub async fn reconcile(
        &self,
        scope: &Scope,
        store: &impl Objects,
        clock: &(impl Clock + Sync),
    ) -> Result<usize> {
        let namespace = hex(&scope.id);
        let mut restored = 0;
        for (id, prior) in self.io(|idx| Ok(idx.read()?.1)).await? {
            if prior.scope != namespace || prior.phase == Phase::Confirmed {
                continue;
            }
            let (lock, current) = self.locked(id.clone()).await?;
            let Some(mut row) = current else { continue };
            if row.phase == Phase::Confirmed
                || row.upload_id != prior.upload_id
                || !row.owned(scope, &id)
            {
                continue;
            }
            let until = clock.now() + scope.ttl;
            match row.validate_remote(store, until, None).await {
                Ok(()) => {}
                Err(Failure::Missing) => continue, // No bytes to re-upload until the next matching request.
                Err(e) => return Err(e),
            }
            let url = checked(store.sign(&row.object_key, until)?)?;
            row.phase = Phase::Confirmed;
            row.url = url.into();
            row.expires = seconds(until)?;
            row.protected_until = row.protected_until.max(row.expires + 1);
            row.ttl = scope.ttl.as_secs();
            self.publish(lock, id, row).await?;
            restored += 1;
        }
        Ok(restored)
    }
    pub async fn resolve(
        &self,
        scope: &Scope,
        store: &impl Objects,
        clock: &(impl Clock + Sync),
        image: &Image,
    ) -> Result<(Url, bool)> {
        self.resolve_timed(scope, store, clock, image)
            .await
            .map(|(url, uploaded, _)| (url, uploaded))
    }
    pub(crate) async fn resolve_timed(
        &self,
        scope: &Scope,
        store: &impl Objects,
        clock: &(impl Clock + Sync),
        image: &Image,
    ) -> Result<(Url, bool, SystemTime)> {
        let (md5, sha256) = hashes(&image.bytes);
        let namespace = hex(&scope.id);
        let id = format!("{namespace}:{md5}:{sha256}");
        let (mut lock, existing) = self.locked(id.clone()).await?;
        let now = seconds(clock.now())?;
        let mut found = None;
        if let Some(mut entry) = existing {
            if entry.md5.is_empty() {
                if entry.object_key != format!("{}bridge-{}", scope.prefix, entry.upload_id)
                    || uuid::Uuid::parse_str(&entry.upload_id).is_err()
                    || !entry.url.is_empty()
                {
                    return Err(Failure::Index);
                }
                entry.size = image.bytes.len();
                entry.mime = image.mime.clone();
                entry.md5 = md5.clone();
                entry.ttl = 0;
            }
            if entry.scope != namespace
                || entry.md5 != md5
                || entry.sha256 != sha256
                || entry.size != image.bytes.len()
                || entry.mime != image.mime
            {
                return Err(Failure::Index);
            }
            if !entry.owned(scope, &id) {
                return Err(Failure::Index);
            }
            let cold = self.cold.lock().unwrap().contains(&entry.upload_id);
            if entry.phase == Phase::Confirmed
                && entry.ttl == scope.ttl.as_secs()
                && entry.expires > now + 301
            {
                let url = checked(Url::parse(&entry.url).map_err(|_| Failure::Index)?)?;
                let check = if cold {
                    entry
                        .validate_remote(store, clock.now() + scope.ttl, Some(&image.bytes))
                        .await
                } else {
                    Ok(())
                };
                match check {
                    Ok(()) => {
                        self.cold.lock().unwrap().remove(&entry.upload_id);
                        let expires = UNIX_EPOCH + Duration::from_secs(entry.expires);
                        if now > entry.last_used {
                            entry.last_used = now;
                            self.publish(lock, id, entry).await?;
                        }
                        return Ok((url, false, expires));
                    }
                    Err(Failure::Missing) => {}
                    Err(e) => return Err(e),
                }
            } else {
                match entry
                    .validate_remote(store, clock.now() + scope.ttl, Some(&image.bytes))
                    .await
                {
                    Ok(()) => found = Some(entry),
                    Err(Failure::Missing) => {}
                    Err(e) => return Err(e),
                }
            }
        }
        let uploaded = found.is_none();
        let mut entry = if let Some(e) = found {
            e
        } else {
            let _permit = self.uploads.acquire().await.map_err(|_| Failure::Index)?;
            let upload_id = uuid::Uuid::new_v4().to_string();
            let object_key = format!("{}bridge-{upload_id}", scope.prefix);
            let mut pending = Entry {
                phase: Phase::Pending,
                version: None,
                scope: namespace,
                md5,
                sha256,
                mime: image.mime.clone(),
                size: image.bytes.len(),
                object_key,
                upload_id,
                uploaded_at: seconds(clock.now())?,
                last_used: seconds(clock.now())?,
                expires: 0,
                protected_until: 0,
                ttl: 0,
                url: String::new(),
            };
            lock = self.publish(lock, id.clone(), pending.clone()).await?;
            crate::proxy::storage_event(None);
            pending.version = store
                .upload_version(&pending.object_key, &image.bytes, &image.mime)
                .await?;
            crate::proxy::storage_event(Some(image.bytes.len()));
            pending.phase = Phase::CleanupNeeded;
            lock = self.publish(lock, id.clone(), pending.clone()).await?;
            pending
        };
        let now = clock.now();
        let expiry = now + scope.ttl;
        let url = checked(store.sign(&entry.object_key, expiry)?)?;
        entry.phase = Phase::Confirmed;
        entry.url = url.to_string();
        entry.expires = seconds(expiry)?;
        entry.last_used = seconds(now)?;
        entry.ttl = scope.ttl.as_secs();
        entry.protected_until = entry.protected_until.max(entry.expires + 1);
        self.publish(lock, id, entry).await?;
        Ok((
            url,
            uploaded,
            UNIX_EPOCH + Duration::from_secs(seconds(expiry)?),
        ))
    }
    pub async fn stats(&self) -> Result<Stats> {
        self.io(|idx| {
            let (generation, rows) = idx.read()?;
            let bytes = if generation == 0 {
                0
            } else {
                std::fs::metadata(idx.dir.join(PURPOSE))
                    .map_err(|_| Failure::Index)?
                    .len()
            };
            Ok(Stats {
                objects: rows.len(),
                links: rows.values().filter(|v| !v.url.is_empty()).count(),
                bytes,
            })
        })
        .await
    }
    // Detach confirmed mappings. Keep the evidence needed for later verified deletion.
    pub async fn clear_local(&self) -> Result<()> {
        for (id, prior) in self.io(|idx| Ok(idx.read()?.1)).await? {
            if prior.phase != Phase::Confirmed || prior.url.is_empty() || prior.md5.is_empty() {
                continue;
            }
            let (lock, current) = self.locked(id.clone()).await?;
            let Some(mut row) = current else { continue };
            if row.phase != Phase::Confirmed
                || row.upload_id != prior.upload_id
                || row.url.is_empty()
            {
                continue;
            }
            row.url.clear();
            row.ttl = 0;
            let upload = row.upload_id.clone();
            self.io(move |idx| {
                let _held = lock;
                idx.update(|rows| {
                    rows.remove(&id);
                    rows.insert(format!("retained:{}", row.upload_id), row.clone());
                })
            })
            .await?;
            self.cold.lock().unwrap().remove(&upload);
        }
        Ok(())
    }
    pub async fn cleanup(
        &self,
        scope: &Scope,
        store: &impl Objects,
        clock: &(impl Clock + Sync),
        retention: Option<Duration>,
    ) -> Result<usize> {
        let Some(age) = retention else { return Ok(0) };
        Ok(self
            .sweep(scope, store, clock, age, Action::Scheduled)
            .await?
            .removed)
    }
    pub async fn sweep(
        &self,
        scope: &Scope,
        store: &impl Objects,
        clock: &(impl Clock + Sync),
        age: Duration,
        action: Action,
    ) -> Result<Impact> {
        let now = seconds(clock.now())?;
        let mut rows = self.io(|idx| Ok(idx.read()?.1)).await?;
        rows.retain(|id, row| row.eligible(scope, id, now, age));
        let mut impact = Impact {
            count: rows.len(),
            bytes: rows.values().map(|r| r.size as u64).sum(),
            ..Default::default()
        };
        if let Action::Manual {
            session,
            ref confirmation,
        } = action
        {
            let mut digest = Sha256::new();
            digest.update(session.as_bytes());
            digest.update(&scope.id);
            digest.update(age.as_secs().to_be_bytes());
            for (id, row) in &rows {
                digest.update(id.as_bytes());
                digest.update(row.upload_id.as_bytes());
                digest.update(row.size.to_be_bytes());
            }
            impact.token = hex(&digest.finalize());
            let Some(token) = confirmation else {
                return Ok(impact);
            };
            if token != &impact.token {
                return Err(Failure::Invalid);
            }
        }
        for (id, candidate) in rows {
            let result = async {
                let (lock, current) = self.locked(id.clone()).await?;
                let Some(row) = current else { return Ok(false) };
                if row.upload_id != candidate.upload_id
                    || !row.eligible(scope, &id, seconds(clock.now())?, age)
                {
                    return Ok(false);
                }
                match row
                    .validate_remote(store, clock.now() + scope.ttl, None)
                    .await
                {
                    Ok(()) => match store.delete(&row.object_key).await {
                        Ok(()) | Err(Failure::Missing) => {}
                        Err(e) => return Err(e),
                    },
                    Err(Failure::Missing) => {}
                    Err(e) => return Err(e),
                }
                self.io(move |idx| {
                    let _held = lock;
                    idx.change(id, None)
                })
                .await?;
                Ok(true)
            }
            .await;
            match result {
                Ok(true) => impact.removed += 1,
                Ok(false) => {}
                Err(e) if matches!(action, Action::Scheduled) => return Err(e),
                Err(_) => impact.failed += 1,
            }
        }
        Ok(impact)
    }
}
pub enum Action {
    Scheduled,
    Manual {
        session: uuid::Uuid,
        confirmation: Option<String>,
    },
}
