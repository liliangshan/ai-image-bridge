use ai_image_bridge::{
    cache::{Cache, Scope},
    config::{
        storage::{Failure, Objects},
        Profile,
    },
    images::Image,
    Clock,
};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        Arc, Mutex,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::Url;
#[derive(Default)]
struct Mock {
    time: AtomicUsize,
    deletes: AtomicUsize,
    uploads: AtomicUsize,
    signs: AtomicUsize,
    heads: AtomicUsize,
    gets: AtomicUsize,
    failure: AtomicUsize,
    active: AtomicUsize,
    after_put: tokio::sync::Notify,
    renewing: tokio::sync::Notify,
    resume: tokio::sync::Notify,
    overlap: tokio::sync::OnceCell<tokio::sync::Barrier>,
    remote: Option<std::path::PathBuf>,
    peak: AtomicUsize,
    objects: Mutex<HashMap<String, Vec<u8>>>,
}
impl Clock for Mock {
    fn now(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(self.time.load(SeqCst) as u64)
    }
}
impl Objects for Mock {
    async fn upload_version(
        &self,
        key: &str,
        bytes: &[u8],
        mime: &str,
    ) -> Result<Option<String>, Failure> {
        self.upload(key, bytes, mime).await?;
        Ok(Some("v1".into()))
    }
    async fn head(
        &self,
        key: &str,
    ) -> Result<Option<ai_image_bridge::config::storage::Metadata>, Failure> {
        self.heads.fetch_add(1, SeqCst);
        let mode = self.failure.load(SeqCst);
        match mode {
            4 => return Err(Failure::Transport),
            7 => return Err(Failure::Denied),
            8 => return Err(Failure::Timeout),
            _ => {}
        }
        let objects = self.objects.lock().unwrap();
        let data = objects.get(key).ok_or(Failure::Missing)?;
        let version = match mode {
            6 | 9 => None,
            10 => Some("v2".into()),
            _ => Some("v1".into()),
        };
        Ok(Some(ai_image_bridge::config::storage::Metadata {
            version,
            size: Some(data.len()),
            sha256: None,
        }))
    }
    async fn upload(&self, key: &str, data: &[u8], _: &str) -> Result<(), Failure> {
        let ordinal = self.uploads.fetch_add(1, SeqCst);
        if self.failure.load(SeqCst) == 1 {
            return Err(Failure::Transport);
        }
        self.peak
            .fetch_max(self.active.fetch_add(1, SeqCst) + 1, SeqCst);
        if let Some(dir) = &self.remote {
            std::fs::write(dir.join("object"), data).unwrap();
            std::fs::write(dir.join("key"), key).unwrap();
            std::process::exit(75);
        }
        if let Some(barrier) = self.overlap.get().filter(|_| ordinal < 3) {
            tokio::time::timeout(Duration::from_secs(5), barrier.wait())
                .await
                .unwrap();
        }
        tokio::task::yield_now().await;
        self.objects
            .lock()
            .unwrap()
            .insert(key.into(), data.to_vec());
        self.active.fetch_sub(1, SeqCst);
        self.after_put.notify_one();
        if self.failure.load(SeqCst) == 3 {
            std::future::pending::<()>().await;
        }
        Ok(())
    }
    fn sign(&self, key: &str, expiry: SystemTime) -> Result<Url, Failure> {
        self.signs.fetch_add(1, SeqCst);
        if self.failure.load(SeqCst) == 2 {
            return Err(Failure::Transport);
        }
        Ok(Url::parse(&format!(
            "https://mock.invalid/{key}?until={}",
            expiry.duration_since(UNIX_EPOCH).unwrap().as_secs()
        ))
        .unwrap())
    }
    async fn verify_digest(&self, url: Url, size: usize, digest: &str) -> Result<(), Failure> {
        use sha2::{Digest, Sha256};
        use std::fmt::Write;
        if self.failure.load(SeqCst) == 4 {
            return Err(Failure::Transport);
        }
        let objects = self.objects.lock().unwrap();
        let bytes = objects.get(&url.path()[1..]).ok_or(Failure::Missing)?;
        let mut hash = String::new();
        for byte in Sha256::digest(bytes) {
            write!(hash, "{byte:02x}").unwrap();
        }
        if hash != digest || bytes.len() != size {
            return Err(Failure::Invalid);
        }
        Ok(())
    }
    async fn verify(&self, url: Url, expected: &[u8]) -> Result<(), Failure> {
        self.gets.fetch_add(1, SeqCst);
        if self.failure.load(SeqCst) == 6 {
            self.renewing.notify_one();
            self.resume.notified().await;
        }
        let objects = self.objects.lock().unwrap();
        let bytes = objects.get(&url.path()[1..]).ok_or(Failure::Missing)?;
        assert_eq!(bytes, expected);
        Ok(())
    }
    async fn delete(&self, key: &str) -> Result<(), Failure> {
        if self.deletes.fetch_add(1, SeqCst) == 0 && self.failure.load(SeqCst) == 11 {
            return Err(Failure::Denied);
        }
        if self.failure.load(SeqCst) == 5 {
            return Err(Failure::Transport);
        }
        self.objects.lock().unwrap().remove(key);
        Ok(())
    }
}
fn scope(id: &str) -> Scope {
    let p:Profile=serde_json::from_value(serde_json::json!({"name":"mock","kind":"aws-s3","region":"us-east-1","bucket":"images","prefix":"img/","enabled":false,"signedUrlTtlMinutes":10,"onFailure":"stop"})).unwrap();
    Scope::new(&p, id).unwrap()
}
fn image(n: u8) -> Image {
    Image {
        bytes: vec![n],
        mime: "image/png".into(),
    }
}

#[tokio::test]
async fn restart_expiry_isolation_and_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let s = Mock::default();
    let a = scope("a");
    let b = scope("b");
    let img = image(1);
    let cache = Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([7; 32]))
        .await
        .unwrap();
    let (first, uploaded) = cache.resolve(&a, &s, &s, &img).await.unwrap();
    assert!(uploaded);
    assert!(cache.resolve(&b, &s, &s, &img).await.unwrap().1);
    drop(cache);
    let cache = Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([7; 32]))
        .await
        .unwrap();
    assert_eq!(
        cache.resolve(&a, &s, &s, &img).await.unwrap(),
        (first.clone(), false)
    );
    assert_eq!(s.signs.load(SeqCst), 2);
    s.time.store(601, SeqCst);
    let (renewed, uploaded) = cache.resolve(&a, &s, &s, &img).await.unwrap();
    assert!(!uploaded);
    assert_eq!(first.path(), renewed.path());
    assert_ne!(first, renewed);
    assert_eq!(
        cache
            .cleanup(&a, &s, &s, Some(Duration::ZERO))
            .await
            .unwrap(),
        0
    );
    s.objects.lock().unwrap().remove(&first.path()[1..]);
    s.time.store(1202, SeqCst);
    let (new, uploaded) = cache.resolve(&a, &s, &s, &img).await.unwrap();
    assert!(uploaded);
    assert_ne!(new.path(), first.path());
    assert_eq!(s.uploads.load(SeqCst), 3);
    s.objects
        .lock()
        .unwrap()
        .insert("img/unrelated".into(), vec![7]);
    drop(cache);
    let cache = Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([7; 32]))
        .await
        .unwrap();
    assert_eq!(
        cache
            .cleanup(&a, &s, &s, Some(Duration::ZERO))
            .await
            .unwrap(),
        0
    );
    s.time.store(1803, SeqCst);
    assert_eq!(cache.cleanup(&a, &s, &s, None).await.unwrap(), 0);
    assert_eq!(
        cache
            .cleanup(&a, &s, &s, Some(Duration::ZERO))
            .await
            .unwrap(),
        1
    );
    let objects = s.objects.lock().unwrap();
    assert_eq!(objects.len(), 2);
    assert!(objects.contains_key("img/unrelated"));
    assert!(!objects.contains_key(&new.path()[1..]));
}

#[tokio::test]
async fn ports_share_upload_limit_and_links() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Arc::new(
        Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([7; 32]))
            .await
            .unwrap(),
    );
    let store = Arc::new(Mock::default());
    let mut ports = Vec::new();
    let mut servers = Vec::new();
    for _ in 0..2 {
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        ports.push(socket.local_addr().unwrap());
        let c = cache.clone();
        let s = store.clone();
        let app = axum::Router::new().route(
            "/",
            axum::routing::post(move || {
                let c = c.clone();
                let s = s.clone();
                async move {
                    c.resolve(&scope("a"), &*s, &*s, &image(1))
                        .await
                        .unwrap()
                        .0
                        .to_string()
                }
            }),
        );
        servers.push(tokio::spawn(async move {
            axum::serve(socket, app).await.unwrap()
        }));
    }
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let links = futures_util::future::join_all((0..10).map(|i| {
        let req = client.post(format!("http://{}/", ports[i % 2]));
        async move { req.send().await.unwrap().text().await.unwrap() }
    }))
    .await;
    assert!(links.iter().all(|l| l == &links[0]));
    assert_eq!(store.uploads.load(SeqCst), 1);
    for task in servers {
        task.abort();
    }
    store.overlap.set(tokio::sync::Barrier::new(2)).unwrap();
    let s = &*store;
    let c = &*cache;
    futures_util::future::join_all(
        (2..12).map(|n| async move { c.resolve(&scope("a"), s, s, &image(n)).await.unwrap() }),
    )
    .await;
    assert_eq!(store.peak.load(SeqCst), 2);
}

#[tokio::test]
async fn collision_keeps_separate_encrypted_links() {
    let dir = tempfile::tempdir().unwrap();
    let store = Mock::default();
    let scope = scope("account");
    // Two distinct 128-byte Wang/Yu collision blocks at the decoded-byte boundary.
    let raw="d131dd02c5e6eec4693d9a0698aff95c2fcab58712467eab4004583eb8fb7f8955ad340609f4b30283e488832571415a085125e8f7cdc99fd91dbdf280373c5bd8823e3156348f5bae6dacd436c919c6dd53e2b487da03fd02396306d248cda0e99f33420f577ee8ce54b67080a80d1ec69821bcb6a8839396f9652b6ff72a70";
    let mut a = image(0);
    a.bytes = (0..raw.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&raw[i..i + 2], 16).unwrap())
        .collect();
    let mut b = image(0);
    b.bytes = a.bytes.clone();
    for i in [19, 45, 59, 83, 109, 123] {
        b.bytes[i] ^= 128;
    }
    assert_ne!(a.bytes, b.bytes);
    assert_eq!(md5::compute(&a.bytes), md5::compute(&b.bytes));
    let open = || Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([7; 32]));
    let cache = open().await.unwrap();
    let left = cache.resolve(&scope, &store, &store, &a).await.unwrap().0;
    let right = cache.resolve(&scope, &store, &store, &b).await.unwrap().0;
    assert_ne!(left, right);
    drop(cache);
    let file = dir.path().join("images.json");
    let raw = std::fs::read_to_string(&file).unwrap();
    assert!(!raw.contains("mock.invalid") && !raw.contains("79054025255fb1a26e4bc422aef54eb4"));
    assert!(!dir.path().join("cache.sqlite3").exists());
    assert!(
        Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([8; 32]))
            .await
            .is_err()
    );
    let cache = open().await.unwrap();
    for (img, url) in [(&a, left), (&b, right)] {
        assert_eq!(
            cache.resolve(&scope, &store, &store, img).await.unwrap(),
            (url, false)
        );
    }
    assert_eq!(store.uploads.load(SeqCst), 2);
    assert_eq!(store.signs.load(SeqCst), 2);
}
#[tokio::test]
async fn failures_never_publish_links() {
    let dir = tempfile::tempdir().unwrap();
    let s = Mock::default();
    let cache = Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([9; 32]))
        .await
        .unwrap();
    let scope = scope("test");
    cache.resolve(&scope, &s, &s, &image(1)).await.unwrap();
    let path = dir.path().join("images.json");
    for failure in [1, 2] {
        s.failure.store(failure, SeqCst);
        assert_eq!(
            cache
                .resolve(&scope, &s, &s, &image(failure as u8 + 1))
                .await,
            Err(Failure::Transport)
        );
        assert!(!std::fs::read_to_string(&path)
            .unwrap()
            .contains("mock.invalid"));
    }
    s.failure.store(0, SeqCst);
    assert_eq!(cache.reconcile(&scope, &s, &s).await.unwrap(), 1);
    assert!(!cache.resolve(&scope, &s, &s, &image(3)).await.unwrap().1);
    assert!(cache.resolve(&scope, &s, &s, &image(2)).await.unwrap().1);
}

#[tokio::test]
async fn interrupted_put_recovery() {
    for mode in ["abort", "write"] {
        let dir = tempfile::tempdir().unwrap();
        let open = || Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([8; 32]));
        let cache = Arc::new(open().await.unwrap());
        let s = Arc::new(Mock::default());
        s.failure.store(3, SeqCst);
        let c = cache.clone();
        let m = s.clone();
        let job = tokio::spawn(async move { c.resolve(&scope("a"), &*m, &*m, &image(1)).await });
        tokio::time::timeout(Duration::from_secs(3), s.after_put.notified())
            .await
            .unwrap();
        job.abort();
        assert!(job.await.unwrap_err().is_cancelled());
        drop(cache);
        let cache = open().await.unwrap();
        let a = scope("a");
        s.failure.store(4, SeqCst);
        assert_eq!(cache.reconcile(&a, &*s, &*s).await, Err(Failure::Transport));
        assert_eq!(
            cache
                .cleanup(&a, &*s, &*s, Some(Duration::ZERO))
                .await
                .unwrap(),
            0
        );
        s.failure.store(0, SeqCst);
        if mode == "write" {
            let lock = dir.path().join("images.json.lock");
            std::fs::remove_file(&lock).unwrap();
            std::fs::create_dir(&lock).unwrap();
            assert_eq!(cache.reconcile(&a, &*s, &*s).await, Err(Failure::Index));
            std::fs::remove_dir(lock).unwrap();
        }
        assert_eq!(cache.reconcile(&a, &*s, &*s).await.unwrap(), 1);
        assert!(!cache.resolve(&a, &*s, &*s, &image(1)).await.unwrap().1);
        assert_eq!(s.uploads.load(SeqCst), 1);
    }
}
#[tokio::test]
async fn no_put_without_journal() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open_with_key(dir.path(), 1, zeroize::Zeroizing::new([9; 32]))
        .await
        .unwrap();
    let s = Mock::default();
    std::fs::create_dir(dir.path().join("images.json.lock")).unwrap();
    assert_eq!(
        cache.resolve(&scope("a"), &s, &s, &image(1)).await,
        Err(Failure::Index)
    );
    assert_eq!(s.uploads.load(SeqCst), 0);
}

#[tokio::test]
async fn process_exit_after_put() {
    if let Some(dir) = std::env::var_os("BRIDGE_R04_CHILD") {
        let dir = std::path::PathBuf::from(dir);
        let cache = Cache::open_with_key(&dir, 1, zeroize::Zeroizing::new([5; 32]))
            .await
            .unwrap();
        let store = Mock {
            remote: Some(dir),
            ..Default::default()
        };
        cache
            .resolve(&scope("a"), &store, &store, &image(1))
            .await
            .unwrap();
        panic!("expected abrupt exit");
    }
    let dir = tempfile::tempdir().unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "process_exit_after_put"])
        .env("BRIDGE_R04_CHILD", dir.path())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(75));
    let cache = Cache::open_with_key(dir.path(), 1, zeroize::Zeroizing::new([5; 32]))
        .await
        .unwrap();
    let s = Mock::default();
    let key = std::fs::read_to_string(dir.path().join("key")).unwrap();
    s.objects.lock().unwrap().insert(key.clone(), vec![99]);
    assert_eq!(
        cache.reconcile(&scope("a"), &s, &s).await,
        Err(Failure::Invalid)
    );
    assert_eq!(
        cache
            .cleanup(&scope("a"), &s, &s, Some(Duration::ZERO))
            .await
            .unwrap(),
        0
    );
    assert!(s.objects.lock().unwrap().contains_key(&key));
    s.objects
        .lock()
        .unwrap()
        .insert(key, std::fs::read(dir.path().join("object")).unwrap());
    assert_eq!(cache.reconcile(&scope("a"), &s, &s).await.unwrap(), 1);
    assert!(
        !cache
            .resolve(&scope("a"), &s, &s, &image(1))
            .await
            .unwrap()
            .1
    );
    assert_eq!(s.uploads.load(SeqCst), 0);
}

#[tokio::test]
async fn retention_boundary_restart_and_renewal() {
    let dir = tempfile::tempdir().unwrap();
    let open = || Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([2; 32]));
    let s = Arc::new(Mock::default());
    let day = Some(Duration::from_secs(86400));
    let a = scope("a");
    let c = open().await.unwrap();
    c.resolve(&a, &*s, &*s, &image(1)).await.unwrap();
    drop(c);
    let c = Arc::new(open().await.unwrap());
    s.time.store(86399, SeqCst);
    assert_eq!(c.cleanup(&a, &*s, &*s, day).await.unwrap(), 0);
    s.time.store(86400, SeqCst);
    assert_eq!(c.cleanup(&scope("b"), &*s, &*s, day).await.unwrap(), 0);
    s.failure.store(5, SeqCst);
    assert_eq!(c.cleanup(&a, &*s, &*s, day).await, Err(Failure::Transport));
    s.failure.store(6, SeqCst);
    let (cache, m) = (c.clone(), s.clone());
    let renewal = tokio::spawn(async move {
        cache
            .resolve(&scope("a"), &*m, &*m, &image(1))
            .await
            .unwrap()
    });
    tokio::time::timeout(Duration::from_secs(3), s.renewing.notified())
        .await
        .unwrap();
    let cleanup = c.cleanup(&a, &*s, &*s, day);
    tokio::pin!(cleanup);
    assert!(
        tokio::time::timeout(Duration::from_millis(30), &mut cleanup)
            .await
            .is_err()
    );
    s.resume.notify_one();
    renewal.await.unwrap();
    assert_eq!(cleanup.await.unwrap(), 0);
    s.time.store(172800, SeqCst);
    assert_eq!(c.cleanup(&a, &*s, &*s, day).await.unwrap(), 1);
}

#[tokio::test]
async fn head_revalidation_and_error_isolation() {
    let dir = tempfile::tempdir().unwrap();
    let open = || Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([9; 32]));
    let s = Mock::default();
    let account = scope("a");
    let img = image(3);
    open()
        .await
        .unwrap()
        .resolve(&account, &s, &s, &img)
        .await
        .unwrap();
    let cache = open().await.unwrap();
    assert!(!cache.resolve(&account, &s, &s, &img).await.unwrap().1);
    s.time.store(601, SeqCst);
    assert!(!cache.resolve(&account, &s, &s, &img).await.unwrap().1);
    assert_eq!(s.heads.load(SeqCst), 2);
    assert_eq!(s.gets.load(SeqCst), 0);
    s.time.store(1202, SeqCst);
    for (mode, error) in [
        (7, Failure::Denied),
        (8, Failure::Timeout),
        (10, Failure::Invalid),
    ] {
        s.failure.store(mode, SeqCst);
        assert_eq!(cache.resolve(&account, &s, &s, &img).await, Err(error));
    }
    assert_eq!(s.uploads.load(SeqCst), 1);
    assert_eq!(s.gets.load(SeqCst), 0);
    assert_eq!(
        cache.cleanup(&account, &s, &s, Some(Duration::ZERO)).await,
        Err(Failure::Invalid)
    );
    assert_eq!(s.objects.lock().unwrap().len(), 1);
    s.failure.store(9, SeqCst);
    cache.resolve(&account, &s, &s, &img).await.unwrap();
    assert_eq!(s.gets.load(SeqCst), 1);
    s.objects.lock().unwrap().clear();
    s.time.store(1803, SeqCst);
    assert!(cache.resolve(&account, &s, &s, &img).await.unwrap().1);
    assert_eq!(s.uploads.load(SeqCst), 2);
}

#[tokio::test]
async fn local_clear_and_confirmed_partial_cleanup() {
    use ai_image_bridge::cache::Action;
    let dir = tempfile::tempdir().unwrap();
    let s = Mock::default();
    let a = scope("a");
    let open = || Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([7; 32]));
    let c = open().await.unwrap();
    for n in 1..=2 {
        c.resolve(&a, &s, &s, &image(n)).await.unwrap();
    }
    c.resolve(&scope("b"), &s, &s, &image(3)).await.unwrap();
    s.objects
        .lock()
        .unwrap()
        .insert("unrelated".into(), vec![1]);
    c.clear_local().await.unwrap();
    drop(c);
    let c = open().await.unwrap();
    let stats = c.stats().await.unwrap();
    assert_eq!(
        (stats.objects, stats.links, s.deletes.load(SeqCst)),
        (3, 0, 0)
    );
    assert!(stats.bytes > 0);
    let session = uuid::Uuid::new_v4();
    let run = |confirmation| {
        c.sweep(
            &a,
            &s,
            &s,
            Duration::ZERO,
            Action::Manual {
                session,
                confirmation,
            },
        )
    };
    let empty = run(None).await.unwrap();
    assert_eq!(empty.count, 0);
    s.time.store(700, SeqCst);
    assert!(c.resolve(&a, &s, &s, &image(1)).await.unwrap().1);
    assert!(run(Some(empty.token)).await.is_err());
    let plan = run(None).await.unwrap();
    assert_eq!((plan.count, plan.bytes, s.deletes.load(SeqCst)), (2, 2, 0));
    s.failure.store(11, SeqCst);
    let partial = run(Some(plan.token)).await.unwrap();
    assert_eq!((partial.removed, partial.failed), (1, 1));
    let retry = run(None).await.unwrap();
    assert_eq!(retry.count, 1);
    assert_eq!(run(Some(retry.token)).await.unwrap().removed, 1);
    assert_eq!(s.objects.lock().unwrap().len(), 3);
    assert!(s.objects.lock().unwrap().contains_key("unrelated"));
}
