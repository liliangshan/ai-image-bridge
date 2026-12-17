use ai_image_bridge::{
    cache::Cache,
    config::{
        storage::{Failure, Objects},
        Profile,
    },
    proxy::{self, Pipeline},
};
use reqwest::Url;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        Arc,
    },
    time::{Duration, SystemTime},
};
use tokio::{sync::Semaphore, time::timeout};

struct Gate {
    started: Semaphore,
    release: Semaphore,
    active: AtomicUsize,
    peak: AtomicUsize,
}
struct Upload(Arc<Gate>);
struct Active<'a>(&'a AtomicUsize);
impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}
impl Objects for Upload {
    async fn upload(&self, _: &str, _: &[u8], _: &str) -> Result<(), Failure> {
        let _guard = Active(&self.0.active);
        self.0
            .peak
            .fetch_max(self.0.active.fetch_add(1, SeqCst) + 1, SeqCst);
        self.0.started.add_permits(1);
        self.0.release.acquire().await.unwrap().forget();
        Ok(())
    }
    fn sign(&self, key: &str, _: SystemTime) -> Result<Url, Failure> {
        Ok(Url::parse(&format!("https://store.invalid/{key}")).unwrap())
    }
    async fn verify(&self, _: Url, _: &[u8]) -> Result<(), Failure> {
        Err(Failure::Missing)
    }
    async fn delete(&self, _: &str) -> Result<(), Failure> {
        unreachable!()
    }
}
async fn serve(app: axum::Router) -> Url {
    let s = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!("http://{}/v1/responses", s.local_addr().unwrap())).unwrap();
    tokio::spawn(async move { axum::serve(s, app).await.unwrap() });
    url
}
fn batch(start: u8) -> String {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use serde_json::json;
    let parts: Vec<_> = (start..start + 4)
        .map(|i| {
            let encoded = STANDARD.encode([71, 73, 70, 56, 57, 97, i]);
            json!({"type":"input_image","image_url":format!("data:image/gif;base64,{encoded}")})
        })
        .collect();
    json!({"input":[{"role":"user","content":parts}]}).to_string()
}

#[tokio::test]
async fn batch_overlap_shared_budget_and_disconnect() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Arc::new(
        Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([6; 32]))
            .await
            .unwrap(),
    );
    let gate = Arc::new(Gate {
        started: Semaphore::new(0),
        release: Semaphore::new(0),
        active: AtomicUsize::new(0),
        peak: AtomicUsize::new(0),
    });
    let profile:Profile=serde_json::from_value(serde_json::json!({"name":"test","kind":"aws-s3","region":"us-east-1","bucket":"images","prefix":"img/","enabled":true,"signedUrlTtlMinutes":60,"onFailure":"stop"})).unwrap();
    let upstream = serve(axum::Router::new().fallback(|body: String| async move { body })).await;
    let mut ports = Vec::new();
    for _ in 0..2 {
        let pipeline = Pipeline::new(
            &profile,
            "account",
            cache.clone(),
            4096,
            Upload(gate.clone()),
        )
        .unwrap();
        ports.push(
            serve(
                proxy::router(4096)
                    .unwrap()
                    .layer(axum::Extension(upstream.clone()))
                    .layer(axum::Extension(pipeline)),
            )
            .await,
        );
    }
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()
        .unwrap();
    let start = |i: usize, n| {
        tokio::spawn(
            client
                .post(ports[i].clone())
                .header("content-type", "application/json")
                .body(batch(n))
                .send(),
        )
    };
    let first = start(0, 1);
    timeout(Duration::from_secs(4), gate.started.acquire_many(2))
        .await
        .unwrap()
        .unwrap()
        .forget();
    let second = start(1, 30);
    assert!(timeout(Duration::from_millis(100), gate.started.acquire())
        .await
        .is_err());
    first.abort();
    let _ = first.await;
    // No release tokens exist yet: the second port can progress only after cancellation.
    timeout(Duration::from_secs(4), gate.started.acquire_many(2))
        .await
        .unwrap()
        .unwrap()
        .forget();
    gate.release.add_permits(4);
    let response = second.await.unwrap().unwrap();
    assert_eq!(response.status(), 200);
    let body = response.text().await.unwrap();
    assert_eq!(body.matches("https://store.invalid/").count(), 4);
    assert_eq!(gate.active.load(SeqCst), 0);
    assert_eq!(gate.peak.load(SeqCst), 2);
}
