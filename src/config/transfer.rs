//! Portable allowlist and authenticated, local-only rollback checkpoint.
use super::*;
use serde_json::{json, Value};
const BACKUP: &str = "before-import.json";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Portable {
    version: u32,
    language: String,
    listeners: Vec<ListenerConfig>,
    storage: Option<Profile>,
}
fn portable(cfg: &Settings) -> Value {
    let mut rules = cfg.listeners.clone();
    for rule in &mut rules {
        if let Some(i) = rule.base_url.find('?') {
            rule.base_url.truncate(i)
        }
    }
    let mut storage = json!(cfg.storage);
    if let Some(obj) = storage.as_object_mut() {
        obj.remove("credential_ref");
        obj.insert("enabled".into(), json!(false));
    }
    json!({"version":1,"language":cfg.language,"listeners":rules,"storage":storage})
}
fn parse(raw: &str) -> Result<Payload, Error> {
    if raw.len() > 1024 * 1024 {
        return Err(Error::InvalidConfig);
    }
    let doc: Portable = serde_json::from_str(raw).map_err(|_| Error::InvalidConfig)?;
    if doc.version != 1
        || doc
            .listeners
            .iter()
            .any(|r| r.id.trim().is_empty() || r.name.trim().is_empty() || r.base_url.contains('?'))
    {
        return Err(Error::InvalidConfig);
    }
    if let Some(p) = &doc.storage {
        if p.enabled
            || p.credential_ref.is_some()
            || p.retention_days.is_some_and(|d| !(1..=365).contains(&d))
        {
            return Err(Error::InvalidConfig);
        }
        p.validate()?;
    }
    let settings = Settings {
        language: doc.language,
        listeners: doc.listeners,
        storage: doc.storage,
        ..Default::default()
    };
    settings.validate()?;
    Ok(Payload {
        settings,
        credentials: None,
        approval: None,
    })
}
impl<K: Keychain> Store<K> {
    pub fn export_safe(&self) -> Result<Value, Error> {
        Ok(portable(&self.load()?))
    }
    fn backup_file(&self) -> Checkpoint {
        Checkpoint::new(self.dir.join(BACKUP), 1, Duration::from_secs(3))
    }
    fn backup(&self, data: &Payload) -> Result<(), Error> {
        let cp = self.backup_file();
        let generation = cp.read::<Envelope>()?.map_or(0, |r| r.generation);
        let sealed = self.keys.with_master(|k| {
            Envelope::seal(
                k,
                BACKUP,
                generation.checked_add(1).ok_or(Error::InvalidConfig)?,
                data,
            )
        })?;
        cp.update(Some(generation), |_| Ok(sealed))?;
        Ok(())
    }
    pub fn transfer(&self, raw: Option<&str>, confirmation: Option<&str>) -> Result<Value, Error> {
        use sha2::{Digest, Sha256};
        let (generation, old) = self.snapshot()?;
        let mut digest = Sha256::new();
        digest.update(generation.to_le_bytes());
        let mut next = if let Some(text) = raw {
            digest.update(b"import");
            digest.update(text.as_bytes());
            parse(text)?
        } else {
            let row = self
                .backup_file()
                .read::<Envelope>()?
                .ok_or(Error::FileAccess)?;
            digest.update(b"rollback");
            digest.update(row.generation.to_le_bytes());
            self.keys
                .with_master(|k| row.payload.open::<Payload>(k, BACKUP, row.generation))?
        };
        next.settings.validate()?;
        next.settings.running_ids.clear();
        next.settings.restore_listeners = false;
        next.settings.close_to_tray = old.settings.close_to_tray;
        next.settings.max_body_mib = old.settings.max_body_mib;
        next.settings.max_image_mib = old.settings.max_image_mib;
        next.settings.upload_concurrency = old.settings.upload_concurrency;
        if let Some(p) = &mut next.settings.storage {
            p.enabled = false;
            p.validate()?;
        }
        next.approval = None;
        let token = base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            digest.finalize(),
        );
        let Some(confirm) = confirmation else {
            let conflicts: Vec<_> = next
                .settings
                .listeners
                .iter()
                .filter(|r| {
                    old.settings
                        .listeners
                        .iter()
                        .any(|s| s.port == r.port || s.id == r.id)
                })
                .map(|r| r.port)
                .collect();
            let removed: Vec<_> = old
                .settings
                .listeners
                .iter()
                .filter(|r| !next.settings.listeners.iter().any(|s| s.id == r.id))
                .map(|r| r.port)
                .collect();
            return Ok(
                json!({"token":token,"target":portable(&next.settings),"conflicts":conflicts,"removed":removed}),
            );
        };
        if token != confirm {
            return Err(Error::InvalidConfig);
        }
        let sealed = self.keys.with_master(|k| {
            Envelope::seal(
                k,
                CONFIG,
                generation.checked_add(1).ok_or(Error::InvalidConfig)?,
                &next,
            )
        })?;
        if raw.is_some() {
            self.backup(&old)?;
        }
        self.checkpoint().update(Some(generation), |_| Ok(sealed))?;
        Ok(Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Keys;
    impl Keychain for Keys {
        fn get(&self, _: &str) -> Result<zeroize::Zeroizing<Vec<u8>>, Error> {
            Ok(zeroize::Zeroizing::new(vec![8; 32]))
        }
        fn put(&self, _: &str, _: &[u8]) -> Result<(), Error> {
            unreachable!()
        }
        fn remove(&self, _: &str) -> Result<(), Error> {
            unreachable!()
        }
    }
    #[test]
    fn sanitized_round_trip_and_rollback() {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path(), Keys).unwrap();
        let mut cfg = Settings::default();
        cfg.listeners.push(ListenerConfig {
            id: "one".into(),
            name: "test".into(),
            port: 17890,
            base_url: "https://example.invalid/v1?token=secret-marker".into(),
            ..Default::default()
        });
        cfg.storage=Some(serde_json::from_value(json!({"kind":"aws-s3","name":"test","region":"us-east-1","bucket":"images","prefix":"img/","enabled":false,"signedUrlTtlMinutes":60,"onFailure":"stop","credential_ref":"secret-marker"})).unwrap());
        store.save(&cfg).unwrap();
        let mut doc = store.export_safe().unwrap();
        assert!(!doc.to_string().contains("secret-marker"));
        assert!(doc["storage"].get("credential_ref").is_none());
        let original = std::fs::read(store.dir.join(CONFIG)).unwrap();
        for case in 0..5 {
            let mut bad = doc.clone();
            match case {
                0 => bad["version"] = json!(2),
                1 => bad["listeners"][0]["base_url"] = json!("https://localhost"),
                2 => {
                    let mut r = doc["listeners"][0].clone();
                    r["id"] = json!("other");
                    bad["listeners"].as_array_mut().unwrap().push(r)
                }
                3 => bad["storage"]["enabled"] = json!(true),
                _ => bad["approval"] = json!(true),
            }
            assert!(store.transfer(Some(&bad.to_string()), None).is_err());
        }
        assert_eq!(original, std::fs::read(store.dir.join(CONFIG)).unwrap());
        doc["language"] = json!("de");
        let text = doc.to_string();
        let view = store.transfer(Some(&text), None).unwrap();
        assert_eq!(view["conflicts"], json!([17890]));
        let token = view["token"].as_str();
        assert!(store.transfer(Some(&format!("{text} ")), token).is_err());
        std::fs::create_dir(store.dir.join(BACKUP)).unwrap();
        assert!(store.transfer(Some(&text), token).is_err());
        assert_eq!(original, std::fs::read(store.dir.join(CONFIG)).unwrap());
        std::fs::remove_dir(store.dir.join(BACKUP)).unwrap();
        store.transfer(Some(&text), token).unwrap();
        assert_eq!(store.export_safe().unwrap(), doc);
        assert!(store.pipeline_snapshot(true).is_err());
        assert!(store.transfer(Some(&text), token).is_err());
        assert!(!std::fs::read_to_string(store.dir.join(BACKUP))
            .unwrap()
            .contains("secret-marker"));
        let rollback = store.transfer(None, None).unwrap();
        assert!(!rollback.to_string().contains("secret-marker"));
        store.transfer(None, rollback["token"].as_str()).unwrap();
        assert_eq!(
            store.load().unwrap().listeners[0].base_url,
            cfg.listeners[0].base_url
        );
    }
}
