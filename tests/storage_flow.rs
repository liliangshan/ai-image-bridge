use ai_image_bridge::{
    config::{
        storage::{Failure, Objects, Verification},
        Error, Keychain, Profile, Settings, Store,
    },
    Clock,
};
use std::{
    cell::RefCell,
    time::{Duration, SystemTime},
};
use zeroize::Zeroizing;
#[derive(Default)]
struct Keys(RefCell<std::collections::HashMap<String, Vec<u8>>>);
impl Keychain for Keys {
    fn with_master<T>(&self, f: impl FnOnce(&[u8]) -> Result<T, Error>) -> Result<T, Error> {
        f(&[9; 32])
    }
    fn put(&self, id: &str, value: &[u8]) -> Result<(), Error> {
        self.0.borrow_mut().insert(id.into(), value.to_vec());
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
struct Time(u64);
impl Clock for Time {
    fn now(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(self.0)
    }
}
struct Probe(bool);

async fn probe(flow: &mut Verification, pass: bool, cancel: bool) -> Result<(), Failure> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    if cancel {
        tx.send(()).unwrap();
    }
    flow.test(
        profile(),
        Zeroizing::new(b"storage-only".to_vec()),
        |p, key| {
            assert_eq!(key, b"storage-only");
            assert!(!p.enabled);
            Ok(Probe(pass))
        },
        &Time(0),
        rx,
    )
    .await
}
#[tokio::test]
async fn explicit_save_and_consent() {
    let home = tempfile::tempdir().unwrap();
    let mut s = Store::open(home.path(), Keys::default()).unwrap();
    let mut v = Verification::default();
    probe(&mut v, true, false).await.unwrap();
    assert!(s.load().unwrap().storage.is_none());
    assert!(v.enable(&mut s, &Time(1), true).is_err());
    v.save(&mut s, &Time(1)).unwrap();
    assert!(!s.load().unwrap().storage.unwrap().enabled);
    assert!(v.enable(&mut s, &Time(2), false).is_err());
    v.enable(&mut s, &Time(2), true).unwrap();
    assert!(s.load().unwrap().storage.unwrap().enabled);
    for _ in 0..2 {
        let mut paused = s.load().unwrap();
        paused.storage.as_mut().unwrap().enabled = false;
        s.save(&paused).unwrap();
        assert!(s.pipeline_snapshot(true).is_err());
        paused.language = "de".into();
        s.save(&paused).unwrap();
        let mut restarted = Verification::default();
        assert!(restarted.enable(&mut s, &Time(900), false).is_err());
        restarted.enable(&mut s, &Time(900), true).unwrap();
        assert!(s.pipeline_snapshot(true).is_ok());
    }
    s.replace_credentials(Zeroizing::new(vec![7])).unwrap();
    assert!(Verification::default()
        .enable(&mut s, &Time(901), true)
        .is_err());
    assert!(!s.load().unwrap().storage.unwrap().enabled);
    let mut cfg = s.load().unwrap();
    cfg.storage.as_mut().unwrap().enabled = true;
    assert!(s.save(&cfg).is_err());
}
#[tokio::test]
async fn revoked_proofs() {
    let home = tempfile::tempdir().unwrap();
    let mut s = Store::open(home.path(), Keys::default()).unwrap();
    let mut v = Verification::default();
    probe(&mut v, true, false).await.unwrap();
    v.save(&mut s, &Time(1)).unwrap();
    assert_eq!(probe(&mut v, false, false).await, Err(Failure::Transport));
    assert!(v.enable(&mut s, &Time(1), true).is_err());
    assert_eq!(probe(&mut v, true, true).await, Err(Failure::Cancelled));
    assert!(v.save(&mut s, &Time(1)).is_err());
    probe(&mut v, true, false).await.unwrap();
    v.save(&mut s, &Time(1)).unwrap();
    assert!(v.enable(&mut s, &Time(300), true).is_err());
    s.replace_credentials(Zeroizing::new(vec![8])).unwrap();
    assert!(v.enable(&mut s, &Time(2), true).is_err());
}
impl Objects for Probe {
    async fn head(
        &self,
        _: &str,
    ) -> Result<Option<ai_image_bridge::config::storage::Metadata>, Failure> {
        Ok(Some(Default::default()))
    }
    async fn upload(&self, key: &str, data: &[u8], mime: &str) -> Result<(), Failure> {
        assert!(key.contains("/_probe/"));
        assert_eq!(mime, "image/png");
        assert!(data.starts_with(b"\x89PNG"));
        Ok(())
    }
    fn sign(&self, key: &str, _: SystemTime) -> Result<tauri::Url, Failure> {
        Ok(tauri::Url::parse(&format!("https://objects.invalid/{key}")).unwrap())
    }
    async fn verify(&self, url: tauri::Url, _: &[u8]) -> Result<(), Failure> {
        assert_eq!(url.host_str(), Some("objects.invalid"));
        if self.0 {
            Ok(())
        } else {
            Err(Failure::Transport)
        }
    }
    async fn delete(&self, key: &str) -> Result<(), Failure> {
        assert!(key.contains("/_probe/"));
        Ok(())
    }
}
fn profile() -> Profile {
    let raw = include_str!("../docs/DEVELOPMENT.md")
        .split("```toml")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    toml::from_str::<Settings>(raw).unwrap().storage.unwrap()
}
#[test]
fn providers() {
    let mut p = profile();
    for ttl in [9, 10, 1440, 1441] {
        p.ttl = ttl;
        assert_eq!(p.validate().is_ok(), matches!(ttl, 10 | 1440));
    }
    p.ttl = 60;
    p.kind = "aws-s3".into();
    assert!(p.validate().is_err());
    p.endpoint = None;
    p.addressing_style = None;
    p.validate().unwrap();
    p.kind = "tencent-cos".into();
    assert!(p.validate().is_err());
    p.bucket = "images-12345".into();
    p.validate().unwrap();
    p.kind = "aliyun-oss".into();
    assert!(p.validate().is_err());
    p.region = "oss-cn-hangzhou".into();
    p.validate().unwrap();
    p.bucket = "images.bad".into();
    assert!(p.validate().is_err());
}

#[tokio::test]
async fn reuse_and_clear() {
    let home = tempfile::tempdir().unwrap();
    let mut s = Store::open(home.path(), Keys::default()).unwrap();
    let mut proof = Verification::default();
    probe(&mut proof, true, false).await.unwrap();
    proof.save(&mut s, &Time(1)).unwrap();
    proof.enable(&mut s, &Time(2), true).unwrap();
    let view = s.storage_view().unwrap().unwrap();
    assert_eq!(view["hasCredentials"], true);
    assert!(!view.to_string().contains("storage-only"));
    assert!(view.get("credential_ref").is_none());
    let rev = view["revision"].as_str().unwrap();
    let mut target = profile();
    target.name = "Renamed".into();
    target.retention_days = Some(12);
    for field in [
        "kind",
        "endpoint",
        "region",
        "bucket",
        "prefix",
        "addressingStyle",
    ] {
        let mut changed = serde_json::to_value(&target).unwrap();
        changed[field] = serde_json::json!("changed");
        assert!(s
            .reuse_for_test(&serde_json::from_value(changed).unwrap(), rev)
            .is_err());
    }
    assert_eq!(probe(&mut proof, true, true).await, Err(Failure::Cancelled));
    assert!(s.load().unwrap().storage.unwrap().enabled);
    let bytes = s.reuse_for_test(&target, rev).unwrap();
    let (_tx, rx) = tokio::sync::oneshot::channel();
    proof
        .test(
            target,
            bytes,
            |_, key| {
                assert_eq!(key, b"storage-only");
                Ok(Probe(true))
            },
            &Time(4),
            rx,
        )
        .await
        .unwrap();
    proof.save(&mut s, &Time(5)).unwrap();
    assert!(!s.load().unwrap().storage.unwrap().enabled);
    proof.enable(&mut s, &Time(6), true).unwrap();
    assert!(s.clear_credentials(rev).is_err());
    let view = s.storage_view().unwrap().unwrap();
    assert_eq!(view["name"], "Renamed");
    assert_eq!(view["retentionDays"], 12);
    s.clear_credentials(view["revision"].as_str().unwrap())
        .unwrap();
    assert!(s.credentials().is_err());
    assert!(!s.load().unwrap().storage.unwrap().enabled);
    assert_eq!(s.storage_view().unwrap().unwrap()["hasCredentials"], false);
}

struct Permissions(&'static str);
impl Objects for Permissions {
    async fn upload(&self, _: &str, _: &[u8], _: &str) -> Result<(), Failure> {
        if self.0 == "put" {
            Err(Failure::Denied)
        } else {
            Ok(())
        }
    }
    fn sign(&self, key: &str, _: SystemTime) -> Result<tauri::Url, Failure> {
        Ok(tauri::Url::parse(&format!("https://objects.invalid/{key}")).unwrap())
    }
    async fn verify(&self, _: tauri::Url, _: &[u8]) -> Result<(), Failure> {
        match self.0 {
            "get" => Err(Failure::Denied),
            "timeout" => std::future::pending().await,
            _ => Ok(()),
        }
    }
    async fn head(
        &self,
        _: &str,
    ) -> Result<Option<ai_image_bridge::config::storage::Metadata>, Failure> {
        if self.0 == "head" {
            Err(Failure::Denied)
        } else {
            Ok(Some(Default::default()))
        }
    }
    async fn delete(&self, _: &str) -> Result<(), Failure> {
        if self.0 == "delete" {
            Err(Failure::Denied)
        } else {
            Ok(())
        }
    }
}
#[tokio::test(start_paused = true)]
async fn permissions_matrix() {
    use ai_image_bridge::config::storage::Outcome;
    for (fail, clean) in [
        ("put", false),
        ("get", false),
        ("head", false),
        ("delete", true),
        ("timeout", false),
        ("delete", false),
        ("ok", true),
    ] {
        let home = tempfile::tempdir().unwrap();
        let mut store = Store::open(home.path(), Keys::default()).unwrap();
        let mut v = Verification::default();
        let mut p = profile();
        p.retention_days = clean.then_some(1);
        let (_tx, rx) = tokio::sync::oneshot::channel();
        let result = v
            .tracked_test(
                &store,
                p.clone(),
                Zeroizing::new(b"synthetic".to_vec()),
                |_, _| Ok(Permissions(fail)),
                &Time(0),
                rx,
            )
            .await;
        let allowed = fail == "ok" || (fail == "delete" && !clean);
        assert_eq!(result.is_ok(), allowed);
        assert_eq!(v.1.allowed, allowed);
        match fail {
            "put" => assert_eq!(v.1.put, Outcome::Denied),
            "get" => assert_eq!(v.1.get, Outcome::Denied),
            "head" => assert_eq!(v.1.head, Outcome::Denied),
            "timeout" => assert_eq!(v.1.get, Outcome::Timeout),
            "delete" => {
                assert_eq!(v.1.delete, Outcome::Denied);
                assert!(v.1.retained);
                assert_eq!(store.track_probe(&p, "nonexistent", false).unwrap(), 1);
            }
            _ => assert_eq!(v.1.delete, Outcome::Passed),
        }
        assert_eq!(v.save(&mut store, &Time(1)).is_ok(), allowed);
        assert_eq!(v.enable(&mut store, &Time(2), true).is_ok(), allowed);
    }
}

#[test]
fn rule_policy_restart() {
    use ai_image_bridge::config::{Conversion, FailurePolicy};
    let home = tempfile::tempdir().unwrap();
    let open = || Store::open(home.path(), Keys::default()).unwrap();
    let mut cfg = Settings::default();
    cfg.listeners.push(
        serde_json::from_str(r#"{"port":17890,"name":"old","base_url":"https://example.org/v1"}"#)
            .unwrap(),
    );
    open().save(&cfg).unwrap();
    let mut loaded = open().load().unwrap();
    let r = &mut loaded.listeners[0];
    assert_eq!(r.conversion, Conversion::Inherit);
    assert_eq!(r.failure, FailurePolicy::Inherit);
    let id = r.id.clone();
    assert!(!id.is_empty());
    r.port = 17893;
    r.conversion = Conversion::On;
    r.failure = FailurePolicy::Stop;
    open().save(&loaded).unwrap();
    let r = open().load().unwrap().listeners.remove(0);
    assert_eq!(r.id, id);
    assert_eq!(r.conversion, Conversion::On);
    assert_eq!(r.failure, FailurePolicy::Stop);
}
