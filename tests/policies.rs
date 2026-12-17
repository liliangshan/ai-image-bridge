use ai_image_bridge::{
    cache::Cache,
    config::{
        storage::{Failure, Objects},
        Conversion, FailurePolicy, ListenerConfig, Profile,
    },
    proxy::{self, Live, Pipeline},
    Bridge,
};
use axum::{Extension, Router};
use reqwest::Url;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering::SeqCst},
        Arc,
    },
    time::SystemTime,
};

struct Fail(Arc<AtomicUsize>);
impl Objects for Fail {
    async fn upload(&self, _: &str, _: &[u8], _: &str) -> Result<(), Failure> {
        self.0.fetch_add(1, SeqCst);
        Err(Failure::Transport)
    }
    fn sign(&self, _: &str, _: SystemTime) -> Result<Url, Failure> {
        Err(Failure::Transport)
    }
    async fn verify(&self, _: Url, _: &[u8]) -> Result<(), Failure> {
        unreachable!()
    }
    async fn delete(&self, _: &str) -> Result<(), Failure> {
        unreachable!()
    }
}
#[tokio::test]
async fn independent_policies() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Arc::new(
        Cache::open_with_key(dir.path(), 2, zeroize::Zeroizing::new([5; 32]))
            .await
            .unwrap(),
    );
    let p:Profile=serde_json::from_value(serde_json::json!({"name":"mock","kind":"aws-s3","region":"us-east-1","bucket":"images","prefix":"img/","enabled":true,"signedUrlTtlMinutes":60,"onFailure":"stop"})).unwrap();
    let live = Live::default();
    let puts = Arc::new(AtomicUsize::new(0));
    let calls = Arc::new(AtomicUsize::new(0));
    let n = calls.clone();
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let local = Url::parse(&format!(
        "http://{}/team/v1?x=fixed",
        socket.local_addr().unwrap()
    ))
    .unwrap();
    let app = Router::new().fallback(move |uri: axum::http::Uri, body: String| {
        n.fetch_add(1, SeqCst);
        async move {
            assert_eq!(uri.to_string(), "/team/v1/responses?x=fixed&y=2");
            body
        }
    });
    tokio::spawn(async move { axum::serve(socket, app).await.unwrap() });
    let router = proxy::router(4096)
        .unwrap()
        .layer(Extension(local))
        .layer(Extension(live.clone()));
    let mut bridge = Bridge::default();
    for (port, conversion, failure) in [
        (17890, Conversion::On, FailurePolicy::Inline),
        (17891, Conversion::On, FailurePolicy::Stop),
        (17892, Conversion::Off, FailurePolicy::Stop),
    ] {
        let r = ListenerConfig {
            id: port.to_string(),
            name: "test".into(),
            port,
            base_url: "https://gateway.invalid/v1?x=fixed".into(),
            conversion,
            failure,
        };
        bridge.start(&r, router.clone()).await.unwrap();
    }
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let raw = r#"{ "input":[{"content":[{"type":"input_image","image_url":"data:image/gif;base64,R0lGODlh"}]}]}"#;
    let send = |port: u16| {
        client
            .post(format!(
                "http://127.0.0.1:{port}/v1/responses?x=ignored&y=2"
            ))
            .header("content-type", "application/json")
            .body(raw)
            .send()
    };
    assert_eq!(send(17891).await.unwrap().text().await.unwrap(), raw);
    assert_eq!(puts.load(SeqCst), 0);
    live.pipeline.send_replace(Some(
        Pipeline::new(&p, "a", cache, 4096, Fail(puts.clone())).unwrap(),
    ));
    let (a, b, c) = tokio::join!(send(17890), send(17891), send(17892));
    assert_eq!(a.unwrap().text().await.unwrap(), raw);
    assert_eq!(b.unwrap().status(), 502);
    assert_eq!(c.unwrap().text().await.unwrap(), raw);
    assert_eq!(calls.load(SeqCst), 3);
    assert_eq!(puts.load(SeqCst), 1);
    live.blocked.store(true, SeqCst);
    assert_eq!(send(17890).await.unwrap().status(), 502);
    assert_eq!(send(17892).await.unwrap().text().await.unwrap(), raw);
    bridge.shutdown().await;
}
