//! One-time import. All paths are relative to the private Store directory.
use super::*;
use crate::cache::{Entry, Rows};
use rusqlite::{Connection, OpenFlags};
use serde::de::DeserializeOwned;

const JOURNAL: &str = "migration-v1.json";
const IMAGES: &str = "images.json";
const OLD: &str = "config.toml";
const DB: &str = "cache.sqlite3";

fn regular(path: &Path) -> Result<bool, Error> {
    match path.symlink_metadata() {
        Ok(m) if m.is_file() => Ok(true),
        Ok(_) => Err(Error::FileAccess),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}
fn read_rows(path: &Path) -> Result<Rows, Error> {
    let invalid = |_: rusqlite::Error| Error::InvalidConfig;
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(invalid)?;
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")
        .map_err(invalid)?;
    let mut stmt=db.prepare("SELECT lower(hex(scope)),lower(hex(digest)),object_key,last_used,protected_until FROM objects").map_err(invalid)?;
    let mut cursor = stmt.query([]).map_err(invalid)?;
    let mut rows = Rows::new();
    while let Some(r) = cursor.next().map_err(invalid)? {
        let scope: String = r.get(0).map_err(invalid)?;
        let sha256: String = r.get(1).map_err(invalid)?;
        let object_key: String = r.get(2).map_err(invalid)?;
        let last_used = r.get(3).map_err(invalid)?;
        let protected_until = r.get(4).map_err(invalid)?;
        if scope.len() != 64 || sha256.len() != 64 || object_key.is_empty() {
            return Err(Error::InvalidConfig);
        }
        let upload_id = object_key
            .rsplit('/')
            .next()
            .and_then(|s| s.strip_prefix("bridge-"))
            .unwrap_or_default()
            .to_owned();
        let row = Entry {
            phase: Default::default(),
            version: None,
            scope: scope.clone(),
            sha256: sha256.clone(),
            object_key,
            upload_id,
            last_used,
            protected_until,
            uploaded_at: 0,
            expires: 0,
            ttl: 0,
            md5: String::new(),
            url: String::new(),
            mime: String::new(),
            size: 0,
        };
        if rows.insert(format!("{scope}::{sha256}"), row).is_some() {
            return Err(Error::InvalidConfig);
        }
    }
    Ok(rows)
}

#[derive(Serialize, Deserialize)]
struct Import {
    config: Payload,
    rows: Rows,
    sources: Vec<(String, Vec<u8>)>,
}
fn fingerprint(path: &Path) -> Result<Vec<u8>, Error> {
    use sha2::{Digest, Sha256};
    let mut file = fs::File::open(path)?;
    let mut h = Sha256::new();
    use std::io::Read;
    let mut buf = Zeroizing::new(vec![0; 65536]);
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().to_vec())
}
impl<K: Keychain> Store<K> {
    fn migration_file(&self, name: &str) -> Checkpoint {
        Checkpoint::new(self.dir.join(name), 1, Duration::from_secs(5))
    }
    fn reopen<T: DeserializeOwned>(&self, name: &str) -> Result<T, Error> {
        let row = self
            .migration_file(name)
            .read::<Envelope>()?
            .ok_or(Error::InvalidConfig)?;
        self.keys
            .with_master(|k| row.payload.open(k, name, row.generation))
    }
    fn publish<T: Serialize + DeserializeOwned>(&self, name: &str, data: &T) -> Result<(), Error> {
        if !regular(&self.dir.join(name))? {
            let sealed = self
                .keys
                .with_master(|k| Envelope::seal(k, name, 1, data))?;
            self.migration_file(name).update(Some(0), |_| Ok(sealed))?;
        }
        let check: T = self.reopen(name)?;
        let encode = |value: &T| {
            serde_json::to_vec(value)
                .map(Zeroizing::new)
                .map_err(|_| Error::InvalidConfig)
        };
        if encode(&check)? != encode(data)? {
            return Err(Error::InvalidConfig);
        }
        Ok(())
    }
    pub fn migrate_legacy(&self) -> Result<(), Error> {
        self.migrate_with(|_| Ok(()))
    }
    fn migrate_with(&self, hook: impl Fn(&str) -> Result<(), Error>) -> Result<(), Error> {
        let journal = self.dir.join(JOURNAL);
        if !regular(&journal)? && !regular(&self.dir.join(OLD))? && !regular(&self.dir.join(DB))? {
            return Ok(());
        }
        let _guard = self.migration_file("legacy-import").acquire()?;
        let plan: Import = if regular(&journal)? {
            self.reopen(JOURNAL)?
        } else {
            let mut sources = Vec::new();
            for sidecar in [
                "cache.sqlite3-wal",
                "cache.sqlite3-shm",
                "cache.sqlite3-journal",
            ] {
                if regular(&self.dir.join(sidecar))? {
                    return Err(Error::FileAccess);
                }
            }
            for name in [OLD, DB] {
                let path = self.dir.join(name);
                if regular(&path)? {
                    sources.push((name.into(), fingerprint(&path)?));
                }
            }
            if sources.is_empty() {
                return Ok(());
            }
            for name in [CONFIG, IMAGES, "config.toml.bak", "cache.sqlite3.bak"] {
                if regular(&self.dir.join(name))? {
                    return Err(Error::FileAccess);
                }
            }
            let mut config = Payload::default();
            if regular(&self.dir.join(OLD))? {
                let text = Zeroizing::new(fs::read_to_string(self.dir.join(OLD))?);
                config.settings = toml::from_str(&text).map_err(|_| Error::InvalidConfig)?;
                config.settings.validate()?;
                if let Some(profile) = config.settings.storage.as_mut() {
                    profile.enabled = false;
                    profile.validate()?;
                    if let Some(id) = &profile.credential_ref {
                        if uuid::Uuid::parse_str(id).is_err() && id != "bridge-default" {
                            return Err(Error::InvalidConfig);
                        }
                        let secret = self.keys.get(id)?;
                        if secret.is_empty() {
                            return Err(Error::Keychain);
                        }
                        config.credentials = Some(secret.to_vec());
                    }
                }
            }
            let rows = if regular(&self.dir.join(DB))? {
                read_rows(&self.dir.join(DB))?
            } else {
                Rows::new()
            };
            let plan = Import {
                config,
                rows,
                sources,
            };
            self.publish(JOURNAL, &plan)?;
            plan
        };
        self.publish(IMAGES, &plan.rows)?;
        hook(IMAGES)?;
        self.publish(CONFIG, &plan.config)?;
        hook(CONFIG)?;
        // Verify both files together, even when recovering a partial commit.
        self.publish(IMAGES, &plan.rows)?;
        self.publish(CONFIG, &plan.config)?;
        for (name, hash) in &plan.sources {
            if !matches!(name.as_str(), OLD | DB) {
                return Err(Error::InvalidConfig);
            }
            let src = self.dir.join(name);
            let backup = self.dir.join(format!("{name}.bak"));
            if regular(&src)? {
                if regular(&backup)? || fingerprint(&src)? != *hash {
                    return Err(Error::FileAccess);
                }
                fs::rename(&src, &backup)?;
            }
            if !regular(&backup)? || fingerprint(&backup)? != *hash {
                return Err(Error::FileAccess);
            }
        }
        #[cfg(unix)]
        fs::File::open(&self.dir)?.sync_all()?;
        hook("archived")?;
        if let Some(id) = plan
            .config
            .settings
            .storage
            .as_ref()
            .and_then(|p| p.credential_ref.as_deref())
        {
            match self.keys.legacy(id)? {
                Some(value) if Some(value.as_slice()) == plan.config.credentials.as_deref() => {
                    self.keys.remove(id)?
                }
                None => {}
                _ => return Err(Error::Keychain),
            }
        }
        hook("retired")?;
        fs::remove_file(journal)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
