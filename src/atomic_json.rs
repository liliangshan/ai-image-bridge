//! Blocking JSON checkpoints for a private application directory. Call from a
//! blocking worker, and never perform network I/O in the merge callback.
use same_file::Handle;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Busy,
    Conflict,
    Invalid,
    Version,
    Io(io::ErrorKind),
    PublishedSyncFailed,
}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Self::Io(e.kind())
    }
}
type Result<T> = std::result::Result<T, Error>;
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Snapshot<T> {
    pub version: u32,
    pub generation: u64,
    pub payload: T,
}

fn regular(path: &Path) -> io::Result<()> {
    let m = path.symlink_metadata()?;
    if !m.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if m.nlink() != 1 {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    Ok(())
}
fn owns(path: &Path, id: &Handle) -> bool {
    regular(path).is_ok() && Handle::from_path(path).is_ok_and(|h| h == *id)
}
fn private() -> OpenOptions {
    let mut opts = OpenOptions::new();
    opts.read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    opts
}
pub(crate) struct Lock(Handle);
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.as_file().unlock();
    }
}
struct Stage {
    path: PathBuf,
    id: Handle,
    published: bool,
}
impl Drop for Stage {
    fn drop(&mut self) {
        if !self.published && owns(&self.path, &self.id) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub struct Checkpoint {
    path: PathBuf,
    lock: PathBuf,
    version: u32,
    timeout: Duration,
}
impl Checkpoint {
    pub fn new(path: impl Into<PathBuf>, version: u32, timeout: Duration) -> Self {
        let path = path.into();
        let mut lock = path.as_os_str().to_owned();
        lock.push(".lock");
        Self {
            path,
            lock: lock.into(),
            version,
            timeout,
        }
    }
    pub(crate) fn acquire(&self) -> Result<Lock> {
        let file = private().create(true).open(&self.lock)?;
        let start = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => break,
                Err(fs::TryLockError::WouldBlock) => {
                    let left = self.timeout.saturating_sub(start.elapsed());
                    if left.is_zero() {
                        return Err(Error::Busy);
                    }
                    std::thread::sleep(left.min(Duration::from_millis(10)));
                }
                Err(fs::TryLockError::Error(e)) => return Err(e.into()),
            }
        }
        // Never unlink the lock file: waiters may already hold an open descriptor.
        let lock = Handle::from_file(file)?;
        if !owns(&self.lock, &lock) {
            return Err(Error::Conflict);
        }
        Ok(Lock(lock))
    }
    fn bytes(&self) -> Result<Option<Vec<u8>>> {
        // Pin a single snapshot. A concurrent rename may unlink this inode
        // after open, but the descriptor still contains a complete generation.
        let mut opts = OpenOptions::new();
        opts.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        #[cfg(not(unix))]
        if self.path.is_symlink() {
            return Err(Error::Invalid);
        }
        let mut file = match opts.open(&self.path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(Error::Invalid);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.nlink() > 1 {
                return Err(Error::Invalid);
            }
        }
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        Ok(Some(bytes))
    }
    fn decode<T: DeserializeOwned>(&self, raw: Option<&[u8]>) -> Result<Option<Snapshot<T>>> {
        let Some(bytes) = raw else { return Ok(None) };
        let data: Snapshot<T> = serde_json::from_slice(bytes).map_err(|_| Error::Invalid)?;
        if data.version != self.version {
            return Err(Error::Version);
        }
        if data.generation == 0 {
            return Err(Error::Invalid);
        }
        Ok(Some(data))
    }
    pub fn read<T: DeserializeOwned>(&self) -> Result<Option<Snapshot<T>>> {
        self.decode(self.bytes()?.as_deref())
    }
    /// `Some(0)` means create only; `None` merges against the latest snapshot.
    pub fn update<T: Serialize + DeserializeOwned>(
        &self,
        expected: Option<u64>,
        merge: impl FnOnce(Option<T>) -> Result<T>,
    ) -> Result<u64> {
        self.commit(expected, merge, |_, _| Ok(()))
    }
    pub(crate) fn commit<T: Serialize + DeserializeOwned>(
        &self,
        expected: Option<u64>,
        merge: impl FnOnce(Option<T>) -> Result<T>,
        hook: impl Fn(&str, &Path) -> io::Result<()>,
    ) -> Result<u64> {
        let lock = self.acquire()?;
        let before = self.bytes()?;
        let current = self.decode::<T>(before.as_deref())?;
        let generation = current.as_ref().map_or(0, |s| s.generation);
        if expected.is_some_and(|g| g != generation) {
            return Err(Error::Conflict);
        }
        let generation = generation.checked_add(1).ok_or(Error::Invalid)?;
        let payload = merge(current.map(|s| s.payload))?;
        let bytes = serde_json::to_vec(&Snapshot {
            version: self.version,
            generation,
            payload,
        })
        .map_err(|_| Error::Invalid)?;
        let dir = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let path = dir.join(format!(".{}.tmp", uuid::Uuid::new_v4()));
        let mut file = private().create_new(true).open(&path)?;
        let mut stage = Stage {
            path,
            id: Handle::from_file(file.try_clone()?)?,
            published: false,
        };
        file.write_all(&bytes)?;
        hook("written", &stage.path)?;
        file.sync_all()?;
        drop(file);
        hook("synced", &stage.path)?;
        if self.bytes()? != before
            || !owns(&self.lock, &lock.0)
            || !owns(&stage.path, &stage.id)
            || fs::read(&stage.path)? != bytes
        {
            return Err(Error::Conflict);
        }
        fs::rename(&stage.path, &self.path)?;
        stage.published = true;
        hook("published", &self.path).map_err(|_| Error::PublishedSyncFailed)?;
        #[cfg(unix)]
        File::open(dir)
            .and_then(|d| d.sync_all())
            .map_err(|_| Error::PublishedSyncFailed)?;
        Ok(generation)
    }
}
#[cfg(test)]
mod tests;
