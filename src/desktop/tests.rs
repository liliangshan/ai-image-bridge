use super::*;
use ai_image_bridge::config::storage::Objects;
use ai_image_bridge::{config::PROFILE_DIR, proxy};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use zeroize::Zeroizing;
#[derive(Clone, Default)]
struct Keys(Arc<AtomicBool>);
impl Keychain for Keys {
    fn get(&self, _: &str) -> Result<Zeroizing<Vec<u8>>, Error> {
        if self.0.load(SeqCst) {
            Err(Error::Keychain)
        } else {
            Ok(Zeroizing::new(vec![9; 32]))
        }
    }
    fn put(&self, _: &str, _: &[u8]) -> Result<(), Error> {
        panic!()
    }
    fn remove(&self, _: &str) -> Result<(), Error> {
        panic!()
    }
}
struct Mock;
impl Objects for Mock {
    async fn upload(&self, key: &str, _: &[u8], _: &str) -> Result<(), Failure> {
        if key.contains("_probe/") {
            Ok(())
        } else {
            Err(Failure::Transport)
        }
    }
    fn sign(&self, key: &str, _: SystemTime) -> Result<tauri::Url, Failure> {
        Ok(tauri::Url::parse(&format!("https://mock.invalid/{key}")).unwrap())
    }
    async fn verify(&self, url: tauri::Url, _: &[u8]) -> Result<(), Failure> {
        if url.path().contains("/_probe/") {
            Ok(())
        } else {
            Err(Failure::Missing)
        }
    }
    async fn delete(&self, _: &str) -> Result<(), Failure> {
        Ok(())
    }
}
async fn verified(name: &str) -> Verification {
    let p:Profile=serde_json::from_value(serde_json::json!({"name":name,"kind":"aws-s3","region":"us-east-1","bucket":name,"prefix":"img/","enabled":false,"signedUrlTtlMinutes":60,"onFailure":"stop"})).unwrap();
    let mut proof = Verification::default();
    let (_tx, rx) = oneshot::channel();
    proof
        .test(
            p,
            Zeroizing::new(b"invalid-provider-credentials".to_vec()),
            |_, _| Ok(Mock),
            &Now,
            rx,
        )
        .await
        .unwrap();
    proof
}
async fn serve(app: axum::Router) -> String {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", socket.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    url
}
async fn check(ports: &[String], status: u16) {
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    for port in ports {
        let response=client.post(format!("{port}/v1/responses")).header("content-type","application/json").body(r#"{"input":[{"content":[{"type":"input_image","image_url":"data:image/gif;base64,R0lGODlh"}]}]}"#).send().await.unwrap();
        assert_eq!(response.status(), status);
    }
}

#[tokio::test]
async fn storage_commit_boundaries() {
    let home = tempfile::tempdir().unwrap();
    let keys = Keys::default();
    let open = || Store::open(home.path(), keys.clone()).unwrap();
    let mut store = open();
    let cloud = Cloud::default();
    let cache = Arc::new(
        Cache::open_with_key(home.path(), 2, Zeroizing::new([1; 32]))
            .await
            .unwrap(),
    );
    assert!(cloud.cache.set(cache.clone()).is_ok());
    let mut proof = verified("original").await;
    proof.save(&mut store, &Now).unwrap();
    assert!(cloud.prepare(&store, false).await.is_err());
    assert!(!open().load().unwrap().storage.unwrap().enabled);
    let mut profile = store.load().unwrap().storage.unwrap();
    profile.enabled = true;
    let live = Pipeline::new(&profile, "original", cache, 4096, Mock).unwrap();
    cloud
        .commit(Some(live), || proof.enable(&mut store, &Now, true))
        .await
        .unwrap();
    let up = serve(axum::Router::new().fallback(|| async { "ok" })).await;
    let mut ports = vec![];
    for _ in 0..2 {
        ports.push(
            serve(
                proxy::router(4096)
                    .unwrap()
                    .layer(axum::Extension(tauri::Url::parse(&up).unwrap()))
                    .layer(axum::Extension(cloud.live.clone())),
            )
            .await,
        );
    }
    check(&ports, 502).await;
    let mut next = verified("replacement").await;
    keys.0.store(true, SeqCst);
    assert!(cloud
        .commit(None, || next.save(&mut store, &Now))
        .await
        .is_err());
    keys.0.store(false, SeqCst);
    check(&ports, 502).await;
    assert!(open().load().unwrap().storage.unwrap().enabled);
    let mut cfg = store.load().unwrap();
    cfg.storage.as_mut().unwrap().enabled = false;
    let lock = home.path().join(PROFILE_DIR).join("config.json.lock");
    std::fs::remove_file(&lock).unwrap();
    std::fs::create_dir(&lock).unwrap();
    assert!(cloud
        .commit(None, || store.save(&cfg).map_err(Failure::Config))
        .await
        .is_err());
    assert!(cloud
        .commit(None, || next.save(&mut store, &Now))
        .await
        .is_err());
    std::fs::remove_dir(lock).unwrap();
    check(&ports, 502).await;
    let prior = open().load().unwrap().storage.unwrap();
    assert!(prior.enabled);
    assert_eq!(prior.name, "original");
    let lease = cloud.live.transition.read().await;
    let switch = cloud.commit(None, || {
        next.save(&mut store, &Now)?;
        Err(Failure::Config(Error::PublishedSyncFailed))
    });
    tokio::pin!(switch);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(15), &mut switch)
            .await
            .is_err()
    );
    assert_eq!(open().load().unwrap().storage.unwrap().name, "original");
    drop(lease);
    assert!(switch.await.is_err());
    let saved = open().load().unwrap().storage.unwrap();
    assert_eq!(saved.name, "replacement");
    assert!(!saved.enabled);
    check(&ports, 200).await;
}

#[tokio::test]
async fn restart_and_second_port_revalidate() {
    let home = tempfile::tempdir().unwrap();
    let keys = Keys::default();
    let open = || Store::open(home.path(), keys.clone()).unwrap();
    let mut store = open();
    let p:Profile=serde_json::from_value(serde_json::json!({"name":"approved","kind":"aws-s3","region":"us-east-1","bucket":"approved","prefix":"img/","enabled":false,"signedUrlTtlMinutes":60,"onFailure":"stop"})).unwrap();
    let mut proof = Verification::default();
    let (_tx, rx) = oneshot::channel();
    proof
        .test(
            p,
            Zeroizing::new(br#"{"access_key":"alpha","secret_key":"one"}"#.to_vec()),
            |_, _| Ok(Mock),
            &Now,
            rx,
        )
        .await
        .unwrap();
    proof.save(&mut store, &Now).unwrap();
    assert!(proof.enable(&mut store, &Now, false).is_err());
    proof.enable(&mut store, &Now, true).unwrap();
    let cloud = Cloud::default();
    assert!(cloud
        .cache
        .set(Arc::new(
            Cache::open_with_key(home.path(), 2, Zeroizing::new([1; 32]))
                .await
                .unwrap()
        ))
        .is_ok());
    let up = serve(axum::Router::new().fallback(|| async { "ok" })).await;
    let mut ports = vec![];
    for _ in 0..2 {
        cloud.restore(&open()).await.unwrap();
        assert!(cloud.live.pipeline.borrow().is_some());
        ports.push(
            serve(
                proxy::router(4096)
                    .unwrap()
                    .layer(axum::Extension(tauri::Url::parse(&up).unwrap()))
                    .layer(axum::Extension(cloud.live.clone())),
            )
            .await,
        );
    }
    store
        .replace_credentials(Zeroizing::new(b"revoked".to_vec()))
        .unwrap();
    assert!(cloud.restore(&open()).await.is_err());
    assert!(cloud.live.pipeline.borrow().is_none());
    check(&ports, 502).await;
}

#[tokio::test(start_paused = true)]
async fn schedule_retry_switch_and_quit() {
    use std::sync::atomic::AtomicUsize;
    use tokio::time::{advance, Duration};
    let cloud = Cloud::default();
    let live = cloud.live.clone();
    let worker = tokio::spawn(crate::cleanup::schedule(live.clone(), cloud.report.clone()));
    let dir = tempfile::tempdir().unwrap();
    let cache = Arc::new(
        Cache::open_with_key(dir.path(), 1, Zeroizing::new([2; 32]))
            .await
            .unwrap(),
    );
    let mut p:Profile=serde_json::from_value(serde_json::json!({"name":"demo","kind":"aws-s3","region":"us-east-1","bucket":"images","prefix":"img/","enabled":true,"signedUrlTtlMinutes":60,"onFailure":"stop"})).unwrap();
    let mut pipe = Pipeline::new(&p, "a", cache.clone(), 4096, Mock).unwrap();
    assert!(pipe.cleanup.is_none());
    p.retention_days = Some(1);
    let other = Pipeline::new(&p, "b", cache, 4096, Mock).unwrap();
    assert!(other.cleanup.is_some());
    let count = Arc::new(AtomicUsize::new(0));
    let n = count.clone();
    pipe.cleanup = Some(Arc::new(move || {
        let i = n.fetch_add(1, SeqCst);
        Box::pin(async move {
            if i == 0 {
                Err(Failure::Transport)
            } else {
                Ok(2)
            }
        })
    }));
    live.pipeline.send_replace(Some(pipe));
    tokio::task::yield_now().await;
    assert_eq!(count.load(SeqCst), 1);
    advance(Duration::from_secs(59)).await;
    tokio::task::yield_now().await;
    assert_eq!(count.load(SeqCst), 1);
    advance(Duration::from_secs(1)).await;
    tokio::task::yield_now().await;
    assert_eq!(count.load(SeqCst), 2);
    advance(Duration::from_secs(3600)).await;
    tokio::task::yield_now().await;
    assert_eq!(count.load(SeqCst), 3);
    live.pipeline.send_replace(None);
    tokio::task::yield_now().await;
    advance(Duration::from_secs(86400)).await;
    tokio::task::yield_now().await;
    assert_eq!(count.load(SeqCst), 3);
    live.pipeline.send_replace(Some(other));
    tokio::task::yield_now().await;
    worker.abort();
    assert!(worker.await.unwrap_err().is_cancelled());
    assert_eq!(count.load(SeqCst), 3);
}
